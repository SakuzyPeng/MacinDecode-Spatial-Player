//! Settings and search share the library grid. Start the cycle at the
//! header, even on a page whose first row is a control.
use super::super::{pages, shell, theme};
use crate::{i18n::tr, ui_kit::table};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

const NAME_WIDTH: f32 = 160.;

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
        let row = allocate(ui, height);
        let colour = if self.index.is_multiple_of(3) {
            theme::RULE
        } else {
            theme::RULE_SOFT
        };
        pages::hline(ui.painter(), row.left(), row.right(), row.bottom(), colour);
        row
    }

    pub(crate) fn row(&mut self, ui: &mut Ui, name: &str) -> Rect {
        let row = self.full(ui);
        label(ui, row, name)
    }

    pub(crate) fn toggle(
        &mut self,
        ui: &mut Ui,
        label: &str,
        on: &mut bool,
        note: &str,
    ) -> egui::Response {
        let row = self.full(ui);
        let cell = self::label(ui, row, label);
        let response = ui.interact(
            row.with_max_x(cell.left()),
            ui.next_auto_id().with("switch-label"),
            Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, label)
        });
        if response.clicked() {
            *on = !*on;
        }
        let [value, detail] = cut(ui, cell, 180_f32.min(cell.width() * 0.44));
        boolean(ui, value, on);
        text(ui, detail, note, theme::TEXT_SECONDARY)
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
    let label = row.with_max_x(divider);
    paint_text(
        ui,
        label,
        name,
        pages::FIRST_COLUMN_INSET,
        theme::LABEL,
        FontId::proportional(11.5),
    );
    row.with_min_x(divider)
}

pub(crate) fn name_divider(row: Rect) -> f32 {
    row.left() + NAME_WIDTH.min(row.width() * 0.38)
}

/// Keep the table's column rules running down to the playback bar when
/// there are no more settings below it.
#[cfg(not(windows_spatial_output))]
pub(super) fn finish(ui: &Ui) {
    let rest = ui.available_rect_before_wrap().intersect(ui.clip_rect());
    if rest.is_positive() {
        let x = name_divider(rest);
        pages::vline(ui.painter(), x, rest.top(), rest.bottom(), theme::RULE_SOFT);
        split(ui, rest.with_min_x(x));
    }
}

pub(crate) fn split(ui: &Ui, cell: Rect) -> [Rect; 2] {
    let width = (cell.width() - 232.).max(cell.width() * 0.51).min(300.);
    cut(ui, cell, width)
}

pub(crate) fn cut(ui: &Ui, cell: Rect, width: f32) -> [Rect; 2] {
    let width = width.clamp(0., cell.width().max(0.));
    let x = cell.left() + width;
    pages::vline(ui.painter(), x, cell.top(), cell.bottom(), theme::RULE_SOFT);
    [cell.with_max_x(x), cell.with_min_x(x)]
}

pub(crate) fn text(ui: &mut Ui, cell: Rect, label: &str, colour: Color32) -> egui::Response {
    paint_text(ui, cell, label, 10., colour, FontId::proportional(11.5))
}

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
        (cell.width() - inset - 8.).max(1.),
    );
    job.wrap.max_rows = if cell.height() < 34. { 1 } else { 2 };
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

/// A band consumes its full pitch, including the bottom rule.
fn allocate(ui: &mut Ui, height: f32) -> Rect {
    ui.spacing_mut().item_spacing.y = 0.;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    rect
}

