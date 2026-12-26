use std::time::Duration;

use eframe::egui::{self, Align, Layout, RichText, Stroke};
use macindecode_ac4_inspect::{
    FieldStatus, InspectAudioSubstream, InspectDialogueEnhancement, InspectDownmix, InspectDrc,
    InspectLoudness, InspectMixing, InspectPreprocessing, InspectPresentation, InspectReport,
    InspectSourceKind, ReportedField,
};

use crate::app::pages::{self, Tone};
use crate::app::settings_rows::{self as rows, Readings};
use crate::i18n::tr;
use crate::inspection::{
    FieldReport, InspectionReport, InspectionSnapshot, InspectionState, field_summary_text,
    field_text,
};
use crate::model::SelectedSource;
use crate::theme;
use crate::ui_kit;

mod sidebar;
pub use sidebar::draw_sidebar;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitstreamAction {
    Retry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct DetailsFilterState {
    query: String,
    hide_absent: bool,
}

fn preferred_bit_rate(report: &InspectReport) -> &ReportedField {
    if report.stream.bit_rate.status == FieldStatus::Present {
        &report.stream.bit_rate
    } else {
        &report.stream.estimated_average_bit_rate
    }
}

fn bit_rate_and_core_text(report: &InspectReport) -> String {
    let bit_rate = preferred_bit_rate(report);
    let bit_rate_text = field_summary_text(bit_rate);
    if !has_object_coded_audio(report) {
        return bit_rate_text;
    }

    bit_rate
        .value
        .as_ref()
        .and_then(serde_json::Value::as_u64)
        .and_then(object_core_layout)
        .map_or(bit_rate_text.clone(), |layout| {
            format!("{bit_rate_text} · {layout}")
        })
}

fn has_object_coded_audio(report: &InspectReport) -> bool {
    report.audio_substreams.iter().any(|substream| {
        substream.object_coded.status == FieldStatus::Present
            && substream
                .object_coded
                .value
                .as_ref()
                .and_then(serde_json::Value::as_bool)
                == Some(true)
    })
}

fn content_summary_text(report: &InspectReport) -> String {
    let Some(presentation) = report.presentations.first() else {
        return tr::bitstream_not_present();
    };
    let content = compact_content_summary(&field_summary_text(&presentation.summary));
    if !has_object_coded_audio(report) {
        return content;
    }

    presentation
        .minimal_compatibility_level
        .value
        .as_ref()
        .and_then(serde_json::Value::as_u64)
        .and_then(object_profile)
        .map_or(content.clone(), |profile| format!("{content} · {profile}"))
}

fn compact_content_summary(summary: &str) -> String {
    let Some((description, configuration)) =
        summary
            .rsplit_once(" (")
            .and_then(|(description, configuration)| {
                configuration
                    .strip_suffix(')')
                    .map(|configuration| (description, configuration))
            })
    else {
        return summary.strip_suffix(" main").unwrap_or(summary).to_owned();
    };
    let description = description.strip_suffix(" main").unwrap_or(description);
    if configuration == "single_group" {
        description.to_owned()
    } else {
        format!("{description} ({configuration})")
    }
}

const fn object_profile(compatibility_level: u64) -> Option<&'static str> {
    match compatibility_level {
        3 => Some("16 objects (L3)"),
        4 => Some("20 objects (L4)"),
        _ => None,
    }
}

const fn object_core_layout(bit_rate_kbps: u64) -> Option<&'static str> {
    match bit_rate_kbps {
        768 => Some("5.1.4 (9.1)"),
        1_500 => Some("7.1.4 (11.1)"),
        _ => None,
    }
}

const fn source_kind_text(kind: InspectSourceKind) -> &'static str {
    match kind {
        InspectSourceKind::Mp4 => "MP4",
        InspectSourceKind::AnnexG => "Annex G",
    }
}

pub fn draw_details(
    root: &mut egui::Ui,
    source: &SelectedSource,
    state: Option<&InspectionState>,
) -> Option<BitstreamAction> {
    let mut action = None;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
        .show(root, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let grid = Readings::new(ui.max_rect());
            details_header(ui, grid, source, state);
            match state {
                Some(InspectionState::Ready(snapshot)) => {
                    draw_ready_details(ui, grid, &snapshot.report);
                }
                Some(InspectionState::Failed(error)) => {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::same(20))
                        .show(ui, |ui| {
                            action = draw_details_error(ui, error);
                        });
                }
                Some(InspectionState::Pending) | None => draw_details_pending(ui),
            }
        });
    action
}

fn details_header(
    ui: &mut egui::Ui,
    grid: Readings,
    source: &SelectedSource,
    state: Option<&InspectionState>,
) {
    let snapshot = match state {
        Some(InspectionState::Ready(snapshot)) => Some(snapshot.as_ref()),
        _ => None,
    };
    let band = rows::band(ui, 57.);
    let [.., reveal, copy] = grid.spans(band);
    let title = band.with_max_x(reveal.left());
    let centre = band.center().y;
    let left = title.left() + INSET;
    line(
        ui,
        left,
        centre - 10.,
        title.right() - left - 10.,
        source.display_name(),
        16.,
        theme::TEXT,
    );
    let path = source.path().display().to_string();
    line(
        ui,
        left,
        centre + 11.,
        title.right() - left - 10.,
        &path,
        11.,
        theme::LABEL,
    );
    ui.interact(title, ui.id().with("details-path"), egui::Sense::hover())
        .on_hover_text(&path);
    if pages::button(
        ui,
        pages::inset(reveal),
        &tr::bitstream_reveal_file(),
        false,
        true,
    )
    .clicked()
    {
        let _ = opener::reveal(source.path());
    }
    copy_report(ui, pages::inset(copy), source, snapshot);
    if let Some(snapshot) = snapshot {
        draw_summary(ui, grid, &snapshot.report);
    }
}

/// One elided line of interface text; returns where it ends.
fn line(
    ui: &egui::Ui,
    x: f32,
    y: f32,
    width: f32,
    text: &str,
    size: f32,
    ink: egui::Color32,
) -> f32 {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(egui::FontId::proportional(size), ink),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
    let galley = ui.painter().layout_job(job);
    let end = x + galley.size().x;
    ui.painter()
        .galley(egui::pos2(x, y - galley.size().y / 2.), galley, ink);
    end
}

