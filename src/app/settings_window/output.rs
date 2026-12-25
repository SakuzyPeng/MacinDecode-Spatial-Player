//! Playback mode chooses the output path. Its renderer and device choices
//! follow that path, while Configure only navigates to the corresponding page.
use super::super::{head_puck, output_phase_label, speaker_renderer_choices};
use super::form::{self, Cell, Setting};
use super::{
    ActiveEngine, BinauralRenderer, OutputSettings, PlayerApp, SettingsSection, SpatialBackendKind,
    theme, tr,
};
use eframe::egui::{self, Rect, Ui, pos2};

impl PlayerApp {
    pub(super) fn draw_output_mode_overview(
        &mut self,
        ui: &mut Ui,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        let active = ActiveEngine::of(settings);
        let mut cells = form::many(ui, 5 + usize::from(cfg!(macinrender_output)));
        playback_mode(ui, cells.next(), settings, active, editable);
        self.renderer(ui, cells.next(), settings, active, editable);
        let phase = output_phase_label(self.output.snapshot().phase());
        let (device, hint) = self.device_label();
        let selectable = editable && active.is_some() && self.device_selectable();
        let (_, chosen) = Setting::new(&tr::header_output_device(), &phase)
            .hint(&hint)
            .dropdown(ui, cells.next(), &device, selectable, |ui| {
                self.device_menu(ui)
            });
        if let Some(Some(device)) = chosen {
            settings.select_device(device);
        }
        self.tracking(ui, cells.next(), settings, editable);
        self.compensation(ui, cells.next(), settings);
        #[cfg(macinrender_output)]
        self.draw_leveling_choice(ui, cells.next());
        form::end_group(ui);
        let steps = signal_flow(
            self.output.settings(),
            self.discrete_bed().is_some(),
            self.output.fixed_discrete_bed(),
            self.output.active_hptf().is_some(),
        );
        let row = form::row(ui);
        let area = row.wide();
        Setting::new(&tr::output_flow_section(), "").before(ui, row, area.left());
        if let Some(section) = draw_flow(ui, area, &steps, active) {
            self.select_settings_section(section);
        }
        form::end_group(ui);
        #[cfg(macinrender_output)]
        self.draw_leveling_details(ui);
    }

    fn renderer(
        &mut self,
        ui: &mut Ui,
        cell: Cell,
        settings: &mut OutputSettings,
        active: Option<ActiveEngine>,
        editable: bool,
    ) {
        let name = tr::output_engine_section();
        let Some(engine) = active else {
            Setting::new(&name, &tr::settings_no_backend()).plain(ui, cell);
            return;
        };
        let bed = self.discrete_bed();
        let layout = bed.map_or_else(|| settings.layout.label(), |bed| bed.label());
        let note = engine.detail(settings, layout);
        let (summary, format) = engine.overview();
        let hint = format!("{summary}\n{format}");
        let configure = tr::engine_configure();
        let mut open = false;
        let setting = Setting::new(&name, &note)
            .hint(&hint)
            .link(&configure, &mut open);
        match (engine, bed) {
            (ActiveEngine::SafHrtf | ActiveEngine::Room, _) => {
                let renderers = [
                    (BinauralRenderer::SafHrtf, tr::engine_saf_hrtf()),
                    (BinauralRenderer::Room, tr::engine_room()),
                ];
                let current = &mut settings.binaural_renderer;
                setting.choice(ui, cell, current, &renderers, editable);
            }
            (ActiveEngine::Speakers, Some(bed)) => {
                let value = tr::speakers_discrete(bed.label());
                setting
                    .value(ui, cell, &value, theme::TEXT_SECONDARY)
                    .on_hover_text(tr::speakers_discrete_note());
            }
            (ActiveEngine::Speakers, None) => {
                let current = settings.speaker_renderer.label();
                let support = self.output.triple_balance_support(settings.layout);
                setting.dropdown(ui, cell, current, editable, |ui| {
                    speaker_renderer_choices(ui, settings, support);
                });
            }
            (ActiveEngine::WindowsPassthrough, _) => {
                setting.value(ui, cell, &tr::flow_windows(), theme::TEXT_SECONDARY);
            }
        }
        if open {
            self.select_settings_section(engine.section());
        }
    }

    fn tracking(&mut self, ui: &mut Ui, cell: Cell, settings: &mut OutputSettings, editable: bool) {
        let name = tr::settings_nav_head();
        let head = self.output.head_snapshot();
        let status = head_puck::status_text(head.status, &self.preferences.shortcuts);
        let configure = tr::engine_configure();
        let mut open = false;
        let setting = Setting::new(&name, &status).link(&configure, &mut open);
        if self.output.fixed_discrete_bed() {
            let hint = tr::settings_head_paused();
            let value = tr::settings_nav_head_fixed();
            let setting = setting.hint(&hint);
            setting.value(ui, cell, &value, theme::TEXT_SECONDARY);
        } else if !self.owns_head_orientation() {
            let hint = tr::head_system();
            let value = tr::head_tag_system();
            let setting = setting.hint(&hint);
            setting.value(ui, cell, &value, theme::TEXT_SECONDARY);
        } else {
            let angles = head.pose.euler();
            let hint = tr::head_angles(
                format!("{:.0}", angles[1]),
                format!("{:.0}", angles[2]),
                format!("{:.0}", angles[0]),
            );
            let source = settings.head_source;
            let editable = editable && self.head_source_selectable();
            let (_, chosen) =
                setting
                    .hint(&hint)
                    .dropdown(ui, cell, &source.tag(), editable, |ui| {
                        head_puck::source_choices(ui, source)
                    });
            if let Some(Some(source)) = chosen {
                settings.head_source = source;
            }
        }
        if open {
            self.select_settings_section(SettingsSection::Head);
        }
    }

