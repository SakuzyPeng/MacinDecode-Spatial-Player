//! What stands at the right end of a setting, each in a box of the same height.
use super::super::super::pages::Tone;
use super::text::{centred, explain, line, line_top, text_width};
use super::{CLEAR, CONTROL_SIZE, Cell, GAP, INSET, NAME_SIZE, NOTE_SIZE, pages, row, rows, theme};
use crate::ui_kit::{self, menu};
use eframe::egui::{
    self, Color32, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    WidgetType, pos2, vec2,
};

fn frame(ui: &Ui, area: Rect, fill: Color32, edge: Color32) {
    let edge = Stroke::new(1., edge);
    ui.painter().rect(area, 0., fill, edge, StrokeKind::Inside);
}

/// Text that acts where it stands, such as the way to a renderer's own page.
/// `at` is its left end at half its height.
pub(crate) fn link(ui: &Ui, at: egui::Pos2, id: Id, label: &str, enabled: bool) -> Response {
    let width = text_width(ui, label, NOTE_SIZE);
    let area = Rect::from_min_size(at - vec2(4., 9.), vec2(width + 8., 18.));
    // Reset appears mid-drag. Creating a child here would shift the automatic
    // IDs of the slider and number editor that still own the pointer.
    let enabled = enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(area, id, sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, enabled, label));
    if !enabled {
        line(ui, at, f32::INFINITY, label, NOTE_SIZE, theme::MUTED);
        return response;
    }
    let ink = theme::ACCENT_TEXT;
    line(ui, at, f32::INFINITY, label, NOTE_SIZE, ink);
    if response.hovered() || response.has_focus() {
        let y = at.y + 7.;
        pages::hline(ui.painter(), at.x, at.x + width, y, ink);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A boxed button. One that has nothing to do is only its name, so that a row
/// shows at a glance what can be pressed.
#[derive(Clone, Copy)]
pub(crate) struct Button<'a> {
    pub(super) label: &'a str,
    tone: Tone,
    enabled: bool,
}

impl<'a> Button<'a> {
    pub(crate) fn new(label: &'a str) -> Self {
        Self {
            label,
            tone: Tone::Plain,
            enabled: true,
        }
    }

    /// The row's one solid button.
    pub(crate) fn primary(label: &'a str) -> Self {
        Self {
            tone: Tone::Primary,
            ..Self::new(label)
        }
    }

    /// What it does cannot be undone from here.
    pub(crate) fn danger(label: &'a str) -> Self {
        Self {
            tone: Tone::Danger,
            ..Self::new(label)
        }
    }

    pub(crate) fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub(crate) fn show(self, ui: &mut Ui, area: Rect, id: Id) -> Response {
        let Self {
            label,
            tone,
            enabled,
        } = self;
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(area, id.with(label), sense);
        let active = enabled && ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, label));
        let cut = if enabled {
            let lit = response.hovered() || response.has_focus();
            pages::paint_button(ui.painter(), area, label, tone, lit)
        } else {
            let size = if text_width(ui, label, NAME_SIZE) > area.width() - 8. {
                10.5
            } else {
                NAME_SIZE
            };
            centred(ui, area, label, size, theme::MUTED)
        };
        let response = if active {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        explain(response, if cut { label } else { "" })
    }
}

