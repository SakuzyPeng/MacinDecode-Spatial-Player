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
use crate::ui_kit;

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

        let columns = rows::Columns::new(ui.max_rect());
        let scale = grid.row(ui, &tr::room_scene_unit());
        let [options, detail] = rows::at(ui, scale, columns.control_end);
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
            let [note, editor, reset] = columns.actions(ui, detail);
            rows::text(ui, note, &tr::room_unit_scale(), theme::LABEL)
                .on_hover_text(tr::room_scale_fixed_note());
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
                let [size, rate] = rows::at(ui, details, columns.actions_mid);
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
            self.draw_room_geometry(ui, settings);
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
        let [state, description] = rows::at(ui, info, columns.control_mid);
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
        let columns = rows::Columns::new(ui.max_rect());
        let [value, import, folder] = columns.actions(ui, cell);
        let value = if builtin {
            value
        } else {
            let [name, reset] = rows::tail(ui, value, folder.width());
            if rows::action(ui, reset, &tr::room_use_builtin(), Style::Plain, true).clicked() {
                settings.room.clear();
            }
            name
        };
        rows::text(ui, value, &name, theme::TEXT).on_hover_text(format!(
            "{tag}\n{}\n{}",
            tr::room_switch_note(),
            settings.room
        ));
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
        let [value, choose, reset] = columns.actions(ui, hrir);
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
        let [options, description] = rows::at(ui, quality, columns.control_end);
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
        let [apply, revert, copy] = rows::thirds(ui, row);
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
        match room_geometry(&mut self.room_geometry, &settings.room) {
            Ok(room) => draw_room_facts(ui, room, settings.room_fixed_scale()),
            Err(error) => {
                let band = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
                rows::text(ui, band, error, theme::WARNING);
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
    let columns = rows::Columns::new(line);
    let [toggle, rest] = rows::at(ui, body, columns.control_mid);
    let mut on = !level.muted;
    rows::boolean(ui, toggle, &mut on);
    level.muted = !on;
    let [slider, value, clear] = columns.actions(ui, rest);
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
    if rows::action(ui, clear, &tr::room_reset(), Style::Plain, level.db != 0).clicked() {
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
    let columns = rows::Columns::new(row);
    let [left, revert, defaults] = columns.actions(ui, body);
    let [status, apply] = rows::tail(ui, left, defaults.width());
    rows::text(ui, status, &message, theme::LABEL);
    let dirty = draft != applied;
    if rows::action(ui, apply, &tr::room_apply_levels(), Style::Primary, dirty).clicked() {
        draft.normalize();
        applied.clone_from(draft);
    }
    if rows::action(ui, revert, &tr::room_revert(), Style::Plain, dirty).clicked() {
        draft.clone_from(applied);
    }
    if rows::action(
        ui,
        defaults,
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
        matrix_editor(ui, draft, state);
    }

    if *state != previous {
        ui.ctx().request_repaint();
    }
}

fn matrix_editor(ui: &mut egui::Ui, draft: &mut RoomLevels, state: &mut RoomMatrixUiState) {
    let columns = rows::Columns::new(ui.max_rect());
    let mut grid = rows::Rows::default();
    grid.toggle(
        ui,
        &tr::room_link_lr(),
        &mut state.link_lr,
        &tr::room_link_lr_hint(),
    )
    .on_hover_text(tr::room_bed_note());
    let body = grid.row(ui, &tr::room_matrix_layout());
    let [layout, note] = rows::at(ui, body, columns.control_end);
    let options = [
        RoomMatrixLayout::FiveOne,
        RoomMatrixLayout::SevenOneFour,
        RoomMatrixLayout::NineOneSix,
        RoomMatrixLayout::TwentyTwoTwo,
    ]
    .map(|key| (key, key.shape().0.to_owned()));
    if rows::choices(
        ui,
        layout,
        "room-matrix-layout",
        &mut state.layout,
        &options,
        true,
    ) {
        state.layer = RoomMatrixLayer::All;
    }
    rows::text(ui, note, &state.layout.lfe_note(), theme::LABEL)
        .on_hover_text(tr::room_overrides_note());

    let layers = [
        (RoomMatrixLayer::All, tr::room_layer_all()),
        (RoomMatrixLayer::Mid, tr::room_layer_mid()),
        (RoomMatrixLayer::Upper, tr::room_layer_upper()),
        (RoomMatrixLayer::Bottom, tr::room_layer_bottom()),
    ];
    let count = match state.layout {
        RoomMatrixLayout::FiveOne => 1,
        RoomMatrixLayout::SevenOneFour | RoomMatrixLayout::NineOneSix => 3,
        RoomMatrixLayout::TwentyTwoTwo => 4,
    };
    if !layers[..count]
        .iter()
        .any(|(layer, _)| *layer == state.layer)
    {
        state.layer = RoomMatrixLayer::All;
    }
    let body = grid.row(ui, &tr::room_matrix_layer());
    let [controls, rest] = rows::at(ui, body, columns.control_end);
    rows::choices(
        ui,
        controls,
        "room-matrix-layer",
        &mut state.layer,
        &layers[..count],
        count > 1,
    );
    let [note, button] = rows::at(ui, rest, columns.actions_mid);
    rows::text(ui, note, &tr::room_overrides_note(), theme::LABEL);
    let toggle = ui.interact(
        button,
        ui.make_persistent_id("room-table-fold"),
        egui::Sense::click(),
    );
    toggle.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            tr::room_speaker_table(),
        )
    });
    if toggle.hovered() || toggle.has_focus() {
        ui.painter()
            .rect_filled(button.shrink(1.), 0., theme::HOVER);
    }
    rows::text(
        ui,
        button.with_min_x(button.left() + 15.),
        &tr::room_speaker_table(),
        theme::TEXT,
    );
    if toggle.clicked() {
        state.table_open = !state.table_open;
    }
    ui.ctx()
        .accesskit_node_builder(toggle.id, |node| node.set_expanded(state.table_open));
    ui_kit::paint_disclosure_icon(
        ui,
        &toggle,
        egui::pos2(button.left() + 8., button.center().y),
        state.table_open,
    );
    if state.table_open {
        draw_speaker_table(ui, draft, *state);
    }
}

