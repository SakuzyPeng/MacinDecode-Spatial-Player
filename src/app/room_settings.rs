//! The binaural page's renderer choice, and the room renderer's own controls.
//!
//! SAF HRTF and the room renderer write the same two channels to the same
//! stereo device, so they share the binaural mode and its HRTF page the way
//! SAF VBAP and Triple Balance share the Speakers page. What differs is what
//! each one is handed: a SOFA dataset for SAF, and for the room a room package,
//! an optional personal HRIR and a scale. Room packages and selected
//! multi-distance HRIR collections are copied into the player's rooms directory.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::settings_rows::{self as rows, Style};
use super::{Arc, Context, DialogWake, PlayerApp, Poll, Waker, egui, theme};
use crate::backend::{
    BinauralRenderer, OutputSettings, ROOM_METRES_PER_UNIT_DEFAULT, ROOM_METRES_PER_UNIT_RANGE,
    RoomChannelOverride, RoomFieldLevel, RoomLevels, RoomQuality, RoomScale, ScreenCoordinates,
    ScreenGeometry,
};
use crate::i18n::tr;
use crate::room_package::{
    BUILTIN_MANIFEST, REVERBERATION_TOLERANCE, RoomGeometry, Surface, storage,
};
use crate::scene3d::room::RoomView;
use crate::ui_kit::{self, BadgeTone};

/// A room manifest read once for the page, keyed by its path.
pub(super) type RoomGeometrySlot = Option<(String, Result<RoomGeometry, String>)>;

/// Which of the room renderer's two packages a file dialog is choosing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RoomPackage {
    Room,
    Hrir,
}

pub(super) struct RoomPicker {
    pub(super) package: RoomPackage,
    pub(super) future: Pin<Box<dyn Future<Output = Option<PathBuf>>>>,
}

struct RoomSelection {
    package: RoomPackage,
    path: PathBuf,
    imported: bool,
    geometry: Option<RoomGeometry>,
}

pub(super) struct RoomFolder {
    root: PathBuf,
    worker: Option<JoinHandle<Result<RoomSelection, String>>>,
    cancelled: Arc<AtomicBool>,
    notice: RoomNotice,
}

/// What the importer is doing, worded by the page when it draws.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum RoomNotice {
    #[default]
    None,
    Working(RoomPackage),
    Imported(String),
}

impl RoomNotice {
    fn text(&self) -> Option<String> {
        match self {
            Self::None => None,
            Self::Working(RoomPackage::Room) => Some(tr::room_notice_importing()),
            Self::Working(RoomPackage::Hrir) => Some(tr::room_notice_preparing_hrir()),
            Self::Imported(name) => Some(tr::room_notice_imported(name.as_str())),
        }
    }
}

