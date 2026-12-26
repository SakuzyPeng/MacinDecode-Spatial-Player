//! Playback diagnostics, a pane of the stage column: what the decoder and the
//! output report, in the order the signal takes, to look at or to copy.
use super::settings_rows as rows;
use super::{
    Arc, DecodeMetrics, DecodePhase, DecoderSnapshot, OutputPhase, OutputSnapshot,
    SpatialBackendKind, backend_availability, backend_mode_name, container_label,
    decode_phase_label, egui, output_clock_label, output_phase_label, stage_page, theme, tr,
    tracking_issue_text, ui_kit,
};
use crate::decoder::TrackingSummary;
use egui::{Color32, FontId, Rect, Ui, pos2, vec2};

/// Half a cell of the navigation rail, the pitch of a menu.
const ROW: f32 = ui_kit::NAV_CELL_HEIGHT / 2.;
/// The values begin behind a divider of the tabs above, as those of the table
/// below do.
const VALUES: f32 = 3. * stage_page::TAB_WIDTH + 10.;
const FONT: f32 = 11.5;

/// A sentence above the readings: what went wrong, or what is being waited for.
pub(super) struct Message {
    pub text: String,
    pub warning: bool,
}

/// Numbers are set in fixed-width digits, so a live one does not shift.
struct Reading {
    name: String,
    value: String,
    number: bool,
    hint: Option<String>,
}

fn number(name: String, value: impl std::fmt::Display) -> Reading {
    Reading {
        number: true,
        ..word(name, format!("{value}"))
    }
}

fn word(name: String, value: impl Into<String>) -> Reading {
    Reading {
        name,
        value: value.into(),
        number: false,
        hint: None,
    }
}

struct Section {
    title: String,
    readings: Vec<Reading>,
    issue: Option<String>,
}

/// Everything the pane shows. What is copied is written from the same list, so
/// a reading is never in one of the two only.
pub(super) struct Report {
    /// The output's own phase, and whether the decoder has given up before it.
    phase: OutputPhase,
    undecoded: bool,
    messages: Vec<Message>,
    sections: Vec<Section>,
}

impl Report {
    pub(super) fn new(
        backend: SpatialBackendKind,
        decoder: &DecoderSnapshot,
        output: &OutputSnapshot,
        tracking: Option<TrackingSummary>,
        status: Option<Message>,
    ) -> Self {
        let mut messages = Vec::from_iter(status);
        for (reason, warning) in [
            (decoder.detail(), decoder.phase() == DecodePhase::Failed),
            (output.error(), output.phase() == OutputPhase::Failed),
        ] {
            // The status mostly names the reason already.
            if let Some(reason) = reason
                && !messages.iter().any(|m| m.text.contains(reason))
            {
                messages.push(Message {
                    text: tr::diag_error(reason),
                    warning,
                });
            }
        }
        let mut sections = vec![decoder_section(decoder), output_section(backend, output)];
        sections.extend(tracking.map(tracking_section));
        Self {
            phase: output.phase(),
            undecoded: decoder.phase() == DecodePhase::Failed,
            messages,
            sections,
        }
    }

    /// The same as plain text, with what a reader elsewhere has to ask for
    /// first: the version, the system and the features.
    fn text(&self) -> String {
        use std::fmt::Write as _;
        let mut text = crate::licenses::environment_summary();
        let state = output_phase_label(self.phase);
        write!(
            text,
            "\n\n{}\n{}: {state}",
            tr::diag_title(),
            tr::diag_spatial_stream()
        )
        .expect("writing a String");
        for message in &self.messages {
            write!(text, "\n{}", message.text).expect("writing a String");
        }
        for section in &self.sections {
            write!(text, "\n\n{}", section.title).expect("writing a String");
            for Reading { name, value, .. } in &section.readings {
                write!(text, "\n{name}: {value}").expect("writing a String");
            }
            if let Some(issue) = &section.issue {
                write!(text, "\n{issue}").expect("writing a String");
            }
        }
        text.push('\n');
        text
    }
}

