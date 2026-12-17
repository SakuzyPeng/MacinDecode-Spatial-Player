//! Unified Settings viewport window (0 px sharp Warm Paper, left sidebar + right cards).
//!
//! Keeps `SAF HRTF`, `Room Renderer`, and `Speakers / System` as explicitly
//! independent, mutually exclusive render engines rather than stacked stages.

use eframe::egui::{self, Align, Layout, RichText, Stroke};

use super::{PlayerApp, draw_head_page, theme};
use crate::backend::{BinauralRenderer, OutputSettings, SpatialBackendKind};
use crate::i18n::{self, Language, LanguagePreference, tr};
use crate::ui_kit::{self, BadgeTone};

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
    Language,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveEngine {
    SafHrtf,
    Room,
    Speakers,
    WindowsPassthrough,
}

impl ActiveEngine {
    pub(super) fn of(settings: &OutputSettings) -> Option<Self> {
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

    pub(crate) fn label(self) -> String {
        match self {
            Self::SafHrtf => tr::engine_saf_hrtf(),
            Self::Room => tr::engine_room(),
            Self::Speakers => tr::engine_speakers(),
            Self::WindowsPassthrough => tr::engine_windows_passthrough(),
        }
    }

    fn overview(self) -> (String, String) {
        match self {
            Self::SafHrtf => (tr::engine_saf_hrtf_summary(), tr::engine_saf_hrtf_format()),
            Self::Room => (tr::engine_room_summary(), tr::engine_room_format()),
            Self::Speakers => (tr::engine_speakers_summary(), tr::engine_speakers_format()),
            Self::WindowsPassthrough => (
                tr::engine_windows_passthrough_summary(),
                tr::engine_windows_passthrough_format(),
            ),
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

    pub(crate) fn supported(self) -> bool {
        match self {
            Self::SafHrtf | Self::Room => SpatialBackendKind::SafBinaural.supported(),
            Self::Speakers => SpatialBackendKind::SystemSpatial.supported(),
            Self::WindowsPassthrough => SpatialBackendKind::WindowsSpatialAudio.supported(),
        }
    }

    pub(super) fn apply_to(self, settings: &mut OutputSettings) {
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

/// This strip stays outside the scrolling page and keeps the same height in every state.
fn draw_output_status(
    root: &mut egui::Ui,
    active: Option<ActiveEngine>,
    error: Option<&str>,
    waiting: bool,
    preparing: bool,
) {
    egui::Panel::bottom("settings-output-status")
        .resizable(false)
        .exact_size(32.0)
        .frame(
            egui::Frame::NONE
                .fill(theme::STAGE)
                .inner_margin(egui::Margin::symmetric(12, 0)),
        )
        .show(root, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (text, colour) = if let Some(error) = error {
                    (error.to_owned(), theme::WARNING)
                } else if waiting {
                    (tr::settings_status_room_pending(), theme::TEXT)
                } else if preparing {
                    ui.add(egui::Spinner::new().size(14.0));
                    (tr::settings_status_preparing(), theme::TEXT)
                } else {
                    ui.label(
                        RichText::new(tr::settings_status_current())
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    (
                        active.map_or_else(tr::settings_no_backend, ActiveEngine::label),
                        theme::INK,
                    )
                };
                // A multiline diagnostic must also fit the strip. The tooltip keeps the full text.
                ui.add(
                    egui::Label::new(
                        RichText::new(text.lines().next().unwrap_or_default())
                            .size(11.5)
                            .color(colour),
                    )
                    .truncate(),
                )
                .on_hover_text(&text);
            });
        });
}

fn draw_engine_cards(
    ui: &mut egui::Ui,
    engines: &[ActiveEngine],
    active: Option<ActiveEngine>,
) -> Option<ActiveEngine> {
    const MIN_WIDTH: f32 = 166.0;
    const INSET: i8 = 12;
    let width = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    let columns: u8 = if engines.len() == 3 && width >= 3.0 * MIN_WIDTH + 2.0 * gap {
        3
    } else if width >= 2.0 * MIN_WIDTH + gap {
        2
    } else {
        1
    };
    let count = f32::from(columns);
    let inner_width =
        ((width - (count - 1.0) * gap) / count - 2.0 * (f32::from(INSET) + 1.0)).max(1.0);

    // Measure each text band at the actual column width. All cards reserve its
    // tallest value, even when Windows adds a second row of engines.
    let mut heights = [0.0_f32; 3];
    let cards: Vec<_> = engines
        .iter()
        .map(|&engine| {
            let (description, format) = engine.overview();
            let lines = [
                RichText::new(engine.label())
                    .size(14.0)
                    .strong()
                    .color(theme::INK),
                RichText::new(description).size(12.0).color(theme::TEXT),
                RichText::new(format).size(11.0).color(theme::MUTED),
            ]
            .map(|text| {
                egui::WidgetText::from(text).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Wrap),
                    inner_width,
                    egui::TextStyle::Body,
                )
            });
            for (height, line) in heights.iter_mut().zip(&lines) {
                *height = height.max(line.size().y);
            }
            (engine, lines)
        })
        .collect();

    let mut clicked = None;
    for row in cards.chunks(usize::from(columns)) {
        ui.columns(usize::from(columns), |cols| {
            for (col, (engine, lines)) in cols.iter_mut().zip(row) {
                let selected = Some(*engine) == active;
                let border = if selected {
                    theme::ACCENT
                } else {
                    theme::BORDER
                };
                col.with_layout(Layout::top_down(Align::Min), |col| {
                    egui::Frame::NONE
                        .fill(theme::SURFACE)
                        .stroke(Stroke::new(1.0, border))
                        .inner_margin(egui::Margin::same(INSET))
                        .show(col, |ui| {
                            ui.set_width(inner_width);
                            ui.spacing_mut().item_spacing.y = 7.0;
                            ui_kit::badge(
                                ui,
                                &active_or_standby(selected),
                                if selected {
                                    BadgeTone::Success
                                } else {
                                    BadgeTone::Neutral
                                },
                            );
                            for (line, height) in lines.iter().zip(heights) {
                                ui.scope(|ui| {
                                    ui.set_min_height(height);
                                    ui.label(line.clone());
                                });
                            }
                            let label = if selected {
                                tr::engine_configure()
                            } else {
                                tr::engine_select()
                            };
                            let mut button = egui::Button::new(
                                RichText::new(label).size(12.0).color(theme::INK),
                            )
                            .min_size(egui::vec2(inner_width, 32.0));
                            if selected {
                                button = button
                                    .fill(theme::ACCENT_SOFT)
                                    .stroke(Stroke::new(1.0, theme::ACCENT));
                            }
                            if ui
                                .add_enabled(selected || engine.supported(), button)
                                .clicked()
                            {
                                clicked = Some(*engine);
                            }
                        });
                });
            }
        });
    }
    clicked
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
        // A device wait has no output left to acknowledge the pending settings.
        // Keep the rollback choice until playback succeeds, but allow another selection.
        let busy = (self.pending_output_change.is_some() && self.waiting_for_device.is_none())
            || self.sofa_picker.is_some()
            || self.sofa.busy()
            || self.hptf_picker.is_some()
            || self.hptf.importing()
            || self.room_picker.is_some()
            || self.rooms.busy();

        let id = Self::settings_viewport_id();
        let mut builder = egui::ViewportBuilder::default()
            .with_title(tr::settings_window_title())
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
                busy,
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
        busy: bool,
        context: &egui::Context,
        manual: &mut Option<[f32; 3]>,
        recenter: &mut bool,
    ) {
        let editable = !busy && !self.hptf.busy() && !self.output.settings_pending();
        let active_engine = ActiveEngine::of(settings);
        let direct = self.discrete_bed();
        let layout = direct.map_or(settings.layout.label(), crate::backend::SystemBed::label);
        let fixed_bed = self.output.fixed_discrete_bed();
        let (head_tag, head_hint) = if fixed_bed {
            (
                tr::settings_nav_head_fixed(),
                tr::settings_nav_head_fixed_hint(),
            )
        } else {
            (
                settings.head_source.short_label().to_owned(),
                settings.head_source.label().to_owned(),
            )
        };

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
                ui_kit::section_title(ui, &tr::settings_nav_render_mode());
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Output,
                    &tr::settings_nav_output(),
                    Some((&tr::settings_nav_output_tag(), theme::MUTED)),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Output;
                }
                let mut engine_nav = vec![
                    (
                        SettingsSection::SafHrtf,
                        ActiveEngine::SafHrtf,
                        tr::engine_saf_hrtf(),
                    ),
                    (SettingsSection::Room, ActiveEngine::Room, tr::engine_room()),
                    (
                        SettingsSection::Speakers,
                        ActiveEngine::Speakers,
                        tr::engine_speakers(),
                    ),
                ];
                if SpatialBackendKind::WindowsSpatialAudio.supported() {
                    engine_nav.push((
                        SettingsSection::WindowsPassthrough,
                        ActiveEngine::WindowsPassthrough,
                        tr::settings_nav_windows_passthrough(),
                    ));
                }
                for (sec, eng, label) in engine_nav {
                    let is_active = active_engine == Some(eng);
                    let dot = if is_active {
                        theme::SUCCESS
                    } else {
                        ui_kit::BORDER_STRONG
                    };
                    let tag = active_or_standby(is_active);
                    let tag_colour = if is_active {
                        theme::SUCCESS
                    } else {
                        theme::MUTED
                    };
                    if ui_kit::nav_item(
                        ui,
                        self.settings_section == sec,
                        &label,
                        Some((&tag, tag_colour)),
                        Some(dot),
                    )
                    .clicked()
                    {
                        self.settings_section = sec;
                    }
                }

