//! The settings page: the section column on the left, and on the right a
//! 57 px band (the section, the current output, the settings search) over the
//! section's contents, drawn as ruled regions (`ui_kit::ruled`).
//!
//! Keeps `SAF HRTF`, `Room Renderer`, and `Speakers / System` as explicitly
//! independent, mutually exclusive render engines rather than stacked stages.

use eframe::egui::{self, Align, Layout, RichText, Stroke};

use super::{PlayerApp, draw_head_page, theme};
use crate::backend::{BinauralRenderer, OutputSettings, SpatialBackendKind};
use crate::i18n::{self, Language, LanguagePreference, tr};
use crate::ui_kit::{self, BadgeTone};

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
    title: &str,
    query: &mut String,
    active: Option<ActiveEngine>,
    error: Option<&str>,
    waiting: bool,
    preparing: bool,
) {
    const SEARCH_WIDTH: f32 = 240.0;
    egui::Panel::top("settings-output-status")
        .resizable(false)
        .exact_size(super::shell::TOP_BAND)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
        .show(root, |ui| {
            let band = ui.max_rect();
            ui.painter().line_segment(
                [
                    egui::pos2(band.left(), band.bottom() - 0.5),
                    egui::pos2(band.right(), band.bottom() - 0.5),
                ],
                Stroke::new(1.0, theme::RULE),
            );
            let search_width = SEARCH_WIDTH.min((band.width() - 240.0).max(120.0));
            let search = egui::Rect::from_min_size(
                egui::pos2(band.right() - 22.0 - search_width, band.center().y - 15.0),
                egui::vec2(search_width, 30.0),
            );
            ui.put(
                search,
                egui::TextEdit::singleline(query)
                    .id_salt("settings-search")
                    .hint_text(tr::settings_search_hint())
                    .vertical_align(Align::Center),
            );
            let left = egui::Rect::from_min_max(
                egui::pos2(band.left() + 22.0, band.top()),
                egui::pos2(search.left() - 16.0, band.bottom()),
            );
            let mut row = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(left)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            row.set_clip_rect(left.intersect(ui.clip_rect()));
            row.label(RichText::new(title).size(16.0).color(theme::TEXT));
            row.add_space(12.0);
            let (text, colour) = if let Some(error) = error {
                (error.to_owned(), theme::WARNING)
            } else if waiting {
                (tr::settings_status_room_pending(), theme::TEXT)
            } else if preparing {
                row.add(egui::Spinner::new().size(14.0));
                (tr::settings_status_preparing(), theme::TEXT)
            } else {
                row.label(
                    RichText::new(tr::settings_status_current())
                        .size(11.5)
                        .color(theme::MUTED),
                );
                (
                    active.map_or_else(tr::settings_no_backend, ActiveEngine::label),
                    theme::INK,
                )
            };
            // A multiline diagnostic must also fit the strip. The tooltip keeps the full text.
            row.add(
                egui::Label::new(
                    RichText::new(text.lines().next().unwrap_or_default())
                        .size(11.5)
                        .color(colour),
                )
                .truncate(),
            )
            .on_hover_text(&text);
        });
}