fn decoder_section(decoder: &DecoderSnapshot) -> Section {
    let metrics = decoder.metrics();
    Section {
        title: tr::diag_section_decoder(),
        readings: vec![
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
                tr::diag_scene_buffer(),
                format!(
                    "{} ms",
                    metrics.map_or(0, DecodeMetrics::buffered_milliseconds)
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
        ],
        issue: None,
    }
}

/// Where the sound goes and whether it arrives, then what has been submitted.
fn output_section(backend: SpatialBackendKind, output: &OutputSnapshot) -> Section {
    let open = !matches!(output.phase(), OutputPhase::Idle | OutputPhase::Unavailable);
    let objects = if backend.resolved() == SpatialBackendKind::WindowsSpatialAudio {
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
    };
    let mut readings = vec![
        Reading {
            hint: Some(backend_availability(backend)),
            ..word(tr::diag_backend_policy(), backend_mode_name(backend))
        },
        word(
            tr::diag_endpoint(),
            if open { output.device_label() } else { "—" },
        ),
        number(tr::diag_underruns(), output.underruns()),
        output.queued_output_frames().map_or_else(
            || word(tr::diag_queued(), tr::diag_not_reported()),
            |frames| number(tr::diag_queued(), frames),
        ),
        word(tr::diag_clock(), output_clock_label(output.clock())),
        number(tr::diag_playhead(), output.playhead_frames()),
        objects,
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
    ];
    readings.extend(atmos_assist(output).map(|status| word(tr::diag_atmos_helper(), status)));
    Section {
        title: tr::diag_section_output(),
        readings,
        issue: None,
    }
}

/// What the content asks of head tracking.
fn tracking_section(tracking: TrackingSummary) -> Section {
    let TrackingSummary {
        scene_relative,
        head_relative,
        ..
    } = tracking;
    Section {
        title: tr::diag_content_tracking(),
        readings: vec![
            number(
                tr::diag_scene_head(),
                format!("{scene_relative} / {head_relative}"),
            ),
            number(tr::diag_unspecified(), tracking.unspecified),
            number(tr::diag_unsupported(), tracking.unsupported),
        ],
        issue: tracking
            .first_issue
            .map(|(element, issue)| tr::diag_issue(element, tracking_issue_text(issue))),
    }
}

/// What the Atmos label assist reported last.
#[cfg(all(target_os = "macos", macinrender_output))]
fn atmos_assist(output: &OutputSnapshot) -> Option<&str> {
    output.atmos_assist_status()
}

#[cfg(not(all(target_os = "macos", macinrender_output)))]
fn atmos_assist(_output: &OutputSnapshot) -> Option<&str> {
    None
}

pub(super) fn draw(ui: &mut Ui, report: &Report, reveal_warning: bool) {
    ui.spacing_mut().item_spacing.y = 0.;
    band(ui, report);
    let sentences: Vec<_> = report
        .messages
        .iter()
        .map(|message| Sentence::new(ui, &message.text, message.warning))
        .collect();
    // They stay in sight while the readings scroll, unless they would leave
    // those no room.
    let height: f32 = sentences.iter().map(Sentence::height).sum();
    let pinned = height <= ui.available_height() / 2.;
    let mut items = Vec::new();
    for sentence in sentences {
        if pinned {
            let height = sentence.height();
            sentence.show(ui, height);
        } else {
            items.push(Item::Message(sentence));
        }
    }
    for section in &report.sections {
        items.push(Item::Heading(&section.title));
        items.extend(
            section
                .readings
                .iter()
                .map(|entry| Item::reading(ui, entry)),
        );
        if let Some(issue) = &section.issue {
            items.push(Item::Message(Sentence::new(ui, issue, true)));
        }
    }
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("stage-diagnostics")
        .auto_shrink([false, false]);
    if reveal_warning && !pinned {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    let area = ui.available_rect_before_wrap();
    if area.height() > 0. && !items.is_empty() {
        scroll.show_viewport(ui, |ui, viewport| {
            draw_readings(ui, area, viewport.top(), items);
        });
    }
}

/// Wrapped readings keep their extra lines. Share the rest of the pane
/// equally among the complete rows in view, including section headings.
fn draw_readings(ui: &mut Ui, area: Rect, offset: f32, items: Vec<Item<'_>>) {
    let mut edges = vec![0.];
    for item in &items {
        edges.push(edges.last().unwrap() + item.height());
    }
    let height = area.height();
    let total = edges[items.len()];
    // The last scroll position starts at a row boundary too.
    let last = edges
        .partition_point(|&y| total - y > height)
        .min(items.len() - 1);
    let extent = (total - height).max(edges[last]);
    ui.set_height(extent + height);
    let offset = offset.clamp(0., extent);
    let mut first = edges
        .partition_point(|&y| y <= offset)
        .saturating_sub(1)
        .min(last);
    let overflow = |index: usize| (items[index].height() - height).max(0.);
    if first < last && offset > (edges[first] + overflow(first)).midpoint(edges[first + 1]) {
        first += 1;
    }
    // A single warning taller than the entire pane must still scroll freely.
    let within = (offset - edges[first]).clamp(0., overflow(first));
    let end = edges
        .partition_point(|&y| y <= edges[first] + height)
        .saturating_sub(1)
        .max(first + 1);
    let count = u16::try_from(end - first).expect("bounded diagnostic readings");
    let extra = (height - (edges[end] - edges[first])).max(0.) / f32::from(count);
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(area.translate(vec2(0., -within))));
    body.skip_ahead_auto_ids(first);
    let mut bottom = area.top() - within;
    for item in items.into_iter().take(end).skip(first) {
        bottom += item.height() + extra;
        let row_height = bottom - body.cursor().top();
        item.show(&mut body, row_height);
    }
}

/// One line of text in the middle of a row, level with the button beside it.
fn line(ui: &Ui, cell: Rect, text: &str, size: f32, ink: Color32) {
    let format = egui::TextFormat::simple(FontId::proportional(size), ink);
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
    job.wrap = egui::text::TextWrapping::truncate_at_width(cell.width());
    let galley = ui.painter().layout_job(job);
    let at = pos2(cell.left(), rows::line_top(ui.painter(), cell, size));
    ui.painter().galley(at, galley, ink);
}

/// Where the first line of a text stands. A name and its value share it, in
/// whichever font and of whatever letters they are.
fn baseline(galley: &egui::Galley) -> f32 {
    let row = galley.rows.first();
    row.and_then(|row| Some(row.pos.y + row.glyphs.first()?.pos.y))
        .unwrap_or_default()
}

/// What stands in a place, for a screen reader: names and values are painted
/// apart from each other.
fn named(ui: &mut Ui, place: Rect, text: &str) -> egui::Response {
    let id = ui.next_auto_id().with("diagnostics");
    ui.skip_ahead_auto_ids(1);
    let response = ui.interact(place, id, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    response
}

/// The state at a glance, and the button.
fn band(ui: &mut Ui, report: &Report) {
    let (state, button) = stage_page::pane_band(ui);
    let phase = if report.undecoded {
        OutputPhase::Failed
    } else {
        report.phase
    };
    let mark = match phase {
        OutputPhase::Playing => theme::SUCCESS,
        OutputPhase::Failed => theme::WARNING,
        _ => theme::MUTED,
    };
    let square = Rect::from_center_size(pos2(state.left() + 3., state.center().y), vec2(6., 6.));
    ui.painter().rect_filled(square, 0., mark);
    let phase = output_phase_label(phase);
    let text = state.with_min_x(square.right() + 8.);
    line(ui, text, &phase, 12., theme::TEXT);
    named(ui, state, &format!("{}: {phase}", tr::diag_title()));
    let id = ui.id().with("copy-diagnostics");
    stage_page::pane_copy(ui, button, id, || report.text());
}

enum Item<'a> {
    Heading(&'a str),
    Message(Sentence),
    Reading {
        line: &'a Reading,
        name: Arc<egui::Galley>,
        value: Arc<egui::Galley>,
        wrap: f32,
    },
}

impl<'a> Item<'a> {
    fn height(&self) -> f32 {
        match self {
            Self::Heading(_) => ROW,
            Self::Reading { wrap, .. } => ROW + wrap,
            Self::Message(sentence) => sentence.height(),
        }
    }

    fn reading(ui: &Ui, line: &'a Reading) -> Self {
        let width = ui.available_width();
        let name = ui.painter().layout(
            line.name.clone(),
            FontId::proportional(FONT),
            theme::LABEL,
            VALUES - stage_page::PANE_INSET - 6.,
        );
        let font = if line.number {
            FontId::monospace(FONT)
        } else {
            FontId::proportional(FONT)
        };
        let value = ui.painter().layout(
            line.value.clone(),
            font,
            theme::TEXT,
            width - VALUES - stage_page::PANE_INSET,
        );
        let more = [&name, &value]
            .map(|text| text.size().y - text.rows.first().map_or(0., |row| row.size.y));
        Self::Reading {
            line,
            name,
            value,
            wrap: more[0].max(more[1]).ceil(),
        }
    }

    fn show(self, ui: &mut Ui, height: f32) {
        match self {
            Self::Message(sentence) => sentence.show(ui, height),
            Self::Heading(name) => {
                let title = rows::band(ui, height);
                let fill = title.with_max_y(title.bottom() - 1.);
                ui.painter().rect_filled(fill, 0., theme::SIDE);
                let text = fill.shrink2(vec2(stage_page::PANE_INSET, 0.));
                line(ui, text, &name.to_uppercase(), FONT, theme::LABEL);
                named(ui, title, name);
            }
            Self::Reading {
                line,
                name,
                value,
                wrap,
            } => {
                let row = rows::ruled_band(ui, height, theme::RULE_SOFT);
                let first = row.with_max_y(row.bottom() - wrap - 1.);
                let top = rows::line_top(ui.painter(), first, FONT);
                let level = top + baseline(&name) - baseline(&value);
                let left = row.left() + stage_page::PANE_INSET;
                ui.painter().galley(pos2(left, top), name, theme::LABEL);
                selectable(ui, pos2(row.left() + VALUES, level), value);
                let response = named(ui, row, &format!("{}: {}", line.name, line.value));
                if let Some(hint) = &line.hint {
                    response.on_hover_text(hint);
                }
            }
        }
    }
}

/// Never cut short: this is where a warning can be read to its end.
struct Sentence {
    text: Arc<egui::Galley>,
    fill: Color32,
}

impl Sentence {
    fn new(ui: &Ui, text: &str, warning: bool) -> Self {
        let (ink, fill) = if warning {
            (theme::WARNING, ui_kit::WARNING_SOFT)
        } else {
            (theme::TEXT_SECONDARY, theme::BACKGROUND)
        };
        let width = ui.available_width() - 2. * stage_page::PANE_INSET;
        let font = FontId::proportional(FONT);
        let text = ui.painter().layout(text.to_owned(), font, ink, width);
        Self { text, fill }
    }

    fn height(&self) -> f32 {
        (self.text.size().y + 17.).ceil()
    }

    fn show(self, ui: &mut Ui, height: f32) {
        let row = rows::band(ui, height);
        let body = row.with_max_y(row.bottom() - 1.);
        ui.painter().rect_filled(body, 0., self.fill);
        let left = row.left() + stage_page::PANE_INSET;
        let at = pos2(left, rows::text_top(body, &self.text));
        selectable(ui, at, self.text);
    }
}

/// Text that can also be copied out a piece at a time.
fn selectable(ui: &mut Ui, at: egui::Pos2, galley: Arc<egui::Galley>) {
    let place = Rect::from_min_size(at, galley.size());
    let label = egui::Label::new(galley).selectable(true);
    rows::child(ui, place).put(place, label);
}
