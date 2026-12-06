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

use super::{Arc, Context, DialogWake, PlayerApp, Poll, Waker, egui, theme};
use crate::backend::{
    BinauralRenderer, OutputSettings, ROOM_METRES_PER_UNIT_DEFAULT, ROOM_METRES_PER_UNIT_RANGE,
    RoomFieldLevel, RoomLevels, RoomQuality, RoomScale, ScreenCoordinates, ScreenGeometry,
};
use crate::room_package::{
    BUILTIN_MANIFEST, REVERBERATION_TOLERANCE, RoomGeometry, Surface, storage,
};
use crate::scene3d::room::RoomView;
use crate::ui_kit::{self, BadgeTone, BannerTone};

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
}

pub(super) struct RoomFolder {
    root: PathBuf,
    worker: Option<JoinHandle<Result<RoomSelection, String>>>,
    cancelled: Arc<AtomicBool>,
    message: String,
}

impl RoomFolder {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            root,
            worker: None,
            cancelled: Arc::default(),
            message: String::new(),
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
        self.message.clear();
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
                    Ok(RoomSelection {
                        package,
                        imported: managed.is_some(),
                        path: managed.unwrap_or(source),
                    })
                })
                .map_err(|e| e.to_string())?,
        );
        self.message = match package {
            RoomPackage::Room => "Importing room package…",
            RoomPackage::Hrir => "Preparing HRIR selection…",
        }
        .into();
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
        self.message = result
            .as_ref()
            .ok()
            .filter(|selection| selection.imported)
            .map(|selection| {
                format!(
                    "Imported {}",
                    package_label(&selection.path.to_string_lossy())
                )
            })
            .unwrap_or_default();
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
                // Choosing the same package again is how an edited one is re-read.
                self.room_geometry = None;
                path.clone_into(&mut settings.room);
            }
            RoomPackage::Hrir => path.clone_into(&mut settings.room_hrir),
        }
        self.change_output_settings(settings, context);
    }

    /// The binaural mode's renderer page: which renderer, then its controls.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn draw_binaural_page(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        egui::Frame::NONE
            .fill(theme::SURFACE)
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Binaural renderer")
                            .size(12.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    egui::ComboBox::from_id_salt("binaural-renderer")
                        .selected_text(settings.binaural_renderer.label())
                        .show_ui(ui, |ui| {
                            for renderer in BinauralRenderer::ALL {
                                ui.selectable_value(
                                    &mut settings.binaural_renderer,
                                    renderer,
                                    renderer.label(),
                                );
                            }
                        });
                    ui_kit::badge(
                        ui,
                        match settings.binaural_renderer {
                            BinauralRenderer::SafHrtf => "Free-field engine",
                            BinauralRenderer::Room => "Acoustic room engine",
                        },
                        BadgeTone::Accent,
                    );
                });
            });
        ui.add_space(6.0);
        match settings.binaural_renderer {
            BinauralRenderer::SafHrtf => {
                self.draw_hrtf_page(ui, settings, context);
                ui.add_space(6.0);
                ui.collapsing("Room packages", |ui| {
                    self.draw_room_folder(ui, context);
                    self.draw_room_hrir(ui, settings, context);
                });
            }
            BinauralRenderer::Room => self.draw_room_controls(ui, settings, context),
        }
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(super) fn draw_room_controls_public(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        self.draw_room_controls(ui, settings, context);
    }

    fn draw_room_folder(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Import room package…").clicked() {
                self.pick_room_package(RoomPackage::Room, "", context);
            }
            if ui
                .button("Open rooms folder")
                .on_hover_text(self.rooms.root.display().to_string())
                .clicked()
                && let Err(error) = opener::open(&self.rooms.root)
            {
                self.audio_settings_error = Some(format!("Cannot open the rooms folder: {error}"));
            }
        });
        if !self.rooms.message.is_empty() {
            ui.label(
                egui::RichText::new(&self.rooms.message)
                    .size(11.5)
                    .color(theme::MUTED),
            );
        }
    }

    #[allow(clippy::too_many_lines)]
    fn draw_room_controls(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        // Card 1: Room Package & Personal HRIR
        ui_kit::section_title(ui, "Room Package & HRIR");
        ui_kit::card(ui, |ui| {
            let room = ui.label(
                egui::RichText::new(if settings.room.is_empty() {
                    "Room: Built-in balanced reference listening room v1 (48 kHz)".to_owned()
                } else {
                    format!("Room: {}", package_label(&settings.room))
                })
                .strong(),
            );
            if !settings.room.is_empty() {
                room.on_hover_text(&settings.room);
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                self.draw_room_folder(ui, context);
                if !settings.room.is_empty() && ui.button("Use built-in room").clicked() {
                    settings.room.clear();
                }
            });
            ui.add_space(8.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            self.draw_room_hrir(ui, settings, context);
            ui.add_space(8.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Room quality")
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui_kit::segmented(
                    ui,
                    &mut settings.room_quality,
                    &[
                        (RoomQuality::Light, RoomQuality::Light.label()),
                        (RoomQuality::Realtime, RoomQuality::Realtime.label()),
                    ],
                );
            });
            ui.label(
                egui::RichText::new(match settings.room_quality {
                    RoomQuality::Realtime => "Full room filters with staggered reflection updates.",
                    RoomQuality::Light => {
                        "Reduces CPU use with shorter filters and fewer early reflections."
                    }
                })
                .size(11.0)
                .color(theme::MUTED),
            );
        });

        // Card 2: Early & Late Field Levels + Scene Unit
        ui.add_space(12.0);
        ui_kit::section_title(ui, "Acoustics & Scene Scale");
        ui_kit::card(ui, |ui| {
            self.draw_room_levels(ui, settings);
            ui.add_space(10.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Scene unit")
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui_kit::segmented(
                    ui,
                    &mut settings.room_scale,
                    &[
                        (RoomScale::Automatic, RoomScale::Automatic.label()),
                        (RoomScale::Fixed, RoomScale::Fixed.label()),
                    ],
                );
                if settings.room_scale == RoomScale::Fixed {
                    ui.add(
                        egui::DragValue::new(&mut settings.room_metres_per_unit)
                            .range(ROOM_METRES_PER_UNIT_RANGE)
                            .speed(0.01)
                            .max_decimals(2)
                            .suffix(" m"),
                    )
                    .on_hover_text("How many metres one unit of Scene distance spans in the room.");
                    if ui
                        .add_enabled(
                            settings.room_metres_per_unit.to_bits()
                                != ROOM_METRES_PER_UNIT_DEFAULT.to_bits(),
                            egui::Button::new("Reset"),
                        )
                        .clicked()
                    {
                        settings.room_metres_per_unit = ROOM_METRES_PER_UNIT_DEFAULT;
                    }
                }
            });
            ui.label(
                egui::RichText::new(match settings.room_scale {
                    RoomScale::Automatic => "Each direction is mapped on its own, from the listener to that wall: unit distance reaches every wall, kept the room's boundary clearance away from it.",
                    RoomScale::Fixed => "One distance in every direction: sources are kept inside the walls along their own direction.",
                })
                .size(11.0)
                .color(theme::MUTED),
            );
        });

        // Card 3: Room Geometry
        ui.add_space(12.0);
        ui_kit::card(ui, |ui| {
            self.draw_room_geometry(ui, settings);
        });

        // Card 4: Screen Mapping
        ui.add_space(12.0);
        ui_kit::card(ui, |ui| {
            egui::CollapsingHeader::new(if settings.room_screen.maps() {
                "Screen mapping · on"
            } else {
                "Screen mapping · off"
            })
            .id_salt("room-screen-mapping")
            .show(ui, |ui| self.draw_room_screens(ui, settings));
        });

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(
                "Renders at the selected room’s native sample rate around a fixed listening position. Switching rooms can happen during playback. Quality, HRIR, and scene unit changes prepare a new output.",
            )
            .size(11.0)
            .color(theme::MUTED),
        );
    }

    fn draw_room_levels(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let mut draft = self.room_levels_draft.unwrap_or(settings.room_levels);
        let dirty = draft != settings.room_levels;
        if dirty {
            ui_kit::banner(ui, BannerTone::Accent, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Acoustic field changes pending")
                            .size(11.5)
                            .strong()
                            .color(theme::INK),
                    );
                    if ui_kit::primary_button(ui, "Apply levels").clicked() {
                        settings.room_levels = draft;
                    }
                    if ui.button("Revert").clicked() {
                        draft = settings.room_levels;
                    }
                });
            });
            ui.add_space(8.0);
        }

        for (label, mute, level, help) in [
            (
                "Early reflections (per bounce)",
                "Mute early",
                &mut draft.early,
                "Per reflection, relative to the room materials, up to full reflection. Also scales the room’s early scatter.",
            ),
            (
                "Late field",
                "Mute late",
                &mut draft.late,
                "Reverberant tail level relative to the room package.",
            ),
        ] {
            ui_kit::stage_box(ui, |ui| {
                let label_id = ui
                    .horizontal_wrapped(|ui| {
                        let lbl = ui
                            .label(
                                egui::RichText::new(label)
                                    .size(12.0)
                                    .strong()
                                    .color(theme::TEXT),
                            )
                            .on_hover_text(help);
                        ui_kit::badge(
                            ui,
                            if level.muted { "OFF" } else { "ON" },
                            if level.muted {
                                BadgeTone::Warning
                            } else {
                                BadgeTone::Success
                            },
                        );
                        ui.checkbox(&mut level.muted, mute);
                        lbl.id
                    })
                    .inner;
                ui.add_enabled(
                    !level.muted,
                    egui::Slider::new(&mut level.db, RoomFieldLevel::RANGE).suffix(" dB"),
                )
                .labelled_by(label_id)
                .on_hover_text(help);
            });
            ui.add_space(6.0);
        }

        ui.horizontal_wrapped(|ui| {
            if !dirty {
                let _ = ui.add_enabled(false, egui::Button::new("Apply levels"));
            }
            if ui
                .add_enabled(
                    draft != RoomLevels::default() || settings.room_levels != RoomLevels::default(),
                    egui::Button::new("Reset levels"),
                )
                .clicked()
            {
                draft = RoomLevels::default();
                settings.room_levels = draft;
            }
            if draft.early.muted && draft.late.muted {
                ui_kit::badge(ui, "Direct only (Early & Late OFF)", BadgeTone::Warning);
            }
        });
        self.room_levels_draft = (draft != settings.room_levels).then_some(draft);
    }

    fn draw_room_hrir(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        let hrir = ui.label(
            if settings.room_hrir.is_empty() && settings.room.is_empty() {
                "HRIR: Built-in SADIE II D1".to_owned()
            } else if settings.room_hrir.is_empty() {
                "HRIR: room package default".to_owned()
            } else {
                format!("HRIR: {}", package_label(&settings.room_hrir))
            },
        );
        if settings.room_hrir.is_empty() {
            hrir.on_hover_text(
                "Choose a SOFA file, a prepared HRIR, or a multi-distance index. Distance collections are copied into the rooms folder.",
            );
        } else {
            hrir.on_hover_text(&settings.room_hrir);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Choose HRIR…").clicked() {
                self.pick_room_package(RoomPackage::Hrir, &settings.room_hrir, context);
            }
            if ui
                .add_enabled(
                    !settings.room_hrir.is_empty(),
                    egui::Button::new("Use room default"),
                )
                .clicked()
            {
                settings.room_hrir.clear();
            }
        });
    }

    /// The two screens, edited as a draft and applied as one change.
    ///
    /// A room session fixes its screens when it is created, so every applied
    /// edit prepares a new output: dragging a value straight into the settings
    /// would rebuild the output on every frame of the drag, and would hand the
    /// renderer every half-typed geometry on the way.
    pub(super) fn draw_room_screens(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let mut draft = self.room_screen_draft.unwrap_or(settings.room_screen);
        ui.checkbox(&mut draft.reproduction_enabled, "Reproduction screen")
            .on_hover_text(
                "The screen this programme is watched on. Screen-referenced objects move from the reference screen onto it; everything else stays where it is.",
            );
        if draft.reproduction_enabled {
            ui.indent("room-reproduction-screen", |ui| {
                draw_screen_geometry(ui, "room-reproduction-grid", &mut draft.reproduction);
            });
        }
        ui.horizontal(|ui| {
            ui.label("Reference screen").on_hover_text(
                "The screen the programme was mixed against. Standard is the ITU-R reference: straight ahead, 58° wide, 1.78:1.",
            );
            ui.selectable_value(&mut draft.reference_custom, false, "Standard");
            ui.selectable_value(&mut draft.reference_custom, true, "Custom");
        });
        if draft.reference_custom {
            ui.indent("room-reference-screen", |ui| {
                draw_screen_geometry(ui, "room-reference-grid", &mut draft.reference);
            });
        }

        let changed = draft != settings.room_screen;
        let problem = draft.problem();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(changed && problem.is_none(), egui::Button::new("Apply"))
                .clicked()
            {
                settings.room_screen = draft;
            }
            if ui
                .add_enabled(changed, egui::Button::new("Revert"))
                .clicked()
            {
                draft = settings.room_screen;
            }
            if ui
                .add_enabled(problem.is_none(), egui::Button::new("Copy as JSON"))
                .on_hover_text(
                    "mradm.screen-config v1, the form MacinRender's --screen-config option reads",
                )
                .clicked()
            {
                ui.ctx().copy_text(draft.config_json());
            }
        });
        if let Some(problem) = &problem {
            ui.colored_label(theme::WARNING, problem);
        } else if changed {
            ui.colored_label(theme::MUTED, "Not applied yet.");
        }
        if draft.reproduction_enabled && !draft.maps() {
            ui.colored_label(
                theme::MUTED,
                "The reproduction screen matches the reference, so nothing moves.",
            );
        }
        ui.colored_label(
            theme::MUTED,
            "Applies only to screen-referenced objects. Screens are fixed for an output, so applying prepares a new one.",
        );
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
        egui::CollapsingHeader::new("Room geometry")
            .id_salt("room-geometry")
            .default_open(true)
            .show(ui, |ui| match geometry {
                Ok(room) => draw_room_card(ui, room, settings.room_fixed_scale()),
                Err(error) => {
                    ui.colored_label(theme::WARNING, error);
                }
            });
    }

    fn pick_room_package(&mut self, package: RoomPackage, current: &str, context: &egui::Context) {
        let mut dialog = rfd::AsyncFileDialog::new();
        dialog = match package {
            RoomPackage::Room => dialog
                .set_directory(&self.rooms.root)
                .add_filter("Room package", &["json"]),
            // The renderer prepares a SOFA itself when the session is created.
            RoomPackage::Hrir => dialog
                .set_directory(&self.rooms.root)
                .add_filter("SOFA, HRIR or multi-distance index", &["sofa", "json"]),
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

fn mark(ui: &mut egui::Ui, met: bool) {
    if met {
        ui.colored_label(theme::SUCCESS, "✓");
    } else {
        ui.colored_label(theme::WARNING, "×");
    }
}

fn elevation_label(elevation: i32) -> String {
    match elevation {
        0 => "ear level".into(),
        90 => "overhead".into(),
        _ => format!("{elevation:+}°"),
    }
}

fn draw_room_card(ui: &mut egui::Ui, room: &RoomGeometry, metres_per_unit: Option<f64>) {
    draw_room_facts(ui, room);
    ui.add_space(4.0);
    ui.strong("BS.1116-3 · EBU Tech 3276 room geometry");
    for criterion in room.criteria() {
        ui.horizontal_wrapped(|ui| {
            mark(ui, criterion.met);
            ui.label(criterion.label);
            ui.colored_label(theme::MUTED, criterion.detail);
        });
    }
    ui.colored_label(
        theme::MUTED,
        "Geometry only. Decay and early reflections are for the package's acoustic report to state; background noise, room response and listening level belong to the headphones and the room you listen in.",
    );

    ui.add_space(4.0);
    ui.strong("Scene unit in this room");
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
        ui.label(if pulled.is_empty() {
            format!("At {metres_per_unit:.2} m, unit distance clears every wall")
        } else {
            format!(
                "At {metres_per_unit:.2} m, the walls pull in unit distance at {}",
                pulled.join(", ")
            )
        });
    });
    ui.colored_label(
        theme::MUTED,
        format!(
            "Clear up to {}",
            reach
                .iter()
                .map(|reach| format!("{} {:.2} m", elevation_label(reach.elevation), reach.metres))
                .collect::<Vec<_>>()
                .join(" · ")
        ),
    )
    .on_hover_text(
        "The farthest a source can sit in that direction, at its worst azimuth, before the renderer moves it inside the walls along its own direction.",
    );
    ui.colored_label(
        theme::MUTED,
        format!(
            "Unit distance plays {:+.1} dB against the room's {:.2} m reference",
            room.unit_distance_gain_db(metres_per_unit),
            room.reference_distance
        ),
    );
}

