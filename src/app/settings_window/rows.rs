//! Settings and search share the library grid. Start the cycle at the
//! header, even on a page whose first row is a control.
use super::super::{pages, shell, theme};
use crate::{
    i18n::tr,
    ui_kit::{self, table},
};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

/// Absolute column positions in the settings pane, including the toolbar.
/// Split nested rows at these positions rather than sizing them from the
/// space left by a neighbouring button, preview or slider.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Columns {
    pub name_end: f32,
    pub control_mid: f32,
    pub control_end: f32,
    pub actions_start: f32,
    pub actions_mid: f32,
}

impl Columns {
    pub(crate) fn new(pane: Rect) -> Self {
        const NAME: f32 = 160.;
        const CONTROL: f32 = 300.;
        const ACTIONS: f32 = 200.;
        // Leave a flexible gap for the current file or contextual text. On
        // narrow panes shrink both groups together, rounding their halves
        // once so the two buttons always meet exactly at the same place.
        const DETAIL: f32 = 80.;
        let name_end = pane.left() + NAME.min((pane.width() * 0.38).round());
        let scale = ((pane.right() - name_end) / (CONTROL + ACTIONS + DETAIL)).clamp(0., 1.);
        let half_control = (CONTROL * scale / 2.).round();
        let half_actions = (ACTIONS * scale / 2.).round();
        Self {
            name_end,
            control_mid: name_end + half_control,
            control_end: name_end + 2. * half_control,
            actions_start: pane.right() - 2. * half_actions,
            actions_mid: pane.right() - half_actions,
        }
    }

    pub(crate) fn actions(self, ui: &Ui, cell: Rect) -> [Rect; 3] {
        let [body, buttons] = at(ui, cell, self.actions_start);
        let [first, second] = at(ui, buttons, self.actions_mid);
        [body, first, second]
    }
}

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
        let name = Columns::new(pane).name_end;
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
        let [value, detail] = at(ui, cell, Columns::new(row).control_mid);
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