fn copy_report(
    ui: &mut egui::Ui,
    place: egui::Rect,
    source: &SelectedSource,
    snapshot: Option<&InspectionSnapshot>,
) {
    let feedback_id = ui.make_persistent_id("copy-report-feedback");
    let source_id = egui::Id::new(source.path());
    let now = ui.input(|input| input.time);
    let feedback = ui.data(|data| data.get_temp::<(egui::Id, f64)>(feedback_id));
    let copied = feedback.filter(|(id, until)| *id == source_id && now < *until);
    let label = if copied.is_some() {
        tr::stage_copied()
    } else {
        tr::bitstream_copy_report()
    };
    if pages::button(ui, place, &label, true, snapshot.is_some()).clicked()
        && let Some(snapshot) = snapshot
    {
        ui.ctx().copy_text(snapshot.full_text.clone());
        ui.data_mut(|data| data.insert_temp(feedback_id, (source_id, now + 2.)));
        ui.ctx().request_repaint();
    }
    if let Some((_, until)) = copied {
        ui.request_repaint_after(Duration::from_secs_f64(until - now));
    }
}

/// A name over its reading in the summary.
struct Fact {
    name: String,
    value: String,
    ink: egui::Color32,
    /// How many of the window's four parts it takes. The first of a row stands
    /// in the name column instead.
    parts: usize,
}

fn fact(name: String, value: String) -> Fact {
    Fact {
        name,
        value,
        ink: theme::TEXT,
        parts: 1,
    }
}

/// Two readings the report joins with a dot.
fn joined(text: String) -> [String; 2] {
    match text.split_once(" · ") {
        Some((first, second)) => [first.to_owned(), second.to_owned()],
        None => [text, "—".to_owned()],
    }
}

/// The rows of the summary, each with the four parts full.
fn summary_rows(report: &InspectionReport) -> Vec<Vec<Fact>> {
    match report {
        InspectionReport::Ac4(ac4) => ac4_summary(ac4),
        InspectionReport::Apac(apac) => {
            let [codec, layout, processing] = apac.summary.clone();
            let [codec, rate] = joined(codec);
            let [layout, channels] = joined(layout);
            vec![vec![
                fact(tr::bitstream_codec(), codec),
                fact(tr::bitstream_cell_sample_rate(), rate),
                fact(tr::bitstream_apac_layout(), layout),
                fact(tr::bitstream_cell_channels(), channels),
                fact(tr::bitstream_apac_metadata(), processing),
            ]]
        }
        #[cfg(feature = "openjoc")]
        InspectionReport::Eac3(eac3) => {
            // The decoder is named in full wherever it is named.
            let [decoder, layout, playback] = eac3.summary.clone();
            vec![vec![
                fact(tr::bitstream_codec(), "E-AC-3 JOC".to_owned()),
                Fact {
                    parts: 2,
                    ..fact(tr::bitstream_eac3_decoder(), decoder)
                },
                fact(tr::bitstream_eac3_layout(), layout),
                fact(tr::bitstream_eac3_playback(), playback),
            ]]
        }
    }
}

fn ac4_summary(report: &InspectReport) -> Vec<Vec<Fact>> {
    let loudness = report.presentations.first().map(|p| &p.loudness);
    let reading =
        |field: Option<&ReportedField>| field.map_or_else(|| "—".to_owned(), field_summary_text);
    let [rate, core] = joined(bit_rate_and_core_text(report));
    let [content, profile] = joined(content_summary_text(report));
    let (issues, ink) = if report.issues.is_empty() {
        (tr::bitstream_issues_none(), ui_kit::SUCCESS_TEXT)
    } else {
        (tr::bitstream_issues(report.issues.len()), theme::WARNING)
    };
    vec![
        vec![
            fact(
                tr::bitstream_codec(),
                format!("AC-4   {}", source_kind_text(report.source.kind)),
            ),
            fact(tr::bitstream_cell_bit_rate(), rate),
            fact(tr::bitstream_content(), content),
            fact(
                tr::bitstream_cell_loudness(),
                reading(loudness.map(|l| &l.loudness)),
            ),
            fact(
                tr::bitstream_cell_sample_rate(),
                field_summary_text(&report.stream.sample_rate),
            ),
        ],
        vec![
            Fact {
                ink,
                ..fact(tr::bitstream_cell_issues(), issues)
            },
            fact(tr::bitstream_cell_core(), core),
            fact(tr::bitstream_cell_profile(), profile),
            fact(
                tr::bitstream_cell_peak(),
                reading(loudness.map(|l| &l.maximum_true_peak)),
            ),
            fact(
                tr::bitstream_cell_frame_rate(),
                field_summary_text(&report.stream.frame_rate),
            ),
        ],
    ]
}

/// The summary under the header, a navigation cell for each row.
fn draw_summary(ui: &mut egui::Ui, grid: Readings, report: &InspectionReport) {
    let rows = summary_rows(report);
    let last = rows.len();
    for (row, facts) in rows.into_iter().enumerate() {
        let rule = if row + 1 == last {
            theme::RULE
        } else {
            theme::RULE_SOFT
        };
        let band = rows::ruled_band(ui, ui_kit::NAV_CELL_HEIGHT, rule);
        let fill = band.with_max_y(band.bottom() - 1.);
        ui.painter().rect_filled(fill, 0., theme::SURFACE);
        let [names, parts @ ..] = grid.spans(band);
        let mut next = 0;
        for (index, fact) in facts.iter().enumerate() {
            let cell = if index == 0 {
                names
            } else {
                let first = next;
                next += fact.parts;
                rows::at(ui, band, parts[first].left());
                parts[first].union(parts[next - 1])
            };
            rows::stacked(ui, cell, &fact.name, &fact.value, index == 0, fact.ink);
        }
    }
}

