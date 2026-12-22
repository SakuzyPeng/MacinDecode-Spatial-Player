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
