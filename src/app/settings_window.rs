//! The settings page: the section column on the left, and on the right a
//! 57 px band (the section, the current output, the settings search) over the
//! section's contents, drawn as ruled regions (`ui_kit::ruled`).
//!
//! Keeps `SAF HRTF`, `Room Renderer`, and `Speakers / System` as explicitly
//! independent, mutually exclusive render engines rather than stacked stages.

use eframe::egui::{self, RichText, Stroke};

use super::{PlayerApp, draw_head_page, pages, theme};
use crate::backend::{BinauralRenderer, OutputSettings, SpatialBackendKind};
use crate::i18n::{self, Language, LanguagePreference, tr};
use crate::ui_kit;

mod output;
pub(crate) mod rows;
mod search;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsSection {
    #[default]
    Output,
    SafHrtf,
    Room,
    Speakers,
    WindowsPassthrough,
    Headphones,
    Head,
    Visual,
    Language,
    /// Library folders and moved files waiting for a decision.
    Library,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveEngine {
    SafHrtf,
    Room,
    Speakers,
    WindowsPassthrough,
}

impl ActiveEngine {
    pub(super) fn of(settings: &OutputSettings) -> Option<Self> {
        match settings.mode.resolved() {
            SpatialBackendKind::SafBinaural => Some(match settings.binaural_renderer {
                BinauralRenderer::SafHrtf => Self::SafHrtf,
                BinauralRenderer::Room => Self::Room,
            }),
            SpatialBackendKind::WindowsSpatialAudio => Some(Self::WindowsPassthrough),
            SpatialBackendKind::SystemSpatial => Some(Self::Speakers),
            SpatialBackendKind::Automatic => None,
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::SafHrtf => tr::engine_saf_hrtf(),
            Self::Room => tr::engine_room(),
            Self::Speakers => tr::engine_speakers(),
            Self::WindowsPassthrough => tr::engine_windows_passthrough(),
        }
    }

    fn detail(self, settings: &OutputSettings, speaker_layout: &str) -> String {
        match self {
            ActiveEngine::SafHrtf if settings.sofa.is_empty() => "SADIE II D1".to_owned(),
            ActiveEngine::SafHrtf => super::profile_name(&settings.sofa),
            ActiveEngine::Room if settings.room.is_empty() => tr::room_builtin_name(),
            ActiveEngine::Room => super::room_settings::package_label(&settings.room)
                .trim_end_matches("/room.json")
                .to_owned(),
            ActiveEngine::Speakers => speaker_layout.to_owned(),
            ActiveEngine::WindowsPassthrough => tr::engine_windows_passthrough_format(),
        }
    }

    fn overview(self) -> (String, String) {
        match self {
            Self::SafHrtf => (tr::engine_saf_hrtf_summary(), tr::engine_saf_hrtf_format()),
            Self::Room => (tr::engine_room_summary(), tr::engine_room_format()),
            Self::Speakers => (tr::engine_speakers_summary(), tr::engine_speakers_format()),
            Self::WindowsPassthrough => (
                tr::engine_windows_passthrough_summary(),
                tr::engine_windows_passthrough_format(),
            ),
        }
    }

    const fn section(self) -> SettingsSection {
        match self {
            Self::SafHrtf => SettingsSection::SafHrtf,
            Self::Room => SettingsSection::Room,
            Self::Speakers => SettingsSection::Speakers,
            Self::WindowsPassthrough => SettingsSection::WindowsPassthrough,
        }
    }

    pub(crate) fn supported(self) -> bool {
        match self {
            Self::SafHrtf | Self::Room => SpatialBackendKind::SafBinaural.supported(),
            Self::Speakers => SpatialBackendKind::SystemSpatial.supported(),
            Self::WindowsPassthrough => SpatialBackendKind::WindowsSpatialAudio.supported(),
        }
    }