/// What automatic mapping makes of unit distance in this room: a distance of
/// its own in each direction, every one of them the wall less the clearance.
fn draw_automatic_scale(ui: &mut egui::Ui, room: &RoomGeometry) {
    let walls = room.wall_reach();
    ui.horizontal_wrapped(|ui| {
        mark(ui, true);
        ui.label(format!(
            "Automatic: unit distance reaches each wall, {:.2} m short of it",
            room.boundary_clearance
        ));
    });
    ui.colored_label(
        theme::MUTED,
        walls
            .iter()
            .map(|(direction, metres)| format!("{direction} {metres:.2} m"))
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
        format!(
            "Unit distance plays {:+.1} to {:+.1} dB against the room's {:.2} m reference",
            room.unit_distance_gain_db(far),
            room.unit_distance_gain_db(near),
            room.reference_distance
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
            ui.label("Room");
            ui.label(if room.name.is_empty() {
                &room.id
            } else {
                &room.name
            })
            .on_hover_text(&room.id);
            ui.end_row();
            ui.label("Package");
            match room.known_preset() {
                Some(id) => ui.colored_label(theme::SUCCESS, format!("✓ Published preset {id}")),
                None => ui.colored_label(theme::MUTED, "Not a published preset"),
            }
            .on_hover_text(
                "Recognised by the SHA-256 of room.json, byte for byte. The manifest pins the hash of every component, and the renderer checks them when it loads the room.",
            );
            ui.end_row();
            ui.label("SHA-256");
            ui.horizontal(|ui| {
                ui.monospace(format!("{}…", &room.manifest_sha256[..16]))
                    .on_hover_text(&room.manifest_sha256);
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(room.manifest_sha256.clone());
                }
            });
            ui.end_row();
            ui.label("Size");
            ui.label(format!("{front:.2} × {side:.2} × {height:.2} m"))
                .on_hover_text("Front–back × left–right × height");
            ui.end_row();
            ui.label("Listener");
            ui.label(format!("({x:.2}, {y:.2}, {z:.2}) m"))
                .on_hover_text("From the room's corner: front–back, left–right, height");
            ui.end_row();
            ui.label("Floor · volume");
            ui.label(format!(
                "{:.1} m² · {:.1} m³",
                room.floor_area(),
                room.volume()
            ));
            ui.end_row();
            ui.label("Absorption");
            ui.label(if room.treatment_regions>0 {
                format!("{} local treatment regions",room.treatment_regions)
            } else if room.uniform_absorption() {
                format!("{:.2} on every surface and band", room.absorption[0][0])
            } else {
                Surface::ALL
                    .map(|surface| {
                        format!("{} {:.2}", surface.label(), room.mean_absorption(surface))
                    })
                    .join(" · ")
            })
            .on_hover_text(
                "The share of early-reflection energy each surface absorbs in the room model, averaged over its eight bands. A parameter of the hybrid model, not a building material.",
            );
            ui.end_row();
            if !room.calibrated_layouts.is_empty() {
                ui.label("Speaker calibration");
                ui.label(format!("{} · {} kHz",room.calibrated_layouts.join(" / "),room.sample_rate/1000));
                ui.end_row();
            }
            ui.label("Nominal Tm");
            ui.label(format!(
                "{nominal:.3} s ({:.3}–{:.3} s)",
                nominal - REVERBERATION_TOLERANCE,
                nominal + REVERBERATION_TOLERANCE
            ))
            .on_hover_text(
                "0.25 · (V / 100 m³)^⅓, the centre of the BS.1116-3 / EBU Tech 3276 tolerance mask; the range is its 200 Hz – 4 kHz part. A target for the package's decay, not a measurement of it.",
            );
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

struct ScreenRow {
    label: &'static str,
    hover: &'static str,
    field: ScreenField,
    range: (f64, f64),
    speed: f64,
    suffix: &'static str,
}

const fn row(
    label: &'static str,
    hover: &'static str,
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
    "Aspect ratio",
    "Width over height.",
    ScreenField::AspectRatio,
    (0.1, 10.0),
    0.01,
    "",
);
const POLAR_ROWS: [ScreenRow; 5] = [
    row(
        "Azimuth",
        "Of the screen's centre; positive is to the left.",
        ScreenField::Centre(0),
        (-180.0, 180.0),
        0.5,
        "°",
    ),
    row(
        "Elevation",
        "Of the screen's centre; positive is up.",
        ScreenField::Centre(1),
        (-89.9, 89.9),
        0.5,
        "°",
    ),
    row(
        "Distance",
        "From the listener to the screen's centre, in Scene units.",
        ScreenField::Centre(2),
        (0.01, 100.0),
        0.01,
        "",
    ),
    row(
        "Width",
        "The angle the screen spans, seen from the listener.",
        ScreenField::Width,
        (0.1, 179.9),
        0.5,
        "°",
    ),
    ASPECT_RATIO,
];
const CARTESIAN_ROWS: [ScreenRow; 5] = [
    row(
        "X",
        "Of the screen's centre; positive is to the right.",
        ScreenField::Centre(0),
        (-100.0, 100.0),
        0.01,
        "",
    ),
    row(
        "Y",
        "Of the screen's centre; positive is to the front.",
        ScreenField::Centre(1),
        (-100.0, 100.0),
        0.01,
        "",
    ),
    row(
        "Z",
        "Of the screen's centre; positive is up.",
        ScreenField::Centre(2),
        (-100.0, 100.0),
        0.01,
        "",
    ),
    row(
        "Width",
        "Along X, in Scene units.",
        ScreenField::Width,
        (0.001, 100.0),
        0.01,
        "",
    ),
    ASPECT_RATIO,
];

/// One screen's form: its coordinate system, where it is, how big, and the
/// edges that come out of those, or why there are none.
fn draw_screen_geometry(ui: &mut egui::Ui, id: &str, screen: &mut ScreenGeometry) {
    ui.horizontal(|ui| {
        ui.label("Coordinates");
        let mut coordinates = screen.coordinates;
        ui.selectable_value(&mut coordinates, ScreenCoordinates::Polar, "Polar");
        ui.selectable_value(&mut coordinates, ScreenCoordinates::Cartesian, "Cartesian");
        if coordinates != screen.coordinates {
            *screen = screen.converted(coordinates);
        }
    });
    let rows = match screen.coordinates {
        ScreenCoordinates::Polar => &POLAR_ROWS,
        ScreenCoordinates::Cartesian => &CARTESIAN_ROWS,
    };
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        for row in rows {
            ui.label(row.label).on_hover_text(row.hover);
            let value = match row.field {
                ScreenField::Centre(index) => &mut screen.centre[index],
                ScreenField::Width => &mut screen.width,
                ScreenField::AspectRatio => &mut screen.aspect_ratio,
            };
            ui.add(
                egui::DragValue::new(value)
                    .range(row.range.0..=row.range.1)
                    .speed(row.speed)
                    .max_decimals(3)
                    .suffix(row.suffix),
            );
            ui.end_row();
        }
    });
    match screen.edges() {
        Ok(edges) => {
            ui.colored_label(
                theme::MUTED,
                format!(
                    "Spans azimuth {:+.1}° to {:+.1}°, elevation {:+.1}° to {:+.1}°",
                    edges.right, edges.left, edges.bottom, edges.top
                ),
            );
        }
        Err(error) => {
            ui.colored_label(theme::WARNING, error);
        }
    }
}

/// A package's manifest is conventionally `room.json` or `hrir.json`, so its
/// own file name says nothing about which package it is: name the folder too.
fn package_label(path: &str) -> String {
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
