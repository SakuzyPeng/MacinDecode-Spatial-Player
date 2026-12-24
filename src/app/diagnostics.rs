//! Playback diagnostics. The separate window and the stage column read one
//! ordered list, so a reading is never in one of them only.
use super::settings_rows as rows;
use super::{
    Align, Color32, DecodeMetrics, DecoderSnapshot, Layout, OutputPhase, OutputSnapshot, RichText,
    SpatialBackendKind, backend_availability, backend_mode_name, container_label,
    decode_phase_label, egui, output_clock_label, output_phase_label, pages, shell, theme, tr,
    tracking_issue_text, ui_kit,
};
use crate::decoder::TrackingSummary;
use egui::{FontId, Rect, Ui, pos2, vec2};

/// Numbers are set in fixed-width digits, so a live one does not shift.
struct Reading {
    name: String,
    value: String,
    number: bool,
}

fn number(name: String, value: impl std::fmt::Display) -> Reading {
    Reading {
        name,
        value: format!("{value}"),
        number: true,
    }
}

fn word(name: String, value: impl Into<String>) -> Reading {
    Reading {
        name,
        value: value.into(),
        number: false,
    }
}

/// What the content asks of head tracking.
fn tracking_readings(tracking: TrackingSummary) -> [Reading; 3] {
    let TrackingSummary {
        scene_relative,
        head_relative,
        ..
    } = tracking;
    [
        number(
            tr::diag_scene_head(),
            format!("{scene_relative} / {head_relative}"),
        ),
        number(tr::diag_unspecified(), tracking.unspecified),
        number(tr::diag_unsupported(), tracking.unsupported),
    ]
}

fn tracking_issue(tracking: TrackingSummary) -> Option<String> {
    let (element, issue) = tracking.first_issue?;
    Some(tr::diag_issue(element, tracking_issue_text(issue)))
}

/// The session's readings, in the order they follow the signal.
#[allow(
    clippy::too_many_lines,
    reason = "one ordered list, a reading at a time"
)]
fn session_readings(
    backend: SpatialBackendKind,
    decoder: &DecoderSnapshot,
    output: &OutputSnapshot,
) -> Vec<Reading> {
    let metrics = decoder.metrics();
    let modes = SpatialBackendKind::ALL
        .into_iter()
        .filter(|mode| *mode != SpatialBackendKind::Automatic && mode.supported())
        .count();
    vec![
        word(
            tr::diag_container(),
            metrics.map_or_else(tr::diag_not_connected, |v| container_label(v.container())),
        ),
        word(
            tr::diag_decoder_session(),
            decode_phase_label(decoder.phase()),
        ),
        word(
            tr::diag_scene_elements(),
            metrics.map_or_else(
                || "—".to_owned(),
                |v| tr::diag_scene_elements_value(v.lfe_count(), v.object_count()),
            ),
        ),
        number(
            tr::diag_decoded(),
            metrics.map_or_else(
                || "0 / 0".to_owned(),
                |v| {
                    format!(
                        "{} / {}",
                        v.decoded_access_units(),
                        v.decoded_scene_frames()
                    )
                },
            ),
        ),
        number(
            tr::diag_scene_buffer(),
            format!(
                "{} ms",
                metrics.map_or(0, DecodeMetrics::buffered_milliseconds)
            ),
        ),
        word(tr::diag_backend_policy(), backend_mode_name(backend)),
        number(tr::diag_available_modes(), modes),
        word(
            tr::diag_spatial_stream(),
            output_phase_label(output.phase()),
        ),
        word(tr::diag_endpoint(), output.device_label()),
        if backend.resolved() == SpatialBackendKind::WindowsSpatialAudio {
            word(
                tr::diag_dynamic_objects(),
                tr::diag_dynamic_objects_value(
                    output.active_dynamic_objects(),
                    output.max_dynamic_objects(),
                    output.reserved_dynamic_objects(),
                ),
            )
        } else {
            word(
                tr::diag_scene_objects(),
                tr::diag_scene_objects_value(
                    output.active_dynamic_objects(),
                    output.reserved_dynamic_objects(),
                ),
            )
        },
        word(tr::diag_clock(), output_clock_label(output.clock())),
        output.queued_output_frames().map_or_else(
            || word(tr::diag_queued(), tr::diag_not_reported()),
            |frames| number(tr::diag_queued(), frames),
        ),
        number(
            tr::diag_render_updates(),
            format!(
                "{} / {}",
                output.render_updates(),
                output.submitted_frames()
            ),
        ),
        number(
            tr::diag_object_buffers(),
            format!(
                "{} / {}",
                output.object_buffer_submissions(),
                output.position_updates()
            ),
        ),
        number(tr::diag_underruns(), output.underruns()),
    ]
}