    pub(super) fn apply_to(self, settings: &mut OutputSettings) {
        match self {
            Self::SafHrtf => {
                settings.mode = SpatialBackendKind::SafBinaural;
                settings.binaural_renderer = BinauralRenderer::SafHrtf;
            }
            Self::Room => {
                settings.mode = SpatialBackendKind::SafBinaural;
                settings.binaural_renderer = BinauralRenderer::Room;
            }
            Self::Speakers => {
                if SpatialBackendKind::SystemSpatial.supported() {
                    settings.mode = SpatialBackendKind::SystemSpatial;
                }
            }
            Self::WindowsPassthrough => {
                if SpatialBackendKind::WindowsSpatialAudio.supported() {
                    settings.mode = SpatialBackendKind::WindowsSpatialAudio;
                }
            }
        }
    }
}

/// This strip stays outside the scrolling page and keeps the same height in every state.
/// The page's top band, ruled at 56 px: the section's name, what is playing
/// through now (or what went wrong), and the settings search on the right.
#[allow(
    clippy::too_many_arguments,
    reason = "the band shows the section, the output state and the search together"
)]
fn draw_settings_band(
    root: &mut egui::Ui,
    section: SettingsSection,
    query: &mut String,
    active: Option<ActiveEngine>,
    error: Option<&str>,
    waiting: bool,
    preparing: bool,
    editable: bool,
) -> Option<ActiveEngine> {
    let mut activate = None;
    egui::Panel::top("settings-output-status")
        .resizable(false)
        .exact_size(super::shell::TOP_BAND)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
        .show(root, |ui| {
            let band = ui.max_rect();
            pages::hline(
                ui.painter(),
                band.left(),
                band.right(),
                band.bottom(),
                theme::RULE,
            );
            let [title, rest] = rows::cut(ui, band, rows::name_divider(band) - band.left());
            let name = search::section_label(section);
            super::shell::text(
                ui.painter(),
                egui::pos2(title.left() + pages::FIRST_COLUMN_INSET, title.center().y),
                title.width() - 24.,
                &name,
                egui::FontId::proportional(15.),
                theme::TEXT,
            );
            let [mut status, search] =
                rows::tail(ui, rest, (band.width() * 0.23).clamp(104., 200.));
            ui.painter()
                .rect_filled(search.shrink(0.5), 0., theme::STAGE);
            let engine = available_engines()
                .iter()
                .copied()
                .find(|e| e.section() == section);
            if let Some(engine) = engine
                && Some(engine) != active
                && query.trim().is_empty()
            {
                let switch = tr::engine_switch_to(engine.label());
                let width = pages::button_width(ui, &switch).min(status.width() * 0.68);
                let [description, button] = rows::tail(ui, status, width);
                status = description;
                if rows::action(
                    ui,
                    button,
                    &switch,
                    rows::Style::Primary,
                    editable && engine.supported(),
                )
                .clicked()
                {
                    activate = Some(engine);
                }
            }
            // Keep the editor's id independent of the optional action and live status.
            let mut editor = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("settings-search")
                    .max_rect(search),
            );
            rows::filter(&mut editor, search, query, &tr::settings_search_hint());
            if let Some(error) = error {
                rows::text(
                    ui,
                    status,
                    error.lines().next().unwrap_or_default(),
                    theme::WARNING,
                )
                .on_hover_text(error);
            } else if waiting || preparing {
                let message = if waiting {
                    tr::settings_status_room_pending()
                } else {
                    tr::settings_status_preparing()
                };
                rows::text(ui, status, &message, theme::TEXT_SECONDARY);
            } else {
                let subtitle = match engine {
                    Some(ActiveEngine::SafHrtf) => tr::settings_saf_hrtf_subtitle(),
                    Some(ActiveEngine::Room) => tr::settings_room_subtitle(),
                    Some(ActiveEngine::Speakers) => tr::settings_speakers_subtitle(),
                    Some(ActiveEngine::WindowsPassthrough) => tr::settings_windows_subtitle(),
                    None => active.map_or_else(tr::settings_no_backend, ActiveEngine::label),
                };
                if engine.is_none() || engine == active {
                    let current = tr::settings_status_current();
                    let width = pages::button_width(ui, &current) + 10.;
                    let marker = egui::pos2(status.left() + 11., status.center().y);
                    ui.painter().rect_filled(
                        egui::Rect::from_center_size(marker, egui::Vec2::splat(5.)),
                        0.,
                        if active.is_some() {
                            theme::SUCCESS
                        } else {
                            theme::MUTED
                        },
                    );
                    let tag = status
                        .with_min_x(status.left() + 9.)
                        .with_max_x((status.left() + width).min(status.right()));
                    rows::text(ui, tag, &current, theme::LABEL).on_hover_text(&subtitle);
                    status = status.with_min_x(status.left() + width - 9.);
                }
                if status.width() > 54. {
                    rows::text(ui, status, &subtitle, theme::TEXT_SECONDARY);
                }
            }
        });
    activate
}

