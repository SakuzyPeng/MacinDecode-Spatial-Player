//! Settings and search share the library grid. Start the cycle at the
//! header, even on a page whose first row is a control.
use super::super::{pages, shell, theme};
use crate::{
    i18n::tr,
    ui_kit::{self, table},
};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

/// The dividers of a window of readings: the name column, then four equal
/// parts, as in the sensor diagnostics. Every band of the window divides at
/// these places only, so a line runs on from one to the next at any width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Readings {
    pub name: f32,
    pub parts: [f32; 3],
}

impl Readings {
    pub(crate) fn new(pane: Rect) -> Self {
        let name = name_divider(pane);
        let body = pane.with_min_x(name);
        Self {
            name,
            parts: [1, 2, 3].map(|i| part(body, i, 4).left()),
        }
    }

    /// The name column and the four parts of a band, without their lines.
    pub(crate) fn spans(self, band: Rect) -> [Rect; 5] {
        let [first, second, third] = self.parts;
        let edges = [band.left(), self.name, first, second, third, band.right()];
        std::array::from_fn(|i| band.with_min_x(edges[i]).with_max_x(edges[i + 1]))
    }

    /// The same, ruled at every line.
    pub(crate) fn cells(self, ui: &Ui, band: Rect) -> [Rect; 5] {
        for x in [self.name].into_iter().chain(self.parts) {
            at(ui, band, x);
        }
        self.spans(band)
    }
}

/// A name over its reading, one navigation row high. The inset is that of
/// the rows below at any width, so their readings start under this one. What
/// does not fit is set smaller before it is cut, as on a button.
pub(crate) fn stacked(ui: &mut Ui, cell: Rect, name: &str, value: &str, first: bool, ink: Color32) {
    let inset = if first {
        pages::FIRST_COLUMN_INSET
    } else {
        10.
    };
    let width = cell.width() - inset - 4.;
    for (offset, text, ink) in [(-9., name, theme::LABEL), (9., value, ink)] {
        let at = pos2(cell.left() + inset, cell.center().y + offset);
        let font = FontId::proportional(11.5);
        let natural = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font.clone(), ink)
            .size()
            .x;
        let font = if natural > width {
            FontId::proportional(10.5)
        } else {
            font
        };
        shell::text(ui.painter(), at, width, text, font, ink);
    }
    let response = ui.interact(
        cell,
        ui.next_auto_id().with(("stacked", name)),
        Sense::hover(),
    );
    ui.skip_ahead_auto_ids(1);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{name} {value}"))
    });
    if !value.is_empty() {
        response.on_hover_text(format!("{name}\n{value}"));
    }
}

/// `ScrollArea` snaps both edges to physical pixels independently of the
/// fixed toolbar. Restore the original horizontal bounds for every row,
/// including nested file lists, while preserving the vertical scroll offset.
pub(crate) fn scroll(ui: &mut Ui, area: egui::ScrollArea, contents: impl FnOnce(&mut Ui)) {
    use egui::emath::GuiRounding as _;
    let pane = ui.available_rect_before_wrap();
    // ScrollArea reads the target margin from its enclosing UI before
    // entering the content frame. Our rows already include their rules.
    let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.);
    area.show_viewport(ui, |ui, viewport| {
        // Round relative to the toolbar. Rounding absolute coordinates flips
        // the half-pixel tie when the scrolled origin crosses zero.
        let offset = viewport
            .top()
            .round_to_pixels(ui.pixels_per_point())
            .round_ui();
        let adjust = pane.top() - offset - ui.max_rect().top();
        let bounds = Rect::from_x_y_ranges(pane.x_range(), ui.max_rect().y_range());
        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
            ui.add_space(adjust);
            contents(ui);
        });
    });
    ui.spacing_mut().item_spacing.y = spacing;
}

#[derive(Default)]
pub(crate) struct Rows {
    index: usize,
}

impl Rows {
    /// The first column is fixed. The remaining two can merge for a longer
    /// setting, e.g. the list of playback modes or the signal path.
    pub(crate) fn full(&mut self, ui: &mut Ui) -> Rect {
        let height = if self.index == 0 {
            table::HEADER
        } else {
            table::height(self.index - 1)
        };
        self.index += 1;
        let colour = if self.index.is_multiple_of(3) {
            theme::RULE
        } else {
            theme::RULE_SOFT
        };
        ruled_band(ui, height, colour)
    }

    pub(crate) fn row(&mut self, ui: &mut Ui, name: &str) -> Rect {
        let row = self.full(ui);
        label(ui, row, name)
    }
}