/// What the Atmos label assist reported last. A sentence rather than a
/// reading, so both views give it a line of its own.
#[cfg(all(target_os = "macos", macinrender_output))]
fn atmos_assist(output: &OutputSnapshot) -> Option<&str> {
    output.atmos_assist_status()
}

#[cfg(not(all(target_os = "macos", macinrender_output)))]
fn atmos_assist(_output: &OutputSnapshot) -> Option<&str> {
    None
}

/// The window: the state at a glance, then every reading, arranged as the
/// sensor's own diagnostics are.
pub(super) fn draw_window(
    root: &mut Ui,
    backend: SpatialBackendKind,
    decoder: &DecoderSnapshot,
    output: &OutputSnapshot,
    tracking: Option<TrackingSummary>,
) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
        .show(root, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let grid = rows::Readings::new(ui.max_rect());
            summary(ui, grid, decoder, output);
            let mut body = rows::child(ui, ui.available_rect_before_wrap());
            let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
            rows::scroll(&mut body, scroll, |ui| {
                let mut table = rows::Rows::default();
                if let Some(tracking) = tracking {
                    section(ui, &mut table, &tr::diag_content_tracking());
                    for line in tracking_readings(tracking) {
                        reading(ui, &mut table, grid, &line);
                    }
                    if let Some(issue) = tracking_issue(tracking) {
                        paragraph(ui, &issue, theme::WARNING);
                    }
                }
                section(ui, &mut table, &tr::diag_session());
                for line in session_readings(backend, decoder, output) {
                    reading(ui, &mut table, grid, &line);
                }
                if let Some(status) = atmos_assist(output) {
                    let status = format!("{}: {status}", tr::diag_atmos_helper());
                    paragraph(ui, &status, theme::TEXT);
                }
                if let Some(error) = output.error() {
                    paragraph(ui, &tr::diag_error(error), theme::WARNING);
                }
                for note in [backend_availability(backend), tr::diag_independent()] {
                    paragraph(ui, &note, theme::LABEL);
                }
            });
        });
}

fn summary(ui: &mut Ui, grid: rows::Readings, decoder: &DecoderSnapshot, output: &OutputSnapshot) {
    let band = rows::band(ui, shell::TOP_BAND);
    let fill = band.with_max_y(band.bottom() - 1.);
    ui.painter().rect_filled(fill, 0., theme::STAGE);
    let [title, cells @ ..] = grid.cells(ui, band);
    let tone = match output.phase() {
        OutputPhase::Playing => ui_kit::SUCCESS_TEXT,
        OutputPhase::Failed => theme::WARNING,
        _ => theme::TEXT_SECONDARY,
    };
    let phase = output_phase_label(output.phase());
    rows::stacked(ui, title, &tr::diag_title(), &phase, true, tone);
    let metrics = decoder.metrics();
    let dash = || "—".to_owned();
    let strip = [
        (tr::diag_cell_decoder(), decode_phase_label(decoder.phase())),
        (
            tr::metric_objects(),
            metrics.map_or_else(dash, |v| v.object_count().to_string()),
        ),
        (
            tr::metric_buffer(),
            metrics.map_or_else(dash, |v| format!("{} ms", v.buffered_milliseconds())),
        ),
        (tr::diag_underruns(), output.underruns().to_string()),
    ];
    for (cell, (name, value)) in cells.into_iter().zip(strip) {
        rows::stacked(ui, cell, &name, &value, false, theme::TEXT);
    }
}