impl RoomFolder {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            root,
            worker: None,
            cancelled: Arc::default(),
            notice: RoomNotice::None,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.worker.is_some()
    }

    fn import(
        &mut self,
        package: RoomPackage,
        source: PathBuf,
        settings: OutputSettings,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("A room import is already running".into());
        }
        self.notice = RoomNotice::None;
        let root = self.root.clone();
        let cancelled = self.cancelled.clone();
        self.worker = Some(
            thread::Builder::new()
                .name("room-import".into())
                .spawn(move || {
                    let managed = match package {
                        RoomPackage::Room => storage::import(&root, &source, &cancelled).map(Some),
                        RoomPackage::Hrir => {
                            storage::import_hrir(&root, &source, &cancelled, |path| {
                                validate_room_hrir(&settings, path)
                            })
                        }
                    }
                    .map_err(|error| format!("Cannot open {}: {error}", source.display()))?;
                    let imported = managed.is_some();
                    let path = managed.unwrap_or(source);
                    let geometry = (package == RoomPackage::Room)
                        .then(|| RoomGeometry::read(&path))
                        .transpose()?;
                    Ok(RoomSelection {
                        package,
                        path,
                        imported,
                        geometry,
                    })
                })
                .map_err(|e| e.to_string())?,
        );
        self.notice = RoomNotice::Working(package);
        Ok(())
    }

    fn poll(&mut self, context: &egui::Context) -> Option<Result<RoomSelection, String>> {
        if !self.worker.as_ref()?.is_finished() {
            context.request_repaint_after(Duration::from_millis(50));
            return None;
        }
        let result = self
            .worker
            .take()?
            .join()
            .unwrap_or_else(|_| Err("Room import stopped unexpectedly".into()));
        self.notice = result
            .as_ref()
            .ok()
            .filter(|selection| selection.imported)
            .map_or(RoomNotice::None, |selection| {
                RoomNotice::Imported(package_label(&selection.path.to_string_lossy()))
            });
        Some(result)
    }

    pub(super) fn shutdown(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for RoomFolder {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Check the binding at the chosen room's native rate, on the import worker.
#[cfg(macinrender_output)]
fn validate_room_hrir(settings: &OutputSettings, path: &Path) -> Result<(), String> {
    let rate = if settings.room.is_empty() {
        48_000
    } else {
        RoomGeometry::read(Path::new(&settings.room))?.sample_rate
    };
    let candidate = OutputSettings {
        mode: crate::backend::SpatialBackendKind::SafBinaural,
        binaural_renderer: BinauralRenderer::Room,
        room_hrir: path
            .to_str()
            .ok_or("This renderer requires a Unicode HRIR path")?
            .to_owned(),
        ..settings.clone()
    };
    macindecode_macinrender::probe_renderer(&candidate.renderer(), rate)
}

#[cfg(not(macinrender_output))]
fn validate_room_hrir(_: &OutputSettings, _: &Path) -> Result<(), String> {
    Err("Room rendering is unavailable in this build".into())
}

impl PlayerApp {
    pub(super) fn poll_room_picker(&mut self, context: &egui::Context) {
        if let Some(result) = self.rooms.poll(context) {
            match result {
                Ok(selection)
                    if selection.package == RoomPackage::Hrir
                        || self.output.settings().binaural_renderer == BinauralRenderer::Room =>
                {
                    if let Some(geometry) = selection.geometry {
                        self.room_geometry =
                            Some((selection.path.to_string_lossy().into_owned(), Ok(geometry)));
                    }
                    self.set_room_package(selection.package, &selection.path, context);
                }
                Ok(_) => {}
                Err(error) => self.audio_settings_error = Some(error),
            }
        }
        let Some(picker) = self.room_picker.as_mut() else {
            return;
        };
        let waker = Waker::from(Arc::new(DialogWake(context.clone())));
        let Poll::Ready(path) = picker
            .future
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
        else {
            return;
        };
        let package = picker.package;
        self.room_picker = None;
        let Some(path) = path else {
            return;
        };
        self.audio_settings_error = self
            .rooms
            .import(package, path, self.output.settings().clone())
            .err();
        context.request_repaint();
    }

    fn set_room_package(&mut self, package: RoomPackage, path: &Path, context: &egui::Context) {
        let Some(path) = path.to_str() else {
            self.audio_settings_error =
                Some("This renderer requires a Unicode package path".into());
            return;
        };
        let mut settings = self.output.settings().clone();
        match package {
            RoomPackage::Room => {
                path.clone_into(&mut settings.room);
            }
            RoomPackage::Hrir => path.clone_into(&mut settings.room_hrir),
        }
        self.change_output_settings(settings, context);
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn draw_room_controls(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        let mut grid = rows::Rows::default();
        self.room_resources(ui, &mut grid, settings, context);
        let mut draft = self
            .room_levels_draft
            .take()
            .unwrap_or_else(|| settings.room_levels.clone());
        for (level, title, name, hint) in [
            (
                &mut draft.early,
                tr::room_early(),
                tr::room_early_enable(),
                tr::room_early_hint(),
            ),
            (
                &mut draft.late,
                tr::room_late(),
                tr::room_late_enable(),
                tr::room_late_hint(),
            ),
        ] {
            let line = grid.full(ui);
            global_field(ui, line, &title, &name, level, &hint);
        }
        let matrix = grid.full(ui);
        draw_per_channel_matrix(
            ui,
            matrix,
            &mut draft,
            &mut self.preferences.room_matrix,
            &mut settings.room_levels,
        );
        draft.normalize();
        self.room_levels_draft = (draft != settings.room_levels).then_some(draft);

        let scale = grid.row(ui, &tr::room_scene_unit());
        let [options, detail] = rows::cut(ui, scale, 200_f32.min(scale.width() * 0.46));
        rows::choices(
            ui,
            options,
            "scene-scale",
            &mut settings.room_scale,
            &[
                (RoomScale::Automatic, tr::room_scale_automatic()),
                (RoomScale::Fixed, tr::room_scale_fixed()),
            ],
            true,
        );
        if settings.room_scale == RoomScale::Fixed {
            let [editor, reset] = rows::tail(ui, detail, 66.);
            let mut inner = rows::child(ui, editor);
            inner
                .put(
                    editor.shrink2(egui::vec2(5., 3.)),
                    egui::DragValue::new(&mut settings.room_metres_per_unit)
                        .range(ROOM_METRES_PER_UNIT_RANGE)
                        .speed(0.01)
                        .max_decimals(2)
                        .suffix(" m"),
                )
                .on_hover_text(tr::room_scene_unit_hint());
            if rows::action(
                ui,
                reset,
                &tr::room_reset(),
                Style::Plain,
                settings.room_metres_per_unit.to_bits() != ROOM_METRES_PER_UNIT_DEFAULT.to_bits(),
            )
            .clicked()
            {
                settings.room_metres_per_unit = ROOM_METRES_PER_UNIT_DEFAULT;
            }
        } else {
            rows::text(ui, detail, &tr::room_scale_automatic_note(), theme::LABEL);
        }

        let geometry = grid.full(ui);
        let [button, details] =
            rows::cut(ui, geometry, rows::name_divider(geometry) - geometry.left());
        let show_geometry =
            disclosure(ui, button, "room-geometry-open", &tr::room_details(), false);
        match room_geometry(&mut self.room_geometry, &settings.room) {
            Ok(room) => {
                let [x, y, z] = room.dimensions;
                let [size, rate] = rows::tail(ui, details, 104.);
                rows::text(
                    ui,
                    size,
                    &format!("{x:.2} × {y:.2} × {z:.2} m"),
                    theme::TEXT,
                )
                .on_hover_text(tr::room_geometry_title());
                rows::reading(ui, rate, &format!("{} Hz", room.sample_rate));
            }
            Err(err) => {
                rows::text(ui, details, err, theme::WARNING);
            }
        }
        if show_geometry {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    self.draw_room_geometry(ui, settings);
                });
        }
        let screen = grid.full(ui);
        let [button, info] = rows::cut(ui, screen, rows::name_divider(screen) - screen.left());
        let open = disclosure(
            ui,
            button,
            "room-screen-mapping-open",
            &tr::room_screen_mapping(),
            false,
        );
        let [state, description] = rows::cut(ui, info, 76.);
        let enabled = settings.room_screen.maps();
        rows::text(
            ui,
            state,
            &if enabled {
                tr::common_on()
            } else {
                tr::common_off()
            },
            if enabled {
                theme::SUCCESS
            } else {
                theme::MUTED
            },
        );
        rows::text(
            ui,
            description,
            &tr::room_screen_mapping_note(),
            theme::LABEL,
        );
        if open {
            self.draw_room_screens(ui, settings);
        }
        if let Some(notice) = self.rooms.notice.text() {
            let line = grid.full(ui);
            rows::text(ui, line, &notice, theme::LABEL);
        }
    }

    fn room_resources(
        &mut self,
        ui: &mut egui::Ui,
        grid: &mut rows::Rows,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        let builtin = settings.room.is_empty();
        let cell = grid.row(ui, &tr::room_package_section().to_uppercase());
        let name = if builtin {
            tr::room_builtin_name()
        } else {
            package_label(&settings.room)
        };
        let tag = if builtin {
            tr::room_builtin_badge()
        } else {
            tr::room_custom_badge()
        };
        let width = if builtin { 220_f32 } else { 300. };
        let [value, actions] = rows::tail(ui, cell, width.min(cell.width() * 0.67));
        rows::text(ui, value, &name, theme::TEXT).on_hover_text(format!(
            "{tag}\n{}\n{}",
            tr::room_switch_note(),
            settings.room
        ));
        let [import, folder] = if builtin {
            rows::cut(ui, actions, actions.width() * 0.54)
        } else {
            let [buttons, reset] = rows::tail(ui, actions, actions.width() / 3.);
            if rows::action(ui, reset, &tr::room_use_builtin(), Style::Plain, true).clicked() {
                settings.room.clear();
            }
            rows::cut(ui, buttons, buttons.width() * 0.52)
        };
        if rows::action(ui, import, &tr::room_import(), Style::Plain, true).clicked() {
            self.pick_room_package(RoomPackage::Room, "", context);
        }
        if rows::action(ui, folder, &tr::room_open_folder(), Style::Plain, true)
            .on_hover_text(self.rooms.root.display().to_string())
            .clicked()
            && let Err(error) = opener::open(&self.rooms.root)
        {
            self.audio_settings_error = Some(format!("Cannot open the rooms folder: {error}"));
        }
        let hrir = grid.row(ui, &tr::room_hrir());
        let [value, buttons] = rows::tail(ui, hrir, 220_f32.min(hrir.width() * 0.59));
        let name = if !settings.room_hrir.is_empty() {
            package_label(&settings.room_hrir)
        } else if settings.room.is_empty() {
            tr::room_hrir_builtin()
        } else {
            tr::room_hrir_default()
        };
        rows::text(ui, value, &name, theme::TEXT).on_hover_text(format!(
            "{}\n{}",
            settings.room_hrir,
            tr::room_hrir_accepts()
        ));
        let [choose, reset] = rows::cut(ui, buttons, buttons.width() * 0.5);
        if rows::action(ui, choose, &tr::room_choose_hrir(), Style::Plain, true).clicked() {
            self.pick_room_package(RoomPackage::Hrir, &settings.room_hrir, context);
        }
        if rows::action(
            ui,
            reset,
            &tr::room_use_default(),
            Style::Plain,
            !settings.room_hrir.is_empty(),
        )
        .clicked()
        {
            settings.room_hrir.clear();
        }
        let quality = grid.row(ui, &tr::room_quality());
        let [options, description] = rows::cut(ui, quality, 200_f32.min(quality.width() * 0.46));
        rows::choices(
            ui,
            options,
            "room-quality",
            &mut settings.room_quality,
            &[
                (RoomQuality::Light, tr::room_quality_short_light()),
                (RoomQuality::Realtime, tr::room_quality_short_full()),
            ],
            true,
        );
        let note = match settings.room_quality {
            RoomQuality::Light => tr::room_quality_light_note(),
            RoomQuality::Realtime => tr::room_quality_realtime_note(),
        };
        rows::text(ui, description, &note, theme::LABEL).on_hover_text(tr::room_footer());
    }

    /// The two screens, edited as a draft and applied as one change.
    ///
    /// A room session fixes its screens when it is created, so every applied
    /// edit prepares a new output: dragging a value straight into the settings
    /// would rebuild the output on every frame of the drag, and would hand the
    /// renderer every half-typed geometry on the way.
    pub(super) fn draw_room_screens(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let mut draft = self.room_screen_draft.unwrap_or(settings.room_screen);
        let mut grid = rows::Rows::default();
        grid.toggle(
            ui,
            &tr::room_reproduction(),
            &mut draft.reproduction_enabled,
            &tr::room_reproduction_hint(),
        );
        if draft.reproduction_enabled {
            draw_screen_geometry(
                ui,
                &mut grid,
                "room-reproduction-grid",
                &mut draft.reproduction,
            );
        }
        let reference = grid.row(ui, &tr::room_reference());
        rows::choices(
            ui,
            reference,
            "screen-reference",
            &mut draft.reference_custom,
            &[
                (false, tr::room_reference_standard()),
                (true, tr::room_reference_custom()),
            ],
            true,
        );
        ui.interact(
            reference,
            ui.id().with("reference-hint"),
            egui::Sense::hover(),
        )
        .on_hover_text(tr::room_reference_hint());
        if draft.reference_custom {
            draw_screen_geometry(ui, &mut grid, "room-reference-grid", &mut draft.reference);
        }
        let changed = draft != settings.room_screen;
        let problem = draft.problem();
        let row = grid.full(ui);
        let [apply, body] = rows::cut(ui, row, row.width() / 3.);
        let [revert, copy] = rows::cut(ui, body, body.width() / 2.);
        if rows::action(
            ui,
            apply,
            &tr::room_apply(),
            Style::Primary,
            changed && problem.is_none(),
        )
        .clicked()
        {
            settings.room_screen = draft;
        }
        if rows::action(ui, revert, &tr::room_revert(), Style::Plain, changed).clicked() {
            draft = settings.room_screen;
        }
        if rows::action(
            ui,
            copy,
            &tr::room_copy_json(),
            Style::Plain,
            problem.is_none(),
        )
        .on_hover_text(tr::room_copy_json_hint())
        .clicked()
        {
            ui.ctx().copy_text(draft.config_json());
        }
        let mut note = |text: &str, ink| {
            let line = grid.full(ui);
            rows::text(ui, line, text, ink);
        };
        if let Some(problem) = &problem {
            note(problem, theme::WARNING);
        } else if changed {
            note(&tr::room_not_applied(), theme::LABEL);
        }
        if draft.reproduction_enabled && !draft.maps() {
            note(&tr::room_screens_match(), theme::LABEL);
        }
        note(&tr::room_screens_note(), theme::LABEL);
        self.room_screen_draft = (draft != settings.room_screen).then_some(draft);
    }

    /// The room to draw the scene in: the room renderer's, when it is the one
    /// selected to form the headphone feed, its package reads, and the room
    /// view is switched on.
    pub(super) fn room_view(&mut self) -> Option<RoomView> {
        let settings = self.output.settings();
        let array = self
            .decoder
            .snapshot()
            .metrics()
            .and_then(crate::decoder::DecodeMetrics::scene_signature)
            .and_then(|signature| signature.apac_array);
        let room = room_view_of(
            settings,
            self.room_view_enabled,
            &mut self.room_geometry,
            array,
        )?;
        let initial_room = self.output.initial_room();
        Some(room.with_placement(
            initial_room.as_deref(),
            self.output.head_snapshot().pose,
            settings.room_screen.mapping(),
        ))
    }

    /// What the chosen room is, held against the listening-room geometry
    /// recommendations, and how the current scene unit sits inside it.
    pub(super) fn draw_room_geometry(&mut self, ui: &mut egui::Ui, settings: &OutputSettings) {
        let geometry = room_geometry(&mut self.room_geometry, &settings.room);
        match geometry {
            Ok(room) => {
                let criteria = room.criteria();
                let passed = criteria.iter().filter(|c| c.met).count();
                let total = criteria.len();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(tr::room_geometry_title())
                            .size(12.5)
                            .strong()
                            .color(theme::INK),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui_kit::badge(
                            ui,
                            &tr::room_passed(passed, total),
                            if passed == total {
                                BadgeTone::Success
                            } else {
                                BadgeTone::Warning
                            },
                        );
                    });
                });
                ui.add_space(6.0);
                let [front, side, height] = room.dimensions;
                let area = front * side;
                let volume = area * height;
                let pulled = settings
                    .room_fixed_scale()
                    .map_or(0, |m| room.reach().iter().filter(|r| m > r.metres).count());
                let (clearance_text, clearance_sub) = if pulled == 0 {
                    (tr::room_clears_walls(), tr::room_unit_clear())
                } else {
                    (tr::room_pulled(pulled), tr::room_pulled_in())
                };
                ui.columns(4, |cols| {
                    ui_kit::kpi_tile(
                        &mut cols[0],
                        &tr::room_dimensions(),
                        &format!("{front:.1} × {side:.1} × {height:.1} m"),
                        &tr::room_lwh(),
                    );
                    ui_kit::kpi_tile(
                        &mut cols[1],
                        &tr::room_floor_area(),
                        &format!("{area:.1} m²"),
                        "BS.1116-3",
                    );
                    ui_kit::kpi_tile(
                        &mut cols[2],
                        &tr::room_volume(),
                        &format!("{volume:.1} m³"),
                        &tr::room_acoustic_volume(),
                    );
                    ui_kit::kpi_tile(
                        &mut cols[3],
                        &tr::room_clearance(),
                        &clearance_text,
                        &clearance_sub,
                    );
                });
                ui.add_space(6.0);
                draw_room_card(ui, room, settings.room_fixed_scale());
            }
            Err(error) => {
                ui.colored_label(theme::WARNING, error);
            }
        }
    }

    fn pick_room_package(&mut self, package: RoomPackage, current: &str, context: &egui::Context) {
        let mut dialog = rfd::AsyncFileDialog::new();
        dialog = match package {
            RoomPackage::Room => dialog
                .set_directory(&self.rooms.root)
                .add_filter(tr::room_filter_package(), &["json"]),
            // The renderer prepares a SOFA itself when the session is created.
            RoomPackage::Hrir => dialog
                .set_directory(&self.rooms.root)
                .add_filter(tr::room_filter_hrir(), &["sofa", "json"]),
        };
        if package == RoomPackage::Hrir
            && let Some(folder) = Path::new(current).parent().and_then(Path::parent)
            && folder.is_dir()
        {
            dialog = dialog.set_directory(folder);
        }
        let dialog = dialog.pick_file();
        self.room_picker = Some(RoomPicker {
            package,
            future: Box::pin(async move { dialog.await.map(|file| file.path().to_path_buf()) }),
        });
        context.request_repaint();
    }
}

