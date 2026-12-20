//! Settings and search share the library grid. Start the cycle at the
//! header, even on a page whose first row is a control.
use super::super::{pages, shell, theme};
use crate::ui_kit::table;
use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

const NAME_WIDTH: f32 = 160.;

#[derive(Default)]
pub(in crate::app) struct Rows {
    index: usize,
}

impl Rows {
    /// The first column is fixed. The remaining two can merge for a longer
    /// setting, e.g. the list of playback modes or the signal path.
    pub(in crate::app) fn row(&mut self, ui: &mut Ui, name: &str) -> Rect {
        let height = if self.index == 0 {
            table::HEADER
        } else {
            table::height(self.index - 1)
        };
        self.index += 1;
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let divider = name_divider(row);
        let colour = if self.index.is_multiple_of(3) {
            theme::RULE
        } else {
            theme::RULE_SOFT
        };
        pages::hline(ui.painter(), row.left(), row.right(), row.bottom(), colour);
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
}

pub(super) fn name_divider(row: Rect) -> f32 {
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

pub(in crate::app) fn split(ui: &Ui, cell: Rect) -> [Rect; 2] {
    // Leave space for the configuration action even in the smallest window.
    // On wide monitors keep details close to their values.
    let width = (cell.width() * 0.56)
        .round()
        .clamp(210., 340.)
        .min((cell.width() - 112.).max(cell.width() / 2.));
    let x = cell.left() + width;
    pages::vline(ui.painter(), x, cell.top(), cell.bottom(), theme::RULE_SOFT);
    [cell.with_max_x(x), cell.with_min_x(x)]
}

pub(in crate::app) fn text(
    ui: &mut Ui,
    cell: Rect,
    label: &str,
    colour: Color32,
) -> egui::Response {
    paint_text(ui, cell, label, 10., colour, FontId::proportional(11.5))
}

#[cfg(macinrender_output)]
pub(in crate::app) fn reading(ui: &mut Ui, cell: Rect, label: &str) {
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
    job.wrap.max_rows = 2;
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
pub(super) fn text_top(cell: Rect, galley: &egui::Galley) -> f32 {
    let bounds = if galley.mesh_bounds.is_positive() {
        galley.mesh_bounds
    } else {
        galley.rect
    };
    cell.center().y - bounds.center().y
}

/// Use the same segmented buttons as the library toolbar. When even the
/// compact group would overflow, expose every option in one flat menu.
pub(in crate::app) fn choices<T: Copy + Eq>(
    ui: &mut Ui,
    cell: Rect,
    id: &'static str,
    value: &mut T,
    options: &[(T, String)],
    enabled: bool,
) -> bool {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(cell));
    child.set_clip_rect(cell.intersect(ui.clip_rect()));
    if !enabled {
        child.disable();
    }
    let chosen = options.iter().position(|(option, _)| option == value);
    let labels: Vec<_> = options.iter().map(|(_, label)| label.clone()).collect();
    let width = |padding| {
        labels
            .iter()
            .map(|label| pages::button_width(&child, label) - 24. + padding)
            .sum::<f32>()
    };
    let room = cell.width() - 20.;
    let before = *value;
    if let Some(padding) = [20., 12.]
        .into_iter()
        .find(|padding| width(*padding) <= room)
    {
        let origin = pos2(cell.left() + 10., cell.center().y - 15.);
        let (_, clicked) = pages::tool_group_padded(
            &mut child,
            origin,
            &labels,
            chosen.unwrap_or(usize::MAX),
            padding,
        );
        if let Some(index) = clicked {
            *value = options[index].0;
        }
    } else {
        let label = chosen.map_or("—", |i| labels[i].as_str());
        let response =
            shell::choice_cell(&mut child, cell, id, label, enabled).on_hover_text(label);
        if enabled {
            egui::Popup::menu(&response).show(|ui| {
                for (option, name) in options {
                    ui.selectable_value(value, *option, name);
                }
            });
        }
    }
    *value != before
}