/// Keep the outer columns aligned with the settings page. Inside them,
/// the two acoustic fields have identical controls and share the width.
fn speaker_columns(ui: &egui::Ui, body: egui::Rect, cols: rows::Columns) -> [egui::Rect; 3] {
    let [fields, reset] = rows::at(ui, body, cols.actions_mid);
    let [early, late] = rows::at(ui, fields, fields.center().x);
    [early, late, reset]
}

fn draw_speaker_table(ui: &mut egui::Ui, draft: &mut RoomLevels, state: RoomMatrixUiState) {
    const VISIBLE: usize = 8;
    const PITCH: f32 = ui_kit::NAV_CELL_HEIGHT / 2.;
    let speakers = state
        .layout
        .speakers()
        .iter()
        .filter(|s| state.layer == RoomMatrixLayer::All || s.layer == state.layer);
    let count = speakers.clone().count();
    // Two speakers share one sidebar cell. Use the other half of an
    // odd-length layer for the header so the scene controls below always
    // start on a full cell boundary, even when the table is shorter.
    let visible = count.min(VISIBLE);
    let height = f32::from(u16::try_from(visible).expect("at most eight speakers")) * PITCH;
    let header = rows::band(
        ui,
        if visible.is_multiple_of(2) {
            ui_kit::NAV_CELL_HEIGHT
        } else {
            PITCH
        },
    );
    let cols = rows::Columns::new(header);
    ui.painter()
        .rect_filled(header.with_max_y(header.bottom() - 1.), 0., theme::SIDE);
    let body = rows::label(ui, header, &tr::room_column_speaker());
    let [early, late, reset] = speaker_columns(ui, body, cols);
    rows::text(
        ui,
        early,
        &format!("{} · dB", tr::room_early()),
        theme::LABEL,
    );
    rows::text(ui, late, &format!("{} · dB", tr::room_late()), theme::LABEL);
    rows::text(ui, reset, &tr::room_column_reset(), theme::LABEL);

    let scroll = egui::ScrollArea::vertical()
        .id_salt((
            "room-ch-matrix-scroll",
            state.layout as u8,
            state.layer as u8,
        ))
        .min_scrolled_height(height)
        .max_height(height)
        .auto_shrink([false, false]);
    let body = rows::band(ui, height);
    let mut list = rows::child(ui, body);
    rows::scroll(&mut list, scroll, |ui| {
        for (index, spec) in speakers.enumerate() {
            let colour = if (index + 1).is_multiple_of(2) == visible.is_multiple_of(2) {
                theme::RULE
            } else {
                theme::RULE_SOFT
            };
            let row = rows::ruled_band(ui, PITCH, colour);
            let mut ov = draft.channel(spec.code);
            let before = ov;
            let overridden = !ov.is_default();
            if overridden {
                let highlight = row.with_max_y(row.bottom() - 1.);
                ui.painter()
                    .rect_filled(highlight, 0., theme::ACCENT_SOFT.gamma_multiply(0.35));
                ui.painter()
                    .rect_filled(highlight.with_max_x(row.left() + 2.), 0., theme::ACCENT);
            }
            let [label, remaining] = rows::at(ui, row, cols.name_end);
            rows::first_column_text(
                ui,
                label.with_max_x(label.center().x),
                spec.code,
                if overridden {
                    theme::ACCENT_TEXT
                } else {
                    theme::TEXT
                },
            );
            rows::text(
                ui,
                label.with_min_x(label.center().x),
                spec.short,
                theme::LABEL,
            );
            let [early, late, reset] = speaker_columns(ui, remaining, cols);
            speaker_field(ui, early, &mut ov.early);
            speaker_field(ui, late, &mut ov.late);
            if rows::action(ui, reset, &tr::room_reset(), Style::Plain, overridden)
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
        }
    });
    // Keep the wheel on a scrollable matrix even at either boundary.
    if count > VISIBLE && list.is_enabled() && list.rect_contains_pointer(body) {
        list.input_mut(|input| input.smooth_scroll_delta.y = 0.);
    }
}