/// The search results: a ruled table of the sections that matched, each
/// with the settings that did. A click opens the section and ends the search.
fn draw_search_results(ui: &mut egui::Ui, query: &str) -> Option<SettingsSection> {
    use crate::ui_kit::table;
    const NAME: f32 = 220.0;
    let hits = search::results(ui.ctx(), query);
    if hits.is_empty() {
        ui.add_space(14.0);
        ui.label(
            RichText::new(tr::settings_search_none(query.trim()))
                .size(12.0)
                .color(theme::LABEL),
        );
        return None;
    }
    let mut clicked = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    let width = ui.available_width();
    let clip = ui.clip_rect();
    let rule = |ui: &egui::Ui, y: f32, colour| {
        ui.painter().line_segment(
            [
                egui::pos2(clip.left(), y - 0.5),
                egui::pos2(clip.right(), y - 0.5),
            ],
            Stroke::new(1.0, colour),
        );
    };
    let cell = |ui: &egui::Ui, rect: egui::Rect, text: &str, colour, size| {
        let mut job = egui::text::LayoutJob::single_section(
            text.to_owned(),
            egui::TextFormat::simple(egui::FontId::proportional(size), colour),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 24.0).max(0.0));
        let galley = ui.painter().layout_job(job);
        let pos = egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, colour);
    };
    let (header, _) =
        ui.allocate_exact_size(egui::vec2(width, table::HEADER), egui::Sense::hover());
    ui.painter().rect_filled(
        egui::Rect::from_x_y_ranges(clip.x_range(), header.y_range()),
        0.0,
        theme::SIDE,
    );
    let name = |r: egui::Rect| egui::Rect::from_min_size(r.min, egui::vec2(NAME, r.height()));
    let rest =
        |r: egui::Rect| egui::Rect::from_min_max(egui::pos2(r.left() + NAME, r.top()), r.max);
    cell(
        ui,
        name(header),
        &tr::settings_search_section(),
        theme::LABEL,
        11.5,
    );
    cell(
        ui,
        rest(header),
        &tr::settings_search_matches(),
        theme::LABEL,
        11.5,
    );
    rule(ui, header.bottom(), theme::RULE_SOFT);
    let top = header.top();
    let mut bottom = header.bottom();
    for (index, hit) in hits.iter().enumerate() {
        let (row, response) = ui.allocate_exact_size(
            egui::vec2(width, table::height(index)),
            egui::Sense::click(),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &hit.label));
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() {
            ui.painter().rect_filled(
                egui::Rect::from_x_y_ranges(clip.x_range(), row.y_range()),
                0.0,
                theme::HOVER,
            );
        }
        cell(ui, name(row), &hit.label, theme::TEXT, 12.5);
        cell(
            ui,
            rest(row),
            &hit.matches.join("   "),
            theme::TEXT_SECONDARY,
            12.0,
        );
        rule(ui, row.bottom(), theme::RULE_SOFT);
        bottom = row.bottom();
        if response.clicked() {
            clicked = Some(hit.section);
        }
    }
    ui.painter().line_segment(
        [
            egui::pos2(name(header).right() - 0.5, top),
            egui::pos2(name(header).right() - 0.5, bottom),
        ],
        Stroke::new(1.0, theme::RULE_SOFT),
    );
    clicked
}