fn draw_ready_details(ui: &mut egui::Ui, grid: Readings, report: &InspectionReport) {
    let filter_id = egui::Id::new("bitstream-details-filter-state");
    let mut filter = ui
        .ctx()
        .data_mut(|d| d.get_temp::<DetailsFilterState>(filter_id))
        .unwrap_or_default();
    let mut set_all_open = None;
    // The filter stands over the names it filters. The buttons take the parts
    // the header's do, so theirs and these share their edges.
    let band = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    let [.., hide, expand, collapse] = grid.spans(band).map(pages::inset);
    let query = pages::inset(band.with_max_x(grid.parts[0])).with_min_x(band.left() + INSET);
    rows::filter_box(
        ui,
        query,
        &mut filter.query,
        &tr::stage_filter_fields(),
        None,
    );
    let tone = if filter.hide_absent {
        Tone::Lit
    } else {
        Tone::Plain
    };
    if pages::toned(ui, hide, &tr::bitstream_hide_absent(), tone, true).clicked() {
        filter.hide_absent = !filter.hide_absent;
    }
    if pages::button(ui, expand, &tr::bitstream_expand_all(), false, true).clicked() {
        set_all_open = Some(true);
    }
    if pages::button(ui, collapse, &tr::bitstream_collapse_all(), false, true).clicked() {
        set_all_open = Some(false);
    }
    let all_rows = collect_details(ui.ctx(), report, &filter, set_all_open, None);
    ui.ctx().data_mut(|d| d.insert_temp(filter_id, filter));

    draw_table_header(ui, grid, &all_rows);
    if all_rows.is_empty() {
        let band = rows::band(ui, 2. * ui_kit::NAV_CELL_HEIGHT);
        rows::first_column_text(ui, band, &tr::bitstream_no_match(), theme::LABEL);
        return;
    }
    // The column line runs on below the last row.
    rows::at(ui, ui.available_rect_before_wrap(), grid.parts[0]);
    egui::ScrollArea::vertical()
        .id_salt("bitstream-details-scroll")
        .auto_shrink([false, false])
        .animated(false)
        .show_rows(ui, DETAIL_ROW_HEIGHT, all_rows.len(), |ui, visible_rows| {
            for row_index in visible_rows {
                draw_table_row(ui, grid, &all_rows[row_index]);
            }
        });
}

fn draw_details_pending(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(80.0);
        ui.spinner();
        ui.label(RichText::new(tr::bitstream_inspecting()).color(theme::MUTED));
    });
}

fn draw_details_error(ui: &mut egui::Ui, error: &str) -> Option<BitstreamAction> {
    let mut action = None;
    ui_kit::banner(ui, ui_kit::BannerTone::Warning, |ui| {
        ui.label(
            RichText::new(tr::bitstream_failed())
                .strong()
                .color(theme::WARNING),
        );
        ui.add(egui::Label::new(RichText::new(error).size(11.5).color(theme::TEXT)).wrap());
        ui.add_space(8.0);
        if ui
            .add_sized([96.0, 30.0], egui::Button::new(tr::bitstream_retry()))
            .clicked()
        {
            action = Some(BitstreamAction::Retry);
        }
    });
    action
}

/// Half a navigation cell, as in the speaker table.
const DETAIL_ROW_HEIGHT: f32 = ui_kit::NAV_CELL_HEIGHT / 2.;
const INSET: f32 = 20.;
/// What a level of the table is set in by.
const STEP: f32 = 16.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueTone {
    Normal,
    Absent,
    Success,
    Warning,
}

enum DetailTableRow {
    Section {
        title: String,
        state_id: egui::Id,
        default_open: bool,
        open: bool,
        depth: u8,
    },
    Field {
        label: String,
        value: String,
        depth: u8,
        tone: ValueTone,
    },
}

struct DetailTable {
    context: egui::Context,
    scope: Option<egui::Id>,
    rows: Vec<DetailTableRow>,
    field_depth: u8,
    query: String,
    hide_absent: bool,
    set_all_open: Option<bool>,
}

impl DetailTable {
    fn new(
        context: &egui::Context,
        filter: &DetailsFilterState,
        set_all_open: Option<bool>,
    ) -> Self {
        Self {
            context: context.clone(),
            scope: None,
            rows: Vec::new(),
            field_depth: 0,
            query: filter.query.trim().to_lowercase(),
            hide_absent: filter.hide_absent,
            set_all_open,
        }
    }

    fn group(
        &mut self,
        title: impl Into<String>,
        state_id: egui::Id,
        default_open: bool,
        depth: u8,
        contents: impl FnOnce(&mut Self),
    ) {
        let title = title.into();
        let state_id = self.scope.map_or(state_id, |scope| scope.with(state_id));
        let filtering = !self.query.is_empty();
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            &self.context,
            state_id,
            default_open,
        );
        if let Some(target) = self.set_all_open {
            state.set_open(target);
            state.store(&self.context);
        }
        let open = filtering || state.is_open();
        let header_index = self.rows.len();
        self.rows.push(DetailTableRow::Section {
            title,
            state_id,
            default_open,
            open,
            depth,
        });

        if open || self.set_all_open.is_some() {
            let previous_depth = self.field_depth;
            self.field_depth = depth + 1;
            let before_children = self.rows.len();
            contents(self);
            if !open {
                self.rows.truncate(before_children);
            }
            self.field_depth = previous_depth;
            // When searching, omit sections that had zero matching rows.
            if filtering && self.rows.len() == before_children {
                self.rows.truncate(header_index);
            }
        }
    }

    fn field(&mut self, label: impl Into<String>, value: impl Into<String>) {
        let value = value.into();
        let tone = if value == "Not present" {
            ValueTone::Absent
        } else {
            ValueTone::Normal
        };
        self.field_toned(label, value, tone);
    }

    fn field_toned(&mut self, label: impl Into<String>, value: impl Into<String>, tone: ValueTone) {
        let label = label.into();
        let value = value.into();
        if self.hide_absent && tone == ValueTone::Absent {
            return;
        }
        if !self.query.is_empty()
            && !label.to_lowercase().contains(&self.query)
            && !value.to_lowercase().contains(&self.query)
        {
            return;
        }
        self.rows.push(DetailTableRow::Field {
            label,
            value,
            depth: self.field_depth,
            tone,
        });
    }
}

fn collect_details(
    context: &egui::Context,
    report: &InspectionReport,
    filter: &DetailsFilterState,
    set_all_open: Option<bool>,
    scope: Option<egui::Id>,
) -> Vec<DetailTableRow> {
    let mut table = DetailTable::new(context, filter, set_all_open);
    table.scope = scope;
    match report {
        InspectionReport::Ac4(report) => collect_report_rows(&mut table, report),
        InspectionReport::Apac(report) => {
            collect_field_report_rows(&mut table, "APAC Stream", report);
        }
        #[cfg(feature = "openjoc")]
        InspectionReport::Eac3(report) => {
            collect_field_report_rows(&mut table, "E-AC-3 JOC Stream", report);
        }
    }
    table.rows
}

fn collect_field_report_rows(table: &mut DetailTable, section_title: &str, report: &FieldReport) {
    table.group(
        section_title,
        egui::Id::new(("details-field-report", section_title)),
        true,
        0,
        |table| {
            for (name, value) in &report.fields {
                table.field(name, value);
            }
        },
    );
}