fn section(ui: &mut Ui, table: &mut rows::Rows, title: &str) {
    let row = table.full(ui);
    let fill = row.with_max_y(row.bottom() - 1.);
    ui.painter().rect_filled(fill, 0., theme::SIDE);
    rows::first_column_text(ui, row, &title.to_uppercase(), theme::LABEL);
}

fn reading(ui: &mut Ui, table: &mut rows::Rows, grid: rows::Readings, line: &Reading) {
    let cell = table.row(ui, &line.name);
    let font = if line.number {
        FontId::monospace(11.5)
    } else {
        FontId::proportional(11.5)
    };
    // A name that joins two readings has a cell for each.
    if line.name.contains(" / ")
        && let Some((first, second)) = line.value.split_once(" / ")
        && !second.contains(" / ")
    {
        for (cell, value) in rows::at(ui, cell, grid.parts[1])
            .into_iter()
            .zip([first, second])
        {
            selectable(ui, cell, value, font.clone());
        }
    } else {
        selectable(ui, cell, &line.value, font);
    }
}

/// A value placed as `rows::text` places one, that can also be copied out.
fn selectable(ui: &mut Ui, cell: Rect, value: &str, font: FontId) {
    let mut job =
        egui::text::LayoutJob::simple(value.to_owned(), font, theme::TEXT, cell.width() - 18.);
    job.wrap.max_rows = 2;
    let galley = ui.painter().layout_job(job);
    let elided = galley.elided;
    let at = pos2(cell.left() + 10., rows::text_top(cell, &galley));
    let place = Rect::from_min_size(at, galley.size());
    let label = egui::Label::new(galley).selectable(true);
    let response = rows::child(ui, place).put(place, label);
    if elided {
        response.on_hover_text(value);
    }
}

/// A sentence across the table: a row for one line, whole half cells for more.
/// An error is never cut short here, and can be copied out.
fn paragraph(ui: &mut Ui, text: &str, ink: Color32) {
    const HALF: f32 = ui_kit::NAV_CELL_HEIGHT / 2.;
    let width = ui.available_width() - 2. * pages::FIRST_COLUMN_INSET;
    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout(text.to_owned(), font, ink, width);
    let height = if galley.rows.len() < 2 {
        ui_kit::table::HEADER
    } else {
        ((galley.size().y + 16.) / HALF).ceil() * HALF
    };
    let row = rows::ruled_band(ui, height, theme::RULE_SOFT);
    let at = pos2(
        row.left() + pages::FIRST_COLUMN_INSET,
        row.center().y - 0.5 - galley.size().y / 2.,
    );
    let place = Rect::from_min_size(at, vec2(width, galley.size().y));
    let label = egui::Label::new(galley).selectable(true);
    rows::child(ui, place).put(place, label.halign(Align::Min));
}

/// The stage column's pane: the same readings as ruled pairs.
pub(super) fn draw_sidebar(
    ui: &mut Ui,
    backend: SpatialBackendKind,
    decoder: &DecoderSnapshot,
    output: &OutputSnapshot,
    tracking: Option<TrackingSummary>,
) {
    egui::ScrollArea::vertical()
        .id_salt("stage-diagnostics")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.;
                    ui_kit::ruled(|| sidebar_rows(ui, backend, decoder, output, tracking));
                });
        });
}

