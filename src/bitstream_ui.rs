use std::time::Duration;

use eframe::egui::{self, Align, Layout, RichText, Stroke};
use macindecode_ac4_inspect::{
    FieldStatus, InspectAudioSubstream, InspectDialogueEnhancement, InspectDownmix, InspectDrc,
    InspectLoudness, InspectMixing, InspectPreprocessing, InspectPresentation, InspectReport,
    InspectSourceKind, ReportedField,
};

use crate::i18n::tr;
use crate::inspection::{
    FieldReport, InspectionReport, InspectionSnapshot, InspectionState, field_summary_text,
    field_text,
};
use crate::model::SelectedSource;
use crate::theme;
use crate::ui_kit::{self, BadgeTone};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitstreamAction {
    ToggleDetails,
    Retry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct DetailsFilterState {
    query: String,
    hide_absent: bool,
}

fn apac_labels() -> [String; 3] {
    [
        tr::bitstream_apac_codec(),
        tr::bitstream_apac_layout(),
        tr::bitstream_apac_metadata(),
    ]
}

#[cfg(feature = "openjoc")]
fn eac3_labels() -> [String; 3] {
    [
        tr::bitstream_eac3_decoder(),
        tr::bitstream_eac3_layout(),
        tr::bitstream_eac3_playback(),
    ]
}

pub fn draw_card(
    ui: &mut egui::Ui,
    source: Option<&SelectedSource>,
    state: Option<&InspectionState>,
    apac_loudness: Option<&str>,
) -> Option<BitstreamAction> {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        match (source, state) {
            (None, _) => draw_empty_card(ui),
            (Some(_), Some(InspectionState::Pending) | None) => draw_pending_card(ui),
            (Some(_), Some(InspectionState::Ready(snapshot))) => {
                draw_ready_card(ui, snapshot, apac_loudness)
            }
            (Some(_), Some(InspectionState::Failed(error))) => draw_failed_card(ui, error),
        }
    })
    .inner
}

fn draw_empty_card(ui: &mut egui::Ui) -> Option<BitstreamAction> {
    placeholder_rows(ui);
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr::bitstream_select_item())
                .size(11.0)
                .color(theme::MUTED),
        );
    });
    None
}

fn draw_pending_card(ui: &mut egui::Ui) -> Option<BitstreamAction> {
    placeholder_rows(ui);
    ui.separator();
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(
            RichText::new(tr::bitstream_inspecting())
                .size(11.0)
                .color(theme::MUTED),
        );
    });
    None
}

fn draw_ready_card(
    ui: &mut egui::Ui,
    snapshot: &InspectionSnapshot,
    apac_loudness: Option<&str>,
) -> Option<BitstreamAction> {
    let codec_badge = report_codec_badge(&snapshot.report);

    match &snapshot.report {
        InspectionReport::Apac(report) => {
            let [codec, layout, _] = &report.summary;
            let [codec_label, layout_label, _] = apac_labels();
            compact_key_value(ui, &codec_label, codec, 11.5);
            compact_key_value(ui, &layout_label, layout, 11.5);
            let not_measured = tr::bitstream_not_measured();
            compact_key_value(
                ui,
                &tr::bitstream_loudness_peak(),
                apac_loudness.unwrap_or(&not_measured),
                10.0,
            )
            .on_hover_text(tr::bitstream_loudness_peak_hint());
        }
        #[cfg(feature = "openjoc")]
        InspectionReport::Eac3(report) => summary_rows(ui, eac3_labels(), &report.summary),
        InspectionReport::Ac4(report) => {
            let presentation = report.presentations.first();
            let values = [
                bit_rate_and_core_text(report),
                content_summary_text(report),
                presentation.map_or_else(tr::bitstream_not_present, |presentation| {
                    format!(
                        "{} · {}",
                        field_summary_text(&presentation.loudness.loudness),
                        field_summary_text(&presentation.loudness.maximum_true_peak)
                    )
                }),
            ];
            summary_rows(
                ui,
                [
                    tr::bitstream_bit_rate_core(),
                    tr::bitstream_content(),
                    tr::bitstream_loudness_peak(),
                ],
                &values,
            );
            let presentation_count = report.presentations.len();
            let substream_count = report.audio_substreams.len();
            let issue_count = report.issues.len();
            ui.label(
                RichText::new(tr::bitstream_counts(
                    issue_count,
                    presentation_count,
                    substream_count,
                ))
                .size(10.5)
                .monospace()
                .color(if issue_count == 0 {
                    theme::MUTED
                } else {
                    theme::WARNING
                }),
            );
        }
    }
    ui_kit::hairline(ui);
    let mut action = None;
    ui.horizontal(|ui| {
        ui_kit::badge(ui, &codec_badge, BadgeTone::Accent);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_sized(
                    [74.0, 24.0],
                    egui::Button::new(
                        RichText::new(tr::bitstream_details())
                            .size(11.5)
                            .color(theme::TEXT),
                    )
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, ui_kit::BORDER_STRONG))
                    .corner_radius(egui::CornerRadius::ZERO),
                )
                .clicked()
            {
                action = Some(BitstreamAction::ToggleDetails);
            }
        });
    });
    action
}

