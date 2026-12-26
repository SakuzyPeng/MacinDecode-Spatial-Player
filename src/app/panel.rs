//! Compact segmented tabs used by the stage and its inspectors.
use super::{egui, settings_rows, theme};
use egui::{FontId, Rect, Sense, Stroke, StrokeKind, pos2};

pub(super) fn tab(
    ui: &mut egui::Ui,
    slot: Rect,
    caption: &str,
    name: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let rect = Rect::from_center_size(slot.center(), egui::vec2(slot.width(), 30.));
    let response = ui.interact(
        rect,
        ui.id().with(("panel-tab", name)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, name)
    });
    let (fill, ink) = if !enabled {
        (theme::SIDE, theme::MUTED)
    } else if selected {
        (theme::ACCENT_SOFT, theme::ACCENT_TEXT)
    } else if response.hovered() || response.has_focus() {
        (theme::HOVER, theme::ACCENT_TEXT)
    } else {
        (theme::SURFACE, theme::TEXT_SECONDARY)
    };
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        0.,
        fill,
        Stroke::new(1., theme::RULE),
        StrokeKind::Inside,
    );
    let width = rect.width() - 4.;
    let mut font = FontId::proportional(11.);
    if painter
        .layout_no_wrap(caption.to_owned(), font.clone(), ink)
        .size()
        .x
        > width
    {
        font.size = 9.5;
    }
    let mut job = egui::text::LayoutJob::simple(caption.to_owned(), font, ink, width);
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let g = painter.layout_job(job);
    painter.galley(
        pos2(rect.center().x, settings_rows::text_top(rect, &g)),
        g,
        ink,
    );
    let response = response.on_hover_text(name);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

use super::{pages, shell};
use crate::ui_kit;
use egui::{Align, Layout, Ui, vec2};

/// Both inspectors keep the tab strip centred. The labels below it end
/// exactly at its left edge, including in a narrower export window.
pub(crate) fn label_width(width: f32) -> f32 {
    ((width - 30.) / 3.).ceil().max(84.)
}

pub(super) fn header<T: Copy + PartialEq>(
    ui: &mut Ui,
    area: Rect,
    title: &str,
    active: &mut T,
    tabs: &[(T, String); 3],
) -> Rect {
    let band = area.with_max_y(area.top() + shell::TOP_BAND);
    let side = label_width(area.width());
    let group = band.shrink2(vec2(side, 0.));
    ui.painter().rect_filled(band, 0., theme::BACKGROUND);
    pages::hline(
        ui.painter(),
        band.left(),
        band.right(),
        band.bottom(),
        theme::RULE,
    );
    let name = band.with_max_x(group.left());
    settings_rows::text(ui, name, title, theme::TEXT);
    for (i, (value, label)) in tabs.iter().enumerate() {
        let slot = settings_rows::part(group, i, tabs.len());
        if tab(ui, slot, label, label, *active == *value, true).clicked() {
            *active = *value;
            ui.ctx().request_repaint();
        }
    }
    band.with_min_x(group.right())
}

pub(crate) fn line(ui: &mut Ui) -> Rect {
    settings_rows::ruled_band(ui, 40., theme::RULE_SOFT)
}

pub(crate) fn section(ui: &mut Ui, title: &str) {
    let rect = settings_rows::band(ui, 32.);
    ui.painter()
        .rect_filled(rect.with_max_y(rect.bottom() - 1.), 0., theme::SIDE);
    settings_rows::text(ui, rect, &title.to_uppercase(), theme::LABEL);
}

pub(crate) fn row(ui: &mut Ui, label: &str) -> (egui::Response, Rect) {
    let rect = line(ui);
    let [title, body] = settings_rows::cut(ui, rect, label_width(rect.width()));
    (
        settings_rows::text(ui, title, label, theme::TEXT_SECONDARY),
        body,
    )
}

pub(crate) fn inline<R>(ui: &mut Ui, cell: Rect, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = settings_rows::child(ui, cell);
    ui_kit::compact_controls(&mut child);
    child
        .with_layout(Layout::left_to_right(Align::Center), contents)
        .inner
}

pub(crate) fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    current: &mut T,
    options: &[(T, String)],
) -> bool {
    let (_, body) = row(ui, label);
    settings_rows::choices(ui, body, "panel-choice", current, options, true)
}

/// On or off, under a name.
pub(crate) struct Switch<'a> {
    pub name: &'a str,
    pub on: &'a mut bool,
    pub enabled: bool,
}

impl<'a> Switch<'a> {
    const SIZE: f32 = 11.5;

    pub(crate) fn new(name: &'a str, on: &'a mut bool) -> Self {
        Self {
            name,
            on,
            enabled: true,
        }
    }