fn speaker_field(ui: &mut egui::Ui, cell: egui::Rect, level: &mut RoomFieldLevel) {
    let [toggle, value] = rows::at(ui, cell, cell.center().x);
    let mut on = !level.muted;
    rows::boolean(ui, toggle, &mut on);
    level.muted = !on;
    let mut inner = rows::child(ui, value);
    if !on {
        inner.disable();
    }
    // At the minimum window size both groups still fit −30 dB and two step buttons.
    let width = ((value.width() - 58.) / 2.).floor().clamp(0., 28.);
    let mut editor = value;
    if width >= 18. {
        let [minus, rest] = rows::cut(&inner, value, width);
        let [middle, plus] = rows::tail(&inner, rest, width);
        editor = middle;
        for (cell, name, step) in [(minus, "−", -1), (plus, "+", 1)] {
            if rows::action(
                &mut inner,
                cell,
                name,
                Style::Plain,
                RoomFieldLevel::RANGE.contains(&(level.db + step)),
            )
            .clicked()
            {
                level.db += step;
            }
        }
    }
    // Keep the number editor and its hit box within the compact row.
    inner.spacing_mut().interact_size = egui::vec2(0., editor.height() - 6.);
    inner.spacing_mut().button_padding = egui::vec2(1., 1.);
    inner.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    inner.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
    inner.put(
        editor.shrink2(egui::vec2(1., 3.)),
        egui::DragValue::new(&mut level.db)
            .range(RoomFieldLevel::RANGE)
            .speed(0.25)
            .suffix(if editor.width() >= 58. { " dB" } else { "" }),
    );
}

fn elevation_label(elevation: i32) -> String {
    match elevation {
        0 => tr::room_ear_level(),
        90 => tr::room_overhead(),
        _ => format!("{elevation:+}°"),
    }
}

