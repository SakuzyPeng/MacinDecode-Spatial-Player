//! A setting in its cell: the words, and whichever control changes it.
use super::controls::{
    Button, KeyBox, dropdown_in, link, number_in, paint_pick, segments, switch_in,
};
use super::text::{explain, line, note_lines, text_width};
use super::{
    CLEAR, CONTROL_SIZE, Cell, FIRST, GAP, INSET, NAME_SIZE, NOTE_SIZE, NUMBER, SWITCH, rows, theme,
};
use crate::i18n::tr;
use crate::ui_kit;
use eframe::egui::{
    self, Align2, Color32, Id, Response, Sense, Ui, WidgetInfo, WidgetType, emath::Numeric, pos2,
    vec2,
};
use std::ops::RangeInclusive;

/// What a slider and the number after it go through.
pub(crate) struct Level<T> {
    pub range: RangeInclusive<T>,
    pub suffix: &'static str,
    /// Per point the number is dragged.
    pub speed: f64,
    pub decimals: usize,
    /// The value a click on Reset goes back to, if the setting has one.
    pub neutral: Option<T>,
    pub enabled: bool,
}

/// A setting: what it is called, a short note under it and, at the right end of
/// its cell, whatever changes it.
pub(crate) struct Setting<'a> {
    name: &'a str,
    note: &'a str,
    ink: Option<Color32>,
    hint: &'a str,
    link: Option<(&'a str, &'a mut bool)>,
    reset: Option<&'a mut bool>,
    reading: bool,
    lit: bool,
    enabled: bool,
}

impl<'a> Setting<'a> {
    pub(crate) fn new(name: &'a str, note: &'a str) -> Self {
        Self {
            name,
            note,
            ink: None,
            hint: "",
            link: None,
            reset: None,
            reading: false,
            lit: false,
            enabled: true,
        }
    }

    /// A value under its name. It is what the cell is read for, so the name
    /// steps back.
    pub(crate) fn reading(name: &'a str, value: &'a str) -> Self {
        Self {
            reading: true,
            ..Self::new(name, value)
        }
    }

    /// The colour of the note, where it says more than an explanation does.
    pub(crate) fn ink(self, ink: Color32) -> Self {
        Self {
            ink: Some(ink),
            ..self
        }
    }

    /// The long explanation, on hovering.
    pub(crate) fn hint(self, hint: &'a str) -> Self {
        Self { hint, ..self }
    }

    /// Something to press after the note.
    pub(crate) fn link(self, label: &'a str, clicked: &'a mut bool) -> Self {
        Self {
            link: Some((label, clicked)),
            ..self
        }
    }

    /// The way back to the usual value, after the name of a setting that has
    /// left it.
    pub(crate) fn reset(self, clicked: &'a mut bool) -> Self {
        Self {
            reset: Some(clicked),
            ..self
        }
    }

    /// Greyed out as a whole while it does not apply.
    pub(crate) fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    /// The name and the note between two points of the cell. Returns what
    /// hovering over them has to add, and where the name and the note end.
    fn paint(
        &self,
        ui: &Ui,
        cell: Cell,
        left: f32,
        right: f32,
    ) -> (String, egui::Pos2, egui::Pos2) {
        let width = (right - left).max(1.);
        let (first, second) = if self.reading {
            (NOTE_SIZE, NAME_SIZE)
        } else {
            (NAME_SIZE, NOTE_SIZE)
        };
        let (name_ink, note_ink) = if self.reading {
            (theme::LABEL, theme::TEXT)
        } else {
            (theme::TEXT, theme::LABEL)
        };
        let name_ink = if self.lit {
            theme::ACCENT_TEXT
        } else {
            name_ink
        };
        let note_ink = self.ink.unwrap_or(note_ink);
        let top = cell.rect.top();
        let y = if self.note.is_empty() && self.link.is_none() {
            cell.rect.center().y
        } else {
            top + FIRST
        };
        let reserve = if self.reset.is_some() {
            GAP + text_width(ui, &tr::common_reset(), NOTE_SIZE)
        } else {
            0.
        };
        let at = pos2(left, y);
        let (name_end, name_cut) = line(ui, at, width - reserve, self.name, first, name_ink);
        let name_end = pos2(name_end, y);
        let link = self
            .link
            .as_ref()
            .map_or(0., |(label, _)| GAP + text_width(ui, label, NOTE_SIZE));
        let mut cut = Vec::new();
        if name_cut {
            cut.push(self.name);
        }
        let place = cell.rect.with_min_x(left).with_max_x(left + width);
        let (note_end, note_cut) = note_lines(ui, place, self.note, second, note_ink, link);
        if note_cut {
            cut.push(self.note);
        }
        if !self.hint.is_empty() {
            cut.push(self.hint);
        }
        (cut.join("\n"), name_end, note_end)
    }