pub(crate) fn label(ui: &mut Ui, row: Rect, name: &str) -> Rect {
    let divider = name_divider(row);
    pages::vline(
        ui.painter(),
        divider,
        row.top(),
        row.bottom(),
        theme::RULE_SOFT,
    );
    first_column_text(ui, row.with_max_x(divider), name, theme::LABEL);
    row.with_min_x(divider)
}

pub(crate) fn first_column_text(ui: &mut Ui, cell: Rect, name: &str, colour: Color32) {
    paint_text(
        ui,
        cell,
        name,
        pages::FIRST_COLUMN_INSET,
        colour,
        FontId::proportional(11.5),
    );
}

/// Where the column of names ends in a pane, a window or a dialog.
pub(crate) fn name_divider(row: Rect) -> f32 {
    row.left() + (row.width() * 0.38).round().min(160.)
}

pub(crate) fn cut(ui: &Ui, cell: Rect, width: f32) -> [Rect; 2] {
    at(ui, cell, cell.left() + width)
}

pub(crate) fn at(ui: &Ui, cell: Rect, x: f32) -> [Rect; 2] {
    let x = x.clamp(cell.left(), cell.right().max(cell.left()));
    pages::vline(ui.painter(), x, cell.top(), cell.bottom(), theme::RULE_SOFT);
    [cell.with_max_x(x), cell.with_min_x(x)]
}

pub(crate) fn text(ui: &mut Ui, cell: Rect, label: &str, colour: Color32) -> egui::Response {
    let inset = if cell.width() < 80. { 5. } else { 10. };
    paint_text(ui, cell, label, inset, colour, FontId::proportional(11.5))
}

#[cfg(video_export)]
pub(crate) fn reading(ui: &mut Ui, cell: Rect, label: &str) {
    paint_text(ui, cell, label, 10., theme::TEXT, FontId::monospace(11.5));
}

