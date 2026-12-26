//! Compact view of the same inspection report as the standalone window.
use super::{
    BitstreamAction, DetailTableRow, DetailsFilterState, InspectionSnapshot, InspectionState,
    SelectedSource, collect_details, draw_cell_label, draw_details_error, draw_section_row, egui,
    theme, tr, ui_kit, value_colour,
};
use crate::app::{PANE_INSET, PaneRows, pane_band, pane_copy, settings_rows};
use egui::{Align2, FontId, RichText, Sense, Stroke, pos2, vec2};

const ROW: f32 = 38.;

pub fn draw_sidebar(
    ui: &mut egui::Ui,
    source: &SelectedSource,
    state: Option<&InspectionState>,
) -> Option<BitstreamAction> {
    ui_kit::compact_controls(ui);
    match state {
        Some(InspectionState::Ready(snapshot)) => report(ui, source, snapshot),
        Some(InspectionState::Failed(error)) => {
            return egui::ScrollArea::vertical()
                .id_salt("inspection-error")
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(10.)
                        .show(ui, |ui| draw_details_error(ui, error))
                        .inner
                })
                .inner;
        }
        Some(InspectionState::Pending) | None => {
            ui.centered_and_justified(|ui| ui.label(tr::bitstream_inspecting()));
        }
    }
    None
}

fn report(ui: &mut egui::Ui, source: &SelectedSource, snapshot: &InspectionSnapshot) {
    let filter_id = ui.make_persistent_id("sidebar-filter");
    let mut filter = ui
        .data(|d| d.get_temp::<DetailsFilterState>(filter_id))
        .unwrap_or_default();
    let report_id = ui.make_persistent_id(source.path());
    ui.spacing_mut().item_spacing.y = 0.;
    let (field, button) = pane_band(ui);
    let before = filter.query.clone();
    let hint = tr::stage_filter_fields();
    settings_rows::filter_box(ui, field, &mut filter.query, &hint, None);
    let changed = filter.query != before;
    let id = report_id.with("copy-report");
    pane_copy(ui, button, id, || snapshot.full_text.clone());
    let rows = collect_details(ui.ctx(), &snapshot.report, &filter, None, Some(ui.id()));
    if changed {
        ui.data_mut(|d| d.insert_temp(filter_id, filter));
    }
    if rows.is_empty() {
        ui.centered_and_justified(|ui| ui.label(tr::bitstream_no_match()));
        return;
    }
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(report_id)
        .auto_shrink([false, false])
        .animated(false);
    if changed {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    // The whole row toggles its section or copies its value, including clicks
    // directly on its text.
    ui.style_mut().interaction.selectable_labels = false;
    let grid = PaneRows::new(ui.available_rect_before_wrap(), ROW, rows.len());
    scroll.show_viewport(ui, |ui, viewport| {
        for (slot, i) in grid.visible(ui, viewport).enumerate() {
            let height = grid.height(ui, slot);
            match &rows[i] {
                DetailTableRow::Section {
                    title,
                    state_id,
                    default_open,
                    open,
                    depth,
                } => {
                    draw_section_row(ui, title, *state_id, *default_open, *open, *depth, height);
                }
                DetailTableRow::Field {
                    label,
                    value,
                    depth,
                    tone,
                    ..
                } => {
                    let id = report_id.with((i, label, value));
                    draw_field(ui, id, label, value, *depth, *tone, height);
                }
            }
        }
    });
}

fn draw_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    value: &str,
    depth: u8,
    tone: super::ValueTone,
    height: f32,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if response.clicked() {
        ui_kit::copy(ui, id, value.to_owned());
    }
    let done = ui_kit::copied(ui, id);
    let show_copy = response.hovered() || done;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} {label}", tr::bitstream_copy_value()),
        )
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{label}\n{value}"));
    if show_copy {
        ui.painter().rect_filled(rect, 0., theme::HOVER);
        ui.painter().text(
            pos2(rect.right() - PANE_INSET, rect.center().y),
            Align2::RIGHT_CENTER,
            if done {
                tr::stage_copied()
            } else {
                tr::bitstream_copy_value()
            },
            FontId::proportional(11.),
            theme::ACCENT_TEXT,
        );
    }
    let cell = egui::Rect::from_center_size(rect.center(), vec2(rect.width(), ROW))
        .with_min_x(rect.left() + PANE_INSET + 6. * f32::from(depth))
        .with_max_x(rect.right() - if show_copy { 62. } else { PANE_INSET });
    draw_cell_label(
        ui,
        cell.with_max_y(rect.center().y),
        RichText::new(label).size(10.5).color(theme::LABEL),
    );
    draw_cell_label(
        ui,
        cell.with_min_y(rect.center().y - 2.),
        RichText::new(value)
            .monospace()
            .size(11.5)
            .color(value_colour(tone)),
    );
    ui.painter().line_segment(
        [
            rect.left_bottom() - vec2(0., 0.5),
            rect.right_bottom() - vec2(0., 0.5),
        ],
        Stroke::new(1., theme::RULE_SOFT),
    );
}
