use super::{Arc, Context, DialogWake, PlayerApp, Poll, RichText, Waker, egui, theme};
use crate::scene3d::skin::BodyType;
use crate::ui_kit::{self, BadgeTone};

impl PlayerApp {
    pub(super) fn restore_skin(&mut self, context: &egui::Context) {
        if let Some(id) = &self.preferences.skins.selected {
            if let Some(entry) = self
                .preferences
                .skins
                .entries
                .iter()
                .find(|entry| &entry.id == id)
            {
                self.skins.select(entry.clone(), context);
            } else {
                self.skins.error = Some("The saved skin is missing from the import list".into());
            }
        }
    }

    pub(super) fn poll_skin_picker(&mut self, context: &egui::Context) {
        if let Some(picker) = self.skin_picker.as_mut() {
            let waker = Waker::from(Arc::new(DialogWake(context.clone())));
            if let Poll::Ready(path) = picker.as_mut().poll(&mut Context::from_waker(&waker)) {
                self.skin_picker = None;
                if let Some(path) = path {
                    self.skins.import(path.path().to_path_buf(), context);
                }
            }
        }
        if let Some(mut entry) = self.skins.poll() {
            let saved = &mut self.preferences.skins;
            if let Some(existing) = saved
                .entries
                .iter()
                .find(|existing| existing.id == entry.id)
            {
                // Reimporting the same PNG keeps the user's body override.
                if let Some(skin) = &mut self.skins.active {
                    skin.set_model(existing.model);
                }
            } else {
                let name = entry.name.clone();
                let mut suffix = 2;
                while saved
                    .entries
                    .iter()
                    .any(|existing| existing.name == entry.name)
                {
                    entry.name = format!("{name} ({suffix})");
                    suffix += 1;
                }
                saved.entries.push(entry.clone());
            }
            saved.selected = Some(entry.id);
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn draw_visual_settings_contents(
        &mut self,
        ui: &mut egui::Ui,
        context: &egui::Context,
    ) {
        ui_kit::section_title(ui, "Listener Avatar");
        egui::Frame::NONE
            .fill(theme::SURFACE)
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.draw_skin_settings(ui, context);
            });

        ui.add_space(6.0);
        ui_kit::section_title(ui, "Scene Overlays");
        ui_kit::card_flush(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui_kit::setting_row(ui, "Element labels (IDs)", None, |ui| {
                        ui_kit::toggle_switch_with_label(
                            ui,
                            &mut self.object_numbers_visible,
                            "Element labels (IDs)",
                        )
                        .on_hover_text("Show source channel names for channel audio and numbers for spatial objects.");
                    });
                });
            ui_kit::hairline(ui);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui_kit::setting_row(ui, "Object loudness (LVL)", None, |ui| {
                        ui_kit::toggle_switch_with_label(
                            ui,
                            &mut self.object_loudness_visible,
                            "Object loudness (LVL)",
                        )
                        .on_hover_text(
                            "Show measured levels above objects, in their footprints and along their trails.",
                        );
                    });
                });
            ui_kit::hairline(ui);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui_kit::setting_row(
                        ui,
                        "Fade persistently silent objects",
                        Some("Quiet objects fade after ~2 s and return when sound resumes."),
                        |ui| {
                            ui_kit::toggle_switch_with_label(
                                ui,
                                &mut self.fade_silent_objects,
                                "Fade persistently silent objects",
                            );
                        },
                    );
                });
        });

        ui.add_space(6.0);
        ui_kit::section_title(ui, "Workspace & Room View");
        let room_active = self.output.settings().room_selected();
        ui_kit::card_flush(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui_kit::setting_row(
                        ui,
                        "Meter bank (side panel)",
                        Some("A row per object beside the scene: level, metadata gain, peak and clipping."),
                        |ui| {
                            ui_kit::toggle_switch_with_label(
                                ui,
                                &mut self.meter_bank_open,
                                "Meter bank (side panel)",
                            )
                            .on_hover_text(
                                "A row per object beside the scene: level, metadata gain, peak and clipping.",
                            );
                        },
                    );
                });
            ui_kit::hairline(ui);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui_kit::setting_row(
                        ui,
                        "Draw the modelled room",
                        Some("Draws the room at real proportions while Room Renderer is active."),
                        |ui| {
                            ui_kit::toggle_switch_with_label(
                                ui,
                                &mut self.room_view_enabled,
                                "Draw the modelled room",
                            )
                            .on_hover_text(
                                "While the room renderer forms the headphone feed, draw its room at real proportions instead of the panner's box.",
                            );
                            ui_kit::badge(
                                ui,
                                if room_active { "Room active" } else { "Room off" },
                                if room_active {
                                    BadgeTone::Success
                                } else {
                                    BadgeTone::Neutral
                                },
                            );
                        },
                    );
                });
        });
    }

    fn draw_skin_settings(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        let busy = self.skins.busy() || self.skin_picker.is_some();
        let row = ui.horizontal_top(|ui| {
            let (portrait, _) =
                ui.allocate_exact_size(egui::Vec2::splat(64.), egui::Sense::hover());
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.add_enabled_ui(self.library.ready && !busy, |ui| {
                    self.draw_skin_selector(ui, context);
                    let remove = ui
                        .add_enabled(
                            self.preferences.skins.selected.is_some(),
                            egui::Button::new("Remove"),
                        )
                        .on_hover_text("Remove this import from the skin library");
                    if remove.clicked()
                        && let Some(id) = self.preferences.skins.selected.as_deref()
                    {
                        match self.skins.remove(id) {
                            Ok(()) => {
                                self.preferences
                                    .skins
                                    .entries
                                    .retain(|entry| entry.id != id);
                                self.preferences.skins.selected = None;
                            }
                            Err(error) => self.skins.error = Some(error),
                        }
                    }
                    self.draw_skin_body_type(ui);
                });
                let (status, colour) = if self.skin_picker.is_some() {
                    ("Choosing skin…", theme::TEXT)
                } else if self.skins.busy() {
                    ("Loading skin…", theme::TEXT)
                } else if let Some(error) = &self.skins.error {
                    (error.as_str(), theme::WARNING)
                } else {
                    ("64×64 or legacy 64×32 PNG", theme::MUTED)
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(status.lines().next().unwrap_or_default())
                            .size(11.0)
                            .color(colour),
                    )
                    .truncate(),
                )
                .on_hover_text(status);
            });
            portrait
        });
        let portrait = egui::Rect::from_center_size(
            egui::pos2(row.inner.center().x, row.response.rect.center().y),
            row.inner.size(),
        );
        if ui.is_rect_visible(portrait) {
            let painter = ui.painter_at(portrait);
            painter.rect(
                portrait,
                egui::CornerRadius::ZERO,
                theme::STAGE,
                egui::Stroke::new(1., theme::BORDER),
                egui::StrokeKind::Inside,
            );
            crate::scene3d::head_preview::paint(
                &painter,
                portrait.center(),
                portrait.width() / 11.,
                [0.; 3],
                ui_kit::HeadCamera::Front,
                self.skins.active.as_ref(),
            );
        }
    }

    fn draw_skin_selector(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        let saved = &mut self.preferences.skins;
        let selected = saved
            .selected
            .as_ref()
            .and_then(|id| saved.entries.iter().find(|entry| &entry.id == id));
        let name = match (selected, &self.skins.active) {
            (Some(entry), Some(skin)) => format!(
                "{}.png (64×{})",
                entry.name,
                if skin.legacy() { 32 } else { 64 }
            ),
            (Some(entry), None) => format!("{}.png", entry.name),
            (None, _) if saved.selected.is_some() => "Missing skin".into(),
            _ => "Default figure".into(),
        };
        ui.horizontal(|ui| {
            let menu_style = ui.style().clone();
            ui_kit::control_row(ui);
            let width =
                (ui.available_width() - 108.0 - ui.spacing().item_spacing.x).clamp(1., 240.);
            ui.allocate_ui_with_layout(
                egui::vec2(width, ui_kit::CONTROL_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    egui::ComboBox::from_id_salt("listener_skin")
                        .width(width)
                        .truncate()
                        .selected_text(&name)
                        .show_ui(ui, |ui| {
                            ui.set_style(menu_style);
                            if ui
                                .selectable_label(saved.selected.is_none(), "Default figure")
                                .clicked()
                            {
                                saved.selected = None;
                                self.skins.clear();
                                ui.close();
                            }
                            for entry in &saved.entries {
                                if ui
                                    .add(
                                        egui::Button::selectable(
                                            saved.selected.as_ref() == Some(&entry.id),
                                            &entry.name,
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&entry.name)
                                    .clicked()
                                {
                                    self.skins.select(entry.clone(), context);
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(name);
                },
            );
            if ui_kit::secondary_button(ui, "Import PNG…").clicked() {
                self.skin_picker = Some(Box::pin(
                    rfd::AsyncFileDialog::new()
                        .set_title("Import Minecraft skin")
                        .add_filter("Minecraft skin PNG", &["png"])
                        .pick_file(),
                ));
            }
        });
    }

    fn draw_skin_body_type(&mut self, ui: &mut egui::Ui) {
        let saved = &mut self.preferences.skins;
        let entry = saved
            .entries
            .iter_mut()
            .find(|entry| Some(&entry.id) == saved.selected.as_ref());
        let skin = self.skins.active.as_mut();
        let mut model = entry.as_ref().and_then(|entry| entry.model);
        let auto = skin.as_ref().map_or_else(
            || "Auto".to_owned(),
            |skin| format!("Auto ({})", skin.detected.name()),
        );
        let editable = entry.is_some() && skin.as_ref().is_some_and(|skin| !skin.legacy());
        // The same row remains visible for the built-in figure and legacy skins.
        let label = |ui: &mut egui::Ui| {
            ui.label(RichText::new("Body model").size(11.5).color(theme::MUTED));
        };
        let mut choices = |ui: &mut egui::Ui| {
            ui.add_enabled_ui(editable, |ui| {
                ui.spacing_mut().button_padding.x = 6.0;
                ui_kit::segmented_sized(
                    ui,
                    &mut model,
                    &[
                        (None, auto.as_str()),
                        (Some(BodyType::Steve), "Steve"),
                        (Some(BodyType::Alex), "Alex"),
                    ],
                    egui::vec2(84.0, ui_kit::CONTROL_HEIGHT),
                )
            })
            .inner
        };
        let changed = if ui.available_width() < 340.0 {
            label(ui);
            choices(ui)
        } else {
            ui.horizontal(|ui| {
                label(ui);
                choices(ui)
            })
            .inner
        };
        if changed && let (Some(entry), Some(skin)) = (entry, skin) {
            entry.model = model;
            skin.set_model(model);
        }
    }
}
