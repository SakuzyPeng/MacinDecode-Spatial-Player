//! Playback mode chooses the output path. Its renderer and device choices
//! follow that path, while Configure only navigates to the corresponding page.
use super::super::{backend_mode_name, pages, speaker_renderer_choices};
use super::{
    ActiveEngine, BinauralRenderer, OutputSettings, PlayerApp, SettingsSection, SpatialBackendKind,
    rows, theme, tr,
};
use eframe::egui::{self, Rect, Ui, pos2, vec2};

impl PlayerApp {
    pub(super) fn draw_output_mode_overview(
        &mut self,
        ui: &mut Ui,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let mut table = rows::Rows::default();
            let active = ActiveEngine::of(settings);
            let options: Vec<_> = SpatialBackendKind::ALL
                .into_iter()
                .filter(|mode| mode.supported())
                .map(|mode| (mode, backend_mode_name(mode)))
                .collect();
            let mode = table.row(ui, &tr::output_playback_mode());
            let [mode, info] = rows::split(ui, mode);
            if let Some(engine) = active {
                let (description, format) = engine.overview();
                rows::text(ui, info, &format, theme::TEXT_SECONDARY).on_hover_text(description);
            }
            let layout = self
                .discrete_bed()
                .map_or_else(|| settings.layout.label(), |bed| bed.label());
            rows::choices(
                ui,
                mode,
                "playback-mode",
                &mut settings.mode,
                &options,
                editable,
            );

            let renderer = table.row(ui, &tr::output_engine_section());
            if let Some(engine) = active {
                let [value, action] = rows::split(ui, renderer);
                self.renderer_choice(ui, value, engine, settings, editable);
                let (description, format) = engine.overview();
                self.configure(
                    ui,
                    action,
                    engine.section(),
                    &engine.detail(settings, layout),
                )
                .on_hover_text(format!("{description}\n{format}"));
            } else {
                rows::text(ui, renderer, &tr::settings_no_backend(), theme::LABEL);
            }

            let device = table.row(ui, &tr::header_output_device());
            let [device, detail] = rows::split(ui, device);
            let snapshot = self.output.snapshot();
            rows::text(
                ui,
                detail,
                &super::super::output_phase_label(snapshot.phase()),
                theme::TEXT_SECONDARY,
            )
            .on_hover_text(snapshot.device_label());
            if let Some(choice) = self.device_choice(ui, device, editable && active.is_some(), true)
            {
                settings.select_device(choice);
            }
            self.headphone_rows(ui, &mut table, settings, editable);
            let flow = table.row(ui, &tr::output_flow_section());
            let steps = signal_flow(
                self.output.settings(),
                self.discrete_bed().is_some(),
                self.output.fixed_discrete_bed(),
                self.output.active_hptf().is_some(),
            );
            if let Some(section) = draw_flow(ui, flow, &steps, active) {
                self.select_settings_section(section);
            }
            #[cfg(macinrender_output)]
            self.draw_leveling_settings(ui, &mut table);
            #[cfg(not(windows_spatial_output))]
            rows::finish(ui);
        });
    }

    fn headphone_rows(
        &mut self,
        ui: &mut Ui,
        table: &mut rows::Rows,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        let headphones = table.row(ui, &tr::settings_nav_headphones());
        let [value, action] = rows::split(ui, headphones);
        let status = if !settings.hptf_applicable() {
            tr::output_not_applicable()
        } else if settings.headphones.bypassed {
            tr::settings_nav_headphones_bypassed()
        } else if !settings.headphones.ready() {
            tr::output_no_profile()
        } else if self.output.hptf_is_applied(settings) {
            tr::common_active()
        } else {
            tr::hptf_status_selected()
        };
        rows::text(ui, value, &status, theme::TEXT);
        self.configure(
            ui,
            action,
            SettingsSection::Headphones,
            &if settings.headphones.separate_ears {
                tr::hptf_separate()
            } else {
                tr::hptf_shared()
            },
        );

        let head = table.row(ui, &tr::settings_nav_head());
        let [value, action] = rows::split(ui, head);
        if self.output.fixed_discrete_bed() {
            rows::text(ui, value, &tr::settings_nav_head_fixed(), theme::LABEL)
                .on_hover_text(tr::settings_head_paused());
        } else if !self.owns_head_orientation() {
            rows::text(ui, value, &tr::head_tag_system(), theme::LABEL)
                .on_hover_text(tr::head_system());
        } else if let Some(source) = self.head_source_choice(ui, value, editable, true) {
            settings.head_source = source;
        }
        let head = self.output.head_snapshot();
        let note = if self.owns_head_orientation() {
            let a = head.pose.euler();
            tr::head_angles(
                format!("{:.0}", a[1]),
                format!("{:.0}", a[2]),
                format!("{:.0}", a[0]),
            )
        } else {
            head.status.name()
        };
        self.configure(ui, action, SettingsSection::Head, &note);
    }

    fn configure(
        &mut self,
        ui: &mut Ui,
        cell: Rect,
        section: SettingsSection,
        note: &str,
    ) -> egui::Response {
        let label = tr::engine_configure();
        let width = 76_f32.max(pages::button_width(ui, &label) - 12.);
        let button = if cell.width() >= width + 72. {
            let [info, button] = rows::tail(ui, cell, width);
            rows::text(ui, info, note, theme::TEXT_SECONDARY);
            button
        } else {
            cell
        };
        let response = rows::action(ui, button, &label, rows::Style::Plain, true);
        if response.clicked() {
            self.select_settings_section(section);
        }
        response
    }

    fn renderer_choice(
        &self,
        ui: &mut Ui,
        cell: Rect,
        engine: ActiveEngine,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        match engine {
            ActiveEngine::SafHrtf | ActiveEngine::Room => {
                rows::choices(
                    ui,
                    cell,
                    "binaural-renderer",
                    &mut settings.binaural_renderer,
                    &[
                        (BinauralRenderer::SafHrtf, tr::engine_saf_hrtf()),
                        (BinauralRenderer::Room, tr::engine_room()),
                    ],
                    editable,
                );
            }
            ActiveEngine::Speakers => {
                if let Some(bed) = self.discrete_bed() {
                    rows::text(ui, cell, &tr::speakers_discrete(bed.label()), theme::TEXT)
                        .on_hover_text(tr::speakers_discrete_note());
                } else {
                    let trigger = rows::menu(
                        ui,
                        cell,
                        "speaker-renderer",
                        settings.speaker_renderer.label(),
                        editable,
                    );
                    if editable {
                        egui::Popup::menu(&trigger).show(|ui| {
                            let support = self.output.triple_balance_support(settings.layout);
                            speaker_renderer_choices(ui, settings, support);
                        });
                    }
                }
            }
            ActiveEngine::WindowsPassthrough => {
                rows::text(ui, cell, &tr::flow_windows(), theme::TEXT);
            }
        }
    }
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
    cell: Rect,
    steps: &[String],
    active: Option<ActiveEngine>,
) -> Option<SettingsSection> {
    let mut navigate = None;
    let full = steps.join(" → ");
    for (index, step) in steps.iter().enumerate() {
        let target = match (index, active) {
            (1, Some(engine)) => Some(engine.section()),
            (2, _) if steps.len() == 4 => Some(SettingsSection::Headphones),
            _ => None,
        };
        let rect = rows::part(cell, index, steps.len());
        let response = ui.interact(
            rect,
            ui.id().with(("flow-step", index)),
            if target.is_some() {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let ink = if index == 1 {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT_SECONDARY
        };
        let background = if target.is_some() && (response.hovered() || response.has_focus()) {
            theme::HOVER
        } else if index == 1 {
            theme::ACCENT_SOFT
        } else {
            theme::STAGE
        };
        let painter = ui.painter_at(cell);
        let base = rect.with_max_y(rect.bottom() - 1.);
        painter.rect_filled(base, 0., background);
        if index > 0 {
            let x = base.left();
            let arrow = vec![
                pos2(x - 1., base.top()),
                pos2(x + 7., base.center().y),
                pos2(x - 1., base.bottom()),
            ];
            painter.add(egui::Shape::convex_polygon(
                arrow.clone(),
                if index == 2 {
                    theme::ACCENT_SOFT
                } else {
                    theme::STAGE
                },
                egui::Stroke::NONE,
            ));
            painter.add(egui::Shape::line(arrow, egui::Stroke::new(1., theme::RULE)));
        }
        let number = if base.width() > 142. { 22. } else { 0. };
        if number > 0. {
            painter.text(
                pos2(base.left() + 11., base.center().y),
                egui::Align2::LEFT_CENTER,
                format!("{:02}", index + 1),
                egui::FontId::monospace(10.),
                theme::MUTED,
            );
        }
        let right = if target.is_some() { 17. } else { 4. };
        let mut job = egui::text::LayoutJob::simple(
            step.clone(),
            egui::FontId::proportional(11.5),
            ink,
            (base.width() - number - right - 12.).max(1.),
        );
        job.wrap.max_rows = 2;
        let galley = painter.layout_job(job);
        painter.galley(
            pos2(base.left() + 11. + number, rows::text_top(base, &galley)),
            galley,
            ink,
        );
        if let Some(section) = target {
            painter.text(
                base.right_center() - vec2(8., 0.),
                egui::Align2::CENTER_CENTER,
                "↗",
                egui::FontId::proportional(10.),
                ink,
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, step));
            if response.clicked() {
                navigate = Some(section);
            }
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&full);
        } else {
            response.on_hover_text(&full);
        }
    }
    navigate
}
