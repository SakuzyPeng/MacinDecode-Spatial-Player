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

use super::{Arc, Context, DialogWake, PlayerApp, Poll, Waker, egui, theme};
use crate::backend::{
    BinauralRenderer, OutputSettings, ROOM_METRES_PER_UNIT_DEFAULT, ROOM_METRES_PER_UNIT_RANGE,
    RoomChannelOverride, RoomFieldLevel, RoomLevels, RoomQuality, RoomScale, ScreenCoordinates,
    ScreenGeometry,
};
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
        // Card 1: Room Package & Personal HRIR
        ui_kit::section_title(ui, "Room Package & HRIR");
        ui_kit::card(ui, |ui| {
            ui.horizontal(|ui| {
                let builtin = settings.room.is_empty();
                ui_kit::control_badge(
                    ui,
                    if builtin {
                        "Built-in · 48 kHz"
                    } else {
                        "Custom package"
                    },
                    if builtin {
                        BadgeTone::Accent
                    } else {
                        BadgeTone::Neutral
                    },
                );
                let name = if builtin {
                    "Balanced reference listening room v1".to_owned()
                } else {
                    package_label(&settings.room)
                };
                let label = ui.add(
                    egui::Label::new(
                        egui::RichText::new(name)
                            .size(12.5)
                            .strong()
                            .color(theme::INK),
                    )
                    .truncate(),
                );
                if !builtin {
                    label.on_hover_text(&settings.room);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui_kit::control_row(ui);
                if ui.button("Import room package…").clicked() {
                    self.pick_room_package(RoomPackage::Room, "", context);
                }
                if ui
                    .button("Open rooms folder")
                    .on_hover_text(self.rooms.root.display().to_string())
                    .clicked()
                    && let Err(error) = opener::open(&self.rooms.root)
                {
                    self.audio_settings_error =
                        Some(format!("Cannot open the rooms folder: {error}"));
                }
                if !settings.room.is_empty() && ui.button("Use built-in room").clicked() {
                    settings.room.clear();
                }
            });
            ui.label(
                egui::RichText::new("Switching rooms works during playback.")
                    .size(11.0)
                    .color(theme::MUTED),
            );
            if !self.rooms.message.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(&self.rooms.message)
                        .size(11.0)
                        .color(theme::MUTED),
                );
            }

            ui.add_space(8.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);

            // Row 2: Room HRIR
            self.draw_room_hrir(ui, settings, context);

            ui.add_space(8.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new("Room quality")
                    .size(12.5)
                    .strong()
                    .color(theme::INK),
            );
            ui_kit::segmented(
                ui,
                &mut settings.room_quality,
                &[
                    (RoomQuality::Light, RoomQuality::Light.label()),
                    (RoomQuality::Realtime, RoomQuality::Realtime.label()),
                ],
            );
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

        // Card 2: Early & Late Field Controls (Global + Multi-Layout Per-Channel Matrix)
        ui.add_space(12.0);
        self.draw_room_levels(ui, settings);

        // Card 3: Scene Unit & Room Geometry
        ui.add_space(12.0);
        ui_kit::section_title(ui, "Scene Unit & Room Geometry");
        ui_kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Scene unit")
                        .size(12.5)
                        .strong()
                        .color(theme::INK),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if settings.room_scale == RoomScale::Fixed {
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
                        ui.add(
                            egui::DragValue::new(&mut settings.room_metres_per_unit)
                                .range(ROOM_METRES_PER_UNIT_RANGE)
                                .speed(0.01)
                                .max_decimals(2)
                                .suffix(" m"),
                        )
                        .on_hover_text(
                            "How many metres one unit of Scene distance spans in the room.",
                        );
                    }
                    ui_kit::segmented(
                        ui,
                        &mut settings.room_scale,
                        &[
                            (RoomScale::Automatic, RoomScale::Automatic.label()),
                            (RoomScale::Fixed, RoomScale::Fixed.label()),
                        ],
                    );
                });
            });
            ui.label(
                egui::RichText::new(match settings.room_scale {
                    RoomScale::Automatic => {
                        "Each direction maps from listener to wall, less boundary clearance."
                    }
                    RoomScale::Fixed => {
                        "One distance in every direction; sources are kept inside the walls."
                    }
                })
                .size(11.0)
                .color(theme::MUTED),
            );
            ui.add_space(8.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            self.draw_room_geometry(ui, settings);
        });

        // Card 4: Collapsible Screen Mapping
        ui.add_space(12.0);
        ui_kit::card(ui, |ui| {
            let open_id = egui::Id::new("room-screen-mapping-open");
            let mut open = ui
                .ctx()
                .data_mut(|d| d.get_temp::<bool>(open_id))
                .unwrap_or(false);
            let header = ui.horizontal(|ui| {
                let icon = open_id.with("icon");
                let toggle = egui::Button::new((
                    egui::Atom::custom(
                        icon,
                        egui::vec2(ui.spacing().indent, ui.spacing().icon_width),
                    ),
                    egui::RichText::new("Screen mapping")
                        .size(12.5)
                        .strong()
                        .color(theme::INK),
                ))
                .gap(0.0)
                .frame(false)
                .atom_ui(ui);
                if toggle.response.clicked() {
                    open = !open;
                    ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
                }
                if let Some(rect) = toggle.rect(icon) {
                    ui_kit::paint_disclosure_icon(ui, &toggle.response, rect.center(), open);
                }
                ui.label(
                    egui::RichText::new("Move screen-referenced objects onto reproduction screen")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui_kit::badge(
                        ui,
                        if settings.room_screen.maps() {
                            "ON"
                        } else {
                            "OFF"
                        },
                        if settings.room_screen.maps() {
                            BadgeTone::Success
                        } else {
                            BadgeTone::Neutral
                        },
                    );
                });
                toggle.response
            });
            ui.ctx().accesskit_node_builder(header.inner.id, |node| {
                node.set_label("Screen mapping");
                node.set_expanded(open);
            });
            if open {
                ui.add_space(8.0);
                ui_kit::hairline(ui);
                ui.add_space(8.0);
                self.draw_room_screens(ui, settings);
            }
        });

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(
                "Audio is resampled to the room’s native rate when needed. Changing the room rate, quality, HRIR or scene units prepares a new output.",
            )
            .size(11.0)
            .color(theme::MUTED),
        );
    }

    #[allow(clippy::too_many_lines)]
    fn draw_room_levels(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let mut draft = self
            .room_levels_draft
            .clone()
            .unwrap_or_else(|| settings.room_levels.clone());
        let dirty = draft != settings.room_levels;

        ui.horizontal(|ui| {
            ui_kit::section_title(ui, "Early & Late Field Controls");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if draft.early.muted && draft.late.muted {
                    ui_kit::badge(ui, "Direct only (Early & Late OFF)", BadgeTone::Warning);
                } else if !draft.channels.is_empty() {
                    ui_kit::badge(
                        ui,
                        &format!("{} ch overrides", draft.channels.len()),
                        BadgeTone::Accent,
                    );
                } else {
                    ui_kit::badge(ui, "Global only", BadgeTone::Neutral);
                }
            });
        });

        ui_kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Global acoustic fields")
                        .size(12.0)
                        .strong()
                        .color(theme::INK),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(
                            "Toggle either field off directly for dry auditioning, or trim -30..+6 dB",
                        )
                        .size(11.0)
                        .color(theme::MUTED),
                    );
                });
            });
            ui.add_space(8.0);

            // Side-by-side Global Early & Late boxes
            ui.columns(2, |cols| {
                draw_global_field_box(
                    &mut cols[0],
                    "Early reflections",
                    "Per bounce & early scatter",
                    "Enable early reflections",
                    &mut draft.early,
                    "Per reflection, relative to the room materials, up to full reflection. Also scales the room’s early scatter.",
                );
                draw_global_field_box(
                    &mut cols[1],
                    "Late field",
                    "Reverberant tail energy",
                    "Enable late field",
                    &mut draft.late,
                    "Reverberant tail level relative to the room package.",
                );
            });

            // Per-channel Early / Late Matrix (Multi-Layout BS.2051)
            ui.add_space(10.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            draw_per_channel_matrix(ui, &mut draft, &mut self.preferences.room_matrix);

            // Permanent bottom action bar (zero layout shift)
            ui.add_space(10.0);
            ui_kit::hairline(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let apply = if dirty {
                    ui_kit::primary_button(ui, "Apply levels")
                } else {
                    ui.add_enabled(false, egui::Button::new("Apply levels"))
                };
                if apply.clicked() {
                    draft.normalize();
                    settings.room_levels = draft.clone();
                }
                if ui.add_enabled(dirty, egui::Button::new("Revert")).clicked() {
                    draft = settings.room_levels.clone();
                }
                if ui
                    .add_enabled(
                        draft != RoomLevels::default()
                            || settings.room_levels != RoomLevels::default(),
                        egui::Button::new("Reset levels"),
                    )
                    .clicked()
                {
                    draft = RoomLevels::default();
                    settings.room_levels = draft.clone();
                }
            });
        });

        draft.normalize();
        self.room_levels_draft = (draft != settings.room_levels).then_some(draft);
    }

    fn draw_room_hrir(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        context: &egui::Context,
    ) {
        let name = if !settings.room_hrir.is_empty() {
            package_label(&settings.room_hrir)
        } else if settings.room.is_empty() {
            "Built-in SADIE II D1".to_owned()
        } else {
            "Room package default".to_owned()
        };
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Room HRIR")
                    .size(12.5)
                    .strong()
                    .color(theme::INK),
            );
            let label = ui_kit::control_badge(ui, &name, BadgeTone::Neutral);
            if !settings.room_hrir.is_empty() {
                label.on_hover_text(&settings.room_hrir);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui_kit::control_row(ui);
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
        ui.label(
            egui::RichText::new("Accepts SOFA, prepared HRIR, or multi-distance index.")
                .size(11.0)
                .color(theme::MUTED),
        );
    }

    /// The two screens, edited as a draft and applied as one change.
    ///
    /// A room session fixes its screens when it is created, so every applied
    /// edit prepares a new output: dragging a value straight into the settings
    /// would rebuild the output on every frame of the drag, and would hand the
    /// renderer every half-typed geometry on the way.
    pub(super) fn draw_room_screens(&mut self, ui: &mut egui::Ui, settings: &mut OutputSettings) {
        let mut draft = self.room_screen_draft.unwrap_or(settings.room_screen);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Reproduction screen")
                    .size(12.0)
                    .strong()
                    .color(theme::INK),
            )
            .on_hover_text(
                "The screen this programme is watched on. Screen-referenced objects move from the reference screen onto it; everything else stays where it is.",
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui_kit::toggle_switch_with_label(
                    ui,
                    &mut draft.reproduction_enabled,
                    "Reproduction screen",
                );
            });
        });
        if draft.reproduction_enabled {
            ui.add_space(4.0);
            ui.indent("room-reproduction-screen", |ui| {
                draw_screen_geometry(ui, "room-reproduction-grid", &mut draft.reproduction);
            });
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("Reference screen")
                    .size(12.0)
                    .strong()
                    .color(theme::INK),
            )
            .on_hover_text(
                "The screen the programme was mixed against. Standard is the ITU-R reference: straight ahead, 58° wide, 1.78:1.",
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui_kit::segmented(
                    ui,
                    &mut draft.reference_custom,
                    &[(false, "Standard (ITU-R 58°)"), (true, "Custom")],
                );
            });
        });
        if draft.reference_custom {
            ui.add_space(4.0);
            ui.indent("room-reference-screen", |ui| {
                draw_screen_geometry(ui, "room-reference-grid", &mut draft.reference);
            });
        }

        let changed = draft != settings.room_screen;
        let problem = draft.problem();
        ui.add_space(8.0);
        ui_kit::hairline(ui);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            let apply = if changed && problem.is_none() {
                ui_kit::primary_button(ui, "Apply")
            } else {
                ui.add_enabled(false, egui::Button::new("Apply"))
            };
            if apply.clicked() {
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
        ui.label(
            egui::RichText::new(
                "Applies only to screen-referenced objects. Screens are fixed for an output, so applying prepares a new one.",
            )
            .size(11.0)
            .color(theme::MUTED),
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
        match geometry {
            Ok(room) => {
                let criteria = room.criteria();
                let passed = criteria.iter().filter(|c| c.met).count();
                let total = criteria.len();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("BS.1116-3 · EBU Tech 3276 room geometry")
                            .size(12.5)
                            .strong()
                            .color(theme::INK),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui_kit::badge(
                            ui,
                            &format!("{passed} / {total} passed"),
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
                let clearance_text = if let Some(m) = settings.room_fixed_scale() {
                    let pulled = room.reach().iter().filter(|r| m > r.metres).count();
                    if pulled == 0 {
                        "Clears all walls".to_owned()
                    } else {
                        format!("Pulled ({pulled})")
                    }
                } else {
                    "Clears all walls".to_owned()
                };
                let clearance_sub = if clearance_text == "Clears all walls" {
                    "Unit distance clear"
                } else {
                    "Pulled in by walls"
                };
                ui.columns(4, |cols| {
                    ui_kit::kpi_tile(
                        &mut cols[0],
                        "Dimensions",
                        &format!("{front:.1} × {side:.1} × {height:.1} m"),
                        "L × W × H",
                    );
                    ui_kit::kpi_tile(
                        &mut cols[1],
                        "Floor area",
                        &format!("{area:.1} m²"),
                        "BS.1116-3",
                    );
                    ui_kit::kpi_tile(
                        &mut cols[2],
                        "Volume",
                        &format!("{volume:.1} m³"),
                        "Acoustic volume",
                    );
                    ui_kit::kpi_tile(&mut cols[3], "Clearance", &clearance_text, clearance_sub);
                });
                ui.add_space(6.0);
                egui::CollapsingHeader::new("Room geometry details")
                    .id_salt("room-geometry")
                    .default_open(cfg!(test))
                    .show(ui, |ui| {
                        draw_room_card(ui, room, settings.room_fixed_scale());
                    });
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

fn draw_global_field_box(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    toggle_a11y_label: &str,
    level: &mut RoomFieldLevel,
    help: &str,
) {
    ui_kit::stage_box(ui, |ui| {
        let title_label = |ui: &mut egui::Ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(12.0)
                    .strong()
                    .color(theme::INK),
            )
            .on_hover_text(help)
            .id
        };
        let controls = |ui: &mut egui::Ui| {
            let mut enabled = !level.muted;
            if ui_kit::toggle_switch_sized(
                ui,
                &mut enabled,
                toggle_a11y_label,
                egui::vec2(ui_kit::COMPACT_CONTROL_WIDTH, ui_kit::CONTROL_HEIGHT),
            )
            .changed()
            {
                level.muted = !enabled;
            }
            ui_kit::control_badge(
                ui,
                if level.muted { "OFF" } else { "ON" },
                if level.muted {
                    BadgeTone::Warning
                } else {
                    BadgeTone::Success
                },
            );
        };
        let label_id = if ui.available_width() >= 224.0 {
            ui.horizontal(|ui| {
                let id = title_label(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), controls);
                id
            })
            .inner
        } else {
            let id = title_label(ui);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), controls)
            });
            id
        };
        ui.label(egui::RichText::new(subtitle).size(10.5).color(theme::MUTED));
        ui.add_space(6.0);
        ui_kit::hairline(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = ui.spacing().slider_width.min(
                (ui.available_width()
                    - ui_kit::COMPACT_CONTROL_WIDTH
                    - ui.spacing().item_spacing.x)
                    .max(32.0),
            );
            ui.add_enabled(
                !level.muted,
                ui_kit::slider(
                    egui::Slider::new(&mut level.db, RoomFieldLevel::RANGE)
                        .show_value(false)
                        .suffix(" dB"),
                ),
            )
            .labelled_by(label_id)
            .on_hover_text(help);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let readout = if level.muted {
                    "OFF".to_owned()
                } else if level.db > 0 {
                    format!("+{} dB", level.db)
                } else {
                    format!("{} dB", level.db)
                };
                ui.label(
                    egui::RichText::new(readout)
                        .size(11.5)
                        .monospace()
                        .strong()
                        .color(if level.muted {
                            theme::MUTED
                        } else {
                            theme::ACCENT
                        }),
                );
            });
        });
    });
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

    const fn lfe_note(self) -> &'static str {
        match self {
            Self::FiveOne => "5.1 · 5 full-range + LFE1",
            Self::SevenOneFour => "7.1.4 · 11 full-range + LFE1",
            Self::NineOneSix => "9.1.6 · 15 full-range + LFE1",
            Self::TwentyTwoTwo => "22.2 · 22 full-range + LFE1/LFE2",
        }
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
    draft: &mut RoomLevels,
    state: &mut RoomMatrixUiState,
) {
    let previous = *state;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().icon_width = 20.0;
        ui.spacing_mut().icon_width_inner = 14.0;
        ui.checkbox(
            &mut state.open,
            egui::RichText::new("Per-channel Early / Late")
                .size(12.0)
                .strong()
                .color(theme::INK),
        );
        ui.checkbox(&mut state.link_lr, "Link L/R pairs")
            .on_hover_text(
                "Adjusting a left or right speaker automatically mirrors its symmetric pair.",
            );
    });
    ui.label(
        egui::RichText::new("Bed speakers by BS.2051 label · dynamic objects follow global")
            .size(11.0)
            .color(theme::MUTED),
    );

    if state.open {
        ui.add_space(6.0);
        let tab_size = egui::vec2(104.0, ui.spacing().interact_size.y.max(32.0));
        if ui_kit::segmented_sized(
            ui,
            &mut state.layout,
            &[
                (RoomMatrixLayout::FiveOne, "5.1 (5 ch)"),
                (RoomMatrixLayout::SevenOneFour, "7.1.4 (11 ch)"),
                (RoomMatrixLayout::NineOneSix, "9.1.6 (15 ch)"),
                (RoomMatrixLayout::TwentyTwoTwo, "22.2 (22 ch)"),
            ],
            tab_size,
        ) {
            state.layer = RoomMatrixLayer::All;
        }
        let layers = [
            (RoomMatrixLayer::All, "All"),
            (RoomMatrixLayer::Mid, "Mid"),
            (RoomMatrixLayer::Upper, "Upper"),
            (RoomMatrixLayer::Bottom, "Bottom"),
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
                egui::RichText::new(
                    "Overrides are keyed by BS.2051 speaker label (shared across layouts). LFE bypasses room reflections.",
                )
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
        egui::RichText::new("Speaker table")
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
                            egui::RichText::new("Speaker")
                                .size(11.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.label(
                            egui::RichText::new("Early")
                                .size(11.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.label(
                            egui::RichText::new("Late")
                                .size(11.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.label(
                            egui::RichText::new("Reset")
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
                                    egui::Button::new(egui::RichText::new("Reset").size(11.5))
                                        .min_size(ui.spacing().interact_size),
                                )
                                .on_hover_text("Reset speaker to unity")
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

#[cfg(test)]
mod matrix_tests;
