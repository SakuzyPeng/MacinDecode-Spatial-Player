//! Menus on the library grid (design A). A row is half a navigation cell.
//! Hover, selection and rules run from edge to edge, and a label starts where
//! the trigger above it starts its own. The border of a menu is not a second
//! line beside those around its trigger: it lies on them.
use super::{NAV_CELL_HEIGHT, WARNING_SOFT};
use crate::theme;
use eframe::egui::{
    self, Color32, FontId, Galley, InnerResponse, Popup, PopupCloseBehavior, Rect, RectAlign,
    Response, ScrollArea, Sense, Stroke, Style, Ui, UiBuilder, WidgetInfo, WidgetType,
    containers::menu::{MenuState, SubMenu, menu_style},
    pos2, vec2,
};
use std::sync::Arc;

pub const ROW: f32 = NAV_CELL_HEIGHT / 2.;
/// A trigger's label is inset 10 pt (`settings_rows::menu`), one of which is
/// the menu's own border. Rows read it from the style, so that the menu of a
/// narrower trigger can set its own.
const INSET: f32 = 9.;
const FONT: f32 = 11.5;
const SMALL: f32 = 11.;
/// From a trigger's right edge to the centre of its arrow.
const ARROW: f32 = 13.;
/// Half the transport at the default window size; two points are the border.
const CONTEXT_WIDTH: f32 = 163.;
const MAX_LABEL: f32 = 340.;

/// The lines around a cell of a ruled table. Its right and lower rules are its
/// own last point; the left and upper ones end where it starts.
pub fn ruled(cell: Rect) -> Rect {
    Rect::from_min_max(cell.min - vec2(1., 1.), cell.max)
}

/// The same where the column lines are centred on their coordinate, as in the
/// library and on the stage.
pub fn columns(cell: Rect) -> Rect {
    Rect::from_min_max(cell.min - vec2(0.5, 1.), cell.max + vec2(0.5, 0.))
}

fn style(style: &mut Style) {
    menu_style(style);
    flush(style);
    style.spacing.button_padding.x = INSET;
}

/// The contents reach the border and rule themselves.
fn flush(style: &mut Style) {
    style.spacing.menu_margin = egui::Margin::ZERO;
    style.spacing.item_spacing.y = 0.;
}

fn inset(ui: &Ui) -> f32 {
    ui.spacing().button_padding.x
}

/// Whether the keys of this pass are for a menu: one that is open, or one
/// that was drawn earlier in the pass and has closed on them.
pub fn has_keys(ctx: &egui::Context) -> bool {
    Popup::is_any_open(ctx) || ctx.any_popup_open()
}

/// The menu of a boxed trigger, at least as wide as the trigger.
pub fn show<R>(trigger: &Response, contents: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    aligned(trigger, trigger.rect, RectAlign::BOTTOM_START, contents)
}

/// The same for a trigger at the right end of its toolbar: the menu keeps to
/// the trigger's right edge.
pub fn show_end<R>(trigger: &Response, contents: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    aligned(trigger, trigger.rect, RectAlign::BOTTOM_END, contents)
}

/// The same for a trigger that fills a cell, between the cell's `lines`.
pub fn show_in<R>(
    trigger: &Response,
    lines: Rect,
    contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    aligned(trigger, lines, RectAlign::BOTTOM_START, contents)
}

fn aligned<R>(
    trigger: &Response,
    lines: Rect,
    align: RectAlign,
    contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    // The trigger's label counts from its cell, which starts after the line.
    let line = (trigger.rect.left() - lines.left()).clamp(0., 1.);
    popup(trigger, lines, align)
        .show(|ui| {
            ui.set_min_width(lines.width() - 2.);
            ui.spacing_mut().button_padding.x = INSET + line;
            contents(ui)
        })
        .map(|shown| shown.inner)
}

fn popup<'a>(trigger: &Response, lines: Rect, align: RectAlign) -> Popup<'a> {
    let mut anchor = trigger.clone();
    anchor.rect = lines;
    anchor.interact_rect = lines;
    // One point back over the line it meets, above the trigger or below it.
    Popup::menu(&anchor).align(align).gap(-1.).style(style)
}

/// Controls rather than a list, `width` points between the borders. They keep
/// the frames that egui takes from the rows of a menu. It stays open until a
/// click outside.
pub fn panel<R>(trigger: &Response, width: f32, contents: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    popup(trigger, trigger.rect, RectAlign::BOTTOM_START)
        .style(flush)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(width);
            contents(ui)
        })
        .map(|shown| shown.inner)
}