fn draw_room_facts(ui: &mut egui::Ui, room: &RoomGeometry, fixed: Option<f64>) {
    let cols = rows::Columns::new(ui.max_rect());
    let mut grid = rows::Rows::default();
    let package = grid.row(ui, &tr::room_fact_package());
    let [name, rest] = rows::at(ui, package, cols.control_end);
    let [hash, copy] = rows::at(ui, rest, cols.actions_mid);
    let [title, preset] = vertical_pair(name);
    rows::text(
        ui,
        title,
        if room.name.is_empty() {
            &room.id
        } else {
            &room.name
        },
        theme::TEXT,
    )
    .on_hover_text(&room.id);
    let (status, colour) = match room.known_preset() {
        Some(id) => (tr::room_published(id), ui_kit::SUCCESS_TEXT),
        None => (tr::room_not_published(), theme::LABEL),
    };
    rows::text(ui, preset, &status, colour).on_hover_text(tr::room_fact_package_hint());
    rows::text(
        ui,
        hash,
        &format!("{}…", &room.manifest_sha256[..16]),
        theme::LABEL,
    )
    .on_hover_text(format!("SHA-256  {}", room.manifest_sha256));
    if rows::action(ui, copy, &tr::room_copy(), Style::Plain, true).clicked() {
        ui.ctx().copy_text(room.manifest_sha256.clone());
    }

    let [front, width, height] = room.dimensions;
    let [size, area] = {
        let cell = grid.row(ui, &tr::room_fact_size());
        rows::split(ui, cell)
    };
    rows::text(
        ui,
        size,
        &format!("{front:.2} × {width:.2} × {height:.2} m"),
        theme::TEXT,
    )
    .on_hover_text(tr::room_fact_size_hint());
    rows::text(
        ui,
        area,
        &format!("{:.1} m² · {:.1} m³", room.floor_area(), room.volume()),
        theme::TEXT_SECONDARY,
    )
    .on_hover_text(tr::room_fact_floor_volume());

    let [x, y, z] = room.listener;
    let [listener, calibration] = {
        let cell = grid.row(ui, &tr::room_fact_listener());
        rows::split(ui, cell)
    };
    rows::reading(ui, listener, &format!("({x:.2}, {y:.2}, {z:.2}) m"));
    let [layouts, rate] = rows::at(ui, calibration, cols.actions_mid);
    if !room.calibrated_layouts.is_empty() {
        rows::text(
            ui,
            layouts,
            &room.calibrated_layouts.join(" / "),
            theme::TEXT_SECONDARY,
        )
        .on_hover_text(tr::room_fact_calibration());
    }
    rows::reading(ui, rate, &format!("{} Hz", room.sample_rate));
    let [tm, absorption] = {
        let cell = grid.row(ui, &tr::room_acoustics());
        rows::split(ui, cell)
    };
    let nominal = room.nominal_reverberation();
    rows::text(
        ui,
        tm,
        &format!(
            "{nominal:.3} s ({:.3}–{:.3} s)",
            nominal - REVERBERATION_TOLERANCE,
            nominal + REVERBERATION_TOLERANCE
        ),
        theme::TEXT,
    )
    .on_hover_text(tr::room_fact_tm_hint());
    let description = if room.treatment_regions > 0 {
        tr::room_treatment_regions(room.treatment_regions)
    } else if room.uniform_absorption() {
        tr::room_uniform_absorption(format!("{:.2}", room.absorption[0][0]))
    } else {
        Surface::ALL
            .map(|face| format!("{} {:.2}", surface_name(face), room.mean_absorption(face)))
            .join(" · ")
    };
    rows::text(ui, absorption, &description, theme::TEXT_SECONDARY)
        .on_hover_text(tr::room_fact_absorption_hint());
    draw_room_reach(ui, &mut grid, room, fixed);
    draw_room_criteria(ui, room);
}

fn vertical_pair(cell: egui::Rect) -> [egui::Rect; 2] {
    [
        cell.with_max_y(cell.center().y),
        cell.with_min_y(cell.center().y),
    ]
}

