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

use super::settings_form::{self as form, Button, Cell, Level, Setting};
use super::settings_rows as rows;
use super::{Arc, Context, DialogWake, PlayerApp, Poll, Waker, egui, theme};
use crate::backend::{
    BinauralRenderer, ObjectInput, OutputSettings, ROOM_METRES_PER_UNIT_DEFAULT,
    ROOM_METRES_PER_UNIT_RANGE, RoomChannelOverride, RoomFieldLevel, RoomLevels, RoomQuality,
    RoomScale, ScreenCoordinates, ScreenGeometry, SpeakerLayout,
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

    pub(super) fn draw_room_controls(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        let [objects, array, package, hrir, quality, last] = form::cells(ui);
        self.object_input(ui, objects, settings);
        self.virtual_speakers(ui, array, settings);
        self.room_package(ui, package, settings, context);
        self.room_hrir(ui, hrir, settings, context);
        let note = match settings.room_quality {
            RoomQuality::Light => tr::room_quality_short_light_note(),
            RoomQuality::Realtime => tr::room_quality_short_full_note(),
        };
        Setting::new(&tr::room_quality(), &note)
            .hint(&tr::room_footer())
            .choice(
                ui,
                quality,
                &mut settings.room_quality,
                &[
                    (RoomQuality::Light, tr::room_quality_short_light()),
                    (RoomQuality::Realtime, tr::room_quality_short_full()),
                ],
                true,
            );
        // Speakers stand where the room is calibrated for them, so the scale of
        // the Scene gives way to what the stage is to show of them.
        if settings.room_objects == ObjectInput::Speakers {
            let shown = &mut self.preferences.speakers_on_stage;
            Setting::new(&tr::room_stage(), &tr::room_stage_note())
                .hint(&tr::room_stage_hint())
                .choice(
                    ui,
                    last,
                    shown,
                    &[
                        (false, tr::room_stage_objects()),
                        (true, tr::room_stage_speakers()),
                    ],
                    true,
                );
        } else {
            scene_unit(ui, last, settings);
        }
        form::end_group(ui);
        self.room_levels(ui, settings);
        form::end_group(ui);
        self.room_details(ui, settings);
        if let Some(notice) = self.rooms.notice.text() {
            form::remark(ui, &notice, theme::LABEL);
        }
        form::end_group(ui);
    }

    fn object_input(&self, ui: &mut egui::Ui, cell: Cell, settings: &mut OutputSettings) {
        let note = if let Some(layout) = self
            .scene_signature()
            .and_then(crate::backend::SystemBed::source_label)
        {
            tr::room_objects_discrete(&layout)
        } else if settings.room_objects == ObjectInput::Direct {
            tr::room_objects_direct_note()
        } else {
            tr::room_objects_speakers_note()
        };
        Setting::new(&tr::room_objects(), &note)
            .hint(&tr::room_objects_hint())
            .choice(
                ui,
                cell,
                &mut settings.room_objects,
                &[
                    (ObjectInput::Direct, tr::room_objects_direct()),
                    (ObjectInput::Speakers, tr::room_objects_speakers()),
                ],
                true,
            );
    }

    /// The layout that objects are mixed to, or what it would be.
    fn virtual_speakers(&self, ui: &mut egui::Ui, cell: Cell, settings: &mut OutputSettings) {
        let name = tr::room_array();
        if settings.room_objects == ObjectInput::Direct {
            Setting::new(&name, &tr::room_array_unused())
                .hint(&tr::room_array_hint())
                .value(ui, cell, settings.room_speakers.label(), theme::LABEL);
            return;
        }
        let layouts = SpeakerLayout::ROOM.map(|layout| (layout, layout.label().to_owned()));
        // Triple Balance has its 22.2 at this rate alone.
        let refused = settings.room_speakers == SpeakerLayout::TwentyTwoTwo
            && self.discrete_bed().is_none()
            && self
                .decoder
                .snapshot()
                .metrics()
                .is_some_and(|metrics| metrics.sample_rate() != 48_000);
        let (note, ink) = if refused {
            (tr::room_array_rate(), theme::WARNING)
        } else {
            (tr::room_array_note(), theme::LABEL)
        };
        Setting::new(&name, &note)
            .ink(ink)
            .hint(&tr::room_array_hint())
            .choice(ui, cell, &mut settings.room_speakers, &layouts, true);
    }

    fn room_levels(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let mut draft = self
            .room_levels_draft
            .take()
            .unwrap_or_else(|| settings.room_levels.clone());
        let state = &mut self.preferences.room_matrix;
        draw_levels(ui, &mut draft, state, &mut settings.room_levels);
        draft.normalize();
        self.room_levels_draft = (draft != settings.room_levels).then_some(draft);
    }

    /// The room's geometry and its screens, each below this row once opened.
    fn room_details(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let [geometry, screens] = form::cells(ui);
        let (note, ink) = match room_geometry(&mut self.room_geometry, &settings.room) {
            Ok(room) => {
                let [x, y, z] = room.dimensions;
                let rate = room.sample_rate;
                (
                    format!("{x:.2} × {y:.2} × {z:.2} m · {rate} Hz"),
                    theme::LABEL,
                )
            }
            Err(error) => (error.clone(), theme::WARNING),
        };
        let show_geometry = disclosure(
            ui,
            geometry,
            "room-geometry-open",
            Setting::new(&tr::room_details(), &note)
                .ink(ink)
                .hint(&tr::room_geometry_title()),
        );
        let state = if settings.room_screen.maps() {
            tr::common_on()
        } else {
            tr::common_off()
        };
        let note = format!("{state} · {}", tr::room_screen_mapping_note());
        let show_screens = disclosure(
            ui,
            screens,
            "room-screen-mapping-open",
            Setting::new(&tr::room_screen_mapping(), &note),
        );
        if show_geometry {
            form::end_group(ui);
            self.draw_room_geometry(ui, settings);
        }
        if show_screens {
            form::end_group(ui);
            self.draw_room_screens(ui, settings);
        }
    }

    fn room_package(
        &mut self,
        ui: &mut egui::Ui,
        cell: Cell,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        let builtin = settings.room.is_empty();
        let (name, tag) = if builtin {
            (tr::room_builtin_name(), tr::room_builtin_badge())
        } else {
            (package_label(&settings.room), tr::room_custom_badge())
        };
        let hint = format!("{tag}\n{}\n{}", tr::room_switch_note(), settings.room);
        let labels = [tr::room_import(), tr::room_open_folder()];
        let mut reset = false;
        let back = tr::room_use_builtin();
        let title = tr::room_package_section();
        let mut setting = Setting::new(&title, &name).hint(hint.trim_end());
        if !builtin {
            setting = setting.link(&back, &mut reset);
        }
        let [import, folder] = setting.buttons(ui, cell, [0, 1].map(|i| Button::new(&labels[i])));
        if reset {
            settings.room.clear();
        }
        if import.clicked() {
            self.pick_room_package(RoomPackage::Room, "", context);
        }
        if folder
            .on_hover_text(self.rooms.root.display().to_string())
            .clicked()
            && let Err(error) = opener::open(&self.rooms.root)
        {
            self.audio_settings_error = Some(format!("Cannot open the rooms folder: {error}"));
        }
    }

    fn room_hrir(
        &mut self,
        ui: &mut egui::Ui,
        cell: Cell,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        let name = if !settings.room_hrir.is_empty() {
            package_label(&settings.room_hrir)
        } else if settings.room.is_empty() {
            tr::room_hrir_builtin()
        } else {
            tr::room_hrir_default()
        };
        let hint = format!("{}\n{}", settings.room_hrir, tr::room_hrir_accepts());
        let labels = [tr::room_choose_hrir(), tr::room_use_default()];
        let [choose, reset] = Setting::new(&tr::room_hrir(), &name)
            .hint(hint.trim_start())
            .buttons(
                ui,
                cell,
                [
                    Button::new(&labels[0]),
                    Button::new(&labels[1]).enabled(!settings.room_hrir.is_empty()),
                ],
            );
        if choose.clicked() {
            self.pick_room_package(RoomPackage::Hrir, &settings.room_hrir, context);
        }
        if reset.clicked() {
            settings.room_hrir.clear();
        }
    }

    /// The two screens, edited as a draft and applied as one change.
    ///
    /// A room session fixes its screens when it is created, so every applied
    /// edit prepares a new output: dragging a value straight into the settings
    /// would rebuild the output on every frame of the drag, and would hand the
    /// renderer every half-typed geometry on the way.
    pub(super) fn draw_room_screens(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let mut draft = self.room_screen_draft.unwrap_or(settings.room_screen);
        let [reproduction, reference] = form::cells(ui);
        let (shown, mixed) = (tr::room_reproduction(), tr::room_reference());
        Setting::new(&shown, &tr::room_reproduction_note())
            .hint(&tr::room_reproduction_hint())
            .switch(ui, reproduction, &mut draft.reproduction_enabled);
        Setting::new(&mixed, &tr::room_reference_note())
            .hint(&tr::room_reference_hint())
            .choice(
                ui,
                reference,
                &mut draft.reference_custom,
                &[
                    (false, tr::room_reference_standard()),
                    (true, tr::room_reference_custom()),
                ],
                true,
            );
        if draft.reproduction_enabled {
            draw_screen_geometry(ui, &shown, &mut draft.reproduction);
        }
        if draft.reference_custom {
            draw_screen_geometry(ui, &mixed, &mut draft.reference);
        }
        let changed = draft != settings.room_screen;
        let problem = draft.problem();
        let (state, ink) = if let Some(problem) = &problem {
            (problem.clone(), theme::WARNING)
        } else if draft.reproduction_enabled && !draft.maps() {
            (tr::room_screens_match(), theme::LABEL)
        } else {
            (tr::room_screens_note(), theme::LABEL)
        };
        let title = if changed {
            tr::room_not_applied()
        } else {
            tr::room_screens_applied()
        };
        let labels = [tr::room_copy_json(), tr::room_revert(), tr::room_apply()];
        let row = form::row(ui);
        let [copy, revert, apply] = Setting::new(&title, &state)
            .ink(ink)
            .hint(&tr::room_screens_note())
            .buttons(
                ui,
                row,
                [
                    Button::new(&labels[0]).enabled(problem.is_none()),
                    Button::new(&labels[1]).enabled(changed),
                    Button::primary(&labels[2]).enabled(changed && problem.is_none()),
                ],
            );
        if copy.on_hover_text(tr::room_copy_json_hint()).clicked() {
            ui.ctx().copy_text(draft.config_json());
        }
        if apply.clicked() {
            settings.room_screen = draft;
        } else if revert.clicked() {
            draft = settings.room_screen;
        }
        self.room_screen_draft = (draft != settings.room_screen).then_some(draft);
    }

    /// The room to draw the scene in: the room renderer's, when it is the one
    /// selected to form the headphone feed, its package reads, and the room
    /// view is switched on.
    pub(super) fn room_view(&mut self) -> Option<RoomView> {
        let settings = self.output.settings();
        let array = self.scene_signature().and_then(|s| s.apac_array);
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
            Ok(room) => {
                let builtin = settings.room.is_empty();
                draw_room_facts(ui, room, builtin, settings.room_fixed_scale());
            }
            Err(error) => {
                form::remark(ui, error, theme::WARNING);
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
    // Only objects can be head-locked. Their treatment must also hold for
    // an export that begins with a discrete section and later plays objects.
    Some(if settings.virtual_speakers().is_some() {
        view.played_by_speakers()
    } else {
        view
    })
}

/// A setting that opens more below its row, for as long as the player runs.
fn disclosure(ui: &mut egui::Ui, cell: Cell, id: &str, setting: Setting<'_>) -> bool {
    let id = egui::Id::new(id);
    let mut open = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
    if setting.disclosure(ui, cell, &mut open).clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    open
}

/// How far one unit of the scene reaches in the room: up to its walls, or a
/// distance that stands beside the choice.
fn scene_unit(ui: &mut egui::Ui, cell: Cell, settings: &mut OutputSettings) {
    let fixed = settings.room_scale == RoomScale::Fixed;
    let (note, hint) = if fixed {
        (tr::room_unit_scale(), tr::room_scale_fixed_note())
    } else {
        (tr::room_scale_short(), tr::room_scale_automatic_note())
    };
    let hint = format!("{}\n{hint}", tr::room_scene_unit_hint());
    let control = cell.control();
    let number = control.with_min_x(control.right() - form::NUMBER);
    let changed =
        fixed && settings.room_metres_per_unit.to_bits() != ROOM_METRES_PER_UNIT_DEFAULT.to_bits();
    let mut reset = false;
    let name = tr::room_scene_unit();
    let mut setting = Setting::new(&name, &note).hint(&hint);
    if changed {
        setting = setting.reset(&mut reset);
    }
    setting.before(ui, cell, control.left());
    let group = if fixed {
        control.with_max_x(number.left() - form::GAP)
    } else {
        control
    };
    let id = ui.id().with("scene-scale");
    form::segments(
        ui,
        group,
        id,
        &mut settings.room_scale,
        &[
            (RoomScale::Automatic, tr::room_scale_automatic()),
            (RoomScale::Fixed, tr::room_scale_fixed()),
        ],
        true,
    );
    if fixed {
        let metres = egui::DragValue::new(&mut settings.room_metres_per_unit)
            .range(ROOM_METRES_PER_UNIT_RANGE)
            .speed(0.01)
            .max_decimals(2)
            .suffix(" m");
        form::number_in(ui, number, metres, true).on_hover_text(tr::room_scene_unit_hint());
    }
    if reset {
        settings.room_metres_per_unit = ROOM_METRES_PER_UNIT_DEFAULT;
    }
}

/// Both fields and the speakers set apart from them, edited as a draft and
/// applied as one change.
fn draw_levels(
    ui: &mut egui::Ui,
    draft: &mut RoomLevels,
    state: &mut RoomMatrixUiState,
    applied: &mut RoomLevels,
) {
    let previous = *state;
    let [early, late, channels, link] = form::cells(ui);
    for (cell, level, name, hint) in [
        (
            early,
            &mut draft.early,
            tr::room_early(),
            tr::room_early_hint(),
        ),
        (late, &mut draft.late, tr::room_late(), tr::room_late_hint()),
    ] {
        let mut on = !level.muted;
        Setting::new(&name, "").hint(&hint).level(
            ui,
            cell,
            &mut level.db,
            Some(&mut on),
            &Level {
                range: RoomFieldLevel::RANGE,
                suffix: " dB",
                speed: 0.25,
                decimals: 0,
                neutral: Some(0),
                enabled: true,
            },
        );
        level.muted = !on;
    }
    let message = if draft.early.muted && draft.late.muted {
        tr::room_direct_only()
    } else if draft.channels.is_empty() {
        tr::room_global_only()
    } else {
        tr::room_overrides(draft.channels.len())
    };
    Setting::new(&tr::room_per_channel(), &message)
        .hint(&tr::room_bed_note())
        .disclosure(ui, channels, &mut state.open);
    Setting::new(&tr::room_link_lr(), &tr::room_link_lr_hint()).switch(
        ui,
        link,
        &mut state.link_lr,
    );
    if state.open {
        matrix_editor(ui, draft, state);
    }
    if *state != previous {
        ui.ctx().request_repaint();
    }
    level_actions(ui, draft, applied);
}

/// What becomes of the levels above. The room keeps the applied ones until
/// then.
fn level_actions(ui: &mut egui::Ui, draft: &mut RoomLevels, applied: &mut RoomLevels) {
    let dirty = draft != applied;
    let (title, note) = if dirty {
        (tr::room_levels_changed(), tr::room_levels_changed_note())
    } else {
        (tr::room_levels_applied(), tr::room_levels_applied_note())
    };
    let touched = *draft != RoomLevels::default() || *applied != RoomLevels::default();
    let labels = [
        tr::room_reset_levels(),
        tr::room_revert(),
        tr::room_apply_levels(),
    ];
    let row = form::row(ui);
    let [defaults, revert, apply] = Setting::new(&title, &note).buttons(
        ui,
        row,
        [
            Button::new(&labels[0]).enabled(touched),
            Button::new(&labels[1]).enabled(dirty),
            Button::primary(&labels[2]).enabled(dirty),
        ],
    );
    if apply.clicked() {
        draft.normalize();
        applied.clone_from(draft);
    } else if revert.clicked() {
        draft.clone_from(applied);
    } else if defaults.clicked() {
        *draft = RoomLevels::default();
        applied.clone_from(draft);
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
        let (_, channels) = self.shape();
        let lfe = if self == Self::TwentyTwoTwo {
            "LFE1/LFE2"
        } else {
            "LFE1"
        };
        tr::room_lfe_note(channels, lfe)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RoomMatrixUiState {
    open: bool,
    link_lr: bool,
    layout: RoomMatrixLayout,
    layer: RoomMatrixLayer,
}

impl Default for RoomMatrixUiState {
    fn default() -> Self {
        Self {
            open: false,
            link_lr: true,
            layout: RoomMatrixLayout::SevenOneFour,
            layer: RoomMatrixLayer::All,
        }
    }
}

/// Which speakers the table shows, then the table.
fn matrix_editor(ui: &mut egui::Ui, draft: &mut RoomLevels, state: &mut RoomMatrixUiState) {
    let [layout, layer] = form::cells(ui);
    let options = [
        RoomMatrixLayout::FiveOne,
        RoomMatrixLayout::SevenOneFour,
        RoomMatrixLayout::NineOneSix,
        RoomMatrixLayout::TwentyTwoTwo,
    ]
    .map(|key| (key, key.shape().0.to_owned()));
    let note = state.layout.lfe_note();
    if Setting::new(&tr::room_matrix_layout(), &note).choice(
        ui,
        layout,
        &mut state.layout,
        &options,
        true,
    ) {
        state.layer = RoomMatrixLayer::All;
    }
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
    Setting::new(&tr::room_matrix_layer(), &tr::room_matrix_layer_note()).choice(
        ui,
        layer,
        &mut state.layer,
        &layers[..count],
        count > 1,
    );
    form::end_group(ui);
    draw_speaker_table(ui, draft, *state);
}

/// Where a speaker's name and its two fields stand in half of the table.
struct SpeakerColumns {
    code: f32,
    short: f32,
    /// Where the way back to the usual levels ends.
    reset: f32,
    fields: [f32; 2],
    /// How wide a field is, the space before the next one left out.
    field: f32,
}

impl SpeakerColumns {
    /// From the edge to the first field.
    const LABEL: f32 = 134.;
    /// A switch, a level and its two steps.
    const FIELD: f32 = 142.;

    fn new(half: egui::Rect) -> Self {
        let left = half.left();
        let field = ((half.width() - Self::LABEL) / 2.).round();
        Self {
            code: left + form::INSET,
            short: left + 62.,
            reset: left + Self::LABEL - 8.,
            fields: [left + Self::LABEL, left + Self::LABEL + field],
            field: (field - 6.).min(Self::FIELD),
        }
    }
}

/// The table's rows: a left speaker beside its right one, a middle one alone.
/// In a pane for one column every speaker has a row, in the layout's order.
fn speaker_rows(state: RoomMatrixUiState, paired: bool) -> Vec<Vec<&'static SpeakerSpec>> {
    let shown = state
        .layout
        .speakers()
        .iter()
        .filter(|s| state.layer == RoomMatrixLayer::All || s.layer == state.layer);
    if !paired {
        return shown.map(|spec| vec![spec]).collect();
    }
    let speakers: Vec<_> = shown.collect();
    let mut rows = Vec::new();
    for spec in &speakers {
        // The right one of a pair is drawn with its left one.
        if spec.mirror.is_some() && spec.code.contains('-') {
            continue;
        }
        let mirror = speakers
            .iter()
            .find(|other| spec.mirror == Some(other.code));
        rows.push(
            [Some(spec), mirror]
                .into_iter()
                .flatten()
                .copied()
                .collect(),
        );
    }
    rows
}

fn draw_speaker_table(ui: &mut egui::Ui, draft: &mut RoomLevels, state: RoomMatrixUiState) {
    const VISIBLE: usize = 8;
    let paired = form::paired(ui.max_rect());
    let table = speaker_rows(state, paired);
    let titles = if paired {
        vec![tr::room_side_left(), tr::room_side_right()]
    } else {
        vec![tr::room_column_speaker()]
    };
    let header = form::header(ui, titles.len());
    for (half, title) in header.into_iter().zip(&titles) {
        let columns = SpeakerColumns::new(half);
        let y = half.center().y;
        for (x, name) in [
            (columns.code, title),
            (columns.fields[0], &tr::room_early()),
            (columns.fields[1], &tr::room_late()),
        ] {
            let at = egui::pos2(x, y);
            form::line(ui, at, half.right() - x, name, 11., theme::LABEL);
        }
    }
    let visible = table.len().min(VISIBLE);
    #[allow(clippy::cast_precision_loss, reason = "at most eight rows")]
    let height = visible as f32 * form::HALF;
    let (body, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let mut list = rows::child(ui, body);
    let scroll = egui::ScrollArea::vertical()
        .id_salt((
            "room-ch-matrix-scroll",
            state.layout as u8,
            state.layer as u8,
        ))
        .min_scrolled_height(height)
        .max_height(height)
        .auto_shrink([false, false]);
    rows::scroll(&mut list, scroll, |ui| {
        for speakers in &table {
            let halves = form::table_row(ui, titles.len());
            for (half, spec) in halves.into_iter().zip(speakers) {
                speaker_cell(ui, half, spec, draft, state.link_lr);
            }
        }
    });
    // Keep the wheel on a scrollable matrix even at either boundary.
    if table.len() > VISIBLE && list.is_enabled() && list.rect_contains_pointer(body) {
        list.input_mut(|input| input.smooth_scroll_delta.y = 0.);
    }
    // Its header, rows and note end on a cell of the sidebar.
    let whole = (visible + 2).is_multiple_of(2);
    let note = rows::ruled_band(
        ui,
        if whole { form::HALF } else { form::ROW },
        theme::RULE_SOFT,
    );
    form::sentence(ui, note, &tr::room_overrides_note(), theme::LABEL);
}

/// One speaker: its label, a way back to the global levels and both fields.
fn speaker_cell(
    ui: &mut egui::Ui,
    half: egui::Rect,
    spec: &SpeakerSpec,
    draft: &mut RoomLevels,
    linked: bool,
) {
    let columns = SpeakerColumns::new(half);
    let y = half.center().y;
    let mut levels = draft.channel(spec.code);
    let before = levels;
    let changed = !levels.is_default();
    let ink = if changed {
        let bar = half.with_max_y(half.bottom() - 1.);
        let bar = bar.with_max_x(half.left() + 2.);
        ui.painter().rect_filled(bar, 0., theme::ACCENT);
        theme::ACCENT_TEXT
    } else {
        theme::TEXT
    };
    let at = |x: f32| egui::pos2(x, y);
    form::line(ui, at(columns.code), 60., spec.code, 11.5, ink);
    form::line(ui, at(columns.short), 60., spec.short, 11.5, theme::LABEL);
    let id = ui.id().with(spec.code);
    if changed {
        let reset = tr::common_reset();
        let left = columns.reset - form::text_width(ui, &reset, 11.);
        let clear = form::link(ui, at(left), id.with("reset"), &reset, true);
        if clear.on_hover_text(tr::room_reset_speaker()).clicked() {
            levels = RoomChannelOverride::default();
        }
    }
    for (x, level, field) in [
        (columns.fields[0], &mut levels.early, tr::room_early()),
        (columns.fields[1], &mut levels.late, tr::room_late()),
    ] {
        let name = format!("{} {field}", spec.code);
        let area = half.with_min_x(x).with_max_x(x + columns.field);
        speaker_field(ui, area, id.with(&field), &name, level);
    }
    if levels != before {
        draft.set_channel(spec.code, levels);
        if linked && let Some(mirror) = spec.mirror {
            draft.set_channel(mirror, levels);
        }
    }
}

/// A field of one speaker: a switch, then its level between two steps.
fn speaker_field(
    ui: &mut egui::Ui,
    area: egui::Rect,
    id: egui::Id,
    name: &str,
    level: &mut RoomFieldLevel,
) {
    const STEP: f32 = 24.;
    let middle = area.left_center();
    let switch = egui::Rect::from_min_size(middle - egui::vec2(0., 9.), egui::vec2(32., 18.));
    let mut on = !level.muted;
    let target = switch.expand2(egui::vec2(4., 5.));
    form::switch_in(ui, switch, target, id, name, "", &mut on);
    level.muted = !on;
    let area = egui::Rect::from_min_max(
        egui::pos2(switch.right() + 8., middle.y - 12.),
        egui::pos2(area.right(), middle.y + 12.),
    );
    let mut inner = rows::child(ui, area);
    if !on {
        inner.disable();
    }
    let ui = &mut inner;
    let changed = level.db != 0;
    for (area, sign, step) in [
        (area.with_max_x(area.left() + STEP), "−", -1),
        (area.with_min_x(area.right() - STEP), "+", 1),
    ] {
        let next = level.db + step;
        if form::step(
            ui,
            area,
            id.with(sign),
            sign,
            RoomFieldLevel::RANGE.contains(&next),
        ) {
            level.db = next;
        }
    }
    let number = area.shrink2(egui::vec2(STEP, 0.));
    let value = egui::DragValue::new(&mut level.db)
        .range(RoomFieldLevel::RANGE)
        .speed(0.25)
        .suffix(" dB");
    form::bare_number(ui, number, value, changed);
}

/// Distances one after another. Each stays whole where the line has to break.
fn distances_in_line(distances: impl Iterator<Item = (String, f64)>) -> String {
    distances
        .map(|(name, metres)| format!("{name} {metres:.2} m").replace(' ', "\u{a0}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn elevation_label(elevation: i32) -> String {
    match elevation {
        0 => tr::room_ear_level(),
        90 => tr::room_overhead(),
        _ => format!("{elevation:+}°"),
    }
}

/// The package, its dimensions and what they make of the scene, then the
/// recommendations they are held against.
fn draw_room_facts(ui: &mut egui::Ui, room: &RoomGeometry, builtin: bool, fixed: Option<f64>) {
    let [
        package,
        size,
        listener,
        decay,
        absorption,
        unit,
        clearance,
        gain,
    ] = form::cells(ui);
    let name = if builtin {
        tr::room_builtin_name()
    } else if room.name.is_empty() {
        room.id.clone()
    } else {
        room.name.clone()
    };
    let (status, ink) = match room.known_preset() {
        Some(id) => (tr::room_published(id), ui_kit::SUCCESS_TEXT),
        None => (tr::room_not_published(), theme::LABEL),
    };
    let label = tr::room_copy();
    let hint = format!("{}\n{}", room.name, tr::room_fact_package_hint());
    let [copy] = Setting::new(&name, &status).ink(ink).hint(&hint).buttons(
        ui,
        package,
        [Button::new(&label)],
    );
    if copy
        .on_hover_text(format!("SHA-256  {}", room.manifest_sha256))
        .clicked()
    {
        ui.ctx().copy_text(room.manifest_sha256.clone());
    }
    let [front, width, height] = room.dimensions;
    let value = format!(
        "{front:.2} × {width:.2} × {height:.2} m · {:.1} m² · {:.1} m³",
        room.floor_area(),
        room.volume()
    );
    let hint = format!(
        "{}\n{}",
        tr::room_fact_size_hint(),
        tr::room_fact_floor_volume()
    );
    Setting::reading(&tr::room_fact_size(), &value)
        .hint(&hint)
        .plain(ui, size);
    let [x, y, z] = room.listener;
    let mut value = format!("({x:.2}, {y:.2}, {z:.2}) m · {} Hz", room.sample_rate);
    if !room.calibrated_layouts.is_empty() {
        value = format!("{value} · {}", room.calibrated_layouts.join(" / "));
    }
    let hint = format!(
        "{}\n{}",
        tr::room_fact_listener_hint(),
        tr::room_fact_calibration()
    );
    Setting::reading(&tr::room_fact_listener(), &value)
        .hint(&hint)
        .plain(ui, listener);
    let nominal = room.nominal_reverberation();
    let value = format!(
        "{nominal:.3} s ({:.3}–{:.3} s)",
        nominal - REVERBERATION_TOLERANCE,
        nominal + REVERBERATION_TOLERANCE
    );
    Setting::reading(&tr::room_fact_tm(), &value)
        .hint(&tr::room_fact_tm_hint())
        .plain(ui, decay);
    let value = if room.treatment_regions > 0 {
        tr::room_treatment_regions(room.treatment_regions)
    } else if room.uniform_absorption() {
        tr::room_uniform_absorption(format!("{:.2}", room.absorption[0][0]))
    } else {
        Surface::ALL
            .map(|face| format!("{} {:.2}", surface_name(face), room.mean_absorption(face)))
            .join(" · ")
    };
    Setting::reading(&tr::room_fact_absorption(), &value)
        .hint(&tr::room_fact_absorption_hint())
        .plain(ui, absorption);
    draw_room_reach(ui, [unit, clearance, gain], room, fixed);
    form::end_group(ui);
    draw_room_criteria(ui, room);
}

/// How the current scene unit sits inside the room.
fn draw_room_reach(
    ui: &mut egui::Ui,
    [unit, clearance, level]: [Cell; 3],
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
            distances_in_line(
                reach
                    .iter()
                    .map(|r| (elevation_label(r.elevation), r.metres)),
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
            distances_in_line(walls.iter().map(|(wall, m)| (wall_direction(*wall), *m))),
        )
    };
    let (mark, ink) = verdict(clear);
    Setting::reading(&tr::room_unit_in_room(), &summary).value(ui, unit, mark, ink);
    Setting::reading(&tr::room_clearance(), &distances)
        .hint(&tr::room_clearance_hint())
        .plain(ui, clearance);
    Setting::reading(&tr::room_unit_gain_title(), &gain).plain(ui, level);
}

const fn verdict(met: bool) -> (&'static str, egui::Color32) {
    if met {
        ("✓", ui_kit::SUCCESS_TEXT)
    } else {
        ("×", theme::WARNING)
    }
}

/// Each recommendation, what this room has and, at the end, whether it is met.
fn draw_room_criteria(ui: &mut egui::Ui, room: &RoomGeometry) {
    let criteria = room.criteria();
    let passed = criteria.iter().filter(|c| c.met).count();
    let mut cells = form::many(ui, 1 + criteria.len());
    let ink = if passed == criteria.len() {
        ui_kit::SUCCESS_TEXT
    } else {
        theme::WARNING
    };
    let hint = format!(
        "{}\n{}",
        tr::room_geometry_title(),
        tr::room_geometry_only()
    );
    Setting::new(
        &tr::room_criteria(),
        &tr::room_passed(passed, criteria.len()),
    )
    .ink(ink)
    .hint(&hint)
    .plain(ui, cells.next());
    let names = [
        tr::room_floor_area(),
        tr::room_ratios(),
        tr::room_heights(),
        tr::room_integer(),
        tr::room_centre(),
    ];
    for (criterion, name) in criteria.iter().zip(names) {
        let (mark, ink) = verdict(criterion.met);
        Setting::new(&name, &criterion.detail)
            .hint(&criterion.label)
            .value(ui, cells.next(), mark, ink);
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

/// One screen's form: the edges that come out of it, or why there are none,
/// then its coordinate system, where it is and how big.
fn draw_screen_geometry(ui: &mut egui::Ui, name: &str, screen: &mut ScreenGeometry) {
    let (edges, ink) = match screen.edges() {
        Ok(edges) => (
            tr::room_spans(
                format!("{:+.1}", edges.bottom),
                format!("{:+.1}", edges.left),
                format!("{:+.1}", edges.right),
                format!("{:+.1}", edges.top),
            ),
            theme::TEXT,
        ),
        Err(error) => (error.to_string(), theme::WARNING),
    };
    form::end_group(ui);
    let row = form::row(ui);
    Setting::reading(name, &edges).ink(ink).plain(ui, row);
    ui.push_id(("screen-geometry", name), |ui| {
        let fields = match screen.coordinates {
            ScreenCoordinates::Polar => &POLAR_ROWS,
            ScreenCoordinates::Cartesian => &CARTESIAN_ROWS,
        };
        let mut cells = form::many(ui, 1 + fields.len());
        let mut coordinates = screen.coordinates;
        let changed = Setting::new(&tr::room_coordinates(), &tr::room_coordinates_note()).choice(
            ui,
            cells.next(),
            &mut coordinates,
            &[
                (ScreenCoordinates::Polar, tr::room_polar()),
                (ScreenCoordinates::Cartesian, tr::room_cartesian()),
            ],
            true,
        );
        for field in fields {
            let value = match field.field {
                ScreenField::Centre(index) => &mut screen.centre[index],
                ScreenField::Width => &mut screen.width,
                ScreenField::AspectRatio => &mut screen.aspect_ratio,
            };
            let editor = egui::DragValue::new(value)
                .range(field.range.0..=field.range.1)
                .speed(field.speed)
                .max_decimals(3)
                .suffix(field.suffix);
            Setting::new(&(field.label)(), &(field.hover)()).number(ui, cells.next(), editor);
        }
        if changed {
            *screen = screen.converted(coordinates);
        }
    });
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

    #[cfg(macinrender_output)]
    #[test]
    fn room_diagram_matches_the_virtual_speaker_mix() {
        #[derive(serde::Deserialize)]
        struct Object {
            position: [f32; 2],
            gains: std::collections::BTreeMap<String, f32>,
        }

        let objects: [Object; 2] =
            serde_json::from_str(include_str!("../../tests/fixtures/room-input.json")).unwrap();
        let array = super::SpeakerLayout::SevenOneFour.room_array();
        for mut object in objects {
            let [x, y] = object.position;
            for (speaker, actual) in array.speakers().zip(array.gains([x, y, 0.0])) {
                let label = super::SPEAKERS_7_1_4
                    .iter()
                    .find(|s| s.code == speaker.label)
                    .unwrap()
                    .short;
                let shown = object.gains.remove(label).unwrap_or_default();
                assert!(
                    (actual - shown).abs() < 1e-5,
                    "({x}, {y}) at {label}: diagram {shown}, renderer {actual}"
                );
            }
            assert!(
                object.gains.is_empty(),
                "unknown speakers: {:?}",
                object.gains
            );
        }
    }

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