#[allow(
    clippy::too_many_lines,
    reason = "measuring, drawing and ruling the cells are one layout"
)]
fn draw_engine_cards(
    ui: &mut egui::Ui,
    engines: &[ActiveEngine],
    active: Option<ActiveEngine>,
) -> Option<ActiveEngine> {
    const MIN_WIDTH: f32 = 166.0;
    const INSET: i8 = 14;
    let width = ui.available_width();
    // One ruled row of cells, split by column lines rather than gaps.
    let gap = 0.0;
    let columns: u8 = if engines.len() == 3 && width >= 3.0 * MIN_WIDTH + 2.0 * gap {
        3
    } else if width >= 2.0 * MIN_WIDTH + gap {
        2
    } else {
        1
    };
    let count = f32::from(columns);
    let inner_width = ((width - (count - 1.0) * gap) / count - 2.0 * f32::from(INSET)).max(1.0);

    // Measure each text band at the actual column width. All cards reserve its
    // tallest value, even when Windows adds a second row of engines.
    let mut heights = [0.0_f32; 3];
    let cards: Vec<_> = engines
        .iter()
        .map(|&engine| {
            let (description, format) = engine.overview();
            let lines = [
                RichText::new(engine.label())
                    .size(14.0)
                    .strong()
                    .color(theme::INK),
                RichText::new(description).size(12.0).color(theme::TEXT),
                RichText::new(format).size(11.0).color(theme::MUTED),
            ]
            .map(|text| {
                egui::WidgetText::from(text).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Wrap),
                    inner_width,
                    egui::TextStyle::Body,
                )
            });
            for (height, line) in heights.iter_mut().zip(&lines) {
                *height = height.max(line.size().y);
            }
            (engine, lines)
        })
        .collect();

    let mut clicked = None;
    let clip = ui.clip_rect();
    let rule = Stroke::new(1.0, theme::RULE);
    let soft = Stroke::new(1.0, theme::RULE_SOFT);
    for row in cards.chunks(usize::from(columns)) {
        let mut cells = Vec::new();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.columns(usize::from(columns), |cols| {
                for (col, (engine, lines)) in cols.iter_mut().zip(row) {
                    let selected = Some(*engine) == active;
                    col.with_layout(Layout::top_down(Align::Min), |col| {
                        let shown = egui::Frame::NONE
                            .fill(if selected {
                                theme::SURFACE
                            } else {
                                theme::BACKGROUND
                            })
                            .inner_margin(egui::Margin::same(INSET))
                            .show(col, |ui| {
                                ui.set_width(inner_width);
                                ui.spacing_mut().item_spacing.y = 7.0;
                                ui_kit::badge(
                                    ui,
                                    &active_or_standby(selected),
                                    if selected {
                                        BadgeTone::Success
                                    } else {
                                        BadgeTone::Neutral
                                    },
                                );
                                for (line, height) in lines.iter().zip(heights) {
                                    ui.scope(|ui| {
                                        ui.set_min_height(height);
                                        ui.label(line.clone());
                                    });
                                }
                                let label = if selected {
                                    tr::engine_configure()
                                } else {
                                    tr::engine_select()
                                };
                                let mut button = egui::Button::new(
                                    RichText::new(label).size(12.0).color(theme::INK),
                                )
                                .min_size(egui::vec2(inner_width, 32.0));
                                if selected {
                                    button = button
                                        .fill(theme::ACCENT_SOFT)
                                        .stroke(Stroke::new(1.0, theme::ACCENT));
                                }
                                if ui
                                    .add_enabled(selected || engine.supported(), button)
                                    .clicked()
                                {
                                    clicked = Some(*engine);
                                }
                            });
                        cells.push((shown.response.rect, selected));
                    });
                }
            });
        });
        // The row's rules: across the column above and below, and between
        // the cells; the chosen engine carries the accent bar.
        let Some(top) = cells.iter().map(|(r, _)| r.top()).reduce(f32::min) else {
            continue;
        };
        let bottom = cells.iter().map(|(r, _)| r.bottom()).fold(top, f32::max);
        let painter = ui.painter();
        for y in [top + 0.5, bottom - 0.5] {
            painter.line_segment(
                [egui::pos2(clip.left(), y), egui::pos2(clip.right(), y)],
                rule,
            );
        }
        let first = cells.iter().map(|(r, _)| r.left()).fold(f32::MAX, f32::min);
        for (rect, selected) in &cells {
            if rect.left() > first + 1.0 {
                let x = rect.left() + 0.5;
                painter.line_segment([egui::pos2(x, top), egui::pos2(x, bottom)], soft);
            }
            if *selected {
                painter.rect_filled(
                    egui::Rect::from_min_size(
                        egui::pos2(rect.left(), top),
                        egui::vec2(rect.width(), 3.0),
                    ),
                    0.0,
                    theme::ACCENT,
                );
            }
        }
    }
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

