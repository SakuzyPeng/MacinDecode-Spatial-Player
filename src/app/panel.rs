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

/// On or off: a name and, at the other end of its row, a sliding switch. No
/// line divides the two, so the row stays open and a long name has room.
/// Anywhere on the row turns it.
pub(crate) fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> egui::Response {
    let row = line(ui);
    let end = row.right_center() - vec2(10., 0.);
    let switch = egui::Align2::RIGHT_CENTER.anchor_size(end, vec2(40., 22.));
    let name = row.with_max_x(switch.left());
    settings_rows::text(ui, name, label, theme::TEXT_SECONDARY);
    let mut response = ui.interact(row, ui.id().with(("toggle", label)), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, label)
    });
    ui_kit::paint_switch(ui, switch, *on, &response);
    if ui.is_enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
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

    fn draw(
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
        names: &[String; 3],
        on: &mut [bool; 3],
        enabled: bool,
    ) -> (egui::FullOutput, [bool; 3]) {
        let mut changed = [false; 3];
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 200.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            if !enabled {
                ui.disable();
            }
            for ((name, on), changed) in names.iter().zip(on.iter_mut()).zip(&mut changed) {
                *changed = toggle(ui, name, on).changed();
            }
        });
        output.textures_delta.clear();
        (output, changed)
    }

    #[test]
    fn a_switch_ends_an_undivided_row_that_turns_anywhere() {
        for language in Language::ALL {
            with_language(language, || {
                // The narrowest export card, the quick panel and the dock.
                for width in [276., 312., 367.] {
                    check_switches(width);
                }
            });
        }
    }

    fn check_switches(width: f32) {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        // The longest names there are.
        let names = [
            tr::lyrics_fade_over_lyrics(),
            tr::export_normalize(),
            tr::export_include_hptf(),
        ];
        let mut on = [true, false, true];
        let (page, _) = draw(&ctx, width, vec![], &names, &mut on, true);
        assert!(cut_labels(&page).is_empty(), "{width}");
        let rows = [0., 40., 80.].map(|y| Rect::from_min_size(pos2(0., y), vec2(width, 40.)));
        for ((row, name), on) in rows.into_iter().zip(&names).zip(on) {
            let found = boxes(&page, row, 22.);
            let [switch] = found[..] else {
                panic!("{name}: {found:?}");
            };
            assert!((switch.right() - (width - 10.)).abs() < 0.01, "{switch:?}");
            assert!((switch.width() - 40.).abs() < 0.01, "{switch:?}");
            assert!((switch.center().y - row.center().y).abs() < 0.01);
            let text = label_box(&page, name);
            assert!((text.left() - 10.).abs() < 0.01, "{text:?}");
            assert!(text.right() < switch.left() && text.height() < 20.);
            assert!(rules_at(&page, row.center().y).is_empty());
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
            assert!((gap - 3.).abs() < 0.01, "{on} {knob:?} in {switch:?}");
        }
        for (index, row) in rows.into_iter().enumerate() {
            for x in [20., width / 2., width - 30.] {
                for enabled in [true, false] {
                    // A press is matched against the rows of the last pass.
                    draw(&ctx, width, vec![], &names, &mut on, enabled);
                    let before = on;
                    let mut changed = [false; 3];
                    for pressed in [true, false] {
                        let pos = pos2(x, row.center().y);
                        let events = vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ];
                        (_, changed) = draw(&ctx, width, events, &names, &mut on, enabled);
                    }
                    let expected = std::array::from_fn(|i| enabled && i == index);
                    assert_eq!(changed, expected, "{x} {enabled}");
                    let turned: [bool; 3] = std::array::from_fn(|i| on[i] != before[i]);
                    assert_eq!(turned, expected, "{x} {enabled}");
                }
            }
        }
    }
}