fn draw_failed_card(ui: &mut egui::Ui, error: &str) -> Option<BitstreamAction> {
    placeholder_rows(ui);
    ui.separator();

    let mut action = None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr::bitstream_failed())
                .size(11.0)
                .color(theme::WARNING),
        )
        .on_hover_text(error);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_sized([76.0, 28.0], egui::Button::new(tr::bitstream_retry()))
                .clicked()
            {
                action = Some(BitstreamAction::Retry);
            }
        });
    });
    action
}

fn placeholder_rows(ui: &mut egui::Ui) {
    summary_rows(
        ui,
        [
            tr::bitstream_codec(),
            tr::bitstream_content(),
            tr::bitstream_metadata(),
        ],
        &["—"; 3],
    );
}

fn summary_rows(ui: &mut egui::Ui, labels: [String; 3], values: &[impl AsRef<str>; 3]) {
    for (label, value) in labels.into_iter().zip(values) {
        compact_key_value(ui, &label, value.as_ref(), 11.5);
    }
}

fn compact_key_value(ui: &mut egui::Ui, key: &str, value: &str, size: f32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(11.5).color(theme::MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .size(size)
                        .monospace()
                        .color(theme::TEXT),
                )
                .truncate(),
            );
        });
    })
    .response
}

fn report_codec_badge(report: &InspectionReport) -> String {
    match report {
        InspectionReport::Ac4(ac4) => format!("AC-4 · {}", source_kind_text(ac4.source.kind)),
        InspectionReport::Apac(_) => "APAC · MP4".into(),
        #[cfg(feature = "openjoc")]
        InspectionReport::Eac3(_) => "E-AC-3 JOC".into(),
    }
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
            details_header(ui, source, state);
            ui_kit::hairline(ui);
            match state {
                Some(InspectionState::Ready(snapshot)) => {
                    draw_ready_details(ui, &snapshot.report);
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

fn details_header(ui: &mut egui::Ui, source: &SelectedSource, state: Option<&InspectionState>) {
    let snapshot = match state {
        Some(InspectionState::Ready(snapshot)) => Some(snapshot.as_ref()),
        _ => None,
    };
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .inner_margin(egui::Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(source.display_name())
                        .size(16.0)
                        .strong()
                        .color(theme::INK),
                );
                if let Some(snapshot) = snapshot {
                    ui_kit::badge(ui, &report_codec_badge(&snapshot.report), BadgeTone::Accent);
                    if let InspectionReport::Ac4(ac4) = &snapshot.report {
                        let count = ac4.issues.len();
                        ui_kit::badge(
                            ui,
                            &if count == 0 {
                                tr::bitstream_issues_none()
                            } else {
                                tr::bitstream_issues(count)
                            },
                            if count == 0 {
                                BadgeTone::Success
                            } else {
                                BadgeTone::Warning
                            },
                        );
                    }
                }
            });
            let path = source.path().display().to_string();
            ui.add(
                egui::Label::new(
                    RichText::new(&path)
                        .size(11.0)
                        .monospace()
                        .color(theme::MUTED),
                )
                .truncate()
                .show_tooltip_when_elided(false),
            )
            .on_hover_text(&path);
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), ui_kit::CONTROL_HEIGHT),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let copied = snapshot.is_some_and(|snapshot| copy_report(ui, source, snapshot));
                    if ui_kit::secondary_button(ui, &tr::bitstream_reveal_file()).clicked() {
                        let _ = opener::reveal(source.path());
                    }
                    if copied {
                        ui.colored_label(theme::SUCCESS, tr::bitstream_copied());
                    }
                },
            );

            if let Some(snapshot) = snapshot {
                ui.add_space(12.0);
                draw_kpi_strip(ui, &snapshot.report);
            }
        });
}