    /// The words up to `right`, and the link that may follow them. Returns
    /// where the name ends.
    fn words(self, ui: &mut Ui, cell: Cell, right: f32) -> (Response, egui::Pos2) {
        let left = cell.rect.left() + INSET;
        let (tip, name_end, note_end) = self.paint(ui, cell, left, right);
        let area = cell.inside().with_max_x(right.min(cell.inside().right()));
        let id = ui.id().with(("setting", self.name));
        let response = ui.interact(area, id, Sense::hover());
        response.widget_info(|| {
            let words = format!("{} {}", self.name, self.note);
            WidgetInfo::labeled(WidgetType::Label, true, words)
        });
        if let Some(clicked) = self.reset {
            let at = name_end + vec2(GAP, 0.);
            *clicked = link(ui, at, id.with("reset"), &tr::common_reset(), true).clicked();
        }
        if let Some((label, clicked)) = self.link {
            let gap = if self.note.is_empty() { 0. } else { GAP };
            let at = note_end + vec2(gap, 0.);
            *clicked = link(ui, at, id.with("link"), label, true).clicked();
        }
        (explain(response, &tip), name_end)
    }

    fn control_id(&self, ui: &Ui) -> Id {
        ui.id().with(("control", self.name))
    }

    /// No control: the words have the whole cell.
    pub(crate) fn plain(self, ui: &mut Ui, cell: Cell) -> Response {
        let right = cell.right();
        self.words(ui, cell, right).0
    }

    /// The words of a setting whose control the caller draws from `right` on.
    pub(crate) fn before(self, ui: &mut Ui, cell: Cell, right: f32) -> Response {
        self.words(ui, cell, right - CLEAR).0
    }