fn paint_text(
    ui: &mut Ui,
    cell: Rect,
    label: &str,
    inset: f32,
    colour: Color32,
    font: FontId,
) -> egui::Response {
    let painter = ui.painter_at(cell);
    let mut job = egui::text::LayoutJob::simple(
        label.to_owned(),
        font,
        colour,
        (cell.width() - inset - inset.min(8.)).max(1.),
    );
    job.wrap.max_rows = if cell.height() < 34. {
        1
    } else if cell.height() < 56. {
        2
    } else {
        3
    };
    let galley = painter.layout_job(job);
    let elided = galley.elided;
    let pos = pos2(cell.left() + inset, text_top(cell, &galley));
    painter.galley(pos, galley, colour);
    ui.skip_ahead_auto_ids(1);
    let response = ui.interact(cell, ui.next_auto_id().with("setting"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
    if elided {
        response.on_hover_text(label)
    } else {
        response
    }
}

/// The mono digits and the UI font have different ascents. Centre the
/// visible glyphs so a reading and the note beside it share a centre line.
pub(crate) fn text_top(cell: Rect, galley: &egui::Galley) -> f32 {
    let bounds = if galley.mesh_bounds.is_positive() {
        galley.mesh_bounds
    } else {
        galley.rect
    };
    cell.center().y - bounds.center().y
}

/// The same for a line beside another one. It goes by a full-height glyph and
/// not by its own letters, so that names with and without descenders share a
/// baseline.
pub(crate) fn line_top(painter: &egui::Painter, cell: Rect, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let full = painter.layout_no_wrap("国".to_owned(), font, theme::TEXT);
    text_top(cell, &full)
}

/// A band consumes its full pitch, including the bottom rule.
fn allocate(ui: &mut Ui, height: f32) -> Rect {
    ui.spacing_mut().item_spacing.y = 0.;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    rect
}

pub(crate) fn band(ui: &mut Ui, height: f32) -> Rect {
    ruled_band(ui, height, theme::RULE)
}

pub(crate) fn ruled_band(ui: &mut Ui, height: f32, colour: Color32) -> Rect {
    let rect = allocate(ui, height);
    pages::hline(
        ui.painter(),
        rect.left(),
        rect.right(),
        rect.bottom(),
        colour,
    );
    rect
}

pub(crate) fn tail(ui: &Ui, cell: Rect, width: f32) -> [Rect; 2] {
    cut(ui, cell, (cell.width() - width).max(0.))
}

pub(crate) fn part(cell: Rect, index: usize, count: usize) -> Rect {
    let n = f32::from(u16::try_from(count).expect("short control group"));
    let i = f32::from(u16::try_from(index).expect("short control group"));
    let boundary = |i: f32| cell.left() + (i * cell.width() / n).round();
    cell.with_min_x(boundary(i))
        .with_max_x(if index + 1 == count {
            cell.right()
        } else {
            boundary(i + 1.)
        })
}

pub(crate) fn child(ui: &mut Ui, rect: Rect) -> Ui {
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    inner.set_clip_rect(rect.intersect(ui.clip_rect()));
    inner.spacing_mut().item_spacing.y = 0.;
    inner
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    Primary,
    Danger,
    Choice(bool),
}

/// The hit area reaches the cell boundaries. Leave the table's own
/// right and bottom rules intact when painting hover and selection.
pub(crate) fn action(
    ui: &mut Ui,
    cell: Rect,
    label: &str,
    style: Style,
    enabled: bool,
) -> egui::Response {
    let mut inner = child(ui, cell);
    if !enabled {
        inner.disable();
    }
    let enabled = inner.is_enabled();
    let response = inner.interact(cell, inner.next_auto_id(), Sense::click());
    response.widget_info(|| match style {
        Style::Choice(selected) => {
            egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, label)
        }
        _ => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label),
    });
    let r = cell
        .with_max_x(cell.right() - 1.)
        .with_max_y(cell.bottom() - 1.);
    let hover = enabled && (response.hovered() || response.has_focus());
    let (fill, ink, underline) = match style {
        Style::Choice(true) => (theme::ACCENT_SOFT, theme::ACCENT_TEXT, Some(theme::ACCENT)),
        Style::Primary if hover => (theme::ACCENT, theme::SURFACE, None),
        Style::Primary => (theme::ACCENT_SOFT, theme::ACCENT_TEXT, None),
        Style::Danger if hover => (ui_kit::WARNING_SOFT, theme::WARNING, None),
        _ if hover => (theme::HOVER, theme::ACCENT_TEXT, None),
        _ => (theme::SURFACE, theme::TEXT_SECONDARY, None),
    };
    let painter = inner.painter();
    painter.rect_filled(r, 0., fill);
    if let Some(colour) = underline {
        painter.rect_filled(r.with_min_y(r.bottom() - 2.), 0., colour);
    }
    let mut job = egui::text::LayoutJob::simple(
        label.to_owned(),
        FontId::proportional(11.5),
        ink,
        (r.width() - 8.).max(1.),
    );
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let galley = painter.layout_job(job);
    let elided = galley.elided;
    painter.galley(pos2(r.center().x, text_top(r, &galley)), galley, ink);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if elided {
        response.on_hover_text(label)
    } else {
        response
    }
}

struct MenuLabel {
    inset: f32,
    /// What the label leaves for its insets and the arrow.
    space: f32,
    /// From the arrow's centre to the line behind it.
    arrow: f32,
    font: f32,
}

/// A narrow trigger sets its label smaller and closer to the line.
fn menu_label(cell: Rect) -> MenuLabel {
    if cell.width() < 110. {
        MenuLabel {
            inset: 5.,
            space: 22.,
            arrow: 9.,
            font: 10.5,
        }
    } else {
        MenuLabel {
            inset: 10.,
            space: 32.,
            arrow: 13.,
            font: 11.5,
        }
    }
}

pub(crate) fn menu(
    ui: &mut Ui,
    cell: Rect,
    id: &'static str,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let mut inner = child(ui, cell);
    if !enabled {
        inner.disable();
    }
    let response = inner.interact(cell, inner.next_auto_id().with(id), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, inner.is_enabled(), label)
    });
    inner.painter().rect_filled(
        cell.shrink2(vec2(0.5, 0.5)),
        0.,
        if response.hovered() {
            theme::HOVER
        } else {
            theme::STAGE
        },
    );
    let MenuLabel {
        inset,
        space,
        arrow,
        font,
    } = menu_label(cell);
    shell::text(
        inner.painter(),
        pos2(cell.left() + inset, cell.center().y),
        cell.width() - space,
        label,
        FontId::proportional(font),
        theme::TEXT,
    );
    if enabled {
        let centre = pos2(cell.right() - arrow, cell.center().y);
        ui_kit::menu::arrow_down(inner.painter(), centre);
    }
    response.on_hover_text(label)
}