fn copy_report(ui: &mut egui::Ui, source: &SelectedSource, snapshot: &InspectionSnapshot) -> bool {
    let feedback_id = ui.make_persistent_id("copy-report-feedback");
    let source_id = egui::Id::new(source.path());
    let now = ui.input(|input| input.time);
    if ui_kit::primary_button(ui, &tr::bitstream_copy_report()).clicked() {
        let duration = Duration::from_secs(2);
        ui.ctx().copy_text(snapshot.full_text.clone());
        ui.data_mut(|data| {
            data.insert_temp(feedback_id, (source_id, now + duration.as_secs_f64()))
        });
    }
    let feedback = ui.data(|data| data.get_temp::<(egui::Id, f64)>(feedback_id));
    if let Some((id, until)) = feedback
        && id == source_id
        && now < until
    {
        ui.request_repaint_after(Duration::from_secs_f64(until - now));
        return true;
    }
    false
}

fn draw_kpi_strip(ui: &mut egui::Ui, report: &InspectionReport) {
    match report {
        InspectionReport::Ac4(ac4) => {
            let presentation = ac4.presentations.first();
            let loudness = presentation.map_or_else(
                || "—".to_owned(),
                |p| field_summary_text(&p.loudness.loudness),
            );
            let peak = presentation.map_or_else(tr::bitstream_no_peak, |p| {
                tr::bitstream_true_peak(field_summary_text(&p.loudness.maximum_true_peak))
            });
            let rate_info = format!(
                "{} · {}",
                field_summary_text(&ac4.stream.sample_rate),
                field_summary_text(&ac4.stream.frame_rate)
            );
            let frames = tr::bitstream_frames(ac4.source.frame_count);
            ui.columns(4, |cols| {
                ui_kit::kpi_tile(
                    &mut cols[0],
                    &tr::bitstream_tile_bit_rate(),
                    &bit_rate_and_core_text(ac4),
                    &ac4.stream.codec,
                );
                ui_kit::kpi_tile(
                    &mut cols[1],
                    &tr::bitstream_tile_content(),
                    &content_summary_text(ac4),
                    &format!(
                        "{} P · {} SS",
                        ac4.presentations.len(),
                        ac4.audio_substreams.len()
                    ),
                );
                ui_kit::kpi_tile(
                    &mut cols[2],
                    &tr::bitstream_tile_loudness(),
                    &loudness,
                    &peak,
                );
                ui_kit::kpi_tile(
                    &mut cols[3],
                    &tr::bitstream_tile_health(),
                    &rate_info,
                    &frames,
                );
            });
        }
        InspectionReport::Apac(apac) => {
            field_report_tiles(
                ui,
                apac,
                &apac_labels(),
                ["", &tr::bitstream_channel_array(), ""],
            );
        }
        #[cfg(feature = "openjoc")]
        InspectionReport::Eac3(eac3) => {
            field_report_tiles(ui, eac3, &eac3_labels(), ["OpenJOC", "E-AC-3 + JOC", ""]);
        }
    }
}

fn field_report_tiles(
    ui: &mut egui::Ui,
    report: &FieldReport,
    labels: &[String; 3],
    notes: [&str; 3],
) {
    ui.columns(labels.len(), |cols| {
        for (i, col) in cols.iter_mut().enumerate() {
            ui_kit::kpi_tile(col, &labels[i], &report.summary[i], notes[i]);
        }
    });
}