pub(crate) fn band(ui: &mut Ui, height: f32) -> Rect {
    let rect = allocate(ui, height);
    pages::hline(
        ui.painter(),
        rect.left(),
        rect.right(),
        rect.bottom(),
        theme::RULE,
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
    let selected = style == Style::Choice(true);
    response.widget_info(|| match style {
        Style::Choice(on) => {
            egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, label)
        }
        _ => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label),
    });
    let r = cell
        .with_max_x(cell.right() - 1.)
        .with_max_y(cell.bottom() - 1.);
    let hover = enabled && (response.hovered() || response.has_focus());
    let (fill, ink) = match style {
        Style::Primary if hover => (theme::ACCENT, theme::SURFACE),
        Style::Primary | Style::Choice(true) => (theme::ACCENT_SOFT, theme::ACCENT_TEXT),
        Style::Danger if hover => (crate::ui_kit::WARNING_SOFT, theme::WARNING),
        _ if hover => (theme::HOVER, theme::ACCENT_TEXT),
        _ => (theme::SURFACE, theme::TEXT_SECONDARY),
    };
    let painter = inner.painter();
    painter.rect_filled(r, 0., fill);
    if selected {
        painter.rect_filled(r.with_min_y(r.bottom() - 2.), 0., theme::ACCENT);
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

pub(crate) fn list_item(
    ui: &mut Ui,
    cell: Rect,
    name: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let mut inner = child(ui, cell);
    if !enabled {
        inner.disable();
    }
    let response = inner.interact(cell, inner.next_auto_id(), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, inner.is_enabled(), selected, name)
    });
    let r = cell.with_max_y(cell.bottom() - 1.);
    if selected || response.hovered() || response.has_focus() {
        inner.painter().rect_filled(
            r,
            0.,
            if selected {
                theme::ACCENT_SOFT
            } else {
                theme::HOVER
            },
        );
    }
    if selected {
        inner
            .painter()
            .rect_filled(r.with_max_x(r.left() + 2.), 0., theme::ACCENT);
    }
    if inner.is_enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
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
    shell::text(
        inner.painter(),
        pos2(cell.left() + 10., cell.center().y),
        cell.width() - 32.,
        label,
        FontId::proportional(11.5),
        theme::TEXT,
    );
    if enabled {
        let centre = pos2(cell.right() - 13., cell.center().y);
        inner.painter().add(egui::Shape::convex_polygon(
            vec![
                centre + vec2(-4., -2.),
                centre + vec2(4., -2.),
                centre + vec2(0., 2.),
            ],
            theme::LABEL,
            egui::Stroke::NONE,
        ));
    }
    response.on_hover_text(label)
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
        let response = menu(&mut inner, cell, id, label, enabled);
        if enabled {
            egui::Popup::menu(&response).show(|ui| {
                for (option, name) in options {
                    if ui.selectable_value(value, *option, name).clicked() {
                        ui.close();
                    }
                }
            });
        }
    }
    *value != before
}

pub(crate) fn boolean(ui: &mut Ui, cell: Rect, on: &mut bool) {
    let mut inner = child(ui, cell);
    choices(
        &mut inner,
        cell,
        "boolean",
        on,
        &[(false, tr::common_off()), (true, tr::common_on())],
        true,
    );
}

pub(crate) fn filter(ui: &mut Ui, cell: Rect, query: &mut String, hint: &str) {
    let input = if query.is_empty() {
        cell
    } else {
        let [input, clear] = tail(ui, cell, 55.);
        if action(ui, clear, &tr::common_clear(), Style::Plain, true).clicked() {
            query.clear();
        }
        input
    };
    let mut inner = child(ui, input);
    inner.put(
        input.shrink2(vec2(8., 1.)),
        egui::TextEdit::singleline(query)
            .id_salt("filter-input")
            .frame(egui::Frame::NONE)
            .hint_text(hint)
            .vertical_align(egui::Align::Center),
    );
}

/// Keep the drag editor at a stable width as signs and digits change.
pub(crate) fn adjust(
    ui: &mut Ui,
    cell: Rect,
    value: &mut f32,
    limit: f32,
    suffix: &str,
    precision: usize,
    enabled: bool,
) -> bool {
    let [rail, number] = tail(ui, cell, if suffix == "°" { 88. } else { 100. });
    let mut inner = child(ui, cell);
    if !enabled {
        inner.disable();
    }
    let mut changed = false;
    if rail.width() > 36. {
        let mut track = child(&mut inner, rail.shrink2(vec2(10., 0.)));
        track.spacing_mut().slider_width = track.available_width();
        changed = track
            .horizontal_centered(|ui| {
                ui.add(crate::ui_kit::slider(
                    egui::Slider::new(value, -limit..=limit)
                        .show_value(false)
                        .fixed_decimals(precision),
                ))
            })
            .inner
            .changed();
    }
    let rect = Rect::from_center_size(number.center(), vec2(number.width() - 4., 32.));
    let mut editor = child(&mut inner, rect);
    editor.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
    editor.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    changed
        | editor
            .add_sized(
                rect.size(),
                egui::DragValue::new(value)
                    .range(-limit..=limit)
                    .suffix(suffix)
                    .speed(if suffix == "°" {
                        0.5
                    } else if precision == 1 {
                        0.1
                    } else {
                        0.01
                    })
                    .fixed_decimals(precision),
            )
            .changed()
}