/// The search results: a ruled table of the sections that matched, each
/// with the settings that did. A click opens the section and ends the search.
fn draw_search_results(ui: &mut egui::Ui, query: &str) -> Option<SettingsSection> {
    use crate::ui_kit::table;
    let hits = search::results(ui.ctx(), query);
    if hits.is_empty() {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(20, 14))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr::settings_search_none(query.trim()))
                        .size(12.0)
                        .color(theme::LABEL),
                );
            });
        return None;
    }
    let mut clicked = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    let width = ui.available_width();
    let (header, _) =
        ui.allocate_exact_size(egui::vec2(width, table::HEADER), egui::Sense::hover());
    ui.painter().rect_filled(header, 0.0, theme::SIDE);
    let divider = rows::name_divider(header);
    let cells = |ui: &egui::Ui, row: egui::Rect, name: &str, matches: &str, heading: bool| {
        for (cell, inset, text, colour) in [
            (
                row.with_max_x(divider),
                super::pages::FIRST_COLUMN_INSET,
                name,
                theme::TEXT,
            ),
            (row.with_min_x(divider), 10., matches, theme::TEXT_SECONDARY),
        ] {
            super::shell::text(
                ui.painter(),
                egui::pos2(cell.left() + inset, cell.center().y),
                cell.width() - inset - 8.,
                text,
                egui::FontId::proportional(if heading { 11.5 } else { 12. }),
                if heading { theme::LABEL } else { colour },
            );
        }
        super::pages::hline(
            ui.painter(),
            row.left(),
            row.right(),
            row.bottom(),
            theme::RULE_SOFT,
        );
    };
    cells(
        ui,
        header,
        &tr::settings_search_section(),
        &tr::settings_search_matches(),
        true,
    );
    let top = header.top();
    let bottom = ui.clip_rect().bottom();
    for (index, hit) in hits.iter().enumerate() {
        let (row, response) = ui.allocate_exact_size(
            egui::vec2(width, table::height(index)),
            egui::Sense::click(),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &hit.label));
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() {
            ui.painter().rect_filled(row, 0.0, theme::HOVER);
        }
        cells(ui, row, &hit.label, &hit.matches.join("   "), false);
        if response.clicked() {
            clicked = Some(hit.section);
        }
        response.on_hover_text(hit.matches.join("\n"));
    }
    super::pages::vline(ui.painter(), divider, top, bottom, theme::RULE_SOFT);
    clicked
}

const ENGINES: [ActiveEngine; 4] = [
    ActiveEngine::SafHrtf,
    ActiveEngine::Room,
    ActiveEngine::Speakers,
    ActiveEngine::WindowsPassthrough,
];

fn available_engines() -> &'static [ActiveEngine] {
    if SpatialBackendKind::WindowsSpatialAudio.supported() {
        &ENGINES
    } else {
        &ENGINES[..3]
    }
}

/// Navigation details outside the audio settings.
struct NavExtras {
    library_folders: usize,
    projection: &'static str,
    speaker_layout: &'static str,
    about: bool,
}