#[allow(clippy::too_many_lines)]
fn draw_ready_details(ui: &mut egui::Ui, report: &InspectionReport) {
    let filter_id = egui::Id::new("bitstream-details-filter-state");
    let mut filter = ui
        .ctx()
        .data_mut(|d| d.get_temp::<DetailsFilterState>(filter_id))
        .unwrap_or_default();

    let mut set_all_open = None;
    let previous_filter = filter.clone();
    let mut all_rows = collect_details(ui.ctx(), report, &filter, None);
    let field_count = all_rows
        .iter()
        .filter(|row| matches!(row, DetailTableRow::Field { .. }))
        .count();

    // Filter & expand/collapse toolbar
    egui::Frame::NONE
        .fill(theme::STAGE)
        .inner_margin(egui::Margin::symmetric(20, 8))
        .show(ui, |ui| {
            let show_clear = !filter.query.is_empty();
            let ((), clear) = egui::containers::Sides::new().shrink_left().show(
                ui,
                |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut filter.query)
                            .hint_text(tr::bitstream_filter_hint())
                            .desired_width(f32::INFINITY),
                    );
                },
                |ui| {
                    if ui_kit::secondary_button(ui, &tr::bitstream_collapse_all()).clicked() {
                        set_all_open = Some(false);
                    }
                    if ui_kit::secondary_button(ui, &tr::bitstream_expand_all()).clicked() {
                        set_all_open = Some(true);
                    }
                    ui_kit::badge(
                        ui,
                        &tr::bitstream_field_count(field_count),
                        BadgeTone::Neutral,
                    );
                    ui.checkbox(&mut filter.hide_absent, tr::bitstream_hide_absent());
                    show_clear && ui.small_button(tr::bitstream_clear()).clicked()
                },
            );
            if clear {
                filter.query.clear();
            }
        });
    ui_kit::hairline(ui);

    if set_all_open.is_some() || filter != previous_filter {
        all_rows = collect_details(ui.ctx(), report, &filter, set_all_open);
    }
    ui.ctx().data_mut(|d| d.insert_temp(filter_id, filter));

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        draw_table_header(ui);
        if all_rows.is_empty() {
            egui::Frame::NONE
                .inner_margin(egui::Margin::same(24))
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(tr::bitstream_no_match())
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                    });
                });
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("bitstream-details-scroll")
            .auto_shrink([false, false])
            .animated(false)
            .show_rows(ui, DETAIL_ROW_HEIGHT, all_rows.len(), |ui, visible_rows| {
                for row_index in visible_rows {
                    draw_table_row(ui, &all_rows[row_index]);
                }
            });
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

const DETAIL_ROW_HEIGHT: f32 = 28.0;
const DETAIL_HEADER_HEIGHT: f32 = 30.0;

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
        alternate: bool,
        tone: ValueTone,
    },
}

struct DetailTable {
    context: egui::Context,
    rows: Vec<DetailTableRow>,
    field_depth: u8,
    alternate: bool,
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
            rows: Vec::new(),
            field_depth: 0,
            alternate: false,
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
            let previous_alternate = self.alternate;
            contents(self);
            if !open {
                self.alternate = previous_alternate;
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
            alternate: self.alternate,
            tone,
        });
        self.alternate = !self.alternate;
    }
}

fn collect_details(
    context: &egui::Context,
    report: &InspectionReport,
    filter: &DetailsFilterState,
    set_all_open: Option<bool>,
) -> Vec<DetailTableRow> {
    let mut table = DetailTable::new(context, filter, set_all_open);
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

fn draw_table_header(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), DETAIL_HEADER_HEIGHT),
        egui::Sense::hover(),
    );
    let divider_x = rect.left() + detail_field_width(rect.width());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::ZERO, theme::STAGE);
    draw_table_dividers(ui, rect, divider_x);

    draw_cell_label(
        ui,
        table_cell_rect(rect, rect.left() + 14.0, divider_x - 10.0),
        RichText::new(tr::bitstream_column_field().to_uppercase())
            .size(11.0)
            .strong()
            .color(theme::MUTED),
    );
    draw_cell_label(
        ui,
        table_cell_rect(rect, divider_x + 14.0, rect.right() - 10.0),
        RichText::new(tr::bitstream_column_value().to_uppercase())
            .size(11.0)
            .strong()
            .color(theme::MUTED),
    );
}

fn draw_table_row(ui: &mut egui::Ui, row: &DetailTableRow) {
    match row {
        DetailTableRow::Section {
            title,
            state_id,
            default_open,
            open,
            depth,
        } => draw_section_row(ui, title, *state_id, *default_open, *open, *depth),
        DetailTableRow::Field {
            label,
            value,
            depth,
            alternate,
            tone,
        } => draw_field_row(ui, label, value, *depth, *alternate, *tone),
    }
}

fn draw_section_row(
    ui: &mut egui::Ui,
    title: &str,
    state_id: egui::Id,
    default_open: bool,
    open: bool,
    depth: u8,
) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), DETAIL_ROW_HEIGHT),
        egui::Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        theme::HOVER
    } else if depth == 0 {
        ui_kit::SECTION_BG
    } else {
        theme::STAGE
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::ZERO, fill);
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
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

    let left = rect.left() + 12.0 + f32::from(depth) * 18.0;
    let indent = ui.spacing().indent;
    ui_kit::paint_disclosure_icon(
        ui,
        &response,
        egui::pos2(left + indent / 2.0, rect.center().y),
        displayed_open,
    );
    draw_cell_label(
        ui,
        table_cell_rect(rect, left + indent, rect.right() - 10.0),
        RichText::new(title).size(12.0).strong().color(theme::INK),
    );
}