fn collect_report_rows(table: &mut DetailTable, report: &InspectReport) {
    table.group("Audio", egui::Id::new("details-audio"), true, 0, |table| {
        draw_audio(table, report);
    });

    for presentation in &report.presentations {
        table.group(
            format!("Presentation {}", presentation.index),
            egui::Id::new(("details-presentation", presentation.index)),
            true,
            0,
            |table| draw_presentation(table, presentation),
        );
    }

    for substream in &report.audio_substreams {
        table.group(
            format!("Substream {}", substream.index),
            egui::Id::new(("details-substream", substream.index)),
            false,
            0,
            |table| draw_substream(table, substream),
        );
    }

    table.group(
        format!("Issues ({})", report.issues.len()),
        egui::Id::new("details-issues"),
        !report.issues.is_empty(),
        0,
        |table| draw_issues(table, report),
    );
}

fn draw_audio(table: &mut DetailTable, report: &InspectReport) {
    table.field("Codec", &report.stream.codec);
    table.field("Source", source_kind_text(report.source.kind));
    detail_fields(
        table,
        &[
            ("Track index", &report.source.track_index),
            ("Duration", &report.source.duration),
            ("Bit rate", &report.stream.bit_rate),
            (
                "Estimated average bit rate",
                &report.stream.estimated_average_bit_rate,
            ),
            ("Bitstream version", &report.stream.bitstream_version),
            ("Frame rate", &report.stream.frame_rate),
            ("Sample rate", &report.stream.sample_rate),
            ("I-frame", &report.stream.i_frame),
            ("I-frame interval", &report.stream.i_frame_interval),
            ("Sync word", &report.stream.sync_word),
            ("CRC errors", &report.stream.crc_errors),
            (
                "Number of presentations",
                &report.stream.number_of_presentations,
            ),
            (
                "Number of audio substreams",
                &report.stream.number_of_audio_substreams,
            ),
        ],
    );
    table.field("Frames", report.source.frame_count.to_string());
}

fn draw_presentation(table: &mut DetailTable, presentation: &InspectPresentation) {
    detail_fields(
        table,
        &[
            ("Presentation ID", &presentation.presentation_id),
            ("Summary", &presentation.summary),
            ("Type", &presentation.presentation_type),
            (
                "Minimal compatibility level",
                &presentation.minimal_compatibility_level,
            ),
            (
                "Dialogue normalization",
                &presentation.dialogue_normalization,
            ),
            ("Language", &presentation.language),
            ("Multi-PID", &presentation.multi_pid),
            ("Bit rate", &presentation.bit_rate),
            ("Audio substreams", &presentation.audio_substreams),
            (
                "Metadata authentication ID",
                &presentation.metadata_authentication_id,
            ),
        ],
    );
    nested_presentation_groups(table, presentation);
}

fn nested_presentation_groups(table: &mut DetailTable, presentation: &InspectPresentation) {
    let index = presentation.index;
    table.group(
        "Loudness",
        egui::Id::new(("details-loudness", index)),
        false,
        1,
        |table| draw_loudness(table, &presentation.loudness),
    );
    table.group(
        "Dynamic range control",
        egui::Id::new(("details-drc", index)),
        false,
        1,
        |table| draw_drc(table, &presentation.dynamic_range_control),
    );
    table.group(
        "Mixing metadata",
        egui::Id::new(("details-mixing", index)),
        false,
        1,
        |table| draw_mixing(table, &presentation.mixing_metadata),
    );
    table.group(
        "Downmix",
        egui::Id::new(("details-downmix", index)),
        false,
        1,
        |table| draw_downmix(table, &presentation.downmix),
    );
}

fn draw_loudness(table: &mut DetailTable, loudness: &InspectLoudness) {
    detail_fields(
        table,
        &[
            ("Loudness", &loudness.loudness),
            ("Version", &loudness.version),
            ("Regulation type", &loudness.regulation_type),
            ("Correction type", &loudness.correction_type),
            ("Dialogue Intelligence", &loudness.dialogue_intelligence),
            (
                "Integrated loudness (speech-gated)",
                &loudness.integrated_speech_gated,
            ),
            (
                "Integrated loudness (level-gated)",
                &loudness.integrated_level_gated,
            ),
            ("Maximum true peak", &loudness.maximum_true_peak),
            (
                "Maximum momentary loudness",
                &loudness.maximum_momentary_loudness,
            ),
            ("Loudness range", &loudness.loudness_range),
        ],
    );
}

fn draw_drc(table: &mut DetailTable, drc: &InspectDrc) {
    detail_fields(
        table,
        &[
            ("Enhanced AC-3 profile", &drc.enhanced_ac3_profile),
            ("Home theater AVR", &drc.home_theater_avr),
            ("Flat-panel TV", &drc.flat_panel_tv),
            ("Portable speakers", &drc.portable_speakers),
            ("Portable headphones", &drc.portable_headphones),
        ],
    );
}

fn draw_mixing(table: &mut DetailTable, mixing: &InspectMixing) {
    detail_fields(
        table,
        &[
            ("Main audio ducking level", &mixing.main_audio_ducking_level),
            (
                "Main audio ducking level, Center",
                &mixing.main_audio_ducking_level_center,
            ),
            (
                "Main audio ducking level, Front",
                &mixing.main_audio_ducking_level_front,
            ),
        ],
    );
}

fn draw_downmix(table: &mut DetailTable, downmix: &InspectDownmix) {
    detail_fields(
        table,
        &[
            ("Lo/Ro Center mix gain", &downmix.loro_center_mix_gain),
            ("Lo/Ro Surround mix gain", &downmix.loro_surround_mix_gain),
            ("Lt/Rt Center mix gain", &downmix.ltrt_center_mix_gain),
            ("Lt/Rt Surround mix gain", &downmix.ltrt_surround_mix_gain),
            ("LFE mix info", &downmix.lfe_mix_info),
            ("LFE mix gain", &downmix.lfe_mix_gain),
            ("Preferred downmix", &downmix.preferred_downmix),
        ],
    );
}

fn draw_substream(table: &mut DetailTable, substream: &InspectAudioSubstream) {
    detail_fields(
        table,
        &[
            ("Summary", &substream.summary),
            ("Channel configuration", &substream.channel_configuration),
            ("Channel layout", &substream.channel_layout),
            ("Object coded", &substream.object_coded),
            ("Bit rate", &substream.bit_rate),
        ],
    );
    table.group(
        "Preprocessing",
        egui::Id::new(("details-preprocessing", substream.index)),
        false,
        1,
        |table| draw_preprocessing(table, &substream.preprocessing),
    );
    table.group(
        "Dialogue Enhancement",
        egui::Id::new(("details-dialogue-enhancement", substream.index)),
        false,
        1,
        |table| draw_dialogue_enhancement(table, &substream.dialogue_enhancement),
    );
}