#[allow(
    clippy::too_many_arguments,
    reason = "the sidebar draws from the settings and the app's own counts"
)]
fn draw_sidebar(
    root: &mut egui::Ui,
    section: SettingsSection,
    settings: &OutputSettings,
    active_engine: Option<ActiveEngine>,
    fixed_bed: bool,
    engines: &[ActiveEngine],
    extras: &mut NavExtras,
) -> Option<SettingsSection> {
    use super::shell::{CELL, TOP_BAND};
    egui::Panel::left("settings-sidebar")
        .resizable(false)
        .exact_size(SIDEBAR_WIDTH)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SIDE))
        .show(root, |ui| {
            let area = ui.max_rect();
            let painter = ui.painter().clone();
            painter.line_segment(
                [
                    egui::pos2(area.right() - 0.5, area.top()),
                    egui::pos2(area.right() - 0.5, area.bottom()),
                ],
                Stroke::new(1.0, theme::RULE),
            );
            let band = egui::Rect::from_min_size(area.min, egui::vec2(area.width(), TOP_BAND));
            painter.text(
                egui::pos2(band.left() + 20.0, band.center().y),
                egui::Align2::LEFT_CENTER,
                tr::nav_settings(),
                egui::FontId::proportional(16.0),
                theme::TEXT,
            );
            painter.line_segment(
                [
                    egui::pos2(area.left(), band.bottom() - 0.5),
                    egui::pos2(area.right(), band.bottom() - 0.5),
                ],
                Stroke::new(1.0, theme::RULE),
            );
            // About is fixed at the bottom with the version in view.
            let about = egui::Rect::from_min_max(
                egui::pos2(area.left(), area.bottom() - CELL),
                egui::pos2(area.right() - 1.0, area.bottom()),
            );
            painter.line_segment(
                [
                    egui::pos2(area.left(), about.top() + 0.5),
                    egui::pos2(area.right(), about.top() + 0.5),
                ],
                Stroke::new(1.0, theme::RULE),
            );
            extras.about |= section_cell(
                ui,
                about.with_min_y(about.top() + 1.0),
                false,
                &tr::header_about(),
                (env!("CARGO_PKG_VERSION"), theme::LABEL),
                None,
                "settings-about",
            )
            .clicked();
            let cells = egui::Rect::from_min_max(
                egui::pos2(area.left(), band.bottom()),
                egui::pos2(area.right() - 1.0, about.top()),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cells));
            child.set_clip_rect(cells.intersect(ui.clip_rect()));
            child.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical()
                .id_salt("settings-navigation")
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.add_space(ui_kit::table::scroll_origin_adjustment(ui, cells.top()));
                    draw_navigation(
                        ui,
                        section,
                        settings,
                        active_engine,
                        fixed_bed,
                        engines,
                        extras,
                    )
                })
                .inner
        })
        .inner
}

/// The settings section column, as wide as design A asks.
pub(super) const SIDEBAR_WIDTH: f32 = 200.0;

/// One 58 px section cell: the name, and under it a tag. The selected cell
/// is lit with the accent bar, like the rail.
fn section_cell(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    selected: bool,
    label: &str,
    (tag, tag_colour): (&str, egui::Color32),
    dot: Option<egui::Color32>,
    id: &str,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(id), egui::Sense::click());
    let painter = ui.painter();
    let fill = if selected {
        theme::SURFACE
    } else if response.hovered() {
        theme::HOVER
    } else {
        theme::SIDE
    };
    painter.rect_filled(rect, 0.0, fill);
    if selected {
        painter.rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
            0.0,
            theme::ACCENT,
        );
    }
    let left = rect.left() + 20.0;
    if let Some(dot) = dot {
        painter.rect_filled(
            egui::Rect::from_center_size(
                egui::pos2(left - 8.0, rect.center().y - 9.5),
                egui::Vec2::splat(5.0),
            ),
            0.0,
            dot,
        );
    }
    let width = rect.right() - left - 10.0;
    super::shell::text(
        painter,
        egui::pos2(left, rect.center().y - 9.5),
        width,
        label,
        egui::FontId::proportional(13.0),
        if selected {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT
        },
    );
    super::shell::text(
        painter,
        egui::pos2(left, rect.center().y + 9.5),
        width,
        tag,
        egui::FontId::proportional(11.0),
        tag_colour,
    );
    painter.line_segment(
        [
            egui::pos2(rect.left(), rect.bottom() - 0.5),
            egui::pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, theme::RULE_SOFT),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label)
    });
    response
}

