//! Playback mode chooses the output path. Its renderer and device choices
//! follow that path, while Configure only navigates to the corresponding page.
use super::super::{backend_mode_name, pages, shell, speaker_renderer_choices};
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
                self.configure(ui, action, engine.section())
                    .on_hover_text(format!("{description}\n{format}"));
            } else {
                rows::text(ui, renderer, &tr::settings_no_backend(), theme::LABEL);
            }

            let device = table.row(ui, &tr::header_output_device());
            if let Some(choice) = self.device_choice(ui, device, editable && active.is_some()) {
                settings.select_device(choice);
            }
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
            self.configure(ui, action, SettingsSection::Headphones);

            let head = table.row(ui, &tr::settings_nav_head());
            let [value, action] = rows::split(ui, head);
            if self.output.fixed_discrete_bed() {
                rows::text(ui, value, &tr::settings_nav_head_fixed(), theme::LABEL)
                    .on_hover_text(tr::settings_head_paused());
            } else if !self.owns_head_orientation() {
                rows::text(ui, value, &tr::head_tag_system(), theme::LABEL)
                    .on_hover_text(tr::head_system());
            } else if let Some(source) = self.head_source_choice(ui, value, editable) {
                settings.head_source = source;
            }
            self.configure(ui, action, SettingsSection::Head);

            let flow = table.row(ui, &tr::output_flow_section());
            let steps = signal_flow(
                self.output.settings(),
                self.discrete_bed().is_some(),
                self.output.fixed_discrete_bed(),
                self.output.active_hptf().is_some(),
            );
            draw_flow(ui, flow, &steps);
            #[cfg(macinrender_output)]
            self.draw_leveling_settings(ui, &mut table);
            #[cfg(not(windows_spatial_output))]
            rows::finish(ui);
        });
    }

    fn configure(&mut self, ui: &mut Ui, cell: Rect, section: SettingsSection) -> egui::Response {
        let label = tr::engine_configure();
        let width = pages::button_width(ui, &label);
        let rect = Rect::from_min_size(
            pos2(cell.left() + 10., cell.center().y - 15.),
            vec2(width, 30.),
        );
        let response = pages::button(ui, rect, &label, false, true);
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
                    let trigger = shell::choice_cell(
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

fn draw_flow(ui: &mut Ui, cell: Rect, steps: &[String]) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = cell.width() - 20.;
    job.wrap.max_rows = 2;
    let font = egui::FontId::proportional(11.5);
    for (index, step) in steps.iter().enumerate() {
        if index != 0 {
            job.append(
                "  →  ",
                0.,
                egui::TextFormat::simple(font.clone(), theme::MUTED),
            );
        }
        let colour = if index == 1 {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT
        };
        job.append(step, 0., egui::TextFormat::simple(font.clone(), colour));
    }
    let painter = ui.painter_at(cell);
    let galley = painter.layout_job(job);
    let pos = pos2(cell.left() + 10., rows::text_top(cell, &galley));
    painter.galley(pos, galley, theme::TEXT);
    let label = steps.join(" → ");
    let response = ui.interact(cell, ui.id().with("signal-flow"), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
    response.on_hover_text(label);
}