fn draw_preprocessing(table: &mut DetailTable, preprocessing: &InspectPreprocessing) {
    detail_fields(
        table,
        &[
            (
                "Previous mix type 2-channel",
                &preprocessing.previous_mix_type_2channel,
            ),
            (
                "Phase 90 filter info 2-channel",
                &preprocessing.phase90_filter_info_2channel,
            ),
            ("Lo/Ro Center mix gain", &preprocessing.loro_center_mix_gain),
            (
                "Lo/Ro Surround mix gain",
                &preprocessing.loro_surround_mix_gain,
            ),
            (
                "Lo/Ro downmix loudness correction",
                &preprocessing.loro_downmix_loudness_correction,
            ),
            ("Lt/Rt Center mix gain", &preprocessing.ltrt_center_mix_gain),
            (
                "Lt/Rt Surround mix gain",
                &preprocessing.ltrt_surround_mix_gain,
            ),
            (
                "Lt/Rt downmix loudness correction",
                &preprocessing.ltrt_downmix_loudness_correction,
            ),
            ("LFE mix gain", &preprocessing.lfe_mix_gain),
            ("Preferred downmix", &preprocessing.preferred_downmix),
            (
                "Previous downmix type 5-channel",
                &preprocessing.previous_downmix_type_5channel,
            ),
            (
                "Previous upmix type 5-channel",
                &preprocessing.previous_upmix_type_5channel,
            ),
            (
                "Previous upmix type 3/4",
                &preprocessing.previous_upmix_type_3_4,
            ),
            (
                "Previous upmix type 3/2/2",
                &preprocessing.previous_upmix_type_3_2_2,
            ),
            ("Phase 90 filter info", &preprocessing.phase90_filter_info),
            (
                "Surround attenuation known",
                &preprocessing.surround_attenuation_known,
            ),
            (
                "LFE attenuation known",
                &preprocessing.lfe_attenuation_known,
            ),
        ],
    );
}

fn draw_dialogue_enhancement(table: &mut DetailTable, de: &InspectDialogueEnhancement) {
    detail_fields(
        table,
        &[
            ("Enabled", &de.enabled),
            ("Method", &de.method),
            ("Max gain", &de.max_gain),
            ("Channel configuration", &de.channel_configuration),
        ],
    );
}

fn draw_issues(table: &mut DetailTable, report: &InspectReport) {
    if report.issues.is_empty() {
        table.field_toned(
            "Status",
            "No bitstream conformance issues reported",
            ValueTone::Success,
        );
        return;
    }
    for issue in &report.issues {
        table.field_toned(
            format!("{} · {}", issue.severity, issue.code),
            &issue.message,
            ValueTone::Warning,
        );
        let context = issue_context(
            issue.frame_index,
            issue.presentation_id,
            issue.substream_index,
        );
        if !context.is_empty() {
            table.field("Context", context);
        }
    }
}

fn issue_context(frame: Option<u64>, presentation: Option<u32>, substream: Option<u32>) -> String {
    let mut parts = Vec::new();
    if let Some(frame) = frame {
        parts.push(format!("frame {frame}"));
    }
    if let Some(presentation) = presentation {
        parts.push(format!("presentation {presentation}"));
    }
    if let Some(substream) = substream {
        parts.push(format!("substream {substream}"));
    }
    parts.join(" · ")
}

fn draw_table_header(ui: &mut egui::Ui, grid: Readings, all_rows: &[DetailTableRow]) {
    let count = all_rows
        .iter()
        .filter(|row| matches!(row, DetailTableRow::Field { .. }))
        .count();
    let row = rows::band(ui, DETAIL_ROW_HEIGHT);
    ui.painter()
        .rect_filled(row.with_max_y(row.bottom() - 1.), 0., theme::SIDE);
    let [names, values] = rows::at(ui, row, grid.parts[0]);
    rows::first_column_text(ui, names, &tr::bitstream_column_field(), theme::LABEL);
    rows::text(ui, values, &tr::bitstream_column_value(), theme::LABEL);
    let count = tr::bitstream_field_count(count);
    rows::text(ui, values.with_min_x(grid.parts[2]), &count, theme::LABEL);
}

fn draw_table_row(ui: &mut egui::Ui, grid: Readings, row: &DetailTableRow) {
    match row {
        DetailTableRow::Section {
            title,
            state_id,
            default_open,
            open,
            depth,
        } => draw_section_row(
            ui,
            title,
            *state_id,
            *default_open,
            *open,
            *depth,
            DETAIL_ROW_HEIGHT,
        ),
        DetailTableRow::Field {
            label,
            value,
            depth,
            tone,
            ..
        } => draw_field_row(ui, grid, label, value, *depth, *tone),
    }
}

fn draw_section_row(
    ui: &mut egui::Ui,
    title: &str,
    state_id: egui::Id,
    default_open: bool,
    open: bool,
    depth: u8,
    height: f32,
) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        theme::HOVER
    } else {
        theme::SIDE
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::ZERO, fill);
    ui.painter().line_segment(
        [
            rect.left_bottom() - egui::vec2(0., 0.5),
            rect.right_bottom() - egui::vec2(0., 0.5),
        ],
        Stroke::new(1.0, theme::RULE_SOFT),
    );

    let mut displayed_open = open;
    if response.clicked() {
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            state_id,
            default_open,
        );
        state.toggle(ui);
        state.store(ui.ctx());
        displayed_open = !displayed_open;
    }

    // The triangle starts where the names above start, and the title where
    // the names of its own fields do.
    let left = rect.left() + INSET + f32::from(depth) * STEP;
    ui_kit::paint_disclosure_icon(
        ui,
        &response,
        egui::pos2(left + 4., rect.center().y - 0.5),
        displayed_open,
    );
    draw_cell_label(
        ui,
        table_cell_rect(rect, left + STEP, rect.right() - 10.0),
        RichText::new(title).size(12.0).strong().color(theme::INK),
    );
}

fn value_colour(tone: ValueTone) -> egui::Color32 {
    match tone {
        ValueTone::Normal => theme::TEXT,
        ValueTone::Absent => theme::MUTED,
        ValueTone::Success => theme::SUCCESS,
        ValueTone::Warning => theme::WARNING,
    }
}