    /// A state at the right end, where another setting has its control.
    pub(crate) fn value(self, ui: &mut Ui, cell: Cell, value: &str, ink: Color32) -> Response {
        let size = CONTROL_SIZE;
        let width = text_width(ui, value, size).min(cell.width);
        let left = cell.right() - width;
        let at = pos2(left, cell.rect.center().y);
        let (_, cut) = line(ui, at, width + 0.5, value, size, ink);
        let id = self.control_id(ui);
        let area = cell.boxed(left, cell.right());
        let response = ui.interact(area, id, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, value));
        self.before(ui, cell, left);
        explain(response, if cut { value } else { "" })
    }

    /// A number without a slider, under those that have one.
    pub(crate) fn number(self, ui: &mut Ui, cell: Cell, value: egui::DragValue<'_>) -> Response {
        let control = cell.control();
        let area = control.with_min_x(control.right() - NUMBER);
        let hint = self.hint;
        self.before(ui, cell, area.left());
        explain(number_in(ui, area, value, true), hint)
    }

    pub(crate) fn choice<T: Copy + PartialEq>(
        self,
        ui: &mut Ui,
        cell: Cell,
        value: &mut T,
        options: &[(T, String)],
        enabled: bool,
    ) -> bool {
        let area = cell.control();
        let id = self.control_id(ui);
        self.before(ui, cell, area.left());
        segments(ui, area, id, value, options, enabled)
    }

    pub(crate) fn dropdown<R>(
        self,
        ui: &mut Ui,
        cell: Cell,
        label: &str,
        enabled: bool,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> (Response, Option<R>) {
        let area = cell.control();
        let id = self.control_id(ui);
        self.before(ui, cell, area.left());
        dropdown_in(ui, area, id, label, enabled, contents)
    }

    /// Turned by a press anywhere in the cell.
    pub(crate) fn switch(self, ui: &mut Ui, cell: Cell, on: &mut bool) -> Response {
        let mut inner = rows::child(ui, cell.rect);
        if !self.enabled {
            inner.disable();
        }
        let ui = &mut inner;
        let end = pos2(cell.right(), cell.rect.center().y);
        let area = Align2::RIGHT_CENTER.anchor_size(end, SWITCH);
        let left = cell.rect.left() + INSET;
        let (tip, ..) = self.paint(ui, cell, left, area.left() - CLEAR);
        let id = self.control_id(ui);
        switch_in(ui, area, cell.inside(), id, self.name, &tip, on)
    }

    /// One of several things to look at or to choose, the whole cell of it.
    /// `tag` stands at its end.
    pub(crate) fn pick(mut self, ui: &mut Ui, cell: Cell, selected: bool, tag: &str) -> Response {
        self.lit = selected;
        let area = cell.inside();
        let id = self.control_id(ui);
        let response = ui.interact(area, id, Sense::click());
        let enabled = ui.is_enabled();
        response
            .widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, selected, self.name));
        paint_pick(ui, area, selected, &response);
        let left = cell.right() - text_width(ui, tag, NOTE_SIZE);
        let ink = if selected {
            theme::ACCENT_TEXT
        } else {
            theme::LABEL
        };
        let at = pos2(left, cell.rect.center().y);
        line(ui, at, f32::INFINITY, tag, NOTE_SIZE, ink);
        let words = cell.rect.left() + INSET;
        let (tip, ..) = self.paint(ui, cell, words, left - CLEAR);
        explain(
            response.on_hover_cursor(egui::CursorIcon::PointingHand),
            &tip,
        )
    }

    /// Buttons of one width that end where the controls do. A single one whose
    /// name would touch its frame has the control's whole room.
    pub(crate) fn buttons<const N: usize>(
        self,
        ui: &mut Ui,
        cell: Cell,
        buttons: [Button<'_>; N],
    ) -> [Response; N] {
        let id = self.control_id(ui);
        let room = cell.slot(0).width() - 2. * GAP;
        let single = N == 1 && text_width(ui, buttons[0].label, NAME_SIZE) > room;
        let place = |i: usize| {
            if single {
                cell.control()
            } else {
                cell.slot(u8::try_from(N - 1 - i).expect("a few buttons"))
            }
        };
        self.before(ui, cell, place(0).left());
        std::array::from_fn(|i| buttons[i].show(ui, place(i), id))
    }

    /// The keys of an action, in the places of the buttons of other rows.
    pub(crate) fn keys(self, ui: &mut Ui, cell: Cell, keys: &[KeyBox<'_>]) -> Vec<Response> {
        let id = self.control_id(ui);
        let room = cell.slot(0).width() - 2. * GAP;
        // One that waits stays as it is while modifiers come and go in it.
        let wide = match keys {
            [KeyBox::Key(label)] => text_width(ui, label, NAME_SIZE) > room,
            _ => false,
        };
        let place = |i: usize| {
            if wide {
                cell.control()
            } else {
                cell.slot(u8::try_from(keys.len() - 1 - i).expect("a few keys"))
            }
        };
        let name = self.name;
        self.before(ui, cell, place(0).left());
        keys.iter()
            .enumerate()
            .map(|(i, key)| key.show(ui, place(i), id.with(i), name))
            .collect()
    }

    /// A slider and its number, after a switch if the level has one. Returns
    /// whether the value changed.
    pub(crate) fn level<T: Numeric>(
        self,
        ui: &mut Ui,
        cell: Cell,
        value: &mut T,
        on: Option<&mut bool>,
        level: &Level<T>,
    ) -> bool {
        let before = *value;
        let control = cell.control();
        let id = self.control_id(ui);
        let end = pos2(control.left() - 14., control.center().y);
        let switch = Align2::RIGHT_CENTER.anchor_size(end, SWITCH);
        let right = if on.is_some() {
            switch.left() - CLEAR
        } else {
            control.left() - CLEAR
        };
        let reset = tr::common_reset();
        let changed = level
            .neutral
            .filter(|neutral| neutral.to_f64().to_bits() != value.to_f64().to_bits());
        let reserve = if changed.is_some() {
            GAP + text_width(ui, &reset, NOTE_SIZE)
        } else {
            0.
        };
        let left = cell.rect.left() + INSET;
        let (tip, name_end, _) = self.paint(ui, cell, left, right - reserve);
        let mut enabled = level.enabled;
        if let Some(on) = on {
            // The name turns the level on and off as the switch does.
            let target = cell.inside().with_max_x(switch.right() + 6.);
            switch_in(ui, switch, target, id, self.name, &tip, on);
            enabled &= *on;
        } else {
            let words = cell.inside().with_max_x(right);
            let response = ui.interact(words, id.with("words"), Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, self.name));
            explain(response, &tip);
        }
        if let Some(neutral) = changed {
            let at = name_end + vec2(GAP, 0.);
            if link(ui, at, id.with("reset"), &reset, level.enabled).clicked() {
                *value = neutral;
            }
        }
        let number = control.with_min_x(control.right() - NUMBER);
        let rail = control.with_max_x(number.left() - CLEAR);
        let mut track = rows::child(ui, rail);
        // The handle may stand over either end of the rail.
        track.set_clip_rect(rail.expand2(vec2(8., 0.)).intersect(ui.clip_rect()));
        if !enabled {
            track.disable();
        }
        track.spacing_mut().slider_width = rail.width();
        let decimals = level.decimals;
        track.horizontal_centered(|ui| {
            let slider = egui::Slider::new(value, level.range.clone())
                .show_value(false)
                .fixed_decimals(decimals);
            explain(ui.add(ui_kit::slider(slider)), self.hint);
        });
        let editor = egui::DragValue::new(value)
            .range(level.range.clone())
            .speed(level.speed)
            .suffix(level.suffix)
            .fixed_decimals(decimals);
        explain(number_in(ui, number, editor, enabled), self.hint);
        before.to_f64().to_bits() != value.to_f64().to_bits()
    }

    /// The setting as the way to more of them, which `open` shows below it.
    pub(crate) fn disclosure(self, ui: &mut Ui, cell: Cell, open: &mut bool) -> Response {
        let left = cell.rect.left() + INSET;
        let area = cell.inside();
        let id = self.control_id(ui);
        let mut response = ui.interact(area, id, Sense::click());
        if response.clicked() {
            *open = !*open;
            response.mark_changed();
        }
        let (enabled, shown) = (ui.is_enabled(), *open);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, self.name));
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_expanded(shown));
        if enabled && (response.hovered() || response.has_focus()) {
            ui.painter().rect_filled(area, 0., theme::HOVER);
        }
        let (tip, ..) = self.paint(ui, cell, left + 16., cell.right());
        let y = if self.note.is_empty() {
            cell.rect.center().y
        } else {
            cell.rect.top() + FIRST
        };
        let at = pos2(left + 5., y);
        ui_kit::paint_disclosure_icon(ui, &response, at, shown);
        explain(
            response.on_hover_cursor(egui::CursorIcon::PointingHand),
            &tip,
        )
    }
}