/// The key of an action in a box, as large as a button beside another. A press
/// on it is how the key is changed.
#[derive(Clone, Copy)]
pub(crate) enum KeyBox<'a> {
    Key(&'a str),
    /// The action has none, and this says so.
    Missing(&'a str),
    /// Whatever is pressed next goes in here.
    Waiting(&'a str),
}

impl KeyBox<'_> {
    /// `name` is the action's, for whoever hears the page rather than sees it.
    pub(super) fn show(self, ui: &Ui, area: Rect, id: Id, name: &str) -> Response {
        let response = ui.interact(area, id, Sense::click());
        let enabled = ui.is_enabled();
        let (Self::Key(label) | Self::Missing(label) | Self::Waiting(label)) = self;
        response.widget_info(|| {
            let words = format!("{name}: {label}");
            let waiting = matches!(self, Self::Waiting(_));
            WidgetInfo::selected(WidgetType::Button, enabled, waiting, words)
        });
        let fill = if response.hovered() || response.has_focus() {
            theme::HOVER
        } else {
            theme::SURFACE
        };
        let (fill, ink, edge) = match self {
            Self::Key(_) => (fill, theme::TEXT, theme::RULE),
            Self::Missing(_) => (fill, theme::MUTED, theme::RULE),
            Self::Waiting(_) => (theme::ACCENT_SOFT, theme::ACCENT_TEXT, theme::ACCENT),
        };
        frame(ui, area, fill, edge);
        let size = if text_width(ui, label, NAME_SIZE) > area.width() - 8. {
            10.5
        } else {
            NAME_SIZE
        };
        let cut = centred(ui, area, label, size, ink);
        explain(
            response.on_hover_cursor(egui::CursorIcon::PointingHand),
            if cut { label } else { "" },
        )
    }
}

/// Equal parts of one frame, the current value lit. Where a name would not fit
/// its part, the values are in a menu instead.
pub(crate) fn segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    area: Rect,
    id: Id,
    value: &mut T,
    options: &[(T, String)],
    enabled: bool,
) -> bool {
    let before = *value;
    let widest = options
        .iter()
        .map(|(_, label)| text_width(ui, label, CONTROL_SIZE))
        .fold(0., f32::max);
    if widest > rows::part(area, 0, options.len()).width() - 8. {
        let current = options.iter().find(|(option, _)| *option == before);
        let label = current.map_or("—", |(_, label)| label.as_str());
        dropdown_in(ui, area, id, label, enabled, |ui| {
            menu::values(ui, value, options.iter().cloned());
        });
        return *value != before;
    }
    let mut inner = rows::child(ui, area);
    if !enabled {
        inner.disable();
    }
    let ui = &mut inner;
    ui.painter().rect_filled(area, 0., theme::SURFACE);
    let lit = options.iter().position(|(option, _)| *option == before);
    for (i, (option, label)) in options.iter().enumerate() {
        let part = rows::part(area, i, options.len());
        let response = ui.interact(part, id.with(i), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::Button, ui.is_enabled(), lit == Some(i), label)
        });
        let hovered = ui.is_enabled() && (response.hovered() || response.has_focus());
        let ink = if lit == Some(i) {
            ui.painter().rect_filled(part, 0., theme::ACCENT_SOFT);
            theme::ACCENT_TEXT
        } else if hovered {
            ui.painter().rect_filled(part, 0., theme::HOVER);
            theme::TEXT
        } else {
            theme::TEXT_SECONDARY
        };
        // The colour already sets the current part off from its neighbours.
        if i > 0 && lit != Some(i) && lit != Some(i - 1) {
            let (top, bottom) = (area.top() + 8., area.bottom() - 8.);
            pages::vline(ui.painter(), part.left(), top, bottom, theme::RULE);
        }
        centred(ui, part, label, CONTROL_SIZE, ink);
        if response.clicked() {
            *value = *option;
        }
        if ui.is_enabled() {
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    let edge = Stroke::new(1., theme::RULE);
    ui.painter().rect_stroke(area, 0., edge, StrokeKind::Inside);
    *value != before
}

/// The same frame where nothing can be chosen: it says which part this is.
#[cfg(posebridge_input)]
pub(crate) fn marks(ui: &Ui, area: Rect, parts: &[(bool, String)]) {
    ui.painter().rect_filled(area, 0., theme::STAGE);
    for (i, (lit, label)) in parts.iter().enumerate() {
        let part = rows::part(area, i, parts.len());
        let ink = if *lit {
            ui.painter().rect_filled(part, 0., theme::ACCENT_SOFT);
            theme::ACCENT_TEXT
        } else {
            theme::LABEL
        };
        centred(ui, part, label, CONTROL_SIZE, ink);
    }
    let edge = Stroke::new(1., theme::RULE);
    ui.painter().rect_stroke(area, 0., edge, StrokeKind::Inside);
}