pub(super) fn room_geometry<'a>(
    slot: &'a mut RoomGeometrySlot,
    path: &str,
) -> &'a Result<RoomGeometry, String> {
    // Read once per path: the page is drawn every frame, the file is not
    // edited that often.
    if slot.as_ref().is_none_or(|(read, _)| read != path) {
        let geometry = if path.is_empty() {
            RoomGeometry::parse(BUILTIN_MANIFEST)
        } else {
            RoomGeometry::read(Path::new(path))
        };
        *slot = Some((path.to_owned(), geometry));
    }
    &slot.as_ref().expect("filled above").1
}

/// The decision behind [`PlayerApp::room_view`], on its inputs alone.
pub(super) fn room_view_of(
    settings: &OutputSettings,
    enabled: bool,
    slot: &mut RoomGeometrySlot,
    array: Option<crate::apac::FixedLayout>,
) -> Option<RoomView> {
    if !enabled || !settings.room_selected() {
        return None;
    }
    let geometry = room_geometry(slot, &settings.room).as_ref().ok()?;
    let view = RoomView::new(geometry, settings.room_fixed_scale());
    #[cfg(macinrender_output)]
    if let Some(array) = array {
        return Some(view.with_apac_speakers(geometry, array));
    }
    #[cfg(not(macinrender_output))]
    let _ = array;
    Some(view)
}