/// A `menu` that fills its cell, and what it opens between the cell's lines.
pub(crate) fn dropdown<R>(
    ui: &mut Ui,
    cell: Rect,
    id: &'static str,
    label: &str,
    enabled: bool,
    contents: impl FnOnce(&mut Ui) -> R,
) -> (egui::Response, Option<R>) {
    let trigger = menu(ui, cell, id, label, enabled);
    let shown = enabled
        .then(|| {
            ui_kit::menu::show_in(&trigger, ui_kit::menu::ruled(cell), |ui| {
                // The rows start where the trigger's label does.
                ui.spacing_mut().button_padding.x = menu_label(cell).inset;
                contents(ui)
            })
        })
        .flatten();
    (trigger, shown)
}

pub(crate) fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    cell: Rect,
    id: &'static str,
    value: &mut T,
    options: &[(T, String)],
    enabled: bool,
) -> bool {
    let before = *value;
    let mut inner = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(cell));
    let fit = options.iter().enumerate().all(|(i, (_, label))| {
        let available = part(cell, i, options.len()).width() - 9.;
        let galley = inner.painter().layout(
            label.clone(),
            FontId::proportional(11.5),
            theme::TEXT,
            available.max(1.),
        );
        galley.rows.len() <= 2 && galley.size().y <= cell.height() + 1. && available >= 30.
    });
    if fit {
        for (i, (option, label)) in options.iter().enumerate() {
            let r = part(cell, i, options.len());
            if i > 0 {
                pages::vline(
                    ui.painter(),
                    r.left(),
                    r.top(),
                    r.bottom(),
                    theme::RULE_SOFT,
                );
            }
            if action(
                &mut inner,
                r,
                label,
                Style::Choice(*option == *value),
                enabled,
            )
            .clicked()
            {
                *value = *option;
            }
        }
    } else {
        let label = options
            .iter()
            .find(|(v, _)| v == value)
            .map_or("—", |(_, name)| name.as_str());
        dropdown(&mut inner, cell, id, label, enabled, |ui| {
            ui_kit::menu::values(ui, value, options.iter().cloned());
        });
    }
    *value != before
}

/// The same as a box of its own beside boxed buttons, like the search page's.
pub(crate) fn filter_box(
    ui: &mut Ui,
    field: Rect,
    query: &mut String,
    hint: &str,
    count: Option<&str>,
) {
    let edge = egui::Stroke::new(1., theme::RULE);
    ui.painter()
        .rect(field, 0., theme::SURFACE, edge, egui::StrokeKind::Inside);
    let icon = pos2(field.left() + 16., field.center().y);
    shell::paint_icon(ui.painter(), icon, shell::Icon::Search, theme::LABEL);
    let mut inner = field.shrink2(vec2(29., 1.));
    // Reserve room for the count and clear button before the editor lays out
    // and scrolls its text. On very narrow fields the query takes priority.
    let count = count.and_then(|text| {
        let galley =
            ui.painter()
                .layout_no_wrap(text.to_owned(), FontId::proportional(11.), theme::LABEL);
        let end = field.right() - 34. - galley.size().x - 10.;
        if end < inner.left() + 48. {
            return None;
        }
        inner.max.x = end;
        Some(galley)
    });
    // egui centres the line by its box. Set it level with the icon and with
    // the names beside the field.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let font = ui.style().override_font_id.clone().unwrap_or(font);
    let size = font.size;
    let galley = ui
        .painter()
        .layout_no_wrap("0".to_owned(), font, theme::TEXT);
    let shift = line_top(ui.painter(), inner, size) - inner.center().y + galley.size().y / 2.;
    let response = child(ui, inner).put(
        inner.translate(vec2(0., shift)),
        egui::TextEdit::singleline(query)
            .id_salt("filter-input")
            .frame(egui::Frame::NONE)
            .hint_text(hint)
            .vertical_align(egui::Align::Center),
    );
    if let Some(count) = count {
        let right = field.right() - if query.is_empty() { 10. } else { 34. };
        let at = pos2(right - count.size().x, line_top(ui.painter(), field, 11.));
        ui.painter().galley(at, count, theme::LABEL);
    }
    if query.is_empty() {
        return;
    }
    let clear = ui.interact(
        field.with_min_x(field.right() - 28.),
        ui.id().with("filter-clear"),
        Sense::click(),
    );
    clear.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr::common_clear())
    });
    let ink = if clear.hovered() {
        theme::ACCENT_TEXT
    } else {
        theme::LABEL
    };
    shell::paint_icon(ui.painter(), clear.rect.center(), shell::Icon::Close, ink);
    if clear.on_hover_text(tr::common_clear()).clicked() {
        query.clear();
        response.request_focus();
    }
}
