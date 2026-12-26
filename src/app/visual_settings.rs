use super::settings_form::{self as form, Beside, Button, Cell, Setting};
use super::{Arc, Context, DialogWake, PlayerApp, Poll, Waker, egui, theme};
use crate::i18n::tr;
use crate::scene3d::skin::BodyType;
use crate::ui_kit::{self, menu};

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
        let [labels, fade, footprints, nameplates, bank, room, projection] = form::cells(ui);
        for (cell, name, note, on) in [
            (
                labels,
                tr::visual_element_labels(),
                tr::visual_element_labels_hint(),
                &mut self.object_numbers_visible,
            ),
            (
                fade,
                tr::visual_fade_silent(),
                tr::visual_fade_silent_subtitle(),
                &mut self.fade_silent_objects,
            ),
            (
                footprints,
                tr::visual_dynamic_footprints(),
                tr::visual_dynamic_footprints_hint(),
                &mut self.preferences.dynamic_footprints,
            ),
            (
                nameplates,
                tr::visual_level_nameplates(),
                tr::visual_level_nameplates_hint(),
                &mut self.preferences.level_nameplates,
            ),
            (
                bank,
                tr::visual_meter_bank(),
                tr::visual_meter_bank_subtitle(),
                &mut self.meter_bank_open,
            ),
            (
                room,
                tr::visual_room(),
                tr::visual_room_subtitle(),
                &mut self.room_view_enabled,
            ),
        ] {
            Setting::new(&name, &note).switch(ui, cell, on);
        }
        let mut mode = self.camera.projection_mode();
        let note = match mode {
            ProjectionMode::Perspective => tr::visual_perspective_note(),
            ProjectionMode::Orthographic => tr::visual_ortho_note(),
        };
        let changed = Setting::new(&tr::visual_projection(), &note).choice(
            ui,
            projection,
            &mut mode,
            &[
                (ProjectionMode::Perspective, tr::visual_perspective()),
                (ProjectionMode::Orthographic, tr::visual_ortho()),
            ],
            true,
        );
        if changed {
            self.camera.toggle_projection();
        }
        form::end_group(ui);
    }

    /// The listener's figure beside what it is made of.
    fn draw_skin_settings(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        const SIDE: f32 = 96.;
        let (picture, mut cells) = form::beside(ui, 2, Beside::Above(2. * form::ROW));
        let (skin, body) = (cells.next(), cells.next());
        form::end_group(ui);
        let corner = picture.min + egui::vec2(form::INSET, form::GAP);
        let portrait = egui::Rect::from_min_size(corner, egui::Vec2::splat(SIDE));
        let edge = egui::Stroke::new(1., theme::RULE);
        ui.painter()
            .rect(portrait, 0., theme::STAGE, edge, egui::StrokeKind::Inside);
        crate::scene3d::head_preview::paint(
            &ui.painter_at(portrait),
            portrait.center(),
            SIDE / 13.,
            [0.; 3],
            ui_kit::HeadCamera::Front,
            self.skins.active.as_ref(),
        );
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
        // The words stand level with the middle of the portrait.
        let words = picture
            .with_min_x(portrait.right())
            .with_min_y(portrait.center().y - form::HALF)
            .with_max_y(portrait.center().y + form::HALF);
        Setting::new(&tr::visual_listener_avatar(), &status)
            .ink(colour)
            .plain(ui, skin.at(words));
        self.draw_skin_file(ui, skin, context);
        self.draw_skin_body_type(ui, body);
    }

    fn skin_editable(&self) -> bool {
        self.library.ready && !self.skins.busy() && self.skin_picker.is_none()
    }

    /// Which imported file the figure wears, and the ways to add and drop one.
    fn draw_skin_file(&mut self, ui: &mut egui::Ui, cell: Cell, context: &egui::Context) {
        let enabled = self.skin_editable();
        let control = cell.control();
        let select = cell.boxed(cell.rect.left() + form::INSET, control.left() - form::GAP);
        self.draw_skin_selector(ui, select, enabled, context);
        let id = ui.id().with("listener-skin");
        let (import, remove) = (tr::visual_import_png(), tr::visual_remove());
        if Button::new(&import)
            .enabled(enabled)
            .show(ui, cell.slot(1), id)
            .clicked()
        {
            self.skin_picker = Some(Box::pin(
                rfd::AsyncFileDialog::new()
                    .set_title(tr::visual_import_title())
                    .add_filter(tr::visual_import_filter(), &["png"])
                    .pick_file(),
            ));
        }
        if Button::danger(&remove)
            .enabled(enabled && self.preferences.skins.selected.is_some())
            .show(ui, cell.slot(0), id)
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
        area: egui::Rect,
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
        let id = ui.id().with("listener-skin");
        form::dropdown_in(ui, area, id, &name, enabled, |ui| {
            menu::scroll(ui, 11. * menu::ROW, |ui| {
                let default = tr::visual_default_figure();
                if menu::choice(ui, &default, saved.selected.is_none()).clicked() {
                    saved.selected = None;
                    self.skins.clear();
                    ui.close();
                }
                for entry in &saved.entries {
                    let selected = saved.selected.as_ref() == Some(&entry.id);
                    if menu::choice(ui, &entry.name, selected).clicked() {
                        self.skins.select(entry.clone(), context);
                        ui.close();
                    }
                }
            });
        });
    }

    fn draw_skin_body_type(&mut self, ui: &mut egui::Ui, cell: Cell) {
        let enabled = self.skin_editable();
        let saved = &mut self.preferences.skins;
        let entry = saved
            .entries
            .iter_mut()
            .find(|entry| Some(&entry.id) == saved.selected.as_ref());
        let skin = self.skins.active.as_mut();
        let mut model = entry.as_ref().and_then(|entry| entry.model);
        let note = skin.as_ref().map_or_else(tr::visual_body_note, |skin| {
            tr::visual_body_detected(skin.detected.name())
        });
        let editable = entry.is_some() && skin.as_ref().is_some_and(|skin| !skin.legacy());
        let changed = Setting::new(&tr::visual_body_model(), &note).choice(
            ui,
            cell,
            &mut model,
            &[
                (None, tr::visual_body_auto()),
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