fn disclosure(
    ui: &mut egui::Ui,
    cell: egui::Rect,
    id: &str,
    title: &str,
    default_open: bool,
) -> bool {
    let id = egui::Id::new(id);
    let mut open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(id))
        .unwrap_or(default_open);
    let response = ui.interact(cell, id, egui::Sense::click());
    if response.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    if response.hovered() {
        ui.painter().rect_filled(cell.shrink(1.), 0., theme::HOVER);
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title)
    });
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    ui_kit::paint_disclosure_icon(
        ui,
        &response,
        egui::pos2(cell.left() + 12., cell.center().y),
        open,
    );
    rows::text(ui, cell.with_min_x(cell.left() + 14.), title, theme::TEXT);
    open
}

fn global_field(
    ui: &mut egui::Ui,
    line: egui::Rect,
    title: &str,
    control: &str,
    level: &mut RoomFieldLevel,
    hint: &str,
) {
    let body = rows::label(ui, line, title);
    let label = ui.interact(
        line.with_max_x(body.left()),
        ui.next_auto_id().with("field-toggle"),
        egui::Sense::click(),
    );
    label.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            ui.is_enabled(),
            !level.muted,
            control,
        )
    });
    if label.clicked() {
        level.muted = !level.muted;
    }
    label.on_hover_text(hint);
    let [toggle, rest] = rows::cut(ui, body, (body.width() * 0.32).clamp(82., 120.));
    let mut on = !level.muted;
    rows::boolean(ui, toggle, &mut on);
    level.muted = !on;
    let [rest, reset] = rows::tail(ui, rest, 63_f32.min(rest.width() * 0.32));
    let [slider, value] = rows::tail(ui, rest, 69.);
    if slider.width() > 30. {
        let mut inner = rows::child(ui, slider.shrink2(egui::vec2(9., 0.)));
        if level.muted {
            inner.disable();
        }
        inner.spacing_mut().slider_width = inner.available_width();
        inner.horizontal_centered(|ui| {
            ui.add(ui_kit::slider(
                egui::Slider::new(&mut level.db, RoomFieldLevel::RANGE).show_value(false),
            ))
            .on_hover_text(hint);
        });
    }
    let mut inner = rows::child(ui, value);
    if level.muted {
        inner.disable();
    }
    inner.put(
        value.shrink2(egui::vec2(2., 3.)),
        egui::DragValue::new(&mut level.db)
            .range(RoomFieldLevel::RANGE)
            .suffix(" dB"),
    );
    if rows::action(ui, reset, &tr::room_reset(), Style::Plain, level.db != 0).clicked() {
        level.db = 0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoomMatrixLayout {
    FiveOne,
    #[default]
    SevenOneFour,
    NineOneSix,
    TwentyTwoTwo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoomMatrixLayer {
    #[default]
    All,
    Mid,
    Upper,
    Bottom,
}

#[derive(Debug, Clone, Copy)]
struct SpeakerSpec {
    code: &'static str,
    short: &'static str,
    layer: RoomMatrixLayer,
    mirror: Option<&'static str>,
}

const SPEAKERS_5_1: &[SpeakerSpec] = &[
    SpeakerSpec {
        code: "M+030",
        short: "L",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-030"),
    },
    SpeakerSpec {
        code: "M-030",
        short: "R",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+030"),
    },
    SpeakerSpec {
        code: "M+000",
        short: "C",
        layer: RoomMatrixLayer::Mid,
        mirror: None,
    },
    SpeakerSpec {
        code: "M+110",
        short: "Ls",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-110"),
    },
    SpeakerSpec {
        code: "M-110",
        short: "Rs",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+110"),
    },
];

const SPEAKERS_7_1_4: &[SpeakerSpec] = &[
    SpeakerSpec {
        code: "M+030",
        short: "L",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-030"),
    },
    SpeakerSpec {
        code: "M-030",
        short: "R",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+030"),
    },
    SpeakerSpec {
        code: "M+000",
        short: "C",
        layer: RoomMatrixLayer::Mid,
        mirror: None,
    },
    SpeakerSpec {
        code: "M+090",
        short: "Lss",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-090"),
    },
    SpeakerSpec {
        code: "M-090",
        short: "Rss",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+090"),
    },
    SpeakerSpec {
        code: "M+135",
        short: "Lrs",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-135"),
    },
    SpeakerSpec {
        code: "M-135",
        short: "Rrs",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+135"),
    },
    SpeakerSpec {
        code: "U+045",
        short: "Tfl",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-045"),
    },
    SpeakerSpec {
        code: "U-045",
        short: "Tfr",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+045"),
    },
    SpeakerSpec {
        code: "U+135",
        short: "Tbl",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-135"),
    },
    SpeakerSpec {
        code: "U-135",
        short: "Tbr",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+135"),
    },
];

const SPEAKERS_9_1_6: &[SpeakerSpec] = &[
    SpeakerSpec {
        code: "M+030",
        short: "L",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-030"),
    },
    SpeakerSpec {
        code: "M-030",
        short: "R",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+030"),
    },
    SpeakerSpec {
        code: "M+000",
        short: "C",
        layer: RoomMatrixLayer::Mid,
        mirror: None,
    },
    SpeakerSpec {
        code: "M+070",
        short: "Lw",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-070"),
    },
    SpeakerSpec {
        code: "M-070",
        short: "Rw",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+070"),
    },
    SpeakerSpec {
        code: "M+110",
        short: "Ls",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-110"),
    },
    SpeakerSpec {
        code: "M-110",
        short: "Rs",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+110"),
    },
    SpeakerSpec {
        code: "M+150",
        short: "Lb",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-150"),
    },
    SpeakerSpec {
        code: "M-150",
        short: "Rb",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+150"),
    },
    SpeakerSpec {
        code: "U+070",
        short: "Tfl",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-070"),
    },
    SpeakerSpec {
        code: "U-070",
        short: "Tfr",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+070"),
    },
    SpeakerSpec {
        code: "U+110",
        short: "Tml",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-110"),
    },
    SpeakerSpec {
        code: "U-110",
        short: "Tmr",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+110"),
    },
    SpeakerSpec {
        code: "U+150",
        short: "Tbl",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-150"),
    },
    SpeakerSpec {
        code: "U-150",
        short: "Tbr",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+150"),
    },
];

const SPEAKERS_22_2: &[SpeakerSpec] = &[
    SpeakerSpec {
        code: "M+060",
        short: "FL",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-060"),
    },
    SpeakerSpec {
        code: "M-060",
        short: "FR",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+060"),
    },
    SpeakerSpec {
        code: "M+000",
        short: "FC",
        layer: RoomMatrixLayer::Mid,
        mirror: None,
    },
    SpeakerSpec {
        code: "M+030",
        short: "FLc",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-030"),
    },
    SpeakerSpec {
        code: "M-030",
        short: "FRc",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+030"),
    },
    SpeakerSpec {
        code: "M+090",
        short: "SiL",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-090"),
    },
    SpeakerSpec {
        code: "M-090",
        short: "SiR",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+090"),
    },
    SpeakerSpec {
        code: "M+135",
        short: "BL",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M-135"),
    },
    SpeakerSpec {
        code: "M-135",
        short: "BR",
        layer: RoomMatrixLayer::Mid,
        mirror: Some("M+135"),
    },
    SpeakerSpec {
        code: "M+180",
        short: "BC",
        layer: RoomMatrixLayer::Mid,
        mirror: None,
    },
    SpeakerSpec {
        code: "U+045",
        short: "TpFL",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-045"),
    },
    SpeakerSpec {
        code: "U-045",
        short: "TpFR",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+045"),
    },
    SpeakerSpec {
        code: "U+000",
        short: "TpFC",
        layer: RoomMatrixLayer::Upper,
        mirror: None,
    },
    SpeakerSpec {
        code: "T+000",
        short: "TpC",
        layer: RoomMatrixLayer::Upper,
        mirror: None,
    },
    SpeakerSpec {
        code: "U+090",
        short: "TpSiL",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-090"),
    },
    SpeakerSpec {
        code: "U-090",
        short: "TpSiR",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+090"),
    },
    SpeakerSpec {
        code: "U+135",
        short: "TpBL",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U-135"),
    },
    SpeakerSpec {
        code: "U-135",
        short: "TpBR",
        layer: RoomMatrixLayer::Upper,
        mirror: Some("U+135"),
    },
    SpeakerSpec {
        code: "U+180",
        short: "TpBC",
        layer: RoomMatrixLayer::Upper,
        mirror: None,
    },
    SpeakerSpec {
        code: "B+000",
        short: "BtFC",
        layer: RoomMatrixLayer::Bottom,
        mirror: None,
    },
    SpeakerSpec {
        code: "B+045",
        short: "BtFL",
        layer: RoomMatrixLayer::Bottom,
        mirror: Some("B-045"),
    },
    SpeakerSpec {
        code: "B-045",
        short: "BtFR",
        layer: RoomMatrixLayer::Bottom,
        mirror: Some("B+045"),
    },
];

impl RoomMatrixLayout {
    const fn speakers(self) -> &'static [SpeakerSpec] {
        match self {
            Self::FiveOne => SPEAKERS_5_1,
            Self::SevenOneFour => SPEAKERS_7_1_4,
            Self::NineOneSix => SPEAKERS_9_1_6,
            Self::TwentyTwoTwo => SPEAKERS_22_2,
        }
    }

    /// The layout's name and how many full-range channels it has.
    const fn shape(self) -> (&'static str, usize) {
        match self {
            Self::FiveOne => ("5.1", 5),
            Self::SevenOneFour => ("7.1.4", 11),
            Self::NineOneSix => ("9.1.6", 15),
            Self::TwentyTwoTwo => ("22.2", 22),
        }
    }

    fn tab(self) -> String {
        let (layout, channels) = self.shape();
        tr::room_layout_tab(channels, layout)
    }

    fn lfe_note(self) -> String {
        let (layout, channels) = self.shape();
        let lfe = if self == Self::TwentyTwoTwo {
            "LFE1/LFE2"
        } else {
            "LFE1"
        };
        tr::room_lfe_note(channels, layout, lfe)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RoomMatrixUiState {
    open: bool,
    table_open: bool,
    link_lr: bool,
    layout: RoomMatrixLayout,
    layer: RoomMatrixLayer,
}

impl Default for RoomMatrixUiState {
    fn default() -> Self {
        Self {
            open: false,
            table_open: true,
            link_lr: true,
            layout: RoomMatrixLayout::SevenOneFour,
            layer: RoomMatrixLayer::All,
        }
    }
}

fn draw_per_channel_matrix(
    ui: &mut egui::Ui,
    row: egui::Rect,
    draft: &mut RoomLevels,
    state: &mut RoomMatrixUiState,
    applied: &mut RoomLevels,
) {
    let previous = *state;
    let [toggle, body] = rows::cut(ui, row, rows::name_divider(row) - row.left());
    let mut disclosure = rows::child(ui, toggle);
    let header = disclosure.interact(toggle, disclosure.next_auto_id(), egui::Sense::click());
    if header.clicked() {
        state.open = !state.open;
    }
    header.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            disclosure.is_enabled(),
            state.open,
            tr::room_per_channel(),
        )
    });
    ui_kit::paint_disclosure_icon(
        &mut disclosure,
        &header,
        egui::pos2(toggle.left() + 12., toggle.center().y),
        state.open,
    );
    rows::text(
        ui,
        toggle.with_min_x(toggle.left() + 14.),
        &tr::room_per_channel(),
        theme::TEXT,
    );
    let message = if draft.early.muted && draft.late.muted {
        tr::room_direct_only()
    } else if !draft.channels.is_empty() {
        tr::room_overrides(draft.channels.len())
    } else {
        tr::room_global_only()
    };
    header.on_hover_text(format!("{message}\n{}", tr::room_bed_note()));
    let actions = if body.width() > 340. {
        let [status, actions] = rows::tail(ui, body, 272.);
        rows::text(ui, status, &message, theme::LABEL);
        actions
    } else {
        body
    };
    let dirty = draft != applied;
    let [apply, rest] = rows::cut(ui, actions, actions.width() / 3.);
    let [revert, reset] = rows::cut(ui, rest, rest.width() * 0.46);
    if rows::action(ui, apply, &tr::room_apply_levels(), Style::Primary, dirty).clicked() {
        draft.normalize();
        applied.clone_from(draft);
    }
    if rows::action(ui, revert, &tr::room_revert(), Style::Plain, dirty).clicked() {
        draft.clone_from(applied);
    }
    if rows::action(
        ui,
        reset,
        &tr::room_reset_levels(),
        Style::Plain,
        *draft != RoomLevels::default() || *applied != RoomLevels::default(),
    )
    .clicked()
    {
        *draft = RoomLevels::default();
        applied.clone_from(draft);
    }
    if state.open {
        let link = rows::band(ui, ui_kit::table::HEADER);
        let [link, info] = rows::cut(ui, link, 160.);
        if rows::action(
            ui,
            link,
            &tr::room_link_lr(),
            Style::Choice(state.link_lr),
            true,
        )
        .on_hover_text(tr::room_link_lr_hint())
        .clicked()
        {
            state.link_lr = !state.link_lr;
        }
        rows::text(ui, info, &tr::room_bed_note(), theme::LABEL);
        let tab_size = egui::vec2(104.0, ui.spacing().interact_size.y.max(32.0));
        let tabs = [
            RoomMatrixLayout::FiveOne,
            RoomMatrixLayout::SevenOneFour,
            RoomMatrixLayout::NineOneSix,
            RoomMatrixLayout::TwentyTwoTwo,
        ]
        .map(|layout| (layout, layout.tab()));
        let tabs: Vec<_> = tabs
            .iter()
            .map(|(layout, tab)| (*layout, tab.as_str()))
            .collect();
        if ui_kit::segmented_sized(ui, &mut state.layout, &tabs, tab_size) {
            state.layer = RoomMatrixLayer::All;
        }
        let layer_names = [
            tr::room_layer_all(),
            tr::room_layer_mid(),
            tr::room_layer_upper(),
            tr::room_layer_bottom(),
        ];
        let layers = [
            (RoomMatrixLayer::All, layer_names[0].as_str()),
            (RoomMatrixLayer::Mid, layer_names[1].as_str()),
            (RoomMatrixLayer::Upper, layer_names[2].as_str()),
            (RoomMatrixLayer::Bottom, layer_names[3].as_str()),
        ];
        let layer_count = match state.layout {
            RoomMatrixLayout::FiveOne => 0,
            RoomMatrixLayout::SevenOneFour | RoomMatrixLayout::NineOneSix => 3,
            RoomMatrixLayout::TwentyTwoTwo => 4,
        };
        if layer_count > 0 {
            ui_kit::segmented_sized(ui, &mut state.layer, &layers[..layer_count], tab_size);
        }
        ui.add_space(6.0);
        draw_speaker_table_header(ui, &mut state.table_open);
        if state.table_open {
            draw_speaker_table(ui, draft, *state);
        }

        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.label(
                egui::RichText::new(tr::room_overrides_note())
                    .size(10.5)
                    .color(theme::MUTED),
            );
            ui.label(
                egui::RichText::new(state.layout.lfe_note())
                    .size(10.5)
                    .monospace()
                    .color(theme::MUTED),
            );
        });
    }

    if *state != previous {
        ui.ctx().request_repaint();
    }
}