/// The menu of a right click.
pub fn context<R>(response: &Response, contents: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    Popup::context_menu(response)
        .style(style)
        .show(|ui| {
            ui.set_min_width(CONTEXT_WIDTH);
            contents(ui)
        })
        .map(|shown| shown.inner)
}

/// Rows that scroll once they are higher than `height`.
pub fn scroll<R>(ui: &mut Ui, height: f32, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ScrollArea::vertical()
        .max_height(height)
        .show(ui, contents)
        .inner
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Action,
    Danger,
    Choice(bool),
    Parent { open: bool },
}

pub fn item(ui: &mut Ui, label: &str) -> Response {
    row(ui, label, Kind::Action, true)
}

pub fn item_enabled(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    row(ui, label, Kind::Action, enabled)
}

/// An action that deletes something.
pub fn danger(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    row(ui, label, Kind::Danger, enabled)
}

/// One of several values, or a view that is on.
pub fn choice(ui: &mut Ui, label: &str, selected: bool) -> Response {
    row(ui, label, Kind::Choice(selected), true)
}

pub fn choice_enabled(ui: &mut Ui, label: &str, selected: bool, enabled: bool) -> Response {
    row(ui, label, Kind::Choice(selected), enabled)
}

/// Several values of one setting, the current one marked. Reports a change.
pub fn values<T: PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: impl IntoIterator<Item = (T, String)>,
) -> bool {
    let mut changed = false;
    for (value, name) in options {
        if choice(ui, &name, *current == value).clicked() {
            changed |= *current != value;
            *current = value;
            ui.close();
        }
    }
    changed
}

/// A file to act on: what it is over where it is. The path keeps every
/// character, over as many lines as it needs.
pub fn file(ui: &mut Ui, title: &str, path: &str, enabled: bool) -> Response {
    let title_line = line(ui, title, FONT, theme::TEXT);
    let path_lines = wrapped(ui, path, theme::LABEL);
    #[allow(clippy::cast_precision_loss, reason = "a few lines")]
    let more = (path_lines.rows.len().max(1) - 1) as f32 * SMALL * 1.45;
    let width = title_line.size().x.max(path_lines.size().x) + 2. * inset(ui);
    let size = vec2(width, (2. * ROW + more).ceil());
    let (inner, rect, response) = cell(ui, size, title, Kind::Action, enabled);
    // The two baselines of a file's row in the tables.
    let x = rect.left() + inset(ui);
    let first = rect.top() + 18.5 - title_line.size().y / 2.;
    let below = rect.top() + 39.5 + more / 2. - path_lines.size().y / 2.;
    inner
        .painter()
        .galley(pos2(x, first), title_line, theme::TEXT);
    inner
        .painter()
        .galley(pos2(x, below), path_lines, theme::LABEL);
    response
}

/// A row that opens another menu beside it.
pub fn sub<R>(ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let id = SubMenu::id_from_widget_id(ui.next_auto_id());
    let open = MenuState::from_ui(ui, |state, _| state.open_item == Some(id));
    let mut response = row(ui, label, Kind::Parent { open }, true);
    // egui leaves a gap of its own; let the two frames share a border on
    // whichever side the menu opens.
    response.interact_rect = response.interact_rect.shrink2(vec2(3., 0.));
    SubMenu::new()
        .show(ui, &response, |ui| {
            ui.set_min_width(CONTEXT_WIDTH);
            contents(ui)
        })
        .map(|InnerResponse { inner, .. }| inner)
}

/// The rule between two groups.
pub fn rule(ui: &mut Ui) {
    let (_, rect) = ui.allocate_space(vec2(0., 1.));
    ui.painter().rect_filled(rect, 0., theme::RULE_SOFT);
}

/// What the menu acts on, above its rows.
pub fn heading(ui: &mut Ui, label: &str) {
    let rect = band(ui, label, theme::LABEL);
    let rule = rect.with_min_y(rect.bottom() - 1.);
    ui.painter().rect_filled(rule, 0., theme::RULE_SOFT);
}

/// What its rows depend on, below them.
pub fn note(ui: &mut Ui, label: &str) {
    below(ui, label, theme::LABEL);
}

/// What is wrong, below its rows and above what puts it right.
pub fn warning(ui: &mut Ui, label: &str) {
    below(ui, label, theme::WARNING);
}

fn below(ui: &mut Ui, label: &str, ink: Color32) {
    let rect = band(ui, label, ink);
    let rule = rect.with_max_y(rect.top() + 1.);
    ui.painter().rect_filled(rule, 0., theme::RULE_SOFT);
}