    /// The room for the name and, at the end of `area`, the switch.
    fn places(area: Rect) -> [Rect; 2] {
        let area = area.shrink2(vec2(10., 0.));
        let switch = egui::Align2::RIGHT_CENTER.anchor_size(area.right_center(), vec2(40., 22.));
        [area.with_max_x(switch.left() - 8.), switch]
    }

    /// Whether `area` has room for the whole name.
    fn fits(&self, ui: &Ui, area: Rect) -> bool {
        let font = FontId::proportional(Self::SIZE);
        let name = self.name.to_owned();
        let text = ui.painter().layout_no_wrap(name, font, theme::TEXT);
        text.size().x <= Self::places(area)[0].width()
    }

    /// Anywhere in `area` turns it.
    fn show(self, ui: &mut Ui, area: Rect) -> egui::Response {
        let mut inner = settings_rows::child(ui, area);
        if !self.enabled {
            inner.disable();
        }
        let ui = &mut inner;
        let [name, switch] = Self::places(area);
        let painter = ui.painter();
        let top = settings_rows::line_top(painter, area, Self::SIZE);
        let mut job = egui::text::LayoutJob::simple_singleline(
            self.name.to_owned(),
            FontId::proportional(Self::SIZE),
            theme::TEXT_SECONDARY,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(name.width());
        let text = painter.layout_job(job);
        painter.galley(pos2(name.left(), top), text, theme::TEXT_SECONDARY);
        let id = ui.id().with(("toggle", self.name));
        let mut response = ui.interact(area, id, Sense::click());
        if response.clicked() {
            *self.on = !*self.on;
            response.mark_changed();
        }
        let (enabled, on) = (ui.is_enabled(), *self.on);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, self.name)
        });
        ui_kit::paint_switch(ui, switch, on, &response);
        if enabled {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

/// A name and, at the other end of its row, a sliding switch. No line divides
/// the two, so the row stays open and a long name has room.
pub(crate) fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> egui::Response {
    let row = line(ui);
    Switch::new(label, on).show(ui, row)
}

/// Two switches that belong together, each in half of a row. Where a name
/// would not keep to one line there, each has a row of its own.
pub(crate) fn toggles(ui: &mut Ui, pair: [Switch<'_>; 2]) -> [egui::Response; 2] {
    let row = line(ui);
    let halves = [0, 1].map(|i| settings_rows::part(row, i, 2));
    let [first, second] = pair;
    if !first.fits(ui, halves[0]) || !second.fits(ui, halves[1]) {
        let first = first.show(ui, row);
        let below = line(ui);
        return [first, second.show(ui, below)];
    }
    // The first switch is nearer to the second name than to its own. The short
    // rule of the tool groups keeps them apart without making cells of them.
    let (x, y) = (halves[1].left(), row.center().y);
    pages::vline(ui.painter(), x, y - 8., y + 8., theme::RULE);
    [first.show(ui, halves[0]), second.show(ui, halves[1])]
}

pub(crate) fn slider(ui: &mut Ui, label: &str, slider: egui::Slider<'_>) -> egui::Response {
    let (caption, body) = row(ui, label);
    inline(ui, body.shrink2(vec2(9., 0.)), |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 78.).max(60.);
        ui.add(ui_kit::slider(slider)).labelled_by(caption.id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, tr, with_language};
    use crate::ui_kit::tests::{boxes, cut_labels, label_box, rules_at};

    /// The narrowest export card, both lyric panels and the widest inspector.
    const WIDTHS: [f32; 3] = [276., 367., 430.];

    fn pass(
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
        draw: impl FnMut(&mut Ui),
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 200.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, draw);
        output.textures_delta.clear();
        output
    }

    fn click(ctx: &egui::Context, width: f32, pos: egui::Pos2, mut draw: impl FnMut(&mut Ui)) {
        // A press is matched against the rows of the last pass.
        pass(ctx, width, vec![], &mut draw);
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            pass(ctx, width, events, &mut draw);
        }
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        ctx
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// One switch at the end of `area`, its knob on the side of the value and
    /// its name on one line before it.
    fn check(page: &egui::FullOutput, area: Rect, name: &str, on: bool) {
        let found = boxes(page, area, 22.);
        let [switch] = found[..] else {
            panic!("{name}: {found:?}");
        };
        assert!(near(switch.right(), area.right() - 10.), "{switch:?}");
        assert!(near(switch.width(), 40.), "{switch:?}");
        assert!(near(switch.center().y, area.center().y), "{switch:?}");
        let text = label_box(page, name);
        assert!(near(text.left(), area.left() + 10.), "{name} {text:?}");
        assert!(text.right() < switch.left() && text.height() < 20.);
        let fill = if on { theme::ACCENT } else { theme::MUTED };
        let knob = page
            .shapes
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Rect(r) if r.fill == fill && switch.contains_rect(r.rect) => {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("knob");
        let gap = if on {
            switch.right() - knob.right()
        } else {
            knob.left() - switch.left()
        };
        assert!(near(gap, 3.), "{on} {knob:?} in {switch:?}");
    }

    #[test]
    fn a_switch_ends_an_undivided_row_that_turns_anywhere() {
        for language in Language::ALL {
            with_language(language, || {
                // The longest name there is.
                let name = tr::export_normalize();
                for width in WIDTHS {
                    let ctx = context();
                    let row = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 40.));
                    let mut on = false;
                    for x in [20., width / 2., width - 30.] {
                        let page = pass(&ctx, width, vec![], |ui| {
                            toggle(ui, &name, &mut on);
                        });
                        check(&page, row, &name, on);
                        assert!(cut_labels(&page).is_empty());
                        assert!(rules_at(&page, row.center().y).is_empty());
                        let (before, mut changes) = (on, 0);
                        click(&ctx, width, pos2(x, 20.), |ui| {
                            changes += u32::from(toggle(ui, &name, &mut on).changed());
                        });
                        assert_eq!((on, changes), (!before, 1), "{x}");
                    }
                }
            });
        }
    }

    /// Draw the pair, `second` enabled or not, and count the changes.
    fn pair(
        ui: &mut Ui,
        names: &[String; 2],
        on: &mut [bool; 2],
        second: bool,
        changes: &mut [u32; 2],
    ) {
        let [a, b] = on;
        let second = Switch {
            enabled: second,
            ..Switch::new(&names[1], b)
        };
        let shown = toggles(ui, [Switch::new(&names[0], a), second]);
        for (count, response) in changes.iter_mut().zip(shown) {
            *count += u32::from(response.changed());
        }
    }

    #[test]
    fn two_switches_share_a_row_only_where_both_names_fit() {
        for language in Language::ALL {
            with_language(language, || {
                let pairs = [
                    [tr::lyrics_album_cover(), tr::lyrics_cover_on_screen()],
                    [tr::lyrics_pixel_arrow(), tr::lyrics_dim_distant()],
                    [tr::export_hud(), tr::export_room()],
                    [tr::lyrics_hide_objects(), tr::lyrics_fade_over_lyrics()],
                    [tr::export_include_hptf(), tr::export_normalize()],
                ];
                let long = language != Language::English;
                for (names, side_by_side) in pairs.iter().zip([true, true, true, long, false]) {
                    // The width of both lyric panels.
                    assert_eq!(check_pair(names, 367.), side_by_side, "{names:?}");
                    for width in WIDTHS {
                        check_pair(names, width);
                    }
                }
            });
        }
    }

    /// Where the two went, after checking them there.
    fn check_pair(names: &[String; 2], width: f32) -> bool {
        let ctx = context();
        let mut on = [true, false];
        let mut none = [0; 2];
        let page = pass(&ctx, width, vec![], |ui| {
            pair(ui, names, &mut on, true, &mut none);
        });
        assert!(cut_labels(&page).is_empty(), "{names:?} {width}");
        let row = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 40.));
        let together = boxes(&page, row, 22.).len() == 2;
        let areas = if together {
            let middle = (width / 2.).round();
            // A short rule: at the names' height, and clear of the lines.
            assert_eq!(rules_at(&page, 20.), [middle]);
            assert!(rules_at(&page, 5.).is_empty() && rules_at(&page, 34.).is_empty());
            let [first, second] = names.each_ref().map(|name| label_box(&page, name));
            assert!(near(first.top(), second.top()), "{first:?} {second:?}");
            [row.with_max_x(middle), row.with_min_x(middle)]
        } else {
            [row, row.translate(vec2(0., 40.))]
        };
        for i in [0, 1] {
            check(&page, areas[i], &names[i], on[i]);
        }
        for (i, area) in areas.into_iter().enumerate() {
            // egui looks 5 pt around a press for something to turn.
            for x in [area.left() + 6., area.center().x, area.right() - 6.] {
                for enabled in [true, false] {
                    let (before, mut changes) = (on, [0; 2]);
                    click(&ctx, width, pos2(x, area.center().y), |ui| {
                        pair(ui, names, &mut on, enabled, &mut changes);
                    });
                    let turned: [bool; 2] = std::array::from_fn(|k| k == i && (k == 0 || enabled));
                    assert_eq!(changes, turned.map(u32::from), "{x} {enabled}");
                    assert_eq!(on, std::array::from_fn(|k| before[k] != turned[k]));
                }
            }
        }
        together
    }
}