/// A box that names the current value and opens the others below it.
pub(crate) fn dropdown_in<R>(
    ui: &mut Ui,
    area: Rect,
    id: Id,
    label: &str,
    enabled: bool,
    contents: impl FnOnce(&mut Ui) -> R,
) -> (Response, Option<R>) {
    let mut inner = rows::child(ui, area);
    if !enabled {
        inner.disable();
    }
    let ui = &mut inner;
    let response = ui.interact(area, id, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, enabled, label));
    let fill = if enabled && (response.hovered() || response.has_focus()) {
        theme::HOVER
    } else {
        theme::SURFACE
    };
    frame(ui, area, fill, theme::RULE);
    let at = pos2(area.left() + GAP, area.center().y);
    let width = area.width() - if enabled { 34. } else { 2. * GAP };
    let (_, cut) = line(ui, at, width, label, CONTROL_SIZE, theme::TEXT);
    if !enabled {
        return (explain(response, if cut { label } else { "" }), None);
    }
    let arrow = pos2(area.right() - 13., area.center().y);
    menu::arrow_down(ui.painter(), arrow);
    let shown = menu::show(&response, contents);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    (explain(response, if cut { label } else { "" }), shown)
}

/// egui centres a line by its box and not by what is seen of it. Returns how
/// far such a line has to move to stand level with the words of the row.
fn level_with_words(ui: &Ui, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let galley = ui
        .painter()
        .layout_no_wrap("0".to_owned(), font, theme::TEXT);
    line_top(ui, 0., size) + galley.size().y / 2.
}

/// A value in a box, to drag or to type into.
pub(crate) fn number_in(
    ui: &mut Ui,
    area: Rect,
    value: egui::DragValue<'_>,
    enabled: bool,
) -> Response {
    let mut inner = rows::child(ui, area);
    if !enabled {
        inner.disable();
    }
    let ui = &mut inner;
    let place = ui.painter().add(egui::Shape::Noop);
    let response = bare_number(ui, area.shrink(1.), value, false);
    let (fill, edge) = if ui.is_enabled() && (response.hovered() || response.has_focus()) {
        (theme::HOVER, theme::ACCENT)
    } else {
        (theme::SURFACE, theme::RULE)
    };
    let edge = Stroke::new(1., edge);
    let shape = egui::epaint::RectShape::new(area, 0., fill, edge, StrokeKind::Inside);
    ui.painter().set(place, shape);
    response
}

/// The same without the box, for a table. `lit` marks a value set apart.
pub(crate) fn bare_number(
    ui: &mut Ui,
    area: Rect,
    value: egui::DragValue<'_>,
    lit: bool,
) -> Response {
    let mut inner = rows::child(ui, area);
    let ui = &mut inner;
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        state.bg_stroke = Stroke::NONE;
        state.weak_bg_fill = Color32::TRANSPARENT;
        state.expansion = 0.;
    }
    if lit {
        ui.visuals_mut().override_text_color = Some(theme::ACCENT_TEXT);
    }
    ui.spacing_mut().button_padding = vec2(1., 0.);
    ui.spacing_mut().interact_size = vec2(0., area.height() - 4.);
    ui.style_mut().override_font_id = Some(FontId::proportional(NAME_SIZE));
    let shift = vec2(0., level_with_words(ui, NAME_SIZE));
    ui.put(area.shrink2(vec2(0., 2.)).translate(shift), value)
}

/// A sign that moves the number beside it by one.
pub(crate) fn step(ui: &mut Ui, area: Rect, id: Id, sign: &str, enabled: bool) -> bool {
    let mut inner = rows::child(ui, area);
    if !enabled {
        inner.disable();
    }
    let ui = &mut inner;
    let response = ui.interact(area, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), sign));
    let ink = if ui.is_enabled() && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(area, 0., theme::HOVER);
        theme::ACCENT_TEXT
    } else {
        theme::LABEL
    };
    centred(ui, area, sign, NAME_SIZE, ink);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// A sliding switch turned by a press anywhere in `target`.
pub(crate) fn switch_in(
    ui: &mut Ui,
    area: Rect,
    target: Rect,
    id: Id,
    name: &str,
    tip: &str,
    on: &mut bool,
) -> Response {
    let mut response = ui.interact(target, id.with("switch"), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let (enabled, value) = (ui.is_enabled(), *on);
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, value, name));
    ui_kit::paint_switch(ui, area, value, &response);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    explain(response, tip)
}