/// Text on the side colour: half a cell for one line, a quarter more for each
/// further one.
fn band(ui: &mut Ui, label: &str, ink: Color32) -> Rect {
    let galley = wrapped(ui, label, ink);
    #[allow(clippy::cast_precision_loss, reason = "a few lines")]
    let lines = galley.rows.len().max(1) as f32;
    let height = ((lines + 1.) * ROW / 2.).ceil();
    let (_, rect) = ui.allocate_space(vec2(galley.size().x + 2. * inset(ui), height));
    ui.painter().rect_filled(rect, 0., theme::SIDE);
    let at = pos2(
        rect.left() + inset(ui),
        rect.center().y - galley.size().y / 2.,
    );
    ui.painter().galley(at, galley, ink);
    rect
}

fn line(ui: &Ui, text: &str, size: f32, ink: Color32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(FontId::proportional(size), ink),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(MAX_LABEL);
    ui.painter().layout_job(job)
}

fn wrapped(ui: &Ui, text: &str, ink: Color32) -> Arc<Galley> {
    let font = FontId::proportional(SMALL);
    ui.painter().layout(text.to_owned(), font, ink, MAX_LABEL)
}

/// The space of one row, filled for its state. The contents go on the
/// returned `Ui`, which is greyed out with the row.
fn cell(
    ui: &mut Ui,
    size: egui::Vec2,
    label: &str,
    kind: Kind,
    enabled: bool,
) -> (Ui, Rect, Response) {
    // Whole points, for both edges of the menu to meet the lines beside it.
    let (id, rect) = ui.allocate_space(vec2(size.x.ceil(), size.y));
    let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
    if !enabled {
        inner.disable();
    }
    let enabled = inner.is_enabled();
    let response = inner.interact(rect, id, Sense::click());
    response.widget_info(|| match kind {
        Kind::Choice(selected) => {
            WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, label)
        }
        _ => WidgetInfo::labeled(WidgetType::Button, enabled, label),
    });
    let lit = enabled
        && (response.hovered() || response.has_focus() || kind == Kind::Parent { open: true });
    let painter = inner.painter();
    match kind {
        Kind::Choice(true) => {
            painter.rect_filled(rect, 0., theme::ACCENT_SOFT);
            painter.rect_filled(rect.with_max_x(rect.left() + 2.), 0., theme::ACCENT);
        }
        Kind::Danger if lit => {
            painter.rect_filled(rect, 0., WARNING_SOFT);
        }
        _ if lit => {
            painter.rect_filled(rect, 0., theme::HOVER);
        }
        _ => {}
    }
    (inner, rect, response)
}

fn row(ui: &mut Ui, label: &str, kind: Kind, enabled: bool) -> Response {
    let ink = match kind {
        Kind::Danger => theme::WARNING,
        Kind::Choice(true) => theme::ACCENT_TEXT,
        _ => theme::TEXT,
    };
    let galley = line(ui, label, FONT, ink);
    // The same inset on both sides, so that a menu of short words is as wide
    // as the column it hangs from.
    let tail = if matches!(kind, Kind::Parent { .. }) {
        2. * ARROW + 6.
    } else {
        inset(ui)
    };
    let size = vec2(inset(ui) + galley.size().x + tail, ROW);
    let (inner, rect, response) = cell(ui, size, label, kind, enabled);
    let elided = galley.elided;
    let at = pos2(
        rect.left() + inset(ui),
        rect.center().y - galley.size().y / 2.,
    );
    inner.painter().galley(at, galley, ink);
    if matches!(kind, Kind::Parent { .. }) {
        arrow_right(inner.painter(), pos2(rect.right() - ARROW, rect.center().y));
    }
    if elided {
        response.on_hover_text(label)
    } else {
        response
    }
}

fn arrow_right(painter: &egui::Painter, centre: egui::Pos2) {
    arrow(painter, [(-2., -4.), (2., 0.), (-2., 4.)], centre);
}

/// The arrow of every trigger that opens a menu.
pub fn arrow_down(painter: &egui::Painter, centre: egui::Pos2) {
    arrow(painter, [(-4., -2.), (4., -2.), (0., 2.)], centre);
}