fn draw_speaker_table_header(ui: &mut egui::Ui, open: &mut bool) {
    let icon = ui.make_persistent_id("room-speaker-table-disclosure");
    let toggle = egui::Button::new((
        egui::Atom::custom(
            icon,
            egui::vec2(ui.spacing().indent, ui.spacing().icon_width),
        ),
        egui::RichText::new(tr::room_speaker_table())
            .strong()
            .color(theme::INK),
    ))
    .gap(0.0)
    .frame(false)
    .atom_ui(ui);
    if toggle.response.clicked() {
        *open = !*open;
    }
    if let Some(rect) = toggle.rect(icon) {
        ui_kit::paint_disclosure_icon(ui, &toggle.response, rect.center(), *open);
    }
    ui.ctx()
        .accesskit_node_builder(toggle.response.id, |node| node.set_expanded(*open));
}

#[allow(clippy::too_many_lines)]
fn draw_speaker_table(ui: &mut egui::Ui, draft: &mut RoomLevels, state: RoomMatrixUiState) {
    ui_kit::stage_box(ui, |ui| {
        const VISIBLE_ROWS: f32 = 8.0;
        const ROW_GAP: f32 = 4.0;
        ui_kit::control_row(ui);
        ui.spacing_mut().button_padding = egui::vec2(4.0, 2.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        let value_width = ui
            .painter()
            .layout_no_wrap(
                "−30 dB".into(),
                egui::TextStyle::Monospace.resolve(ui.style()),
                theme::TEXT,
            )
            .size()
            .x
            .ceil()
            + 2.0 * ui.spacing().button_padding.x;
        let row_height = ui.spacing().interact_size.y;
        ui.spacing_mut().interact_size.x = value_width.max(ui_kit::COMPACT_CONTROL_WIDTH);
        // Reserve the header and eight data rows even when the outer page
        // initially offers only its remaining space below the fold.
        let height = row_height + VISIBLE_ROWS * (row_height + ROW_GAP);
        let scroll = egui::ScrollArea::vertical()
            .id_salt((
                "room-ch-matrix-scroll",
                state.layout as u8,
                state.layer as u8,
            ))
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("room-per-channel-grid")
                    .num_columns(4)
                    .striped(true)
                    .min_row_height(row_height)
                    .min_col_width(0.0)
                    .spacing([6.0, ROW_GAP])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(tr::room_column_speaker())
                                .size(11.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.label(
                            egui::RichText::new(tr::room_column_early())
                                .size(11.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.label(
                            egui::RichText::new(tr::room_column_late())
                                .size(11.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.label(
                            egui::RichText::new(tr::room_column_reset())
                                .size(11.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.end_row();

                        for spec in state.layout.speakers() {
                            if state.layer != RoomMatrixLayer::All && spec.layer != state.layer {
                                continue;
                            }
                            let mut ov = draft.channel(spec.code);
                            let before = ov;
                            let overridden = !ov.is_default();

                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(spec.code)
                                        .size(11.5)
                                        .monospace()
                                        .strong()
                                        .color(if overridden {
                                            theme::ACCENT
                                        } else {
                                            theme::INK
                                        }),
                                );
                                ui.label(
                                    egui::RichText::new(spec.short)
                                        .size(11.0)
                                        .color(theme::MUTED),
                                );
                            });

                            ui.horizontal(|ui| {
                                let mut early_on = !ov.early.muted;
                                if ui_kit::field_on_off(ui, &mut early_on).changed() {
                                    ov.early.muted = !early_on;
                                }
                                ui.add_enabled(
                                    !ov.early.muted,
                                    egui::DragValue::new(&mut ov.early.db)
                                        .range(RoomFieldLevel::RANGE)
                                        .speed(0.25)
                                        .suffix(" dB"),
                                );
                            });

                            ui.horizontal(|ui| {
                                let mut late_on = !ov.late.muted;
                                if ui_kit::field_on_off(ui, &mut late_on).changed() {
                                    ov.late.muted = !late_on;
                                }
                                ui.add_enabled(
                                    !ov.late.muted,
                                    egui::DragValue::new(&mut ov.late.db)
                                        .range(RoomFieldLevel::RANGE)
                                        .speed(0.25)
                                        .suffix(" dB"),
                                );
                            });

                            if ui
                                .add_enabled(
                                    overridden,
                                    egui::Button::new(
                                        egui::RichText::new(tr::room_reset()).size(11.5),
                                    )
                                    .min_size(ui.spacing().interact_size),
                                )
                                .on_hover_text(tr::room_reset_speaker())
                                .clicked()
                            {
                                ov = RoomChannelOverride::default();
                            }

                            if ov != before {
                                draft.set_channel(spec.code, ov);
                                if state.link_lr
                                    && let Some(mirror) = spec.mirror
                                {
                                    draft.set_channel(mirror, ov);
                                }
                            }

                            ui.end_row();
                        }
                    });
            });
        // egui leaves the wheel delta for the parent at either boundary.
        // Keep that remainder here while the pointer is over a scrollable matrix.
        if scroll.content_size.y > scroll.inner_rect.height().ceil()
            && ui.is_enabled()
            && ui.ui_contains_pointer()
        {
            ui.input_mut(|input| input.smooth_scroll_delta.y = 0.0);
        }
    });
}

fn mark(ui: &mut egui::Ui, met: bool) {
    if met {
        ui.colored_label(theme::SUCCESS, "✓");
    } else {
        ui.colored_label(theme::WARNING, "×");
    }
}

fn elevation_label(elevation: i32) -> String {
    match elevation {
        0 => tr::room_ear_level(),
        90 => tr::room_overhead(),
        _ => format!("{elevation:+}°"),
    }
}

fn draw_room_card(ui: &mut egui::Ui, room: &RoomGeometry, metres_per_unit: Option<f64>) {
    draw_room_facts(ui, room);
    ui.add_space(4.0);
    ui.strong(tr::room_geometry_title());
    for criterion in room.criteria() {
        ui.horizontal_wrapped(|ui| {
            mark(ui, criterion.met);
            ui.label(criterion.label);
            ui.colored_label(theme::MUTED, criterion.detail);
        });
    }
    ui.colored_label(theme::MUTED, tr::room_geometry_only());

    ui.add_space(4.0);
    ui.strong(tr::room_unit_in_room());
    let Some(metres_per_unit) = metres_per_unit else {
        draw_automatic_scale(ui, room);
        return;
    };
    let reach = room.reach();
    let pulled = reach
        .iter()
        .filter(|reach| metres_per_unit > reach.metres)
        .map(|reach| elevation_label(reach.elevation))
        .collect::<Vec<_>>();
    ui.horizontal_wrapped(|ui| {
        mark(ui, pulled.is_empty());
        let metres = format!("{metres_per_unit:.2}");
        ui.label(if pulled.is_empty() {
            tr::room_unit_clears_every_wall(metres)
        } else {
            tr::room_unit_pulled(pulled.join(", "), metres)
        });
    });
    ui.colored_label(
        theme::MUTED,
        tr::room_clear_up_to(
            reach
                .iter()
                .map(|reach| format!("{} {:.2} m", elevation_label(reach.elevation), reach.metres))
                .collect::<Vec<_>>()
                .join(" · "),
        ),
    )
    .on_hover_text(tr::room_clear_up_to_hint());
    ui.colored_label(
        theme::MUTED,
        tr::room_unit_gain(
            format!("{:+.1}", room.unit_distance_gain_db(metres_per_unit)),
            format!("{:.2}", room.reference_distance),
        ),
    );
}

/// What automatic mapping makes of unit distance in this room: a distance of
/// its own in each direction, every one of them the wall less the clearance.
fn draw_automatic_scale(ui: &mut egui::Ui, room: &RoomGeometry) {
    let walls = room.wall_reach();
    ui.horizontal_wrapped(|ui| {
        mark(ui, true);
        ui.label(tr::room_automatic_reach(format!(
            "{:.2}",
            room.boundary_clearance
        )));
    });
    ui.colored_label(
        theme::MUTED,
        walls
            .iter()
            .map(|(wall, metres)| format!("{} {metres:.2} m", wall_direction(*wall)))
            .collect::<Vec<_>>()
            .join(" · "),
    );
    let (near, far) = walls
        .iter()
        .fold((f64::INFINITY, 0.0_f64), |(near, far), (_, metres)| {
            (near.min(*metres), far.max(*metres))
        });
    ui.colored_label(
        theme::MUTED,
        tr::room_unit_gain_range(
            format!("{:+.1}", room.unit_distance_gain_db(far)),
            format!("{:+.1}", room.unit_distance_gain_db(near)),
            format!("{:.2}", room.reference_distance),
        ),
    );
}

/// Which package this is, and the room it describes.
fn draw_room_facts(ui: &mut egui::Ui, room: &RoomGeometry) {
    let [front, side, height] = room.dimensions;
    let [x, y, z] = room.listener;
    let nominal = room.nominal_reverberation();
    egui::Grid::new("room-geometry-facts")
        .num_columns(2)
        .max_col_width(ui.available_width() * 0.68)
        .show(ui, |ui| {
            ui.label(tr::room_fact_room());
            ui.label(if room.name.is_empty() {
                &room.id
            } else {
                &room.name
            })
            .on_hover_text(&room.id);
            ui.end_row();
            ui.label(tr::room_fact_package());
            match room.known_preset() {
                Some(id) => ui.colored_label(theme::SUCCESS, tr::room_published(id)),
                None => ui.colored_label(theme::MUTED, tr::room_not_published()),
            }
            .on_hover_text(tr::room_fact_package_hint());
            ui.end_row();
            ui.label("SHA-256");
            ui.horizontal(|ui| {
                ui.monospace(format!("{}…", &room.manifest_sha256[..16]))
                    .on_hover_text(&room.manifest_sha256);
                if ui.small_button(tr::room_copy()).clicked() {
                    ui.ctx().copy_text(room.manifest_sha256.clone());
                }
            });
            ui.end_row();
            ui.label(tr::room_fact_size());
            ui.label(format!("{front:.2} × {side:.2} × {height:.2} m"))
                .on_hover_text(tr::room_fact_size_hint());
            ui.end_row();
            ui.label(tr::room_fact_listener());
            ui.label(format!("({x:.2}, {y:.2}, {z:.2}) m"))
                .on_hover_text(tr::room_fact_listener_hint());
            ui.end_row();
            ui.label(tr::room_fact_floor_volume());
            ui.label(format!(
                "{:.1} m² · {:.1} m³",
                room.floor_area(),
                room.volume()
            ));
            ui.end_row();
            ui.label(tr::room_fact_absorption());
            ui.label(if room.treatment_regions > 0 {
                tr::room_treatment_regions(room.treatment_regions)
            } else if room.uniform_absorption() {
                tr::room_uniform_absorption(format!("{:.2}", room.absorption[0][0]))
            } else {
                Surface::ALL
                    .map(|surface| {
                        format!(
                            "{} {:.2}",
                            surface_name(surface),
                            room.mean_absorption(surface)
                        )
                    })
                    .join(" · ")
            })
            .on_hover_text(tr::room_fact_absorption_hint());
            ui.end_row();
            if !room.calibrated_layouts.is_empty() {
                ui.label(tr::room_fact_calibration());
                ui.label(format!(
                    "{} · {} kHz",
                    room.calibrated_layouts.join(" / "),
                    room.sample_rate / 1000
                ));
                ui.end_row();
            }
            ui.label(tr::room_fact_tm());
            ui.label(format!(
                "{nominal:.3} s ({:.3}–{:.3} s)",
                nominal - REVERBERATION_TOLERANCE,
                nominal + REVERBERATION_TOLERANCE
            ))
            .on_hover_text(tr::room_fact_tm_hint());
            ui.end_row();
        });
}

/// Which number of a [`ScreenGeometry`] a row of the screen form edits.
#[derive(Clone, Copy)]
enum ScreenField {
    Centre(usize),
    Width,
    AspectRatio,
}

/// Labels and hints are functions so each row is worded when it is drawn.
struct ScreenRow {
    label: fn() -> String,
    hover: fn() -> String,
    field: ScreenField,
    range: (f64, f64),
    speed: f64,
    suffix: &'static str,
}

const fn row(
    label: fn() -> String,
    hover: fn() -> String,
    field: ScreenField,
    range: (f64, f64),
    speed: f64,
    suffix: &'static str,
) -> ScreenRow {
    ScreenRow {
        label,
        hover,
        field,
        range,
        speed,
        suffix,
    }
}

const ASPECT_RATIO: ScreenRow = row(
    tr::room_aspect_ratio,
    tr::room_aspect_ratio_hint,
    ScreenField::AspectRatio,
    (0.1, 10.0),
    0.01,
    "",
);
const POLAR_ROWS: [ScreenRow; 5] = [
    row(
        tr::room_azimuth,
        tr::room_azimuth_hint,
        ScreenField::Centre(0),
        (-180.0, 180.0),
        0.5,
        "°",
    ),
    row(
        tr::room_elevation,
        tr::room_elevation_hint,
        ScreenField::Centre(1),
        (-89.9, 89.9),
        0.5,
        "°",
    ),
    row(
        tr::room_distance,
        tr::room_distance_hint,
        ScreenField::Centre(2),
        (0.01, 100.0),
        0.01,
        "",
    ),
    row(
        tr::room_width,
        tr::room_width_angle,
        ScreenField::Width,
        (0.1, 179.9),
        0.5,
        "°",
    ),
    ASPECT_RATIO,
];
const CARTESIAN_ROWS: [ScreenRow; 5] = [
    row(
        axis_x,
        tr::room_x_hint,
        ScreenField::Centre(0),
        (-100.0, 100.0),
        0.01,
        "",
    ),
    row(
        axis_y,
        tr::room_y_hint,
        ScreenField::Centre(1),
        (-100.0, 100.0),
        0.01,
        "",
    ),
    row(
        axis_z,
        tr::room_z_hint,
        ScreenField::Centre(2),
        (-100.0, 100.0),
        0.01,
        "",
    ),
    row(
        tr::room_width,
        tr::room_width_along_x,
        ScreenField::Width,
        (0.001, 100.0),
        0.01,
        "",
    ),
    ASPECT_RATIO,
];

/// One screen's form: its coordinate system, where it is, how big, and the
/// edges that come out of those, or why there are none.
fn draw_screen_geometry(
    ui: &mut egui::Ui,
    grid: &mut rows::Rows,
    id: &'static str,
    screen: &mut ScreenGeometry,
) {
    let cell = grid.row(ui, &tr::room_coordinates());
    let mut coordinates = screen.coordinates;
    if rows::choices(
        ui,
        cell,
        id,
        &mut coordinates,
        &[
            (ScreenCoordinates::Polar, tr::room_polar()),
            (ScreenCoordinates::Cartesian, tr::room_cartesian()),
        ],
        true,
    ) {
        *screen = screen.converted(coordinates);
    }
    let fields = match screen.coordinates {
        ScreenCoordinates::Polar => &POLAR_ROWS,
        ScreenCoordinates::Cartesian => &CARTESIAN_ROWS,
    };
    for field in fields {
        let value = match field.field {
            ScreenField::Centre(index) => &mut screen.centre[index],
            ScreenField::Width => &mut screen.width,
            ScreenField::AspectRatio => &mut screen.aspect_ratio,
        };
        let row = grid.row(ui, &(field.label)());
        let [editor, info] = rows::cut(ui, row, 128.);
        let mut inner = rows::child(ui, editor);
        inner.put(
            editor.shrink2(egui::vec2(3., 3.)),
            egui::DragValue::new(value)
                .range(field.range.0..=field.range.1)
                .speed(field.speed)
                .max_decimals(3)
                .suffix(field.suffix),
        );
        rows::text(ui, info, &(field.hover)(), theme::LABEL);
    }
    let status = grid.full(ui);
    match screen.edges() {
        Ok(edges) => {
            rows::text(
                ui,
                status,
                &tr::room_spans(
                    format!("{:+.1}", edges.bottom),
                    format!("{:+.1}", edges.left),
                    format!("{:+.1}", edges.right),
                    format!("{:+.1}", edges.top),
                ),
                theme::TEXT_SECONDARY,
            );
        }
        Err(error) => {
            rows::text(ui, status, &error, theme::WARNING);
        }
    }
}

fn axis_x() -> String {
    "X".to_owned()
}

fn axis_y() -> String {
    "Y".to_owned()
}

fn axis_z() -> String {
    "Z".to_owned()
}

fn surface_name(surface: Surface) -> String {
    match surface {
        Surface::Back => tr::room_surface_back(),
        Surface::Front => tr::room_surface_front(),
        Surface::Right => tr::room_surface_right(),
        Surface::Left => tr::room_surface_left(),
        Surface::Floor => tr::room_surface_floor(),
        Surface::Ceiling => tr::room_surface_ceiling(),
    }
}

/// The direction a source travels to reach a wall, from the listener.
fn wall_direction(wall: Surface) -> String {
    match wall {
        Surface::Front => tr::room_wall_front(),
        Surface::Back => tr::room_wall_back(),
        Surface::Left => tr::room_wall_left(),
        Surface::Right => tr::room_wall_right(),
        Surface::Ceiling => tr::room_wall_up(),
        Surface::Floor => tr::room_wall_down(),
    }
}

/// A package's manifest is conventionally `room.json` or `hrir.json`, so its
/// own file name says nothing about which package it is: name the folder too.
pub(super) fn package_label(path: &str) -> String {
    let path = Path::new(path);
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    match path
        .parent()
        .and_then(Path::file_name)
        .map(|folder| folder.to_string_lossy())
    {
        Some(folder) => format!("{folder}/{file}"),
        None => file.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{RoomGeometrySlot, package_label, room_view_of};
    use crate::backend::{BinauralRenderer, OutputSettings, RoomScale, SpatialBackendKind};

    #[test]
    fn the_room_view_needs_the_room_renderer_a_readable_package_and_the_switch() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("room.json");
        std::fs::write(&manifest, crate::room_package::BUILTIN_MANIFEST).unwrap();
        let room = OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: BinauralRenderer::Room,
            room: manifest.to_str().unwrap().into(),
            room_scale: RoomScale::Fixed,
            room_metres_per_unit: 2.1,
            ..OutputSettings::default()
        };
        let mut slot: RoomGeometrySlot = None;
        let view = room_view_of(&room, true, &mut slot, None).expect("a room to draw");
        // Built at the settings' own scene unit: overhead meets the ceiling.
        let k = crate::scene3d::params::ROOM_WIDTH / 7.0;
        assert!((view.place([0.0, 1.0, 0.0], false, false)[1] - 1.85 * k).abs() < 1e-5);

        let builtin = OutputSettings {
            room: String::new(),
            ..room.clone()
        };
        assert!(room_view_of(&builtin, true, &mut slot, None).is_some());
        assert!(room_view_of(&room, false, &mut slot, None).is_none());
        let saf = OutputSettings {
            binaural_renderer: BinauralRenderer::SafHrtf,
            ..room.clone()
        };
        assert!(room_view_of(&saf, true, &mut slot, None).is_none());
        let speakers = OutputSettings {
            mode: SpatialBackendKind::SystemSpatial,
            ..room.clone()
        };
        assert!(room_view_of(&speakers, true, &mut slot, None).is_none());
        let missing = OutputSettings {
            room: dir.path().join("gone.json").to_str().unwrap().into(),
            ..room
        };
        assert!(room_view_of(&missing, true, &mut slot, None).is_none());
    }

    #[test]
    fn a_package_is_named_by_its_folder_and_manifest() {
        let path = std::path::Path::new("packages")
            .join("studio-a")
            .join("room.json");
        assert_eq!(package_label(path.to_str().unwrap()), "studio-a/room.json");
        assert_eq!(package_label("room.json"), "room.json");
    }
}

#[cfg(test)]
mod matrix_tests;