fn draw_field_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    depth: u8,
    alternate: bool,
    tone: ValueTone,
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), DETAIL_ROW_HEIGHT),
        egui::Sense::hover(),
    );
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if hovered {
        theme::HOVER
    } else if alternate {
        theme::BACKGROUND
    } else {
        theme::SURFACE
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::ZERO, fill);

    let divider_x = rect.left() + detail_field_width(rect.width());
    draw_table_dividers(ui, rect, divider_x);
    let label_left = rect.left() + 14.0 + f32::from(depth) * 18.0;
    draw_cell_label(
        ui,
        table_cell_rect(rect, label_left, divider_x - 10.0),
        RichText::new(label).size(11.5).color(theme::MUTED),
    );

    let value_color = match tone {
        ValueTone::Normal => theme::TEXT,
        ValueTone::Absent => theme::MUTED,
        ValueTone::Success => theme::SUCCESS,
        ValueTone::Warning => theme::WARNING,
    };
    draw_cell_label(
        ui,
        table_cell_rect(rect, divider_x + 14.0, rect.right() - 58.0),
        RichText::new(value)
            .size(11.5)
            .monospace()
            .color(value_color),
    );

    if hovered {
        let btn_rect = egui::Rect::from_min_max(
            egui::pos2(
                (rect.right() - 52.0).max(divider_x + 20.0),
                rect.center().y - 10.0,
            ),
            egui::pos2(rect.right() - 8.0, rect.center().y + 10.0),
        );
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(btn_rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        child_ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
        child_ui.spacing_mut().interact_size.y = 20.0;
        if child_ui
            .add(
                egui::Button::new(
                    RichText::new(tr::bitstream_copy_value())
                        .size(10.5)
                        .color(theme::TEXT),
                )
                .fill(theme::SURFACE)
                .stroke(Stroke::new(1.0, ui_kit::BORDER_STRONG))
                .corner_radius(egui::CornerRadius::ZERO)
                .min_size(egui::vec2(44.0, 20.0)),
            )
            .clicked()
        {
            ui.ctx().copy_text(value.to_owned());
        }
    }
}

fn draw_table_dividers(ui: &egui::Ui, rect: egui::Rect, divider_x: f32) {
    ui.painter().line_segment(
        [
            egui::pos2(divider_x, rect.top()),
            egui::pos2(divider_x, rect.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER),
    );
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, theme::BORDER),
    );
}

fn draw_cell_label(ui: &mut egui::Ui, rect: egui::Rect, text: RichText) {
    let clip_rect = ui.clip_rect().intersect(rect);
    let _ = ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_clip_rect(clip_rect);
            ui.add(egui::Label::new(text).truncate());
        },
    );
}

fn table_cell_rect(row_rect: egui::Rect, left: f32, right: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(left.min(row_rect.right()), row_rect.top()),
        egui::pos2(right.max(left).min(row_rect.right()), row_rect.bottom()),
    )
}

