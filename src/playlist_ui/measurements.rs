//! Playlist cards keep selections and compact progress only. Closing the
//! management window leaves the jobs owned by the application.
use super::{Action, PlaylistId, PlaylistSummary, egui};
use crate::app::settings_rows as rows;
use crate::{
    app::ActiveEngine,
    i18n::{Text, tr},
    theme, ui_kit,
};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Measurements {
    pub active: Option<ActiveEngine>,
    pub status: HashMap<PlaylistId, ScanStatus>,
    expanded: HashMap<PlaylistId, Vec<ActiveEngine>>,
}

#[derive(Default)]
pub(crate) struct ScanStatus {
    pub total: usize,
    pub completed: usize,
    pub cached: usize,
    pub failed: usize,
    pub running: usize,
    pub pending: bool,
    pub cancelled: bool,
    pub errors: Vec<Text>,
}

impl ScanStatus {
    pub fn fail(&mut self, error: impl Into<Text>) {
        self.failed += 1;
        if self.errors.len() < 20 {
            self.errors.push(error.into());
        }
    }

    fn label(&self) -> String {
        let state = if self.pending {
            tr::measure_running(self.running)
        } else if self.cancelled {
            tr::measure_cancelled()
        } else {
            tr::measure_done()
        };
        tr::measure_progress(self.cached, self.completed, self.failed, state, self.total)
    }

    #[allow(clippy::cast_precision_loss, reason = "fraction for the progress bar")]
    fn draw(&self, ui: &mut egui::Ui) {
        let fraction = self.completed as f32 / self.total.max(1) as f32;
        ui.add(
            egui::ProgressBar::new(fraction)
                .desired_height(5.)
                .fill(theme::ACCENT),
        );
        if self.failed > 0 {
            let label = if self.failed > self.errors.len() {
                tr::measure_first_errors()
            } else {
                tr::measure_show_errors()
            };
            // A fixed id: the header's text follows the language and the count,
            // and neither may close a list someone has opened.
            egui::CollapsingHeader::new(label)
                .id_salt("measure-errors")
                .show(ui, |ui| {
                    for message in &self.errors {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(message.get())
                                    .color(theme::WARNING)
                                    .small(),
                            )
                            .wrap(),
                        );
                    }
                });
        }
    }
}

impl Measurements {
    pub fn retain_lists(&mut self, lists: &[PlaylistSummary]) {
        let exists = |id: &PlaylistId| lists.iter().any(|p| p.id == *id);
        self.status.retain(|id, _| exists(id));
        self.expanded.retain(|id, _| exists(id));
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        list: &PlaylistSummary,
        button: egui::Rect,
    ) -> Option<Action> {
        let active = self.active?;
        let id = list.id;
        let status = self.status.get(&id);
        let pending = status.is_some_and(|s| s.pending);
        let mut action = None;
        let expanded = self.expanded.contains_key(&id);
        if rows::action(
            ui,
            button,
            &tr::measure_loudness(),
            rows::Style::Choice(expanded),
            !pending,
        )
        .clicked()
        {
            if expanded {
                self.expanded.remove(&id);
            } else {
                self.expanded.insert(id, vec![active]);
            }
        }
        if let Some(s) = status {
            ui.horizontal_wrapped(|ui| {
                ui.small(s.label());
                if pending && ui.button(tr::measure_cancel()).clicked() {
                    action = Some(Action::CancelMeasurement(id));
                }
            });
        }
        if (pending || self.expanded.contains_key(&id))
            && let Some(status) = status
        {
            status.draw(ui);
        }
        if let Some(selected) = self.expanded.get_mut(&id) {
            ui.add_enabled_ui(!pending, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for engine in [
                        ActiveEngine::Speakers,
                        ActiveEngine::SafHrtf,
                        ActiveEngine::Room,
                        ActiveEngine::WindowsPassthrough,
                    ] {
                        if !engine.supported() {
                            continue;
                        }
                        let mut checked = selected.contains(&engine);
                        if ui.checkbox(&mut checked, engine.label()).changed() {
                            if checked {
                                selected.push(engine);
                            } else {
                                selected.retain(|v| *v != engine);
                            }
                        }
                    }
                });
                ui.small(tr::measure_note());
                if !pending {
                    ui.horizontal_wrapped(|ui| {
                        let count = list.count * selected.len();
                        if ui
                            .add_enabled_ui(count > 0, |ui| {
                                ui_kit::primary_button(ui, &tr::measure_start())
                            })
                            .inner
                            .clicked()
                        {
                            action = Some(Action::Measure(id, selected.clone()));
                        }
                        ui.small(tr::measure_tracks_outputs(selected.len(), list.count));
                    });
                }
            });
        }
        action
    }
}