    fn compensation(&mut self, ui: &mut Ui, cell: Cell, settings: &OutputSettings) {
        let headphones = &settings.headphones;
        let note = if headphones.separate_ears {
            tr::hptf_separate()
        } else if headphones.ready() {
            let profile = super::super::profile_title(&headphones.shared.profile);
            format!("{profile} · {}", tr::hptf_shared())
        } else {
            tr::hptf_shared()
        };
        let state = self.hptf_state(settings);
        let configure = tr::engine_configure();
        let mut open = false;
        Setting::new(&tr::settings_nav_headphones(), &note)
            .link(&configure, &mut open)
            .value(ui, cell, &state, theme::TEXT_SECONDARY);
        if open {
            self.select_settings_section(SettingsSection::Headphones);
        }
    }

    /// Whether the selected compensation is applied, and if not why.
    pub(in crate::app) fn hptf_state(&self, settings: &OutputSettings) -> String {
        if !settings.hptf_applicable() {
            tr::output_not_applicable()
        } else if settings.headphones.bypassed {
            tr::settings_nav_headphones_bypassed()
        } else if !settings.headphones.ready() {
            tr::output_no_profile()
        } else if self.output.hptf_is_applied(settings) {
            tr::common_active()
        } else {
            tr::hptf_status_selected()
        }
    }
}

fn playback_mode(
    ui: &mut Ui,
    cell: Cell,
    settings: &mut OutputSettings,
    active: Option<ActiveEngine>,
    editable: bool,
) {
    let modes: Vec<_> = SpatialBackendKind::ALL
        .into_iter()
        .filter(|mode| mode.supported())
        .map(|mode| {
            let name = match mode {
                SpatialBackendKind::Automatic => tr::mode_automatic_short(),
                SpatialBackendKind::WindowsSpatialAudio => tr::mode_windows_passthrough_short(),
                SpatialBackendKind::SystemSpatial => tr::mode_system_spatial_short(),
                SpatialBackendKind::SafBinaural => tr::mode_software_binaural_short(),
            };
            (mode, name)
        })
        .collect();
    let (summary, format) = active.map(ActiveEngine::overview).unwrap_or_default();
    Setting::new(&tr::output_playback_mode(), &format)
        .hint(&summary)
        .choice(ui, cell, &mut settings.mode, &modes, editable);
}

fn signal_flow(
    settings: &OutputSettings,
    discrete: bool,
    fixed: bool,
    compensation_active: bool,
) -> Vec<String> {
    let mut steps = vec![tr::flow_decoder()];
    match ActiveEngine::of(settings) {
        None => return vec![tr::settings_no_backend()],
        Some(engine @ (ActiveEngine::SafHrtf | ActiveEngine::Room)) => {
            steps.push(engine.label());
            if compensation_active {
                steps.push(tr::settings_nav_headphones());
            }
            steps.push(tr::flow_stereo_out());
        }
        Some(ActiveEngine::Speakers) => {
            steps.push(if discrete {
                tr::flow_discrete()
            } else {
                settings.speaker_renderer.label().to_owned()
            });
            steps.push(tr::flow_system_spatialiser());
        }
        Some(ActiveEngine::WindowsPassthrough) if fixed => {
            steps.extend([tr::flow_discrete(), tr::flow_windows()]);
        }
        Some(ActiveEngine::WindowsPassthrough) => {
            steps.extend([tr::flow_windows_objects(), tr::flow_wasapi()]);
        }
    }
    steps
}

/// The acute joins mark direction. Only a stage with a settings page is a link.
fn draw_flow(
    ui: &mut Ui,
    area: Rect,
    steps: &[String],
    active: Option<ActiveEngine>,
) -> Option<SettingsSection> {
    let mut navigate = None;
    let path = steps.join(" → ");
    let edge = egui::Stroke::new(1., theme::RULE);
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0., theme::STAGE);
    let mut lit = None;
    for (index, step) in steps.iter().enumerate() {
        let target = match (index, active) {
            (1, Some(engine)) => Some(engine.section()),
            (2, _) if steps.len() == 4 => Some(SettingsSection::Headphones),
            _ => None,
        };
        let part = super::rows::part(area, index, steps.len());
        let sense = if target.is_some() {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let response = ui.interact(part, ui.id().with(("flow-step", index)), sense);
        let hovered = target.is_some() && (response.hovered() || response.has_focus());
        if hovered {
            painter.rect_filled(part, 0., theme::HOVER);
        }
        if index > 0 {
            // A join belongs to the step before it, as far as its point.
            let join = vec![
                pos2(part.left() - 3., part.top()),
                pos2(part.left() + 5., part.center().y),
                pos2(part.left() - 3., part.bottom()),
            ];
            let fill = if lit == Some(index - 1) {
                theme::HOVER
            } else {
                theme::STAGE
            };
            let clear = egui::Shape::convex_polygon(join.clone(), fill, egui::Stroke::NONE);
            painter.add(clear);
            painter.add(egui::Shape::line(join, edge));
        }
        lit = lit.or(hovered.then_some(index));
        let ink = if index == 1 {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT_SECONDARY
        };
        let inset = if index == 0 {
            form::GAP
        } else {
            form::GAP + 6.
        };
        let words = part.with_min_x(part.left() + inset);
        let cut = form::caption(ui, words.with_max_x(words.right() - 6.), step, ink);
        if let Some(section) = target {
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, step));
            if response.clicked() {
                navigate = Some(section);
            }
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&path);
        } else if cut {
            response.on_hover_text(&path);
        }
    }
    painter.rect_stroke(area, 0., edge, egui::StrokeKind::Inside);
    navigate
}