fn draw_field_row(
    ui: &mut egui::Ui,
    grid: Readings,
    label: &str,
    value: &str,
    depth: u8,
    tone: ValueTone,
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), DETAIL_ROW_HEIGHT),
        egui::Sense::hover(),
    );
    let hovered = ui.rect_contains_pointer(rect);
    let row = rect.with_max_y(rect.bottom() - 1.);
    if hovered {
        ui.painter().rect_filled(row, 0., theme::HOVER);
    }
    ui.painter()
        .rect_filled(rect.with_min_y(row.bottom()), 0., theme::RULE_SOFT);
    let [names, values] = rows::at(ui, rect, grid.parts[0]);
    draw_cell_label(
        ui,
        names
            .with_min_x(names.left() + INSET + f32::from(depth) * STEP)
            .with_max_x(names.right() - 8.),
        RichText::new(label).size(11.5).color(theme::TEXT_SECONDARY),
    );
    // Boxed like the buttons above, and ending where they end.
    let copy = egui::Rect::from_min_max(
        egui::pos2(values.right() - 54., row.center().y - 10.),
        egui::pos2(values.right() - 10., row.center().y + 10.),
    );
    draw_cell_label(
        ui,
        // The fixed-width face sits a point higher in its line.
        values
            .with_min_x(values.left() + 10.)
            .with_max_x(copy.left() - 8.)
            .translate(egui::vec2(0., 1.)),
        RichText::new(value)
            .size(11.5)
            .monospace()
            .color(value_colour(tone)),
    );
    if hovered && pages::button(ui, copy, &tr::bitstream_copy_value(), false, true).clicked() {
        ui.ctx().copy_text(value.to_owned());
    }
}

fn draw_cell_label(ui: &mut egui::Ui, rect: egui::Rect, text: RichText) {
    // The face hangs low in its line box; this centres the letters.
    let rect = rect.translate(egui::vec2(0., -1.));
    let clip_rect = ui.clip_rect().intersect(rect);
    // A child of its own: the row already took its height.
    let mut cell = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    cell.set_clip_rect(clip_rect);
    cell.add(egui::Label::new(text).truncate());
}

fn table_cell_rect(row_rect: egui::Rect, left: f32, right: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(left.min(row_rect.right()), row_rect.top()),
        egui::pos2(right.max(left).min(row_rect.right()), row_rect.bottom()),
    )
}