fn sidebar_rows(
    ui: &mut Ui,
    backend: SpatialBackendKind,
    decoder: &DecoderSnapshot,
    output: &OutputSnapshot,
    tracking: Option<TrackingSummary>,
) {
    if let Some(tracking) = tracking {
        sidebar_title(ui, &tr::diag_content_tracking().to_uppercase());
        ui_kit::card(ui, |ui| {
            for line in tracking_readings(tracking) {
                key_value(ui, &line);
            }
            if let Some(issue) = tracking_issue(tracking) {
                ui.colored_label(theme::WARNING, issue);
            }
        });
        ui.add_space(16.0);
    }
    sidebar_title(ui, &tr::diag_session().to_uppercase());
    ui_kit::card(ui, |ui| {
        for (index, line) in session_readings(backend, decoder, output)
            .iter()
            .enumerate()
        {
            if index > 0 {
                ui.separator();
            }
            key_value(ui, line);
        }
        if let Some(status) = atmos_assist(output) {
            ui.separator();
            ui.label(
                RichText::new(tr::diag_atmos_helper())
                    .size(11.0)
                    .color(theme::MUTED),
            );
            ui.add(egui::Label::new(RichText::new(status).size(11.0).color(theme::TEXT)).wrap());
        }
    });
    ui.add_space(12.0);
    ui.label(
        RichText::new(format!(
            "{} {}{}",
            backend_availability(backend),
            tr::diag_independent(),
            output
                .error()
                .map_or_else(String::new, |error| format!(" {}", tr::diag_error(error)))
        ))
        .size(10.0)
        .color(theme::MUTED),
    );
}

fn sidebar_title(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).size(11.0).strong().color(theme::MUTED));
    ui.add_space(4.0);
}

fn key_value(ui: &mut Ui, line: &Reading) {
    let Reading { name, value, .. } = line;
    if ui.available_width() < shell::CONTROL_WIDTH {
        ui.columns(2, |cells| {
            cells[0]
                .add(egui::Label::new(RichText::new(name).size(11.5).color(theme::LABEL)).wrap());
            cells[1]
                .add(egui::Label::new(RichText::new(value).size(11.5).color(theme::TEXT)).wrap());
        });
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(12.0).color(theme::MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).size(12.0).color(theme::TEXT));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::DecoderController;
    use crate::ui_kit::tests::{cut_labels, label_box, rules_at, window};

    fn drawn(width: f32, tracking: Option<TrackingSummary>) -> egui::FullOutput {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let decoder = DecoderController::new();
        let output = OutputSnapshot::idle();
        let mut pass = ctx.run_ui(window(vec2(width, 1200.), 1.), |ui| {
            let backend = SpatialBackendKind::Automatic;
            draw_window(ui, backend, decoder.snapshot(), &output, tracking);
        });
        pass.textures_delta.clear();
        pass
    }

    /// The strip at the top and every row below divide at the same places.
    #[test]
    fn the_window_has_one_set_of_columns_at_any_width() {
        let tracking = TrackingSummary {
            // Numbers no other reading shows on any platform.
            scene_relative: 41,
            head_relative: 23,
            ..Default::default()
        };
        for width in [448., 460., 700.] {
            let output = drawn(width, Some(tracking));
            let pane = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 1200.));
            let grid = rows::Readings::new(pane);
            let [first, second, third] = grid.parts;
            assert_eq!(rules_at(&output, 28.), [grid.name, first, second, third]);
            // A name with two readings has two cells, any other has one.
            let y = |name: &str| label_box(&output, name).center().y;
            assert_eq!(
                rules_at(&output, y(&tr::diag_scene_head())),
                [grid.name, second]
            );
            assert_eq!(rules_at(&output, y(&tr::diag_unspecified())), [grid.name]);
            for (value, line) in [("41", grid.name), ("23", second)] {
                let left = label_box(&output, value).left();
                assert!(
                    (left - line - 10.).abs() < 0.6,
                    "{width}: {value} at {left}"
                );
            }
        }
    }

    /// A reading is in both views or in neither.
    #[test]
    fn the_window_and_the_stage_column_show_the_same_readings() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let decoder = DecoderController::new();
        let output = OutputSnapshot::idle();
        let backend = SpatialBackendKind::Automatic;
        let mut sidebar = ctx.run_ui(window(vec2(330., 1600.), 1.), |ui| {
            draw_sidebar(ui, backend, decoder.snapshot(), &output, None);
        });
        sidebar.textures_delta.clear();
        let window = drawn(460., None);
        for line in session_readings(backend, decoder.snapshot(), &output) {
            for view in [&window, &sidebar] {
                label_box(view, &line.name);
            }
        }
        for width in [448., 460.] {
            assert_eq!(cut_labels(&drawn(width, None)), [""; 0], "{width}");
        }
    }
}