fn arrow(painter: &egui::Painter, corners: [(f32, f32); 3], centre: egui::Pos2) {
    painter.add(egui::Shape::convex_polygon(
        corners.map(|(x, y)| centre + vec2(x, y)).to_vec(),
        theme::LABEL,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_kit::tests::{cut_labels, label_box, painted_frame_at, window};

    const SIZE: egui::Vec2 = egui::vec2(400., 300.);

    /// Clicks `clicks` one after another and returns the pass after the last.
    fn passes(clicks: &[egui::Pos2], mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        // A frame that is still fading in has other colours and places.
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let mut time = 0.;
        let mut pass = |events| {
            time += 0.4;
            let input = egui::RawInput {
                time: Some(time),
                events,
                ..window(SIZE, 2.)
            };
            let mut output = ctx.run_ui(input, &mut draw);
            output.textures_delta.clear();
            output
        };
        let mut last = pass(vec![]);
        for &pos in clicks {
            for pressed in [true, false] {
                pass(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            // The first pass of a popup only measures it.
            pass(vec![]);
            last = pass(vec![]);
        }
        last
    }

    fn trigger(ui: &mut Ui, cell: Rect) -> Response {
        ui.interact(cell, ui.id().with("trigger"), Sense::click())
    }

    /// The border is one line with those around the trigger, not a second one
    /// beside them, whichever way the menu opens.
    #[test]
    fn a_menu_lies_on_the_lines_around_its_trigger_above_it_or_below() {
        for (top, below) in [(40., true), (250., false)] {
            let cell = Rect::from_min_size(pos2(40., top), vec2(120., 39.));
            for lines in [cell, ruled(cell), columns(cell)] {
                let output = passes(&[cell.center()], |ui| {
                    let trigger = trigger(ui, cell);
                    show_in(&trigger, lines, |ui| {
                        for name in ["One", "Two", "Three"] {
                            item(ui, name);
                        }
                    });
                });
                let label = label_box(&output, "Two");
                let frame = painted_frame_at(&output, label.center());
                assert_eq!(frame.x_range(), lines.x_range(), "{below}");
                assert!((frame.height() - 3. * ROW - 2.).abs() < 0.01, "{frame:?}");
                let overlap = if below {
                    lines.bottom() - frame.top()
                } else {
                    frame.bottom() - lines.top()
                };
                assert!((overlap - 1.).abs() < 0.01, "{frame:?} on {lines:?}");
                // The label starts where the trigger's own does.
                assert!((label.left() - cell.left() - 10.).abs() < 0.01);
            }
        }
    }

    #[test]
    fn a_menu_at_the_end_of_a_toolbar_keeps_to_its_right_edge() {
        let cell = Rect::from_min_size(pos2(360., 40.), vec2(30., 30.));
        let output = passes(&[cell.center()], |ui| {
            let trigger = trigger(ui, cell);
            show_end(&trigger, |ui| item(ui, "Playback diagnostics"));
        });
        let label = label_box(&output, "Playback diagnostics");
        let frame = painted_frame_at(&output, label.center());
        assert!((frame.right() - cell.right()).abs() < 0.01, "{frame:?}");
        assert!(frame.width() > cell.width());
    }

    #[test]
    fn a_value_is_taken_once_and_closes_its_menu_and_a_refused_one_is_not() {
        let cell = Rect::from_min_size(pos2(40., 40.), vec2(120., 39.));
        let mut value = 1;
        let mut changes = 0;
        let row = |index: f32| pos2(60., 40. + 38. + (index + 0.5) * ROW);
        let mut draw = |ui: &mut Ui| {
            let trigger = trigger(ui, cell);
            show_in(&trigger, ruled(cell), |ui| {
                let options = [1, 2].map(|value| (value, format!("Value {value}")));
                changes += u32::from(values(ui, &mut value, options));
                if choice_enabled(ui, "Unavailable", false, false).clicked() {
                    value = 9;
                }
            });
        };
        let output = passes(&[cell.center(), row(1.)], &mut draw);
        let open = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Value 1"));
        assert!(!open, "the menu stayed open");
        passes(&[cell.center(), row(2.)], &mut draw);
        assert_eq!((value, changes), (2, 1));
    }

    #[test]
    fn a_file_keeps_its_whole_path_and_a_long_name_only_its_start() {
        let cell = Rect::from_min_size(pos2(10., 10.), vec2(120., 30.));
        let path = "/Volumes/Music/Deluxe Edition 2023/".repeat(4) + "01 Song.m4a";
        let long = "A playlist with a name that no menu has the room for ".repeat(3);
        let output = passes(&[cell.center()], |ui| {
            let trigger = trigger(ui, cell);
            show(&trigger, |ui| {
                file(ui, "AC-4   16 objects", &path, true);
                item(ui, &long);
            });
        });
        assert_eq!(cut_labels(&output), [long.as_str()]);
        let path = label_box(&output, &path);
        assert!(path.height() > 2. * SMALL, "{path:?}");
        assert!(label_box(&output, "AC-4   16 objects").bottom() <= path.top());
        assert!(path.bottom() < label_box(&output, &long).top());
    }
}