pub(crate) fn name_divider(row: Rect) -> f32 {
    Columns::new(row).name_end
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
    at(ui, cell, Columns::new(ui.max_rect()).control_end)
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

pub(crate) fn thirds(ui: &Ui, cell: Rect) -> [Rect; 3] {
    let [first, rest] = cut(ui, cell, (cell.width() / 3.).round());
    let [second, third] = cut(ui, rest, (rest.width() / 2.).round());
    [first, second, third]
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
    /// Switches distinguish the selected value from a mode or a tab.
    Switch {
        on: bool,
        selected: bool,
    },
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
        Style::Choice(selected) | Style::Switch { selected, .. } => {
            egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, label)
        }
        _ => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label),
    });
    let r = cell
        .with_max_x(cell.right() - 1.)
        .with_max_y(cell.bottom() - 1.);
    let hover = enabled && (response.hovered() || response.has_focus());
    let (fill, ink, underline) = match style {
        Style::Switch {
            on: true,
            selected: true,
        } => (
            ui_kit::SUCCESS_SOFT,
            ui_kit::SUCCESS_TEXT,
            Some(theme::SUCCESS),
        ),
        Style::Switch {
            on: false,
            selected: true,
        } => (theme::PRESSED, theme::TEXT_SECONDARY, Some(theme::MUTED)),
        Style::Switch {
            selected: false, ..
        } => (
            if hover { theme::HOVER } else { theme::SURFACE },
            theme::TEXT,
            None,
        ),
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

pub(crate) fn boolean(ui: &mut Ui, cell: Rect, on: &mut bool) {
    switch(
        ui,
        cell,
        on,
        [(false, tr::common_off()), (true, tr::common_on())],
        true,
    );
}

/// Labels may appear in either order, e.g. Apply / Bypass for `HpTF`.
pub(crate) fn switch(
    ui: &mut Ui,
    cell: Rect,
    on: &mut bool,
    options: [(bool, String); 2],
    enabled: bool,
) {
    let mut inner = child(ui, cell);
    let cells = cut(&inner, cell, (cell.width() / 2.).round());
    let current = *on;
    for ((value, label), rect) in options.into_iter().zip(cells) {
        let style = Style::Switch {
            on: value,
            selected: current == value,
        };
        if action(&mut inner, rect, &label, style, enabled).clicked() {
            *on = value;
        }
    }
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

/// The same as a box of its own beside boxed buttons, like the search page's.
pub(crate) fn filter_box(ui: &mut Ui, field: Rect, query: &mut String, hint: &str) {
    let edge = egui::Stroke::new(1., theme::RULE);
    ui.painter()
        .rect(field, 0., theme::SURFACE, edge, egui::StrokeKind::Inside);
    let icon = pos2(field.left() + 16., field.center().y);
    shell::paint_icon(ui.painter(), icon, shell::Icon::Search, theme::LABEL);
    let inner = field.shrink2(vec2(29., 1.));
    let response = child(ui, inner).put(
        inner,
        egui::TextEdit::singleline(query)
            .id_salt("filter-input")
            .frame(egui::Frame::NONE)
            .hint_text(hint)
            .vertical_align(egui::Align::Center),
    );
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

/// Keep the drag editor at a stable width as signs and digits change.
pub(crate) fn adjust(
    ui: &mut Ui,
    cells: [Rect; 2],
    value: &mut f32,
    limit: f32,
    suffix: &str,
    precision: usize,
    enabled: bool,
) -> bool {
    let [rail, number] = cells;
    let mut inner = child(ui, rail.union(number));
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
    let width = (number.width() - 4.).max(1.);
    let rect = Rect::from_center_size(
        number.center(),
        vec2(
            if suffix == "°" {
                width.min(84.)
            } else {
                width
            },
            32.,
        ),
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_colours_follow_the_value_in_either_order_and_modes_keep_the_accent() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for mut on in [true, false] {
                let cells = band(ui, 39.);
                boolean(ui, cells, &mut on);
            }
            for mut apply in [true, false] {
                let cells = band(ui, 39.);
                switch(
                    ui,
                    cells,
                    &mut apply,
                    [
                        (true, tr::hptf_apply()),
                        (false, tr::settings_headphones_bypass()),
                    ],
                    true,
                );
            }
            let mode = band(ui, 39.);
            action(ui, mode, "5.1", Style::Choice(true), true);
        });
        output.textures_delta.clear();
        let green = (ui_kit::SUCCESS_SOFT, ui_kit::SUCCESS_TEXT, theme::SUCCESS);
        let muted = (theme::PRESSED, theme::TEXT_SECONDARY, theme::MUTED);
        let orange = (theme::ACCENT_SOFT, theme::ACCENT_TEXT, theme::ACCENT);
        let cases = [
            (tr::common_on(), green),
            (tr::common_off(), muted),
            (tr::hptf_apply(), green),
            (tr::settings_headphones_bypass(), muted),
            ("5.1".to_owned(), orange),
        ];
        for (i, (label, (fill, ink, line))) in (0u8..).zip(cases) {
            let y = f32::from(i) * 39.;
            let background = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Rect(r) if r.fill == fill && (r.rect.top() - y).abs() < 0.01 => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("selected background");
            let underline = background.with_min_y(background.bottom() - 2.);
            assert!(
                output.shapes.iter().any(|item| {
                    matches!(&item.shape,egui::Shape::Rect(r) if r.fill==line && r.rect==underline)
                }),
                "{label}"
            );
            assert!(output.shapes.iter().any(|item| {
                matches!(&item.shape,egui::Shape::Text(t)
                    if t.galley.job.text==label && background.contains(t.visual_bounding_rect().center())
                        && t.galley.job.sections[0].format.color==ink)
            }),"{label}");
        }
    }
}