                ui.add_space(14.0);
                ui_kit::section_title(ui, &tr::settings_nav_headphones_pose());
                let hptf_tag = if settings.headphones.bypassed {
                    (tr::settings_nav_headphones_bypassed(), theme::ACCENT)
                } else {
                    ("HpTF".to_owned(), theme::MUTED)
                };
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Headphones,
                    &tr::settings_nav_headphones(),
                    Some((&hptf_tag.0, hptf_tag.1)),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Headphones;
                }
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Head,
                    &tr::settings_nav_head(),
                    Some((&head_tag, theme::MUTED)),
                    None,
                )
                .on_hover_text(&head_hint)
                .clicked()
                {
                    self.settings_section = SettingsSection::Head;
                }

                ui.add_space(14.0);
                ui_kit::section_title(ui, &tr::settings_nav_visual_section());
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Visual,
                    &tr::settings_nav_visual(),
                    Some(("3D", theme::MUTED)),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Visual;
                }

                ui.add_space(14.0);
                ui_kit::section_title(ui, &tr::language_nav_section());
                if ui_kit::nav_item(
                    ui,
                    self.settings_section == SettingsSection::Language,
                    &tr::language_nav(),
                    Some((i18n::language().native_name(), theme::MUTED)),
                    None,
                )
                .clicked()
                {
                    self.settings_section = SettingsSection::Language;
                }

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui_kit::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr::chain_title().to_uppercase())
                                    .size(10.5)
                                    .strong()
                                    .color(theme::MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(match active_engine {
                                        None => tr::chain_no_output(),
                                        Some(ActiveEngine::Speakers) => layout.to_owned(),
                                        Some(ActiveEngine::WindowsPassthrough) if fixed_bed => {
                                            tr::chain_discrete()
                                        }
                                        Some(ActiveEngine::WindowsPassthrough) => {
                                            tr::chain_objects_lfe()
                                        }
                                        Some(ActiveEngine::SafHrtf | ActiveEngine::Room) => {
                                            tr::chain_stereo()
                                        }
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
                                None => tr::settings_no_backend(),
                                Some(ActiveEngine::SafHrtf) => tr::chain_saf_hrtf(),
                                Some(ActiveEngine::Room) => tr::chain_room(),
                                Some(ActiveEngine::Speakers) if direct.is_some() => {
                                    tr::chain_speakers_discrete()
                                }
                                Some(ActiveEngine::Speakers) => tr::chain_speakers(),
                                Some(ActiveEngine::WindowsPassthrough) if fixed_bed => {
                                    tr::chain_windows_discrete()
                                }
                                Some(ActiveEngine::WindowsPassthrough) => tr::chain_windows(),
                            })
                            .size(11.0)
                            .color(theme::TEXT),
                        );
                    });
                });
            });

        let waiting_for_playback = self.output.room_switch_pending() && !self.playback_intent;
        let preparing = self.output.renderer_change_pending();
        let demo_issue = self.demo.then(|| settings.demo_incompatibility()).flatten();
        let output = self.output.snapshot();
        let output_error = (output.phase() == crate::backend::OutputPhase::Failed)
            .then(|| output.error())
            .flatten();
        draw_output_status(
            root,
            active_engine,
            self.audio_settings_error
                .as_deref()
                .or(demo_issue)
                .or(output_error),
            waiting_for_playback,
            preparing,
        );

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
                        match self.settings_section {
                            SettingsSection::Output => {
                                self.draw_output_mode_overview(ui, settings, editable);
                                #[cfg(windows_spatial_output)]
                                self.draw_spatial_endpoint_capabilities(ui);
                            }
                            SettingsSection::SafHrtf => {
                                Self::draw_engine_section_header(
                                    ui,
                                    &tr::engine_saf_hrtf(),
                                    &tr::settings_saf_hrtf_subtitle(),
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
                                    &tr::engine_room(),
                                    &tr::settings_room_subtitle(),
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
                                    &tr::settings_speakers_title(),
                                    &tr::settings_speakers_subtitle(),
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
                                    &tr::engine_windows_passthrough(),
                                    &tr::settings_windows_subtitle(),
                                    ActiveEngine::WindowsPassthrough,
                                    active_engine,
                                    settings,
                                    editable,
                                );
                                ui_kit::card(ui, |ui| {
                                    ui_kit::section_title(ui, &tr::settings_windows_pipeline());
                                    ui.label(
                                        RichText::new(tr::settings_windows_pipeline_body())
                                            .size(11.5)
                                            .color(theme::MUTED),
                                    );
                                    ui.add_space(10.0);
                                    if ui_kit::primary_button(
                                        ui,
                                        &tr::settings_windows_configure_head(),
                                    )
                                    .clicked()
                                    {
                                        self.settings_section = SettingsSection::Head;
                                    }
                                });
                            }
                            SettingsSection::Headphones => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(tr::settings_headphones_title())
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
                                                        &tr::settings_headphones_bypass(),
                                                    );
                                                });
                                                ui.label(
                                                    RichText::new(
                                                        tr::settings_headphones_bypass_ab(),
                                                    )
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
                                // Headphone-only edits can supersede an in-flight filter revision.
                                let can_edit_profiles =
                                    !busy && !self.output.renderer_change_pending();
                                self.draw_headphones_page(ui, settings, context, can_edit_profiles);
                            }
                            SettingsSection::Head => {
                                let mode = settings.mode.resolved();
                                if fixed_bed {
                                    ui_kit::card(ui, |ui| {
                                        ui.label(tr::settings_head_paused());
                                    });
                                    return;
                                }
                                ui.add_enabled_ui(editable, |ui| {
                                    let (m, r) = draw_head_page(
                                        ui,
                                        settings,
                                        mode,
                                        head,
                                        &mut self.head_camera,
                                        self.skins.active.as_ref(),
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
                            SettingsSection::Language => {
                                self.draw_language_page(ui, context);
                            }
                        }
                    });
            });
    }

    #[cfg(windows_spatial_output)]
    fn draw_spatial_endpoint_capabilities(&self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui_kit::section_title(ui, &tr::endpoints_title());
        ui_kit::card(ui, |ui| {
            let devices = match self.output.spatial_endpoint_catalog() {
                Ok(Some(devices)) if !devices.is_empty() => devices,
                Ok(Some(_)) => {
                    ui.label(tr::endpoints_none());
                    return;
                }
                Ok(None) => {
                    ui.label(tr::endpoints_checking());
                    return;
                }
                Err(error) => {
                    ui.label(error);
                    return;
                }
            };
            for device in devices
                .iter()
                .filter(|d| d.is_default())
                .chain(devices.iter().filter(|d| !d.is_default()))
            {
                let title = if device.is_default() {
                    tr::endpoints_system_default(device.label())
                } else {
                    device.label().to_owned()
                };
                egui::CollapsingHeader::new(title)
                    .id_salt(("spatial-capabilities", device.id()))
                    .default_open(device.is_default())
                    .show(ui, |ui| {
                        if let Some(count) = device.max_dynamic_objects() {
                            ui_kit::key_value(ui, &tr::endpoints_max_dynamic(), &count.to_string());
                        } else {
                            ui.label(
                                device
                                    .spatial_error()
                                    .map_or_else(tr::endpoints_dynamic_unavailable, str::to_owned),
                            );
                        }
                        match device.active_format.as_ref() {
                            Some(Ok(format)) => {
                                ui_kit::key_value(
                                    ui,
                                    &tr::endpoints_active_format(),
                                    format.label(),
                                );
                            }
                            Some(Err(error)) => {
                                ui.label(tr::endpoints_active_format_unavailable(error.as_str()));
                            }
                            None => {}
                        }
                        match device.native_static_mask.as_ref() {
                            Some(Ok(mask)) => {
                                ui_kit::key_value(
                                    ui,
                                    &tr::endpoints_static_mask(),
                                    &format!("{:#X}", mask.0),
                                );
                                for (name, supported) in [
                                    (tr::endpoints_static_7_1_4(), mask.supports_7_1_4()),
                                    (tr::endpoints_static_8_1_4_4(), mask.supports_8_1_4_4()),
                                ] {
                                    ui_kit::key_value(
                                        ui,
                                        &name,
                                        &if supported {
                                            tr::endpoints_supported()
                                        } else {
                                            tr::endpoints_not_supported()
                                        },
                                    );
                                }
                            }
                            Some(Err(error)) => {
                                ui.label(error);
                            }
                            None => {
                                ui.label(tr::endpoints_static_not_queried());
                            }
                        }
                    });
            }
        });
    }

    fn draw_output_mode_overview(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        let active = ActiveEngine::of(settings);
        ui.label(
            RichText::new(tr::output_title())
                .size(16.0)
                .strong()
                .color(theme::INK),
        );
        ui.label(
            RichText::new(tr::output_subtitle())
                .size(11.5)
                .color(theme::MUTED),
        );
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(12.0);

        ui_kit::section_title(ui, &tr::output_engine_section());
        let engines = [
            ActiveEngine::SafHrtf,
            ActiveEngine::Room,
            ActiveEngine::Speakers,
            ActiveEngine::WindowsPassthrough,
        ];
        let count = if SpatialBackendKind::WindowsSpatialAudio.supported() {
            4
        } else {
            3
        };
        ui.add_enabled_ui(editable, |ui| {
            if let Some(engine) = draw_engine_cards(ui, &engines[..count], active) {
                if Some(engine) == active {
                    self.settings_section = engine.section();
                } else {
                    engine.apply_to(settings);
                }
            }
        });

        #[cfg(macinrender_output)]
        self.draw_leveling_settings(ui);

        self.draw_signal_flow(ui, active);

        ui.add_space(14.0);
        ui_kit::section_title(ui, &tr::output_policy_section());
        ui_kit::card(ui, |ui| {
            ui.add_enabled_ui(editable, |ui| {
                ui_kit::horizontal_controls(ui, |ui| {
                    ui.label(RichText::new(tr::output_playback_mode()).strong());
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

    fn draw_signal_flow(&self, ui: &mut egui::Ui, active: Option<ActiveEngine>) {
        ui.add_space(14.0);
        ui_kit::section_title(ui, &tr::output_flow_section());
        ui_kit::stage_box(ui, |ui| {
            let steps: Vec<String> = match active {
                None => vec![tr::settings_no_backend()],
                Some(ActiveEngine::SafHrtf) => vec![
                    tr::flow_decoder(),
                    tr::flow_saf_hrtf(),
                    tr::flow_hptf(),
                    tr::flow_stereo_out(),
                ],
                Some(ActiveEngine::Room) => vec![
                    tr::flow_decoder(),
                    tr::flow_room(),
                    tr::flow_hptf(),
                    tr::flow_stereo_out(),
                ],
                Some(ActiveEngine::Speakers) if self.discrete_bed().is_some() => vec![
                    tr::flow_decoder(),
                    tr::flow_discrete(),
                    tr::flow_system_spatialiser(),
                ],
                Some(ActiveEngine::Speakers) => vec![
                    tr::flow_decoder(),
                    tr::flow_speaker_panner(),
                    tr::flow_system_spatialiser(),
                ],
                Some(ActiveEngine::WindowsPassthrough) if self.output.fixed_discrete_bed() => {
                    vec![tr::flow_decoder(), tr::flow_discrete(), tr::flow_windows()]
                }
                Some(ActiveEngine::WindowsPassthrough) => vec![
                    tr::flow_decoder(),
                    tr::flow_windows_objects(),
                    tr::flow_wasapi(),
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
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.label(RichText::new(title).size(16.0).strong().color(theme::INK));
            ui_kit::badge(
                ui,
                &active_or_standby(is_active),
                if is_active {
                    BadgeTone::Success
                } else {
                    BadgeTone::Neutral
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !is_active {
                    ui.add_enabled_ui(editable && page_engine.supported(), |ui| {
                        if ui_kit::primary_button(ui, &tr::engine_switch_to(page_engine.label()))
                            .clicked()
                        {
                            page_engine.apply_to(settings);
                        }
                    });
                }
            });
        });
        ui.label(RichText::new(subtitle).size(11.5).color(theme::MUTED));
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(10.0);
    }
}

fn active_or_standby(active: bool) -> String {
    if active {
        tr::common_active()
    } else {
        tr::common_standby()
    }
}

impl PlayerApp {
    fn draw_language_page(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        ui.label(
            RichText::new(tr::language_title())
                .size(16.0)
                .strong()
                .color(theme::INK),
        );
        ui.label(
            RichText::new(tr::language_subtitle())
                .size(11.5)
                .color(theme::MUTED),
        );
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(12.0);
        let mut chosen = self.preferences.language;
        ui_kit::card(ui, |ui| {
            let system = tr::language_system_current(Language::system().native_name());
            ui.radio_value(&mut chosen, LanguagePreference::System, system);
            for language in Language::ALL {
                ui.radio_value(
                    &mut chosen,
                    LanguagePreference::Fixed(language),
                    language.native_name(),
                );
            }
        });
        if i18n::language() != Language::English {
            ui.add_space(8.0);
            ui.label(
                RichText::new(tr::language_partial())
                    .size(11.5)
                    .color(theme::MUTED),
            );
        }
        if chosen != self.preferences.language {
            self.preferences.language = chosen;
            i18n::set_language(chosen.resolve());
            // The main window draws in the old language until its next pass.
            context.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests;