/// A field to look something up in, as high as the buttons beside it.
pub(crate) fn search(
    ui: &mut Ui,
    field: Rect,
    id: &str,
    query: &mut String,
    hint: &str,
    count: Option<&str>,
) {
    // The editor keeps its id whatever is drawn before it.
    let place = egui::UiBuilder::new().id_salt(id).max_rect(field);
    let mut inner = ui.new_child(place);
    inner.style_mut().override_font_id = Some(FontId::proportional(CONTROL_SIZE));
    rows::filter_box(&mut inner, field, query, hint, count);
}

/// Short readings where the buttons of other rows are, each under its name.
/// Returns where they begin.
#[cfg(any(macinrender_output, posebridge_input))]
pub(crate) fn readings<const N: usize>(
    ui: &mut Ui,
    cell: Cell,
    readings: [(&str, &str, Color32); N],
) -> f32 {
    let mut first = cell.right();
    for (i, (name, value, ink)) in readings.into_iter().enumerate() {
        let slot = cell.slot(u8::try_from(N - 1 - i).expect("a few readings"));
        first = first.min(slot.left());
        let top = cell.rect.top();
        let width = slot.width();
        let at = pos2(slot.left(), top + super::FIRST);
        line(ui, at, width, name, NOTE_SIZE, theme::LABEL);
        let at = pos2(slot.left(), top + super::SECOND);
        line(ui, at, width, value, 13., ink);
        let area = cell
            .inside()
            .with_min_x(slot.left())
            .with_max_x(slot.right());
        let response = ui.interact(area, ui.id().with(("reading", name)), Sense::hover());
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Label, true, format!("{name} {value}"))
        });
        response.on_hover_text(format!("{name}  {value}"));
    }
    first
}

/// The field that narrows a list down, then the buttons of the folder it shows.
pub(crate) fn filter<const N: usize>(
    ui: &mut Ui,
    query: &mut String,
    hint: &str,
    count: &str,
    buttons: [Button<'_>; N],
) -> [Response; N] {
    let cell = row(ui);
    let place = |i: usize| cell.slot(u8::try_from(N - 1 - i).expect("a few buttons"));
    let end = if N == 0 {
        cell.right()
    } else {
        place(0).left() - GAP
    };
    let field = cell.boxed(cell.rect.left() + INSET, end);
    search(ui, field, "list-filter", query, hint, Some(count));
    let id = ui.id().with(("filter", hint));
    std::array::from_fn(|i| buttons[i].show(ui, place(i), id))
}

/// The chosen one of several cells, or the one under the pointer.
pub(super) fn paint_pick(ui: &Ui, area: Rect, selected: bool, response: &Response) {
    let painter = ui.painter();
    if selected {
        painter.rect_filled(area, 0., theme::ACCENT_SOFT);
        painter.rect_filled(area.with_max_x(area.left() + 2.), 0., theme::ACCENT);
    } else if ui.is_enabled() && (response.hovered() || response.has_focus()) {
        painter.rect_filled(area, 0., theme::HOVER);
    }
}

/// One thing in a list: its name, and what is to be said of it at the end.
pub(crate) struct Item<'a> {
    pub name: &'a str,
    pub tag: &'a str,
    pub tag_ink: Color32,
    pub selected: bool,
    pub enabled: bool,
}

impl Item<'_> {
    /// `right` is where the row's own button begins, or its edge.
    pub(crate) fn show(self, ui: &mut Ui, cell: Cell, right: f32) -> Response {
        let area = cell.inside().with_max_x(right.min(cell.inside().right()));
        let mut inner = rows::child(ui, area);
        if !self.enabled {
            inner.disable();
        }
        let ui = &mut inner;
        let id = ui.id().with(("item", self.name));
        let response = ui.interact(area, id, Sense::click());
        let enabled = ui.is_enabled();
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::Button, enabled, self.selected, self.name)
        });
        paint_pick(ui, area, self.selected, &response);
        let y = cell.rect.center().y;
        let end = right.min(cell.right());
        let left = end - text_width(ui, self.tag, NOTE_SIZE);
        let tag = pos2(left, y);
        line(ui, tag, f32::INFINITY, self.tag, NOTE_SIZE, self.tag_ink);
        let ink = if self.selected {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT
        };
        let at = pos2(cell.rect.left() + INSET, y);
        let (_, cut) = line(ui, at, left - CLEAR - at.x, self.name, NAME_SIZE, ink);
        let response = if enabled {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        explain(response, if cut { self.name } else { "" })
    }
}
