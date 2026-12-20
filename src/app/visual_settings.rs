use super::settings_rows::{self as rows, Style};
use super::{Arc, Context, DialogWake, PlayerApp, Poll, Waker, egui, theme};
use crate::i18n::tr;
use crate::scene3d::skin::BodyType;
use crate::ui_kit;

impl PlayerApp {
    pub(super) fn restore_skin(&mut self, context: &egui::Context) {
        // A selection that is not in the list is reported by the page itself
        // (`skin_missing_from_list`), so the message follows the language.
        if let Some(id) = &self.preferences.skins.selected
            && let Some(entry) = self
                .preferences
                .skins
                .entries
                .iter()
                .find(|entry| &entry.id == id)
        {
            self.skins.select(entry.clone(), context);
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

    pub(super) fn draw_visual_settings_contents(
        &mut self,
        ui: &mut egui::Ui,
        context: &egui::Context,
    ) {
        use crate::scene3d::camera::ProjectionMode;
        self.draw_skin_settings(ui, context);
        let mut table = rows::Rows::default();
        table.toggle(
            ui,
            &tr::visual_element_labels(),
            &mut self.object_numbers_visible,
            &tr::visual_element_labels_hint(),
        );
        table.toggle(
            ui,
            &tr::visual_object_loudness(),
            &mut self.object_loudness_visible,
            &tr::visual_object_loudness_hint(),
        );
        table.toggle(
            ui,
            &tr::visual_fade_silent(),
            &mut self.fade_silent_objects,
            &tr::visual_fade_silent_subtitle(),
        );
        table.toggle(
            ui,
            &tr::visual_meter_bank(),
            &mut self.meter_bank_open,
            &tr::visual_meter_bank_subtitle(),
        );
        table.toggle(
            ui,
            &tr::visual_room(),
            &mut self.room_view_enabled,
            &tr::visual_room_subtitle(),
        );
        let cell = table.row(ui, &tr::visual_projection());
        let [control, detail] = rows::at(ui, cell, rows::Columns::new(ui.max_rect()).control_mid);
        let mut projection = self.camera.projection_mode();
        if rows::choices(
            ui,
            control,
            "stage-projection",
            &mut projection,
            &[
                (ProjectionMode::Perspective, tr::visual_perspective()),
                (ProjectionMode::Orthographic, tr::visual_ortho()),
            ],
            true,
        ) {
            self.camera.toggle_projection();
        }
        rows::reading(ui, detail, projection.label());
    }

    fn draw_skin_settings(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        let side = 2. * ui_kit::NAV_CELL_HEIGHT;
        let block = rows::band(ui, side);
        let columns = rows::Columns::new(block);
        let [portrait, controls] = if block.width() >= 600. {
            let body = rows::label(ui, block, &tr::visual_listener_avatar());
            rows::at(ui, body, columns.control_mid)
        } else {
            // The portrait takes the label column when the full header cannot fit.
            rows::at(ui, block, columns.name_end)
        };
        let painter = ui.painter_at(portrait);
        painter.rect_filled(portrait.shrink(0.5), 0., theme::STAGE);
        crate::scene3d::head_preview::paint(
            &painter,
            portrait.center(),
            portrait.width().min(portrait.height()) / 13.,
            [0.; 3],
            ui_kit::HeadCamera::Front,
            self.skins.active.as_ref(),
        );
        let mut inner = rows::child(ui, controls);
        let mut table = rows::Rows::default();
        let first = table.full(&mut inner);
        let model = table.full(&mut inner);
        let note = table.full(&mut inner);
        let enabled = self.library.ready && !self.skins.busy() && self.skin_picker.is_none();
        let [select, import, remove] = columns.actions(ui, first);
        self.draw_skin_selector(&mut inner, select, enabled, context);
        if rows::action(
            &mut inner,
            import,
            &tr::visual_import_png(),
            Style::Plain,
            enabled,
        )
        .clicked()
        {
            self.skin_picker = Some(Box::pin(
                rfd::AsyncFileDialog::new()
                    .set_title(tr::visual_import_title())
                    .add_filter(tr::visual_import_filter(), &["png"])
                    .pick_file(),
            ));
        }
        if rows::action(
            &mut inner,
            remove,
            &tr::visual_remove(),
            Style::Danger,
            enabled && self.preferences.skins.selected.is_some(),
        )
        .on_hover_text(tr::visual_remove_hint())
        .clicked()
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
        let choices = if block.right() - columns.control_end >= 164. {
            let [label, choices] = rows::at(ui, model, columns.control_end);
            rows::text(&mut inner, label, &tr::visual_body_model(), theme::LABEL);
            choices
        } else {
            model
        };
        self.draw_skin_body_type(&mut inner, choices, enabled);
        let (status, colour) = if self.skin_picker.is_some() {
            (tr::visual_choosing_skin(), theme::TEXT)
        } else if self.skins.busy() {
            (tr::visual_loading_skin(), theme::TEXT)
        } else if let Some(error) = &self.skins.error {
            (error.clone(), theme::WARNING)
        } else if self.skin_missing_from_list() {
            (tr::visual_skin_missing_from_list(), theme::WARNING)
        } else {
            (tr::visual_skin_format(), theme::LABEL)
        };
        rows::text(&mut inner, note, &status, colour);
    }

    /// The saved selection names an import that is no longer in the list.
    fn skin_missing_from_list(&self) -> bool {
        let saved = &self.preferences.skins;
        saved
            .selected
            .as_ref()
            .is_some_and(|id| !saved.entries.iter().any(|entry| &entry.id == id))
    }

    fn draw_skin_selector(
        &mut self,
        ui: &mut egui::Ui,
        cell: egui::Rect,
        enabled: bool,
        context: &egui::Context,
    ) {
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
            (None, _) if saved.selected.is_some() => tr::visual_missing_skin(),
            _ => tr::visual_default_figure(),
        };
        let response = rows::menu(ui, cell, "listener-skin", &name, enabled);
        if enabled {
            egui::Popup::menu(&response)
                .width(cell.width().max(200.))
                .show(|ui| {
                    egui::ScrollArea::vertical()
                        .max_height(320.)
                        .show(ui, |ui| {
                            if ui
                                .selectable_label(
                                    saved.selected.is_none(),
                                    tr::visual_default_figure(),
                                )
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
                        });
                });
        }
    }

    fn draw_skin_body_type(&mut self, ui: &mut egui::Ui, cell: egui::Rect, enabled: bool) {
        let saved = &mut self.preferences.skins;
        let entry = saved
            .entries
            .iter_mut()
            .find(|entry| Some(&entry.id) == saved.selected.as_ref());
        let skin = self.skins.active.as_mut();
        let mut model = entry.as_ref().and_then(|entry| entry.model);
        let auto = skin.as_ref().map_or_else(tr::visual_body_auto, |skin| {
            tr::visual_body_auto_detected(skin.detected.name())
        });
        let editable = entry.is_some() && skin.as_ref().is_some_and(|skin| !skin.legacy());
        let changed = rows::choices(
            ui,
            cell,
            "body-model",
            &mut model,
            &[
                (None, auto),
                (Some(BodyType::Steve), "Steve".to_owned()),
                (Some(BodyType::Alex), "Alex".to_owned()),
            ],
            editable && enabled,
        );
        if changed && let (Some(entry), Some(skin)) = (entry, skin) {
            entry.model = model;
            skin.set_model(model);
        }
    }
}