fn detail_field_width(total_width: f32) -> f32 {
    (total_width * 0.30)
        .clamp(180.0, 500.0)
        .min(total_width * 0.46)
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
    use super::{compact_content_summary, detail_field_width, object_core_layout, object_profile};
    use eframe::egui;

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
    fn apac_card_labels_match_the_values_at_sidebar_width() {
        use super::*;
        let source = SelectedSource::from_path("track.m4a".into()).unwrap();
        let values = [
            "APAC · 48000 Hz",
            "7.1.4 · 12 ch",
            "-18.2 LUFS · -12.4 dBTP",
        ];
        let state = InspectionState::Ready(Box::new(InspectionSnapshot {
            report: InspectionReport::Apac(FieldReport {
                summary: [values[0].into(), values[1].into(), "Not applied".into()],
                fields: Vec::new(),
            }),
            full_text: String::new(),
        }));
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(310.0 - 2.0 * 18.0);
            ui_kit::card(ui, |ui| {
                draw_card(ui, Some(&source), Some(&state), Some(values[2]));
            });
        });
        output.textures_delta.clear();
        for (label, value) in ["Codec / sample rate", "Channel layout", "Loudness / peak"]
            .into_iter()
            .zip(values)
        {
            let key = text_bounds(&output, label).expect(label);
            let text = text_bounds(&output, value).expect(value);
            assert!(key.right() < text.left() && key.y_range().contains(text.center().y));
            assert!(output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Text(t) if t.galley.job.text == value && !t.galley.elided
            )));
        }
    }

    #[test]
    fn apac_details_summary_tiles_have_matching_bounds() {
        use super::*;
        let source = SelectedSource::from_path("track.m4a".into()).unwrap();
        let state = InspectionState::Ready(Box::new(InspectionSnapshot {
            report: InspectionReport::Apac(FieldReport {
                summary: ["APAC · 48000 Hz", "9.1.6 · 16 ch", "Not applied"].map(str::to_owned),
                fields: Vec::new(),
            }),
            full_text: String::new(),
        }));
        for (width, density) in [(760., 1.), (560., 1.25), (760., 2.)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 420.),
                )),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut output = ctx.run_ui(input, |ui| {
                draw_details(ui, &source, Some(&state));
            });
            output.textures_delta.clear();
            let cards = apac_labels().map(|label| {
                let title = text_bounds(&output, &label).expect(&label);
                ui_kit::tests::painted_frame_at(&output, title.center())
            });
            for card in &cards[1..] {
                assert_eq!(card.y_range(), cards[0].y_range(), "{cards:?}");
                assert!((card.width() - cards[0].width()).abs() < 1., "{cards:?}");
            }
        }
    }

    #[test]
    fn long_file_names_leave_room_for_report_actions_feedback_and_fields() {
        use super::*;
        let path = format!(
            "/Users/Listener/Music/Albums/{}.m4a",
            "屈しない恋 雪菜 和紗 ".repeat(5)
        );
        let source = SelectedSource::from_path(path.clone().into()).unwrap();
        let state = InspectionState::Ready(Box::new(InspectionSnapshot {
            report: InspectionReport::Apac(FieldReport {
                summary: ["APAC".into(), "Stereo".into(), "Available".into()],
                fields: vec![
                    ("Sample rate".into(), "48000 Hz".into()),
                    ("Channels".into(), "2".into()),
                ],
            }),
            full_text: "Test bitstream report".into(),
        }));

        for (width, height) in [(560., 420.), (760., 680.)] {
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
            let button = |output, label| {
                let text = text_bounds(output, label).unwrap();
                ui_kit::tests::painted_frame_at(output, text.center())
            };
            let copy = button(&idle, "Copy report");
            let reveal = button(&idle, "Reveal file");
            let hide = text_bounds(&idle, "Hide absent").unwrap();
            let count = text_bounds(&idle, "2 fields").unwrap();
            assert!(hide.right() < count.left());
            for label in [
                "Codec / sample rate",
                "Sample rate",
                "FIELD",
                "APAC Stream",
                "48000 Hz",
            ] {
                let bounds = text_bounds(&idle, label).unwrap_or_else(|| panic!("missing {label}"));
                assert!(
                    screen.contains_rect(bounds),
                    "{label} at {bounds:?} outside {screen:?}"
                );
            }
            for label in [source.display_name(), &path] {
                let bounds = text_bounds(&idle, label).expect("source text");
                assert!(screen.contains_rect(bounds));
                assert!(bounds.bottom() <= reveal.top().min(copy.top()));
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
            let feedback = text_bounds(&copied, "Copied to clipboard").expect("copy feedback");
            assert!(screen.contains_rect(feedback));
            assert!(feedback.right() <= reveal.left());
            // Use a frame without the pointer hover when comparing painted bounds.
            let away = egui::Event::PointerMoved(egui::pos2(0., 0.));
            let still_copied = frame(0.3, vec![away]);
            assert!(text_bounds(&still_copied, "Copied to clipboard").is_some());
            assert_eq!(button(&still_copied, "Copy report"), copy);
            assert_eq!(button(&still_copied, "Reveal file"), reveal);
            assert!(text_bounds(&frame(2.3, vec![]), "Copied to clipboard").is_none());
        }
    }

    #[test]
    fn the_copy_button_stays_clickable_under_the_pointer() {
        use crate::i18n::{self, Language};
        i18n::with_language(Language::English, || check_copy_button("Copy"));
        i18n::with_language(Language::SimplifiedChinese, || check_copy_button("复制"));
    }

    fn check_copy_button(label: &str) {
        use super::*;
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
                        draw_field_row(ui, "Rate", "48000 Hz", 0, false, ValueTone::Normal);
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
        use super::*;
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
        use super::*;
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
    fn detail_field_column_tracks_the_window_width_with_sensible_limits() {
        for (window_width, expected_field_width) in
            [(400.0, 180.0), (800.0, 240.0), (2_000.0, 500.0)]
        {
            assert!((detail_field_width(window_width) - expected_field_width).abs() < 0.01);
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