#[allow(
    clippy::too_many_lines,
    reason = "the navigation's rows are listed in their order on screen"
)]
fn draw_navigation(
    ui: &mut egui::Ui,
    section: SettingsSection,
    settings: &OutputSettings,
    active_engine: Option<ActiveEngine>,
    fixed_bed: bool,
    engines: &[ActiveEngine],
    extras: &NavExtras,
) -> Option<SettingsSection> {
    let (head_tag, head_hint) = if fixed_bed {
        (
            tr::settings_nav_head_fixed(),
            tr::settings_nav_head_fixed_hint(),
        )
    } else {
        (settings.head_source.tag(), settings.head_source.name())
    };
    let width = ui.available_width();
    let mut clicked = None;
    let mut row = |ui: &mut egui::Ui, target, label: &str, tag: (&str, _), dot| {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(width, super::shell::CELL), egui::Sense::hover());
        let response = section_cell(
            ui,
            rect,
            section == target,
            label,
            tag,
            dot,
            &format!("settings-section-{target:?}"),
        );
        if response.clicked() {
            clicked = Some(target);
        }
        response
    };

    row(
        ui,
        SettingsSection::Output,
        &tr::settings_nav_output(),
        (
            &super::backend_mode_name(settings.mode.resolved()),
            theme::LABEL,
        ),
        None,
    );
    for &engine in engines {
        let label = match engine {
            ActiveEngine::WindowsPassthrough => tr::settings_nav_windows_passthrough(),
            _ => engine.label(),
        };
        let detail = engine.detail(settings, extras.speaker_layout);
        row(
            ui,
            engine.section(),
            &label,
            (&detail, theme::LABEL),
            (active_engine == Some(engine)).then_some(theme::SUCCESS),
        )
        .on_hover_text(detail);
    }
    let hp = &settings.headphones;
    let hptf_tag = if hp.bypassed {
        (
            format!("HpTF · {}", tr::settings_nav_headphones_bypassed()),
            theme::ACCENT_TEXT,
        )
    } else if hp.separate_ears {
        (format!("HpTF · {}", tr::hptf_separate()), theme::LABEL)
    } else if hp.ready() {
        (
            format!("HpTF · {}", super::profile_name(&hp.shared.profile)),
            theme::LABEL,
        )
    } else {
        ("HpTF".to_owned(), theme::LABEL)
    };
    row(
        ui,
        SettingsSection::Headphones,
        &tr::settings_nav_headphones(),
        (&hptf_tag.0, hptf_tag.1),
        None,
    )
    .on_hover_text(hptf_tag.0);
    row(
        ui,
        SettingsSection::Head,
        &tr::settings_nav_head(),
        (&head_tag, theme::LABEL),
        None,
    )
    .on_hover_text(&head_hint);
    row(
        ui,
        SettingsSection::Visual,
        &tr::settings_nav_visual(),
        (extras.projection, theme::LABEL),
        None,
    );
    row(
        ui,
        SettingsSection::Language,
        &tr::language_nav(),
        (i18n::language().native_name(), theme::LABEL),
        None,
    );
    row(
        ui,
        SettingsSection::Library,
        &tr::playlist_library_folders(),
        (
            &tr::settings_nav_folders(extras.library_folders),
            theme::LABEL,
        ),
        None,
    );
    clicked
}

impl PlayerApp {
    /// An explicit selection, including a click on the current section, ends a search.
    pub(super) fn select_settings_section(&mut self, section: SettingsSection) {
        self.settings_section = section;
        self.settings_query.clear();
    }

