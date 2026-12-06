//! Unified Settings viewport window (0 px sharp Warm Paper, left sidebar + right cards).
//!
//! Keeps `SAF HRTF`, `Room Renderer`, and `Speakers / System` as explicitly
//! independent, mutually exclusive render engines rather than stacked stages.

use eframe::egui::{self, Align, Layout, RichText, Stroke};

use super::{PlayerApp, draw_head_page, theme};
use crate::backend::{BinauralRenderer, OutputSettings, SpatialBackendKind};
use crate::ui_kit::{self, BadgeTone, BannerTone};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsSection {
    #[default]
    Output,
    SafHrtf,
    Room,
    Speakers,
    WindowsPassthrough,
    Headphones,
    Head,
    Visual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveEngine {
    SafHrtf,
    Room,
    Speakers,
    WindowsPassthrough,
}

impl ActiveEngine {
    fn of(settings: &OutputSettings) -> Option<Self> {
        match settings.mode.resolved() {
            SpatialBackendKind::SafBinaural => Some(match settings.binaural_renderer {
                BinauralRenderer::SafHrtf => Self::SafHrtf,
                BinauralRenderer::Room => Self::Room,
            }),
            SpatialBackendKind::WindowsSpatialAudio => Some(Self::WindowsPassthrough),
            SpatialBackendKind::SystemSpatial => Some(Self::Speakers),
            SpatialBackendKind::Automatic => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::SafHrtf => "SAF HRTF",
            Self::Room => "Room Renderer",
            Self::Speakers => "Speakers / System",
            Self::WindowsPassthrough => "Windows Object Passthrough",
        }
    }

    const fn section(self) -> SettingsSection {
        match self {
            Self::SafHrtf => SettingsSection::SafHrtf,
            Self::Room => SettingsSection::Room,
            Self::Speakers => SettingsSection::Speakers,
            Self::WindowsPassthrough => SettingsSection::WindowsPassthrough,
        }
    }

    fn supported(self) -> bool {
        match self {
            Self::SafHrtf | Self::Room => SpatialBackendKind::SafBinaural.supported(),
            Self::Speakers => SpatialBackendKind::SystemSpatial.supported(),
            Self::WindowsPassthrough => SpatialBackendKind::WindowsSpatialAudio.supported(),
        }
    }

    fn apply_to(self, settings: &mut OutputSettings) {
        match self {
            Self::SafHrtf => {
                settings.mode = SpatialBackendKind::SafBinaural;
                settings.binaural_renderer = BinauralRenderer::SafHrtf;
            }
            Self::Room => {
                settings.mode = SpatialBackendKind::SafBinaural;
                settings.binaural_renderer = BinauralRenderer::Room;
            }
            Self::Speakers => {
                if SpatialBackendKind::SystemSpatial.supported() {
                    settings.mode = SpatialBackendKind::SystemSpatial;
                }
            }
            Self::WindowsPassthrough => {
                if SpatialBackendKind::WindowsSpatialAudio.supported() {
                    settings.mode = SpatialBackendKind::WindowsSpatialAudio;
                }
            }
        }
    }
}

impl PlayerApp {
    fn settings_viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("unified-settings")
    }

    pub(super) fn toggle_settings(&mut self, visual: bool, context: &egui::Context) {
        let showing_visual = self.settings_section == SettingsSection::Visual;
        if self.settings_open && showing_visual == visual {
            self.settings_open = false;
            return;
        }
        if visual {
            self.settings_section = SettingsSection::Visual;
        } else if showing_visual {
            self.settings_section = SettingsSection::Output;
        }
        if self.settings_open {
            context
                .send_viewport_cmd_to(Self::settings_viewport_id(), egui::ViewportCommand::Focus);
        }
        self.settings_open = true;
    }

    /// Unified native Settings viewport combining Audio & Visual settings.
    pub(super) fn draw_unified_settings_window(&mut self, context: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut settings = self.output.settings().clone();
        let head = self.output.head_snapshot();
        let mut manual = None;
        let mut recenter = false;
        let busy = self.pending_output_change.is_some()
            || self.sofa_picker.is_some()
            || self.sofa.busy()
            || self.hptf_picker.is_some()
            || self.hptf.busy()
            || self.room_picker.is_some()
            || self.rooms.busy();
        let editable = !busy && !self.output.settings_pending();

        let id = Self::settings_viewport_id();
        let mut builder = egui::ViewportBuilder::default()
            .with_title("MacinDecode Spatial Player — Settings")
            .with_icon(crate::app_icon::load())
            .with_min_inner_size([660.0, 500.0]);
        // Seed a new window once. Sending size commands back during a native
        // resize would race the user's next drag event.
        if !context.input(|i| i.raw.viewports.contains_key(&id)) {
            builder = builder.with_inner_size(self.settings_size);
        }
        let remains_open = context.show_viewport_immediate(id, builder, |root, class| {
            if class == egui::ViewportClass::Immediate
                && let Some(rect) = root.ctx().input(|i| i.viewport().inner_rect)
                && rect.is_finite()
                && rect.is_positive()
            {
                self.settings_size = rect.size();
            }
            let close_requested = root.ctx().input(|input| input.viewport().close_requested());
            self.draw_unified_settings_contents(
                root,
                &mut settings,
                &head,
                editable,
                context,
                &mut manual,
                &mut recenter,
            );
            !close_requested
        });
        if !remains_open {
            self.settings_open = false;
        }
        self.change_output_settings(settings, context);
        if let Some(angles) = manual {
            self.output.manual_head(angles);
            self.preferences.manual_head = angles;
        }
        if recenter {
            self.recenter_listener();
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn draw_unified_settings_contents(
        &mut self,
        root: &mut egui::Ui,
        settings: &mut OutputSettings,
        head: &crate::head_tracking::HeadSnapshot,
        editable: bool,
        context: &egui::Context,
        manual: &mut Option<[f32; 3]>,
        recenter: &mut bool,
    ) {
        let active_engine = ActiveEngine::of(settings);

        egui::Panel::left("settings-sidebar")
            .resizable(false)
            .exact_size(216.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::STAGE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(root, |ui| {
                ui_kit::section_title(ui, "Render Mode");
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Output,
                    "Output & Mode",
                    Some(("Route", theme::MUTED)),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Output;
                }
                let mut engine_nav = vec![
                    (SettingsSection::SafHrtf, ActiveEngine::SafHrtf, "SAF HRTF"),
                    (SettingsSection::Room, ActiveEngine::Room, "Room Renderer"),
                    (
                        SettingsSection::Speakers,
                        ActiveEngine::Speakers,
                        "Speakers / System",
                    ),
                ];
                if SpatialBackendKind::WindowsSpatialAudio.supported() {
                    engine_nav.push((
                        SettingsSection::WindowsPassthrough,
                        ActiveEngine::WindowsPassthrough,
                        "Object Passthrough",
                    ));
                }
                for (sec, eng, label) in engine_nav {
                    let is_active = active_engine == Some(eng);
                    let dot = if is_active {
                        theme::SUCCESS
                    } else {
                        ui_kit::BORDER_STRONG
                    };
                    let tag = if is_active {
                        ("Active", theme::SUCCESS)
                    } else {
                        ("Standby", theme::MUTED)
                    };
                    if ui_kit::nav_item(
                        ui,
                        self.settings_section == sec,
                        label,
                        Some(tag),
                        Some(dot),
                    )
                    .clicked()
                    {
                        self.settings_section = sec;
                    }
                }

                ui.add_space(14.0);
                ui_kit::section_title(ui, "Headphones & Pose");
                let hptf_tag = if settings.headphones.bypassed {
                    ("Bypass", theme::ACCENT)
                } else {
                    ("HpTF", theme::MUTED)
                };
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Headphones,
                    "Headphones (HpTF)",
                    Some(hptf_tag),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Headphones;
                }
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Head,
                    "Head Tracking",
                    Some((settings.head_source.label(), theme::MUTED)),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Head;
                }

                ui.add_space(14.0);
                ui_kit::section_title(ui, "Visual");
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Visual,
                    "Visual & Stage",
                    Some(("3D", theme::MUTED)),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Visual;
                }

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui_kit::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("SIGNAL CHAIN")
                                    .size(10.5)
                                    .strong()
                                    .color(theme::MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(match active_engine {
                                        None => "No audio output",
                                        Some(ActiveEngine::Speakers) => settings.layout.label(),
                                        Some(ActiveEngine::WindowsPassthrough) => "Objects + LFE",
                                        Some(ActiveEngine::SafHrtf | ActiveEngine::Room) => "2 ch",
                                    })
                                    .size(10.5)
                                    .monospace()
                                    .color(theme::ACCENT),
                                );
                            });
                        });
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(match active_engine {
                                None => "No playback backend available",
                                Some(ActiveEngine::SafHrtf) => "SAF HRTF → HpTF → Stereo Out",
                                Some(ActiveEngine::Room) => "Room Renderer → HpTF → Stereo Out",
                                Some(ActiveEngine::Speakers) => "Speaker Panner → System Spatial",
                                Some(ActiveEngine::WindowsPassthrough) => {
                                    "Objects + LFE → Windows Spatial Audio"
                                }
                            })
                            .size(11.0)
                            .color(theme::TEXT),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::BACKGROUND)
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(root, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("unified-settings-scroll", self.settings_section as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(error) = &self.audio_settings_error {
                            ui_kit::banner(ui, BannerTone::Warning, |ui| {
                                ui.colored_label(theme::WARNING, error);
                            });
                            ui.add_space(10.0);
                        }
                        if self.output.room_switch_pending() && !self.playback_intent {
                            ui_kit::banner(ui, BannerTone::Accent, |ui| {
                                ui.label("Room change pending. Resume playback to apply it.");
                            });
                            ui.add_space(10.0);
                        } else if self.output.renderer_change_pending() {
                            ui_kit::banner(ui, BannerTone::Neutral, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Preparing audio settings…");
                                });
                            });
                            ui.add_space(10.0);
                        }

                        match self.settings_section {
                            SettingsSection::Output => {
                                self.draw_output_mode_overview(ui, settings, editable);
                            }
                            SettingsSection::SafHrtf => {
                                Self::draw_engine_section_header(
                                    ui,
                                    "SAF HRTF",
                                    "Free-field binaural convolution directly from a SOFA dataset. Independent of Room Renderer.",
                                    ActiveEngine::SafHrtf,
                                    active_engine,
                                    settings,
                                    editable,
                                );
                                ui.add_enabled_ui(editable, |ui| {
                                    self.draw_hrtf_page(ui, settings, context);
                                });
                            }
                            SettingsSection::Room => {
                                Self::draw_engine_section_header(
                                    ui,
                                    "Room Renderer",
                                    "Independent physical listening-room acoustic renderer (direct + early + late). Replaces SAF HRTF.",
                                    ActiveEngine::Room,
                                    active_engine,
                                    settings,
                                    editable,
                                );
                                ui.add_enabled_ui(editable, |ui| {
                                    self.draw_room_controls(ui, settings, context);
                                });
                            }
                            SettingsSection::Speakers => {
                                Self::draw_engine_section_header(
                                    ui,
                                    "Speakers / System Spatial",
                                    "Multi-channel speaker bed handed to the OS spatialiser or multichannel output.",
                                    ActiveEngine::Speakers,
                                    active_engine,
                                    settings,
                                    editable,
                                );
                                ui.add_enabled_ui(editable, |ui| {
                                    self.draw_speaker_settings(ui, settings);
                                });
                            }
                            SettingsSection::WindowsPassthrough => {
                                Self::draw_engine_section_header(
                                    ui,
                                    "Windows Object Passthrough",
                                    "Passes dynamic audio objects and static LFE directly to Windows Spatial Audio (WASAPI) without local speaker panning or binaural convolution.",
                                    ActiveEngine::WindowsPassthrough,
                                    active_engine,
                                    settings,
                                    editable,
                                );
                                ui_kit::card(ui, |ui| {
                                    ui_kit::section_title(ui, "Passthrough Pipeline");
                                    ui.label(
                                        RichText::new(
                                            "Windows Spatial Audio receives decoded objects and static LFE directly. Speaker bed layouts, SOFA HRTF, Room Renderer, and Headphone HpTF are bypassed in this mode.",
                                        )
                                        .size(11.5)
                                        .color(theme::MUTED),
                                    );
                                    ui.add_space(10.0);
                                    if ui_kit::primary_button(ui, "Configure Head Tracking →")
                                        .clicked()
                                    {
                                        self.settings_section = SettingsSection::Head;
                                    }
                                });
                            }
                            SettingsSection::Headphones => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Headphones (HpTF)")
                                            .size(16.0)
                                            .strong()
                                            .color(theme::INK),
                                    );
                                    if settings.hptf_applicable() {
                                        let can_bypass = self.pending_output_change.is_none()
                                            && !self.output.renderer_change_pending();
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.add_enabled_ui(can_bypass, |ui| {
                                                    ui_kit::toggle_switch_with_label(
                                                        ui,
                                                        &mut settings.headphones.bypassed,
                                                        "Bypass HpTF",
                                                    );
                                                });
                                                ui.label(
                                                    RichText::new("Bypass HpTF (A/B)")
                                                        .size(12.0)
                                                        .strong(),
                                                );
                                            },
                                        );
                                    }
                                });
                                ui.add_space(8.0);
                                ui_kit::hairline(ui);
                                ui.add_space(10.0);
                                ui.add_enabled_ui(editable, |ui| {
                                    self.draw_headphones_page(ui, settings, context);
                                });
                            }
                            SettingsSection::Head => {
                                let mode = settings.mode.resolved();
                                ui.add_enabled_ui(editable, |ui| {
                                    let (m, r) = draw_head_page(
                                        ui,
                                        settings,
                                        mode,
                                        head,
                                        &mut self.head_camera,
                                    );
                                    *manual = m;
                                    *recenter |= r;
                                    #[cfg(posebridge_input)]
                                    if settings.head_source
                                        == crate::head_tracking::HeadSource::PoseBridge
                                    {
                                        ui.add_space(10.0);
                                        ui_kit::card(ui, |ui| {
                                            *recenter |= self.bridge_ui.draw_summary(
                                                ui,
                                                head,
                                                self.output.posebridge(),
                                                mode.carries_head_orientation(),
                                            );
                                        });
                                    }
                                });
                            }
                            SettingsSection::Visual => {
                                self.draw_visual_settings_contents(ui, context);
                            }
                        }
                    });
            });
    }

    #[allow(clippy::too_many_lines)]
    fn draw_output_mode_overview(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        let active = ActiveEngine::of(settings);
        ui.label(
            RichText::new("Output & Render Mode")
                .size(16.0)
                .strong()
                .color(theme::INK),
        );
        ui.label(
            RichText::new(
                "Choose one spatial rendering engine. SAF HRTF and Room Renderer are independent binaural engines, not stacked stages.",
            )
            .size(11.5)
            .color(theme::MUTED),
        );
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(12.0);

        ui_kit::section_title(ui, "Spatial Rendering Engine (Exclusive)");
        let mut cards = vec![
            (
                ActiveEngine::SafHrtf,
                "SAF HRTF",
                "Free-field binaural convolution directly from a SOFA dataset. Dry, zero room reflections.",
                "2 ch Stereo · SOFA",
            ),
            (
                ActiveEngine::Room,
                "Room Renderer",
                "Full physical listening-room acoustics (direct + early + late) rendered natively at room rate.",
                "2 ch Stereo · MacinRender",
            ),
            (
                ActiveEngine::Speakers,
                "Speakers / System",
                "Multi-channel speaker bed (7.1.4 / 9.1.6 / 22.2) via SAF VBAP or Triple Balance.",
                "Multichannel · System",
            ),
        ];
        if SpatialBackendKind::WindowsSpatialAudio.supported() {
            cards.push((
                ActiveEngine::WindowsPassthrough,
                "Windows Object Passthrough",
                "Direct dynamic objects + static LFE passthrough to Windows Spatial Audio (WASAPI).",
                "Objects + LFE · WASAPI",
            ));
        }
        ui.add_enabled_ui(editable, |ui| {
            let draw_card =
                |col: &mut egui::Ui,
                 section_out: &mut Option<SettingsSection>,
                 settings: &mut OutputSettings,
                 (engine, title, desc, footer): (ActiveEngine, &str, &str, &str)| {
                    let is_active = active == Some(engine);
                    let supported = engine.supported();
                    let stroke = if is_active {
                        Stroke::new(1.5, theme::ACCENT)
                    } else {
                        Stroke::new(1.0, theme::BORDER)
                    };
                    egui::Frame::NONE
                        .fill(theme::SURFACE)
                        .stroke(stroke)
                        .inner_margin(egui::Margin::same(12))
                        .show(col, |ui| {
                            ui.set_min_height(132.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(title).size(13.0).strong().color(theme::INK),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui_kit::badge(
                                        ui,
                                        if is_active { "Active" } else { "Standby" },
                                        if is_active {
                                            BadgeTone::Success
                                        } else {
                                            BadgeTone::Neutral
                                        },
                                    );
                                });
                            });
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(desc).size(11.0).color(theme::MUTED),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(footer)
                                    .size(10.5)
                                    .monospace()
                                    .color(theme::MUTED),
                            );
                            ui.add_space(6.0);
                            if !is_active
                                && ui
                                    .add_enabled(supported, egui::Button::new("Select mode"))
                                    .clicked()
                            {
                                engine.apply_to(settings);
                            } else if is_active
                                && ui_kit::primary_button(ui, "Configure →").clicked()
                            {
                                *section_out = Some(engine.section());
                            }
                        });
                };

            let mut next_section = None;
            if cards.len() <= 3 {
                ui.columns(cards.len(), |cols| {
                    for (col, card) in cols.iter_mut().zip(cards) {
                        draw_card(col, &mut next_section, settings, card);
                    }
                });
            } else {
                for (row_idx, row) in cards.chunks(2).enumerate() {
                    if row_idx > 0 {
                        ui.add_space(10.0);
                    }
                    ui.columns(row.len(), |cols| {
                        for (col, &card) in cols.iter_mut().zip(row) {
                            draw_card(col, &mut next_section, settings, card);
                        }
                    });
                }
            }
            if let Some(sec) = next_section {
                self.settings_section = sec;
            }
        });

        ui.add_space(14.0);
        ui_kit::section_title(ui, "Active Signal Flow");
        ui_kit::stage_box(ui, |ui| {
            let steps: &[&str] = match active {
                None => &["No playback backend available"],
                Some(ActiveEngine::SafHrtf) => &[
                    "Decoder",
                    "SAF HRTF (Free-field)",
                    "Headphone HpTF",
                    "Stereo Out",
                ],
                Some(ActiveEngine::Room) => &[
                    "Decoder",
                    "Room Renderer (Direct + Early + Late)",
                    "Headphone HpTF",
                    "Stereo Out",
                ],
                Some(ActiveEngine::Speakers) => {
                    &["Decoder", "Speaker Panner", "System Spatialiser"]
                }
                Some(ActiveEngine::WindowsPassthrough) => &[
                    "Decoder",
                    "Windows Spatial Audio (Objects + LFE)",
                    "WASAPI Endpoint",
                ],
            };
            ui.horizontal_wrapped(|ui| {
                for (idx, step) in steps.iter().enumerate() {
                    ui_kit::badge(
                        ui,
                        step,
                        if idx == 1 {
                            BadgeTone::Accent
                        } else {
                            BadgeTone::Neutral
                        },
                    );
                    if idx + 1 < steps.len() {
                        ui.label(RichText::new("→").monospace().color(theme::MUTED));
                    }
                }
            });
        });

        ui.add_space(14.0);
        ui_kit::section_title(ui, "Backend Policy");
        ui_kit::card(ui, |ui| {
            ui.add_enabled_ui(editable, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Playback mode").strong());
                    egui::ComboBox::from_id_salt("unified-spatial-output-mode")
                        .selected_text(settings.mode.label())
                        .show_ui(ui, |ui| {
                            for mode in SpatialBackendKind::ALL {
                                ui.add_enabled_ui(mode.supported(), |ui| {
                                    ui.selectable_value(&mut settings.mode, mode, mode.label());
                                });
                            }
                        });
                });
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_engine_section_header(
        ui: &mut egui::Ui,
        title: &str,
        subtitle: &str,
        page_engine: ActiveEngine,
        active_engine: Option<ActiveEngine>,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        let is_active = Some(page_engine) == active_engine;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(title).size(16.0).strong().color(theme::INK));
            ui_kit::badge(
                ui,
                if is_active { "Active" } else { "Standby" },
                if is_active {
                    BadgeTone::Success
                } else {
                    BadgeTone::Neutral
                },
            );
        });
        ui.label(RichText::new(subtitle).size(11.5).color(theme::MUTED));
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(10.0);

        if !is_active {
            ui_kit::banner(ui, BannerTone::Neutral, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(active_engine.map_or_else(|| "No playback backend available".to_owned(), |engine| format!(
                        "Current output uses {}. Switch output to {} to audition these settings.",
                        engine.label(),
                        page_engine.label()
                    )));
                    ui.add_enabled_ui(editable && page_engine.supported(), |ui| {
                        if ui_kit::primary_button(ui, &format!("Switch to {}", page_engine.label()))
                            .clicked()
                        {
                            page_engine.apply_to(settings);
                        }
                    });
                });
            });
            ui.add_space(10.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_shows_an_engine_only_if_a_playback_backend_exists() {
        let expected = if cfg!(windows_spatial_output) {
            Some(ActiveEngine::WindowsPassthrough)
        } else if cfg!(macinrender_output) {
            Some(ActiveEngine::Speakers)
        } else {
            None
        };
        assert_eq!(ActiveEngine::of(&OutputSettings::default()), expected);
    }
}