fn detail_fields(table: &mut DetailTable, fields: &[(&str, &ReportedField)]) {
    for (label, field) in fields {
        let tone = match field.status {
            FieldStatus::Present => {
                if *label == "CRC errors"
                    && field.value.as_ref().and_then(serde_json::Value::as_u64) == Some(0)
                {
                    ValueTone::Success
                } else {
                    ValueTone::Normal
                }
            }
            FieldStatus::NotPresent => ValueTone::Absent,
            FieldStatus::Unknown | FieldStatus::Unsupported => ValueTone::Warning,
            FieldStatus::NotApplicable => ValueTone::Normal,
        };
        table.field_toned(*label, field_text(field, true), tone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};
    use crate::ui_kit::tests::{boxes, cut_labels, label_box, painted_frame_at, rules_at, window};
    use macindecode_ac4_inspect::{InspectCoreLayouts, InspectSource, InspectStream};

    fn text_bounds(output: &egui::FullOutput, text: &str) -> Option<egui::Rect> {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(value) if value.galley.job.text == text => {
                let bounds = value.visual_bounding_rect();
                // Glyphs snap to pixels while cell boundaries can be fractional.
                shape
                    .clip_rect
                    .expand(0.5)
                    .contains_rect(bounds)
                    .then_some(bounds)
            }
            _ => None,
        })
    }

    #[test]
    fn stage_sidebar_finds_fields_in_collapsed_groups_and_copies_values_and_reports() {
        for language in [Language::English, Language::SimplifiedChinese] {
            i18n::with_language(language, || {
                let ctx = egui::Context::default();
                theme::install(&ctx);
                let source = SelectedSource::from_path("sample.m4a".into()).unwrap();
                let state = InspectionState::Ready(Box::new(InspectionSnapshot {
                    report: InspectionReport::Apac(FieldReport {
                        summary: ["APAC".into(), "Stereo".into(), "Available".into()],
                        fields: vec![
                            ("Sample rate".into(), "48000 Hz".into()),
                            ("Channels".into(), "2".into()),
                        ],
                    }),
                    full_text: "Complete report".into(),
                }));
                // 329 x 187 points remain below the mini cover at 920 x 620.
                let frame = |time, events| {
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(329., 187.),
                            )),
                            time: Some(time),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            draw_sidebar(ui, &source, Some(&state));
                        },
                    );
                    out.textures_delta.clear();
                    out
                };
                let click = |pos, time| {
                    let events = |pressed| {
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]
                    };
                    frame(time, events(true));
                    frame(time + 0.05, events(false))
                };
                let copied = |out: &egui::FullOutput, text: &str| {
                    out.platform_output
                        .commands
                        .iter()
                        .any(|cmd| matches!(cmd,egui::OutputCommand::CopyText(t) if t == text))
                };
                let _ = frame(0., vec![]);
                let initial = frame(0.1, vec![]);
                // The section and both fields split all 142 points left
                // under the filter, including the space below the last field.
                let edges: Vec<_> = initial
                    .shapes
                    .iter()
                    .filter_map(|shape| {
                        let egui::Shape::LineSegment {
                            points: [a, b],
                            stroke,
                        } = &shape.shape
                        else {
                            return None;
                        };
                        (stroke.color == theme::RULE_SOFT && b.x - a.x > 320.).then_some(a.y + 0.5)
                    })
                    .collect();
                assert_eq!(edges.len(), 3, "{edges:?}");
                for (edge, index) in edges.iter().zip([1., 2., 3.]) {
                    assert!((edge - (45. + index * 142. / 3.)).abs() < 0.1, "{edges:?}");
                }
                let find = |out: &egui::FullOutput, label: &str| {
                    text_bounds(out, label)
                        .unwrap_or_else(|| panic!("missing {label}"))
                        .center()
                };
                let header = find(&initial, "APAC Stream");
                let rate = find(&initial, "48000 Hz");
                let report = find(&initial, &tr::bitstream_copy_report());
                assert!(copied(&click(rate, 0.2), "48000 Hz"));
                assert!(copied(&click(report, 0.4), "Complete report"));
                click(header, 0.6);
                let collapsed = frame(0.7, vec![]);
                assert!(text_bounds(&collapsed, "48000 Hz").is_none());
                click(find(&collapsed, &tr::stage_filter_fields()), 0.8);
                let result = frame(0.9, vec![egui::Event::Text("48000".into())]);
                find(&result, "48000 Hz");
                assert!(text_bounds(&result, "Channels").is_none());
                let empty = frame(1., vec![egui::Event::Text("xyz".into())]);
                find(&empty, &tr::bitstream_no_match());
            });
        }
    }

    fn details(report: InspectionReport) -> InspectionState {
        InspectionState::Ready(Box::new(InspectionSnapshot {
            report,
            full_text: "Test bitstream report".into(),
        }))
    }

    fn field_report(summary: [&str; 3]) -> FieldReport {
        FieldReport {
            summary: summary.map(str::to_owned),
            fields: vec![
                ("Sample rate".into(), "48000 Hz".into()),
                ("Channels".into(), "2".into()),
            ],
        }
    }

    /// Only the stream's own readings; the presentation's are not present.
    fn ac4_report() -> InspectReport {
        let absent = ReportedField {
            status: FieldStatus::NotPresent,
            value: None,
            unit: None,
            raw_code: None,
            reason: None,
        };
        let present = |value: u32, unit| ReportedField {
            status: FieldStatus::Present,
            value: Some(value.into()),
            unit: Some(unit),
            ..absent.clone()
        };
        InspectReport {
            source: InspectSource {
                kind: InspectSourceKind::Mp4,
                input: "track.m4a".into(),
                track_index: absent.clone(),
                frame_count: 5_152,
                duration: absent.clone(),
            },
            stream: InspectStream {
                codec: "AC-4".into(),
                bit_rate: present(768, "kb/s"),
                estimated_average_bit_rate: absent.clone(),
                bitstream_version: absent.clone(),
                frame_rate: present(25, "fps"),
                sample_rate: present(48_000, "Hz"),
                i_frame: absent.clone(),
                i_frame_interval: absent.clone(),
                sync_word: absent.clone(),
                crc_errors: absent.clone(),
                number_of_presentations: absent.clone(),
                number_of_audio_substreams: absent,
            },
            presentations: Vec::new(),
            audio_substreams: Vec::new(),
            issues: Vec::new(),
            core_layouts: InspectCoreLayouts::default(),
        }
    }

    fn drawn(
        ctx: &egui::Context,
        size: egui::Vec2,
        density: f32,
        state: &InspectionState,
    ) -> egui::FullOutput {
        let source = SelectedSource::from_path("track.m4a".into()).unwrap();
        let mut output = ctx.run_ui(window(size, density), |ui| {
            draw_details(ui, &source, Some(state));
        });
        output.textures_delta.clear();
        output
    }

    /// One set of lines for the whole window: the summary, both rows of
    /// buttons and the table divide at the same places at any width.
    #[test]
    fn summary_buttons_and_table_share_one_set_of_columns() {
        let apac = ["APAC · 48000 Hz", "9.1.6 · 16 ch", "Not applied"];
        let reports = [
            (1., details(InspectionReport::Apac(field_report(apac)))),
            (2., details(InspectionReport::Ac4(Box::new(ac4_report())))),
        ];
        for language in Language::ALL {
            i18n::with_language(language, || {
                for (rows, state) in &reports {
                    for (width, density) in [(576., 1.), (636., 1.25), (760., 2.), (1200., 1.)] {
                        let ctx = egui::Context::default();
                        theme::install(&ctx);
                        let size = egui::vec2(width, 420.);
                        let output = drawn(&ctx, size, density, state);
                        check_columns(&output, size, *rows, &format!("{language:?} {width}"));
                    }
                }
            });
        }
    }

    fn check_columns(output: &egui::FullOutput, size: egui::Vec2, rows: f32, what: &str) {
        let width = size.x;
        let grid = Readings::new(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
        let [first, second, third] = grid.parts;
        let band = |top: f32, height: f32| {
            egui::Rect::from_min_size(egui::pos2(0., top), egui::vec2(width, height))
        };
        let expect = |band, places: &[(f32, f32)]| {
            let found = boxes(output, band, 30.);
            assert_eq!(found.len(), places.len(), "{what}: {found:?}");
            for (frame, (left, right)) in found.iter().zip(places) {
                assert!(
                    (frame.left() - left).abs() < 0.01 && (frame.right() - right).abs() < 0.01,
                    "{what}: {frame:?} should be {left}..{right}"
                );
            }
        };
        let ends = [(second + 10., third - 10.), (third + 10., width - 10.)];
        expect(band(0., 57.), &ends);
        let mut top = 57.;
        while top < 57. + rows * ui_kit::NAV_CELL_HEIGHT {
            let line = rules_at(output, top + 29.);
            assert_eq!(line, [grid.name, first, second, third], "{what}");
            top += ui_kit::NAV_CELL_HEIGHT;
        }
        let tools = band(top, ui_kit::NAV_CELL_HEIGHT);
        let starts = [(INSET, first - 10.), (first + 10., second - 10.)];
        expect(tools, &[starts, ends].concat());
        let header = rules_at(output, tools.bottom() + DETAIL_ROW_HEIGHT / 2.);
        assert_eq!(header, [first], "{what}");
        // The buttons of a row share a baseline, with descenders or without.
        let labels = [
            tr::bitstream_hide_absent(),
            tr::bitstream_expand_all(),
            tr::bitstream_collapse_all(),
        ]
        .map(|label| label_box(output, &label).top());
        assert!(
            labels.iter().all(|y| (y - labels[0]).abs() < 0.01),
            "{what}"
        );
        let cut = cut_labels(output);
        for label in [
            tr::bitstream_reveal_file(),
            tr::bitstream_copy_report(),
            tr::bitstream_hide_absent(),
            tr::bitstream_cell_sample_rate(),
        ] {
            assert!(!cut.contains(&label.as_str()), "{what}: {label} is cut");
        }
    }

    /// Wherever the third-party decoder is named, its name is complete.
    #[cfg(feature = "openjoc")]
    #[test]
    fn the_summary_names_the_experimental_decoder_in_full() {
        let decoder = crate::decoder::OPENJOC_LABEL;
        let summary = [decoder, "5.1 (L R C LFE Ls Rs)", "JOC objects · 5.1.4"];
        let state = details(InspectionReport::Eac3(field_report(summary)));
        for language in Language::ALL {
            i18n::with_language(language, || {
                let ctx = egui::Context::default();
                theme::install(&ctx);
                let output = drawn(&ctx, egui::vec2(576., 420.), 1., &state);
                label_box(&output, decoder);
                assert!(!cut_labels(&output).contains(&decoder), "{language:?}");
            });
        }
    }

    #[test]
    fn long_file_names_leave_room_for_report_actions_feedback_and_fields() {
        let path = format!(
            "/Users/Listener/Music/Albums/{}.m4a",
            "屈しない恋 雪菜 和紗 ".repeat(5)
        );
        let source = SelectedSource::from_path(path.clone().into()).unwrap();
        let report = field_report(["APAC · 48000 Hz", "Stereo · 2 ch", "Available"]);
        let state = details(InspectionReport::Apac(report));

        for (width, height) in [(576., 420.), (760., 680.)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let frame = |time, events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        draw_details(ui, &source, Some(&state));
                    },
                );
                output.textures_delta.clear();
                output
            };
            let idle = frame(0.0, vec![]);
            let button = |output, label: &str| {
                let text = text_bounds(output, label).unwrap_or_else(|| panic!("missing {label}"));
                painted_frame_at(output, text.center())
            };
            let copy = button(&idle, "Copy report");
            let reveal = button(&idle, "Reveal file");
            for label in ["Codec", "Field", "2 fields", "APAC Stream", "48000 Hz"] {
                let bounds = text_bounds(&idle, label).unwrap_or_else(|| panic!("missing {label}"));
                assert!(
                    screen.contains_rect(bounds),
                    "{label} at {bounds:?} outside {screen:?}"
                );
            }
            for label in [source.display_name(), &path] {
                let bounds = text_bounds(&idle, label).expect("source text");
                assert!(screen.contains_rect(bounds));
                assert!(bounds.right() <= reveal.left());
            }

            let pos = copy.center();
            let click = |pressed| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            };
            frame(0.1, click(true));
            let copied = frame(0.2, click(false));
            assert!(copied.platform_output.commands.iter().any(
                |command| matches!(command, egui::OutputCommand::CopyText(text) if text == "Test bitstream report")
            ));
            // The button itself says so for two seconds, and nothing moves.
            let away = egui::Event::PointerMoved(egui::pos2(0., 0.));
            let still_copied = frame(0.3, vec![away]);
            assert_eq!(button(&still_copied, "Copied"), copy);
            assert_eq!(button(&still_copied, "Reveal file"), reveal);
            assert!(text_bounds(&still_copied, "Copy report").is_none());
            assert_eq!(button(&frame(2.3, vec![]), "Copy report"), copy);
        }
    }

    #[test]
    fn the_copy_button_stays_clickable_under_the_pointer() {
        i18n::with_language(Language::English, || check_copy_button("Copy"));
        i18n::with_language(Language::SimplifiedChinese, || check_copy_button("复制"));
    }

    fn check_copy_button(label: &str) {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let pos = egui::pos2(475.0, 20.0);
        let mut copied = Vec::new();
        for frame in 0..9 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if frame == 6 || frame == 7 {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: frame == 6,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500.0, 180.0),
                    )),
                    time: Some(f64::from(frame) / 10.0),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let grid = Readings::new(ui.max_rect());
                        draw_field_row(ui, grid, "Rate", "48000 Hz", 0, ValueTone::Normal);
                    });
                },
            );
            output.textures_delta.clear();
            if frame == 5 {
                text_bounds(&output, label).expect(label);
            }
            for command in output.platform_output.commands {
                if let egui::OutputCommand::CopyText(text) = command {
                    copied.push(text);
                }
            }
        }
        assert_eq!(copied, ["48000 Hz"]);
    }

    #[test]
    fn bulk_disclosure_reaches_sections_beneath_closed_parents() {
        let context = egui::Context::default();
        let draw = |target| {
            let mut table = DetailTable::new(&context, &DetailsFilterState::default(), target);
            table.group("Parent", egui::Id::new("parent"), false, 0, |table| {
                table.group("Child", egui::Id::new("child"), false, 1, |table| {
                    table.field("Detail", "value");
                });
            });
            table.rows
        };
        assert_eq!(draw(None).len(), 1);
        assert_eq!(draw(Some(true)).len(), 3);
        assert_eq!(draw(None).len(), 3);
        assert_eq!(draw(Some(false)).len(), 1);
        assert!(
            !egui::collapsing_header::CollapsingState::load(&context, egui::Id::new("child"))
                .unwrap()
                .is_open()
        );
    }

    #[test]
    fn hide_absent_keeps_unavailable_field_diagnostics() {
        let mut table = DetailTable::new(
            &egui::Context::default(),
            &DetailsFilterState {
                hide_absent: true,
                ..Default::default()
            },
            None,
        );
        for status in [
            FieldStatus::NotPresent,
            FieldStatus::Unknown,
            FieldStatus::Unsupported,
            FieldStatus::NotApplicable,
        ] {
            let field = ReportedField {
                status,
                value: None,
                unit: None,
                raw_code: None,
                reason: Some("unreadable".into()),
            };
            let before = table.rows.len();
            detail_fields(&mut table, &[("Test", &field)]);
            assert_eq!(table.rows.len() > before, status != FieldStatus::NotPresent);
        }
    }

    #[test]
    fn maps_only_confirmed_object_core_bit_rate_tiers() {
        assert_eq!(object_core_layout(768), Some("5.1.4 (9.1)"));
        assert_eq!(object_core_layout(1_500), Some("7.1.4 (11.1)"));
        assert_eq!(object_core_layout(1_024), None);
    }

    #[test]
    fn maps_object_profiles_from_the_reported_compatibility_level() {
        assert_eq!(object_profile(3), Some("16 objects (L3)"));
        assert_eq!(object_profile(4), Some("20 objects (L4)"));
        assert_eq!(object_profile(2), None);
    }

    #[test]
    fn compact_content_hides_only_the_main_role_and_redundant_configuration() {
        assert_eq!(
            compact_content_summary("Object-Based main (single_group)"),
            "Object-Based"
        );
        assert_eq!(
            compact_content_summary("Object-Based main (presentation_config_3)"),
            "Object-Based (presentation_config_3)"
        );
        assert_eq!(
            compact_content_summary("Object-Based alternative (single_group)"),
            "Object-Based alternative"
        );
        assert_eq!(compact_content_summary("Main Street"), "Main Street");
    }
}