    /// The settings page: output, renderers, headphones, head tracking,
    /// visuals and language, in the main window.
    pub(super) fn draw_settings_page(&mut self, ui: &mut egui::Ui) {
        let mut settings = self.output.settings().clone();
        let head = self.output.head_snapshot();
        let mut manual = None;
        let mut recenter = false;
        let busy = (self.pending_output_change.is_some() && self.waiting_for_device.is_none())
            || self.sofa_picker.is_some()
            || self.sofa.busy()
            || self.hptf_picker.is_some()
            || self.hptf.importing()
            || self.room_picker.is_some()
            || self.rooms.busy();
        let context = ui.ctx().clone();
        self.draw_unified_settings_contents(
            ui,
            &mut settings,
            &head,
            busy,
            &context,
            &mut manual,
            &mut recenter,
        );
        self.change_output_settings(settings, &context);
        if let Some(angles) = manual {
            self.output.manual_head(angles);
            self.preferences.manual_head = angles;
        }
        if recenter {
            self.recenter_listener();
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn draw_unified_settings_contents(
        &mut self,
        root: &mut egui::Ui,
        settings: &mut OutputSettings,
        head: &crate::head_tracking::HeadSnapshot,
        busy: bool,
        context: &egui::Context,
        manual: &mut Option<[f32; 3]>,
        recenter: &mut bool,
    ) {
        let editable = !busy && !self.hptf.busy() && !self.output.settings_pending();
        let active_engine = ActiveEngine::of(settings);
        let fixed_bed = self.output.fixed_discrete_bed();
        let mut extras = NavExtras {
            library_folders: self.library.roots.len(),
            projection: self.camera.projection_mode().label(),
            speaker_layout: self
                .discrete_bed()
                .map_or_else(|| settings.layout.label(), |bed| bed.label()),
            about: false,
        };
        if let Some(section) = draw_sidebar(
            root,
            self.settings_section,
            settings,
            active_engine,
            fixed_bed,
            available_engines(),
            &mut extras,
        ) {
            self.select_settings_section(section);
        }
        if extras.about {
            self.about.open = !self.about.open;
        }

        let waiting_for_playback = self.output.room_switch_pending() && !self.playback_intent;
        let preparing = self.output.renderer_change_pending();
        let demo_issue = self.demo.then(|| settings.demo_incompatibility()).flatten();
        let output = self.output.snapshot();
        let output_error = (output.phase() == crate::backend::OutputPhase::Failed)
            .then(|| output.error())
            .flatten();
        if let Some(engine) = draw_settings_band(
            root,
            self.settings_section,
            &mut self.settings_query,
            active_engine,
            self.audio_settings_error
                .as_deref()
                .or(demo_issue)
                .or(output_error),
            waiting_for_playback,
            preparing,
            editable,
        ) {
            engine.apply_to(settings);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(root, |ui| {
                // Cards become ruled regions whose rules reach the column's
                // edges, so the margin is inside the scrolled content.
                let searching = !self.settings_query.trim().is_empty();
                let scroll_section = (!searching).then_some(self.settings_section as u8);
                let top_adjust = ui_kit::table::scroll_origin_adjustment(ui, ui.cursor().top());
                egui::ScrollArea::vertical()
                    .id_salt(("unified-settings-scroll", scroll_section))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(top_adjust);
                        // Tables supply their own insets, starting immediately below the band.
                        let margin = if searching
                            || matches!(
                                self.settings_section,
                                SettingsSection::Output
                                    | SettingsSection::Language
                                    | SettingsSection::Visual
                                    | SettingsSection::Head
                                    | SettingsSection::Speakers
                                    | SettingsSection::WindowsPassthrough
                            ) {
                            egui::Margin::ZERO
                        } else {
                            egui::Margin {
                                left: 20,
                                right: 20,
                                top: 14,
                                bottom: 20,
                            }
                        };
                        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                            if searching {
                                if let Some(section) = draw_search_results(ui, &self.settings_query)
                                {
                                    self.select_settings_section(section);
                                }
                                return;
                            }
                            ui_kit::ruled(|| match self.settings_section {
                                SettingsSection::Output => {
                                    self.draw_output_mode_overview(ui, settings, editable);
                                    #[cfg(windows_spatial_output)]
                                    egui::Frame::NONE
                                        .inner_margin(egui::Margin::symmetric(20, 0))
                                        .show(ui, |ui| self.draw_spatial_endpoint_capabilities(ui));
                                }
                                SettingsSection::SafHrtf => {
                                    ui.add_enabled_ui(editable, |ui| {
                                        self.draw_hrtf_page(ui, settings, context);
                                    });
                                }
                                SettingsSection::Room => {
                                    ui.add_enabled_ui(editable, |ui| {
                                        self.draw_room_controls(ui, settings, context);
                                    });
                                }
                                SettingsSection::Speakers => {
                                    ui.add_enabled_ui(editable, |ui| {
                                        self.draw_speaker_settings(ui, settings);
                                    });
                                }
                                SettingsSection::WindowsPassthrough => {
                                    let band = rows::band(ui, 2. * super::shell::CELL);
                                    let body =
                                        rows::label(ui, band, &tr::settings_windows_pipeline());
                                    let [info, action] = rows::tail(ui, body, 180.);
                                    rows::text(
                                        ui,
                                        info,
                                        &tr::settings_windows_pipeline_body(),
                                        theme::LABEL,
                                    );
                                    if rows::action(
                                        ui,
                                        action,
                                        &tr::settings_windows_configure_head(),
                                        rows::Style::Plain,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.select_settings_section(SettingsSection::Head);
                                    }
                                }
                                SettingsSection::Headphones => {
                                    if settings.hptf_applicable() {
                                        let can_bypass = self.pending_output_change.is_none()
                                            && !self.output.renderer_change_pending();
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(tr::settings_headphones_bypass_ab())
                                                    .size(12.0),
                                            );
                                            ui.add_enabled_ui(can_bypass, |ui| {
                                                ui_kit::toggle_switch_with_label(
                                                    ui,
                                                    &mut settings.headphones.bypassed,
                                                    &tr::settings_headphones_bypass(),
                                                );
                                            });
                                        });
                                        ui.add_space(8.0);
                                        ui_kit::hairline(ui);
                                        ui.add_space(10.0);
                                    }
                                    // Headphone-only edits can supersede an in-flight filter revision.
                                    let can_edit_profiles =
                                        !busy && !self.output.renderer_change_pending();
                                    self.draw_headphones_page(
                                        ui,
                                        settings,
                                        context,
                                        can_edit_profiles,
                                    );
                                }
                                SettingsSection::Head => {
                                    let mode = settings.mode.resolved();
                                    if fixed_bed {
                                        let band = rows::band(ui, super::shell::CELL);
                                        rows::text(
                                            ui,
                                            band,
                                            &tr::settings_head_paused(),
                                            theme::LABEL,
                                        );
                                        return;
                                    }
                                    ui.add_enabled_ui(editable, |ui| {
                                        let (m, r) = draw_head_page(
                                            ui,
                                            settings,
                                            mode,
                                            head,
                                            &mut self.head_camera,
                                            self.skins.active.as_ref(),
                                        );
                                        *manual = m;
                                        *recenter |= r;
                                        #[cfg(posebridge_input)]
                                        if settings.head_source
                                            == crate::head_tracking::HeadSource::PoseBridge
                                        {
                                            *recenter |= self.bridge_ui.draw_summary(
                                                ui,
                                                head,
                                                self.output.posebridge(),
                                                mode.carries_head_orientation(),
                                            );
                                        }
                                    });
                                }
                                SettingsSection::Visual => {
                                    self.draw_visual_settings_contents(ui, context);
                                }
                                SettingsSection::Language => {
                                    self.draw_language_page(ui, context);
                                }
                                SettingsSection::Library => {
                                    let mut actions = Vec::new();
                                    let folders = crate::playlist_ui::Folders {
                                        roots: &self.library.roots,
                                        prompts: &self.library.relink_prompts,
                                        conflict: self.folder_request.as_deref().filter(|_| {
                                            self.library.error.as_deref().is_some_and(|error| {
                                                error.contains(crate::library::CONTAINS_ROOTS)
                                            })
                                        }),
                                    };
                                    crate::playlist_ui::folder_section(ui, &folders, &mut actions);
                                    for action in actions {
                                        self.handle_playlist_action(action);
                                    }
                                }
                            });
                        });
                    });
            });
    }

    #[cfg(windows_spatial_output)]
    fn draw_spatial_endpoint_capabilities(&self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui_kit::section_title(ui, &tr::endpoints_title());
        ui_kit::card(ui, |ui| {
            let devices = match self.output.spatial_endpoint_catalog() {
                Ok(Some(devices)) if !devices.is_empty() => devices,
                Ok(Some(_)) => {
                    ui.label(tr::endpoints_none());
                    return;
                }
                Ok(None) => {
                    ui.label(tr::endpoints_checking());
                    return;
                }
                Err(error) => {
                    ui.label(error);
                    return;
                }
            };
            for device in devices
                .iter()
                .filter(|d| d.is_default())
                .chain(devices.iter().filter(|d| !d.is_default()))
            {
                let title = if device.is_default() {
                    tr::endpoints_system_default(device.label())
                } else {
                    device.label().to_owned()
                };
                egui::CollapsingHeader::new(title)
                    .id_salt(("spatial-capabilities", device.id()))
                    .default_open(device.is_default())
                    .show(ui, |ui| {
                        if let Some(count) = device.max_dynamic_objects() {
                            ui_kit::key_value(ui, &tr::endpoints_max_dynamic(), &count.to_string());
                        } else {
                            ui.label(
                                device
                                    .spatial_error()
                                    .map_or_else(tr::endpoints_dynamic_unavailable, str::to_owned),
                            );
                        }
                        match device.active_format.as_ref() {
                            Some(Ok(format)) => {
                                ui_kit::key_value(
                                    ui,
                                    &tr::endpoints_active_format(),
                                    format.label(),
                                );
                            }
                            Some(Err(error)) => {
                                ui.label(tr::endpoints_active_format_unavailable(error.as_str()));
                            }
                            None => {}
                        }
                        match device.native_static_mask.as_ref() {
                            Some(Ok(mask)) => {
                                ui_kit::key_value(
                                    ui,
                                    &tr::endpoints_static_mask(),
                                    &format!("{:#X}", mask.0),
                                );
                                for (name, supported) in [
                                    (tr::endpoints_static_7_1_4(), mask.supports_7_1_4()),
                                    (tr::endpoints_static_8_1_4_4(), mask.supports_8_1_4_4()),
                                ] {
                                    ui_kit::key_value(
                                        ui,
                                        &name,
                                        &if supported {
                                            tr::endpoints_supported()
                                        } else {
                                            tr::endpoints_not_supported()
                                        },
                                    );
                                }
                            }
                            Some(Err(error)) => {
                                ui.label(error);
                            }
                            None => {
                                ui.label(tr::endpoints_static_not_queried());
                            }
                        }
                    });
            }
        });
    }

    fn draw_language_page(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        let mut chosen = self.preferences.language;
        let mut table = rows::Rows::default();
        for (value, name, tag) in std::iter::once((
            LanguagePreference::System,
            tr::language_system_current(Language::system().native_name()),
            "AUTO",
        ))
        .chain(Language::ALL.map(|l| {
            (
                LanguagePreference::Fixed(l),
                l.native_name().to_owned(),
                l.tag(),
            )
        })) {
            let rect = table.full(ui);
            let selected = chosen == value;
            let response = rows::list_item(ui, rect, &name, selected, true);
            let [code, body] = rows::cut(ui, rect, rows::name_divider(rect) - rect.left());
            rows::reading(ui, code, tag);
            rows::text(
                ui,
                body,
                &name,
                if selected {
                    theme::ACCENT_TEXT
                } else {
                    theme::TEXT
                },
            );
            if response.clicked() {
                chosen = value;
            }
        }
        let note = if i18n::language() == Language::English {
            tr::language_subtitle()
        } else {
            tr::language_english_note()
        };
        let hint = table.full(ui);
        rows::text(ui, hint, &note, theme::LABEL);
        if chosen != self.preferences.language {
            self.preferences.language = chosen;
            i18n::set_language(chosen.resolve());
            // The main window draws in the old language until its next pass.
            context.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests;
