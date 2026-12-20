//! Compact view of the same inspection report as the standalone window.
use super::{
    BitstreamAction, DetailTableRow, DetailsFilterState, InspectionSnapshot, InspectionState,
    SelectedSource, collect_details, draw_cell_label, draw_details_error, draw_section_row, egui,
    theme, tr, ui_kit, value_colour,
};
use egui::{Align2, FontId, RichText, Sense, Stroke, pos2, vec2};
use std::time::Duration;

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
    let changed = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let width = ui.available_width() - 102. - ui.spacing().item_spacing.x;
                let search = ui.add_sized(
                    [width, 28.],
                    egui::TextEdit::singleline(&mut filter.query)
                        .hint_text(tr::stage_filter_fields())
                        .id(filter_id.with("text")),
                );
                let button = report_id.with("copy-report");
                let label = if copied(ui, button) {
                    tr::stage_copied()
                } else {
                    tr::bitstream_copy_report()
                };
                if ui
                    .add_sized([102., 28.], egui::Button::new(label))
                    .clicked()
                {
                    copy(ui, button, &snapshot.full_text);
                }
                search.changed()
            })
            .inner
        })
        .inner;
    ui_kit::hairline(ui);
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
    scroll.show_rows(ui, ROW, rows.len(), |ui, range| {
        for i in range {
            match &rows[i] {
                DetailTableRow::Section {
                    title,
                    state_id,
                    default_open,
                    open,
                    depth,
                } => {
                    draw_section_row(ui, title, *state_id, *default_open, *open, *depth, ROW);
                }
                DetailTableRow::Field {
                    label,
                    value,
                    depth,
                    tone,
                    ..
                } => {
                    let id = report_id.with((i, label, value));
                    draw_field(ui, id, label, value, *depth, *tone);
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
) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if response.clicked() {
        copy(ui, id, value);
    }
    let done = copied(ui, id);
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
            pos2(rect.right() - 12., rect.center().y),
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
    let cell = rect
        .with_min_x(rect.left() + 12. + 6. * f32::from(depth))
        .with_max_x(rect.right() - if show_copy { 62. } else { 14. });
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
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1., theme::RULE_SOFT),
    );
}

fn copy(ui: &mut egui::Ui, id: egui::Id, text: &str) {
    ui.ctx().copy_text(text.to_owned());
    let until = ui.input(|i| i.time) + 1.5;
    ui.data_mut(|d| d.insert_temp(ui.id().with("copied"), (id, until)));
    ui.ctx().request_repaint();
}

fn copied(ui: &egui::Ui, id: egui::Id) -> bool {
    let feedback = ui.data(|d| d.get_temp::<(egui::Id, f64)>(ui.id().with("copied")));
    if let Some((last, until)) = feedback
        && last == id
        && let remaining = until - ui.input(|i| i.time)
        && remaining > 0.
    {
        ui.request_repaint_after(Duration::from_secs_f64(remaining));
        return true;
    }
    false
}
