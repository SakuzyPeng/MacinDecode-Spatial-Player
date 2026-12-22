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
    job.wrap.max_rows = 1;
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

pub(crate) fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> egui::Response {
    let (mut caption, body) = row(ui, label);
    let old = *on;
    settings_rows::boolean(ui, body, on);
    if *on != old {
        caption.mark_changed();
    }
    caption
}

pub(crate) fn slider(ui: &mut Ui, label: &str, slider: egui::Slider<'_>) -> egui::Response {
    let (caption, body) = row(ui, label);
    inline(ui, body.shrink2(vec2(9., 0.)), |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 78.).max(60.);
        ui.add(ui_kit::slider(slider)).labelled_by(caption.id)
    })
}