/// What the navigation shows beyond the output: how many library folders
/// there are, and whether About was asked for.
struct NavExtras {
    library_folders: usize,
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
                    draw_navigation(
                        ui,
                        section,
                        settings,
                        active_engine,
                        fixed_bed,
                        engines,
                        extras.library_folders,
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
                egui::pos2(left - 8.0, rect.top() + 21.0),
                egui::Vec2::splat(5.0),
            ),
            0.0,
            dot,
        );
    }
    let width = rect.right() - left - 10.0;
    super::shell::text(
        painter,
        egui::pos2(left, rect.top() + 21.0),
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
        egui::pos2(left, rect.top() + 40.0),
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
    library_folders: usize,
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
        (&tr::settings_nav_output_tag(), theme::LABEL),
        None,
    );
    for &engine in engines {
        let label = match engine {
            ActiveEngine::WindowsPassthrough => tr::settings_nav_windows_passthrough(),
            _ => engine.label(),
        };
        let active = active_engine == Some(engine);
        let (dot, tag_colour) = if active {
            (theme::SUCCESS, theme::SUCCESS)
        } else {
            (ui_kit::BORDER_STRONG, theme::LABEL)
        };
        row(
            ui,
            engine.section(),
            &label,
            (&active_or_standby(active), tag_colour),
            Some(dot),
        );
    }
    let hptf_tag = if settings.headphones.bypassed {
        (tr::settings_nav_headphones_bypassed(), theme::ACCENT_TEXT)
    } else {
        ("HpTF".to_owned(), theme::LABEL)
    };
    row(
        ui,
        SettingsSection::Headphones,
        &tr::settings_nav_headphones(),
        (&hptf_tag.0, hptf_tag.1),
        None,
    );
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
        ("3D", theme::LABEL),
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
        (&library_folders.to_string(), theme::LABEL),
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
        draw_settings_band(
            root,
            &search::section_label(self.settings_section),
            &mut self.settings_query,
            active_engine,
            self.audio_settings_error
                .as_deref()
                .or(demo_issue)
                .or(output_error),
            waiting_for_playback,
            preparing,
        );

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(root, |ui| {
                // Cards become ruled regions whose rules reach the column's
                // edges, so the margin is inside the scrolled content.
                let searching = !self.settings_query.trim().is_empty();
                let scroll_section = (!searching).then_some(self.settings_section as u8);
                egui::ScrollArea::vertical()
                    .id_salt(("unified-settings-scroll", scroll_section))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Search results are a table flush under the band.
                        egui::Frame::NONE
                            .inner_margin(egui::Margin {
                                left: 22,
                                right: 22,
                                top: if searching { 0 } else { 14 },
                                bottom: 22,
                            })
                            .show(ui, |ui| {
                                if searching {
                                    if let Some(section) =
                                        draw_search_results(ui, &self.settings_query)
                                    {
                                        self.select_settings_section(section);
                                    }
                                    return;
                                }
                                ui_kit::ruled(|| match self.settings_section {
                                    SettingsSection::Output => {
                                        self.draw_output_mode_overview(ui, settings, editable);
                                        #[cfg(windows_spatial_output)]
                                        self.draw_spatial_endpoint_capabilities(ui);
                                    }
                                    SettingsSection::SafHrtf => {
                                        Self::draw_engine_section_header(
                                            ui,
                                            &tr::engine_saf_hrtf(),
                                            &tr::settings_saf_hrtf_subtitle(),
                                            ActiveEngine::SafHrtf,
                                            active_engine,
                                            settings,
                                            editable,
                                        );
                                        ui.add_enabled_ui(editable, |ui| {
                                            self.draw_hrtf_page(ui, settings, context);
                                        });
                                    }
                                    SettingsSection::Room => {
                                        Self::draw_engine_section_header(
                                            ui,
                                            &tr::engine_room(),
                                            &tr::settings_room_subtitle(),
                                            ActiveEngine::Room,
                                            active_engine,
                                            settings,
                                            editable,
                                        );
                                        ui.add_enabled_ui(editable, |ui| {
                                            self.draw_room_controls(ui, settings, context);
                                        });
                                    }
                                    SettingsSection::Speakers => {
                                        Self::draw_engine_section_header(
                                            ui,
                                            &tr::settings_speakers_title(),
                                            &tr::settings_speakers_subtitle(),
                                            ActiveEngine::Speakers,
                                            active_engine,
                                            settings,
                                            editable,
                                        );
                                        ui.add_enabled_ui(editable, |ui| {
                                            self.draw_speaker_settings(ui, settings);
                                        });
                                    }
                                    SettingsSection::WindowsPassthrough => {
                                        Self::draw_engine_section_header(
                                            ui,
                                            &tr::engine_windows_passthrough(),
                                            &tr::settings_windows_subtitle(),
                                            ActiveEngine::WindowsPassthrough,
                                            active_engine,
                                            settings,
                                            editable,
                                        );
                                        ui_kit::card(ui, |ui| {
                                            ui_kit::section_title(
                                                ui,
                                                &tr::settings_windows_pipeline(),
                                            );
                                            ui.label(
                                                RichText::new(tr::settings_windows_pipeline_body())
                                                    .size(11.5)
                                                    .color(theme::MUTED),
                                            );
                                            ui.add_space(10.0);
                                            if ui_kit::primary_button(
                                                ui,
                                                &tr::settings_windows_configure_head(),
                                            )
                                            .clicked()
                                            {
                                                self.select_settings_section(SettingsSection::Head);
                                            }
                                        });
                                    }
                                    SettingsSection::Headphones => {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new(tr::settings_headphones_title())
                                                    .size(16.0)
                                                    .strong()
                                                    .color(theme::INK),
                                            );
                                            if settings.hptf_applicable() {
                                                let can_bypass =
                                                    self.pending_output_change.is_none()
                                                        && !self.output.renderer_change_pending();
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.add_enabled_ui(can_bypass, |ui| {
                                                            ui_kit::toggle_switch_with_label(
                                                                ui,
                                                                &mut settings.headphones.bypassed,
                                                                &tr::settings_headphones_bypass(),
                                                            );
                                                        });
                                                        ui.label(
                                                            RichText::new(
                                                                tr::settings_headphones_bypass_ab(),
                                                            )
                                                            .size(12.0)
                                                            .strong(),
                                                        );
                                                    },
                                                );
                                            }
                                        });
                                        ui.add_space(8.0);
                                        ui_kit::hairline(ui);
                                        ui.add_space(10.0);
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
                                            ui_kit::card(ui, |ui| {
                                                ui.label(tr::settings_head_paused());
                                            });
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
                                                ui.add_space(10.0);
                                                ui_kit::card(ui, |ui| {
                                                    *recenter |= self.bridge_ui.draw_summary(
                                                        ui,
                                                        head,
                                                        self.output.posebridge(),
                                                        mode.carries_head_orientation(),
                                                    );
                                                });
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
                                        crate::playlist_ui::folder_section(
                                            ui,
                                            &folders,
                                            &mut actions,
                                        );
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

    fn draw_output_mode_overview(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        let active = ActiveEngine::of(settings);
        ui.label(
            RichText::new(tr::output_title())
                .size(16.0)
                .strong()
                .color(theme::INK),
        );
        ui.label(
            RichText::new(tr::output_subtitle())
                .size(11.5)
                .color(theme::MUTED),
        );
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(12.0);

        ui_kit::section_title(ui, &tr::output_engine_section());
        ui.add_enabled_ui(editable, |ui| {
            if let Some(engine) = draw_engine_cards(ui, available_engines(), active) {
                if Some(engine) == active {
                    self.select_settings_section(engine.section());
                } else {
                    engine.apply_to(settings);
                }
            }
        });

        #[cfg(macinrender_output)]
        self.draw_leveling_settings(ui);

        self.draw_signal_flow(ui, active);

        ui.add_space(14.0);
        ui_kit::section_title(ui, &tr::output_policy_section());
        ui_kit::card(ui, |ui| {
            ui.add_enabled_ui(editable, |ui| {
                ui_kit::horizontal_controls(ui, |ui| {
                    ui.label(RichText::new(tr::output_playback_mode()).strong());
                    egui::ComboBox::from_id_salt("unified-spatial-output-mode")
                        .selected_text(super::backend_mode_name(settings.mode))
                        .show_ui(ui, |ui| {
                            for mode in SpatialBackendKind::ALL {
                                ui.add_enabled_ui(mode.supported(), |ui| {
                                    ui.selectable_value(
                                        &mut settings.mode,
                                        mode,
                                        super::backend_mode_name(mode),
                                    );
                                });
                            }
                        });
                });
            });
        });
    }

    fn draw_signal_flow(&self, ui: &mut egui::Ui, active: Option<ActiveEngine>) {
        ui.add_space(14.0);
        ui_kit::section_title(ui, &tr::output_flow_section());
        ui_kit::stage_box(ui, |ui| {
            let steps: Vec<String> = match active {
                None => vec![tr::settings_no_backend()],
                Some(ActiveEngine::SafHrtf) => vec![
                    tr::flow_decoder(),
                    tr::flow_saf_hrtf(),
                    tr::flow_hptf(),
                    tr::flow_stereo_out(),
                ],
                Some(ActiveEngine::Room) => vec![
                    tr::flow_decoder(),
                    tr::flow_room(),
                    tr::flow_hptf(),
                    tr::flow_stereo_out(),
                ],
                Some(ActiveEngine::Speakers) if self.discrete_bed().is_some() => vec![
                    tr::flow_decoder(),
                    tr::flow_discrete(),
                    tr::flow_system_spatialiser(),
                ],
                Some(ActiveEngine::Speakers) => vec![
                    tr::flow_decoder(),
                    tr::flow_speaker_panner(),
                    tr::flow_system_spatialiser(),
                ],
                Some(ActiveEngine::WindowsPassthrough) if self.output.fixed_discrete_bed() => {
                    vec![tr::flow_decoder(), tr::flow_discrete(), tr::flow_windows()]
                }
                Some(ActiveEngine::WindowsPassthrough) => vec![
                    tr::flow_decoder(),
                    tr::flow_windows_objects(),
                    tr::flow_wasapi(),
                ],
            };
            ui.horizontal_wrapped(|ui| {
                for (idx, step) in steps.iter().enumerate() {
                    ui_kit::badge(
                        ui,
                        step,
                        if idx == 1 {
                            BadgeTone::Accent
                        } else {
                            BadgeTone::Neutral
                        },
                    );
                    if idx + 1 < steps.len() {
                        ui.label(RichText::new("→").monospace().color(theme::MUTED));
                    }
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_engine_section_header(
        ui: &mut egui::Ui,
        title: &str,
        subtitle: &str,
        page_engine: ActiveEngine,
        active_engine: Option<ActiveEngine>,
        settings: &mut OutputSettings,
        editable: bool,
    ) {
        let is_active = Some(page_engine) == active_engine;
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.label(RichText::new(title).size(16.0).strong().color(theme::INK));
            ui_kit::badge(
                ui,
                &active_or_standby(is_active),
                if is_active {
                    BadgeTone::Success
                } else {
                    BadgeTone::Neutral
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !is_active {
                    ui.add_enabled_ui(editable && page_engine.supported(), |ui| {
                        if ui_kit::primary_button(ui, &tr::engine_switch_to(page_engine.label()))
                            .clicked()
                        {
                            page_engine.apply_to(settings);
                        }
                    });
                }
            });
        });
        ui.label(RichText::new(subtitle).size(11.5).color(theme::MUTED));
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(10.0);
    }
}

fn active_or_standby(active: bool) -> String {
    if active {
        tr::common_active()
    } else {
        tr::common_standby()
    }
}

impl PlayerApp {
    fn draw_language_page(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        ui.label(
            RichText::new(tr::language_title())
                .size(16.0)
                .strong()
                .color(theme::INK),
        );
        ui.label(
            RichText::new(tr::language_subtitle())
                .size(11.5)
                .color(theme::MUTED),
        );
        ui.add_space(10.0);
        ui_kit::hairline(ui);
        ui.add_space(12.0);
        let mut chosen = self.preferences.language;
        ui_kit::card(ui, |ui| {
            let system = tr::language_system_current(Language::system().native_name());
            ui_kit::radio_value(ui, &mut chosen, LanguagePreference::System, system);
            for language in Language::ALL {
                ui_kit::radio_value(
                    ui,
                    &mut chosen,
                    LanguagePreference::Fixed(language),
                    language.native_name(),
                );
            }
        });
        if i18n::language() != Language::English {
            ui.add_space(8.0);
            ui.label(
                RichText::new(tr::language_english_note())
                    .size(11.5)
                    .color(theme::MUTED),
            );
        }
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