fn draw_room_reach(
    ui: &mut egui::Ui,
    grid: &mut rows::Rows,
    room: &RoomGeometry,
    fixed: Option<f64>,
) {
    let reference = format!("{:.2}", room.reference_distance);
    let (clear, summary, gain, distances) = if let Some(metres) = fixed {
        let reach = room.reach();
        let pulled = reach
            .iter()
            .filter(|r| metres > r.metres)
            .map(|r| elevation_label(r.elevation))
            .collect::<Vec<_>>();
        let status = if pulled.is_empty() {
            tr::room_unit_clears_every_wall(format!("{metres:.2}"))
        } else {
            tr::room_unit_pulled(pulled.join(", "), format!("{metres:.2}"))
        };
        (
            pulled.is_empty(),
            status,
            tr::room_unit_gain(
                format!("{:+.1}", room.unit_distance_gain_db(metres)),
                reference,
            ),
            tr::room_clear_up_to(
                reach
                    .iter()
                    .map(|r| format!("{} {:.2} m", elevation_label(r.elevation), r.metres))
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
        )
    } else {
        let walls = room.wall_reach();
        let (near, far) = walls
            .iter()
            .fold((f64::INFINITY, 0.0_f64), |(near, far), (_, metres)| {
                (near.min(*metres), far.max(*metres))
            });
        (
            true,
            tr::room_automatic_reach(format!("{:.2}", room.boundary_clearance)),
            tr::room_unit_gain_range(
                format!("{:+.1}", room.unit_distance_gain_db(far)),
                format!("{:+.1}", room.unit_distance_gain_db(near)),
                reference,
            ),
            walls
                .iter()
                .map(|(wall, metres)| format!("{} {metres:.2} m", wall_direction(*wall)))
                .collect::<Vec<_>>()
                .join(" · "),
        )
    };
    let body = grid.row(ui, &tr::room_unit_in_room());
    let [status, level] = rows::split(ui, body);
    let [symbol, label] = rows::cut(ui, status, 22.);
    verdict(ui, symbol, clear);
    rows::text(ui, label, &summary, theme::TEXT);
    rows::text(ui, level, &gain, theme::TEXT_SECONDARY);
    let body = grid.row(ui, &tr::room_clearance());
    rows::text(ui, body, &distances, theme::TEXT).on_hover_text(tr::room_clear_up_to_hint());
}

fn verdict(ui: &mut egui::Ui, cell: egui::Rect, met: bool) {
    if met {
        rows::text(ui, cell, "✓", ui_kit::SUCCESS_TEXT);
    } else {
        rows::text(ui, cell, "×", theme::WARNING);
    }
}

fn draw_room_criteria(ui: &mut egui::Ui, room: &RoomGeometry) {
    let criteria = room.criteria();
    let passed = criteria.iter().filter(|c| c.met).count();
    let band = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    ui.painter()
        .rect_filled(band.with_max_y(band.bottom() - 1.), 0., theme::STAGE);
    let [left, body] = rows::at(ui, band, rows::name_divider(band));
    let [title, count] = vertical_pair(left);
    rows::text(ui, title, &tr::room_criteria(), theme::LABEL)
        .on_hover_text(tr::room_geometry_title());
    rows::text(
        ui,
        count,
        &tr::room_passed(passed, criteria.len()),
        if passed == criteria.len() {
            ui_kit::SUCCESS_TEXT
        } else {
            theme::WARNING
        },
    )
    .on_hover_text(tr::room_geometry_only());
    let names = [
        tr::room_floor_area(),
        tr::room_ratios(),
        tr::room_heights(),
        tr::room_integer(),
        tr::room_centre(),
    ];
    for (i, (criterion, name)) in criteria.iter().zip(names).enumerate() {
        let cell = rows::part(body, i, criteria.len());
        if i > 0 {
            super::pages::vline(
                ui.painter(),
                cell.left(),
                cell.top(),
                cell.bottom(),
                theme::RULE_SOFT,
            );
        }
        let [top, detail] = vertical_pair(cell);
        let mark = top.with_max_x(top.left() + 18.);
        verdict(ui, mark, criterion.met);
        rows::text(ui, top.with_min_x(mark.right()), &name, theme::TEXT)
            .on_hover_text(&criterion.label);
        rows::text(ui, detail, &criterion.detail, theme::LABEL).on_hover_text(&criterion.label);
    }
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
        let [editor, info] = rows::at(ui, row, rows::Columns::new(ui.max_rect()).control_mid);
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
            rows::text(ui, status, error, theme::WARNING);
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
