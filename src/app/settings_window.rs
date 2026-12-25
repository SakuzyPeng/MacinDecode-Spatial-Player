//! The settings page: the section column on the left, and on the right a
//! 57 px band (the section, the current output, the settings search) over the
//! section's contents, which [`form`] arranges.
//!
//! Keeps `SAF HRTF`, `Room Renderer`, and `Speakers / System` as explicitly
//! independent, mutually exclusive render engines rather than stacked stages.

use eframe::egui::{self, Stroke};

use super::{PlayerApp, draw_head_page, pages, theme};
use crate::backend::{
    BinauralRenderer, ObjectInput, OutputSettings, SpatialBackendKind, SystemBed,
};
use crate::decoder::SceneSignature;
use crate::i18n::{self, Language, LanguagePreference, tr};
use crate::ui_kit;

pub(crate) mod form;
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
    Shortcuts,
    Language,
    /// Library folders and moved files waiting for a decision.
    Library,
    About,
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

    fn detail(self, settings: &OutputSettings, scene: Option<&SceneSignature>) -> String {
        match self {
            ActiveEngine::SafHrtf if settings.sofa.is_empty() => "SADIE II D1".to_owned(),
            ActiveEngine::SafHrtf => super::profile_name(&settings.sofa),
            ActiveEngine::Room if settings.room_objects == ObjectInput::Speakers => {
                scene.and_then(SystemBed::source_label).map_or_else(
                    || tr::room_array_detail(settings.room_speakers.label()),
                    |layout| tr::speakers_discrete(&layout),
                )
            }
            ActiveEngine::Room if settings.room.is_empty() => tr::room_builtin_name(),
            ActiveEngine::Room => super::room_settings::package_label(&settings.room)
                .trim_end_matches("/room.json")
                .to_owned(),
            ActiveEngine::Speakers => settings.system_layout(scene).label().to_owned(),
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

    /// What the renderer does, in a few words.
    fn short(self) -> String {
        match self {
            Self::SafHrtf => tr::settings_hrtf_short(),
            Self::Room => tr::settings_room_short(),
            Self::Speakers => tr::settings_speakers_short(),
            Self::WindowsPassthrough => tr::settings_windows_short(),
        }
    }

    fn subtitle(self) -> String {
        match self {
            Self::SafHrtf => tr::settings_saf_hrtf_subtitle(),
            Self::Room => tr::settings_room_subtitle(),
            Self::Speakers => tr::settings_speakers_subtitle(),
            Self::WindowsPassthrough => tr::settings_windows_subtitle(),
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
            // The band ends in its rule. Its field stands over the controls of
            // the right half, which are all as wide.
            let cell = form::Cell::whole(band.with_max_y(band.bottom() - 1.));
            let field = cell.control();
            let engine = available_engines()
                .iter()
                .copied()
                .find(|e| e.section() == section);
            let mut end = field.left() - form::GAP;
            if let Some(engine) = engine
                && Some(engine) != active
                && query.trim().is_empty()
            {
                let switch = tr::engine_switch_to(engine.label());
                let width = pages::button_width(ui, &switch);
                let button = cell.boxed(end - width, end);
                let id = ui.id().with("settings-switch-engine");
                if form::Button::primary(&switch)
                    .enabled(editable && engine.supported())
                    .show(ui, button, id)
                    .clicked()
                {
                    activate = Some(engine);
                }
                end = button.left() - form::GAP;
            }
            let hint = tr::settings_search_hint();
            form::search(ui, field, "settings-search", query, &hint, None);
            let title = search::section_label(section);
            let start = form::title(ui, cell, &title);
            let status = cell.boxed(start, end);
            if let Some(error) = error {
                let line = error.lines().next().unwrap_or_default();
                form::state(ui, status, None, line, theme::WARNING).on_hover_text(error);
            } else if waiting || preparing {
                let message = if waiting {
                    tr::settings_status_room_pending()
                } else {
                    tr::settings_status_preparing()
                };
                form::state(ui, status, None, &message, theme::TEXT_SECONDARY);
            } else {
                draw_engine_status(ui, status, engine, active);
            }
        });
    activate
}

/// What is playing through now or, on the page of another renderer, what that
/// one does.
fn draw_engine_status(
    ui: &mut egui::Ui,
    status: egui::Rect,
    engine: Option<ActiveEngine>,
    active: Option<ActiveEngine>,
) {
    let current = active.filter(|_| engine.is_none() || engine == active);
    let (dot, text) = match (current, engine) {
        (Some(active), _) => (
            Some(theme::SUCCESS),
            tr::settings_status_current(active.label()),
        ),
        (None, Some(engine)) => (None, engine.short()),
        (None, None) => (Some(theme::MUTED), tr::settings_no_backend()),
    };
    // Beside the button that switches to the renderer, its description is the
    // part that can go.
    let size = form::text_width(ui, &text, 11.5);
    if current.is_none() && engine.is_some() && size > status.width() {
        return;
    }
    let detail = engine
        .or(active)
        .map_or_else(String::new, ActiveEngine::subtitle);
    let response = form::state(ui, status, dot, &text, theme::TEXT_SECONDARY);
    if !detail.is_empty() {
        response.on_hover_text(detail);
    }
}

/// The sections that matched, each over the settings that did. A click opens
/// the section and ends the search.
fn draw_search_results(ui: &mut egui::Ui, query: &str) -> Option<SettingsSection> {
    let hits = search::results(ui.ctx(), query);
    if hits.is_empty() {
        let none = tr::settings_search_none(query.trim());
        form::remark(ui, &none, theme::LABEL);
        return None;
    }
    let mut cells = form::many(ui, hits.len());
    let mut clicked = None;
    for hit in &*hits {
        let matches = hit.matches.join(" · ");
        let response = form::Setting::new(&hit.label, &matches).pick(ui, cells.next(), false, "");
        if response.clicked() {
            clicked = Some(hit.section);
        }
    }
    clicked
}

/// One endpoint, with what it offers below it once opened. The default one
/// starts open.
#[cfg(any(windows_spatial_output, test))]
fn draw_endpoint(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    default: bool,
    readings: &[(String, String)],
) {
    let key = egui::Id::new(("spatial-capabilities", id));
    let mut open = ui.ctx().data(|data| data.get_temp(key)).unwrap_or(default);
    let note = if default {
        tr::device_system_default()
    } else {
        String::new()
    };
    let row = form::row(ui);
    ui.push_id(key, |ui| {
        form::Setting::new(label, &note).disclosure(ui, row, &mut open);
        ui.ctx().data_mut(|data| data.insert_temp(key, open));
        if open {
            let mut cells = form::many(ui, readings.len());
            for (name, value) in readings {
                form::Setting::reading(name, value).plain(ui, cells.next());
            }
        }
    });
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
struct NavExtras<'a> {
    library_folders: usize,
    projection: &'static str,
    /// How many of them are not the usual ones.
    changed_shortcuts: usize,
    scene: Option<&'a SceneSignature>,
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
    extras: &NavExtras<'_>,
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
            // Level with the section's own name, over the band's rule.
            let title = egui::pos2(band.left() + form::INSET, band.center().y - 0.5);
            form::line(ui, title, 160., &tr::nav_settings(), 16., theme::TEXT);
            painter.line_segment(
                [
                    egui::pos2(area.left(), band.bottom() - 0.5),
                    egui::pos2(area.right(), band.bottom() - 0.5),
                ],
                Stroke::new(1.0, theme::RULE),
            );
            // About stays pinned to the bottom. Give it the fractional
            // remainder so its top rule lands on the navigation grid.
            let slots = ((area.bottom() - band.bottom() - CELL) / CELL)
                .floor()
                .max(0.);
            let about = egui::Rect::from_min_max(
                egui::pos2(area.left(), band.bottom() + slots * CELL),
                egui::pos2(area.right() - 1.0, area.bottom()),
            );
            painter.line_segment(
                [
                    egui::pos2(area.left(), about.top() - 0.5),
                    egui::pos2(area.right(), about.top() - 0.5),
                ],
                Stroke::new(1.0, theme::RULE),
            );
            let about_clicked = section_cell(
                ui,
                about,
                section == SettingsSection::About,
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
            let clicked = egui::ScrollArea::vertical()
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
                .inner;
            clicked.or_else(|| about_clicked.then_some(SettingsSection::About))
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
    let left = rect.left() + form::INSET;
    // On the lines of the settings beside it.
    let [name, note] = [-0.5, 0.5].map(|half| {
        let y = rect.center().y + half * (form::SECOND - form::FIRST);
        egui::pos2(left, y)
    });
    if let Some(dot) = dot {
        let mark = name - egui::vec2(8., 0.);
        let mark = egui::Rect::from_center_size(mark, egui::Vec2::splat(5.));
        painter.rect_filled(mark, 0.0, dot);
    }
    let width = rect.right() - left - 10.0;
    let ink = if selected {
        theme::ACCENT_TEXT
    } else {
        theme::TEXT
    };
    form::line(ui, name, width, label, 13., ink);
    form::line(ui, note, width, tag, 11., tag_colour);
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
    extras: &NavExtras<'_>,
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
        let detail = engine.detail(settings, extras.scene);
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
    let shortcuts = match extras.changed_shortcuts {
        0 => (tr::shortcuts_usual(), theme::LABEL),
        changed => (tr::shortcuts_changed(changed), theme::ACCENT_TEXT),
    };
    row(
        ui,
        SettingsSection::Shortcuts,
        &tr::shortcuts_nav(),
        (&shortcuts.0, shortcuts.1),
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
    // Chosen once, if at all: the one that may be below the fold in a window
    // of the default height.
    row(
        ui,
        SettingsSection::Language,
        &tr::language_nav(),
        (i18n::language().native_name(), theme::LABEL),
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
    /// visuals, shortcuts and language, in the main window.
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
        let extras = NavExtras {
            library_folders: self.library.roots.len(),
            projection: self.camera.projection_mode().label(),
            changed_shortcuts: self.preferences.shortcuts.changed(),
            scene: self.scene_signature(),
        };
        if let Some(section) = draw_sidebar(
            root,
            self.settings_section,
            settings,
            active_engine,
            fixed_bed,
            available_engines(),
            &extras,
        ) {
            self.select_settings_section(section);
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
                let searching = !self.settings_query.trim().is_empty();
                // The license browser owns both scroll regions.
                if !searching && self.settings_section == SettingsSection::About {
                    self.about.draw(ui);
                    return;
                }
                let scroll_section = (!searching).then_some(self.settings_section as u8);
                let scroll = egui::ScrollArea::vertical()
                    .id_salt(("unified-settings-scroll", scroll_section))
                    .auto_shrink([false, false]);
                rows::scroll(ui, scroll, |ui| {
                    if searching {
                        if let Some(section) = draw_search_results(ui, &self.settings_query) {
                            self.select_settings_section(section);
                        }
                        return;
                    }
                    match self.settings_section {
                        SettingsSection::Output => {
                            self.draw_output_mode_overview(ui, settings, editable);
                            #[cfg(windows_spatial_output)]
                            self.draw_spatial_endpoint_capabilities(ui);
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
                            let row = form::row(ui);
                            let configure = tr::settings_windows_configure_head();
                            let [head] = form::Setting::new(
                                &tr::settings_windows_pipeline(),
                                &tr::settings_windows_pipeline_body(),
                            )
                            .buttons(
                                ui,
                                row,
                                [form::Button::new(&configure)],
                            );
                            if head.clicked() {
                                self.select_settings_section(SettingsSection::Head);
                            }
                            form::end_group(ui);
                        }
                        SettingsSection::Headphones => {
                            // Headphone-only edits can supersede an in-flight filter revision.
                            let can_edit_profiles = !busy && !self.output.renderer_change_pending();
                            self.draw_headphones_page(ui, settings, context, can_edit_profiles);
                        }
                        SettingsSection::Head => {
                            let mode = settings.mode.resolved();
                            let controls = if fixed_bed {
                                let band = rows::band(ui, super::shell::CELL);
                                rows::text(ui, band, &tr::settings_head_paused(), theme::LABEL);
                                None
                            } else {
                                ui.add_enabled_ui(editable, |ui| {
                                    let (m, r, area) = draw_head_page(
                                        ui,
                                        settings,
                                        mode,
                                        head,
                                        &mut self.head_camera,
                                        self.skins.active.as_ref(),
                                        &self.preferences.shortcuts,
                                    );
                                    *manual = m;
                                    *recenter |= r;
                                    area
                                })
                                .inner
                            };
                            #[cfg(posebridge_input)]
                            if editable
                                && settings.head_source
                                    == crate::head_tracking::HeadSource::PoseBridge
                            {
                                self.bridge_ui.draw_inline(
                                    ui,
                                    &mut settings.posebridge,
                                    head,
                                    self.output.posebridge(),
                                    controls,
                                );
                            } else {
                                self.bridge_ui.draw_remaining(ui, self.output.posebridge());
                            }
                            #[cfg(not(posebridge_input))]
                            let _ = controls;
                        }
                        SettingsSection::Visual => {
                            self.draw_visual_settings_contents(ui, context);
                        }
                        SettingsSection::Shortcuts => self.draw_shortcuts_page(ui),
                        SettingsSection::Language => {
                            self.draw_language_page(ui, context);
                        }
                        SettingsSection::About => unreachable!("About owns its scroll regions"),
                        SettingsSection::Library => {
                            let mut actions = Vec::new();
                            let folders = crate::playlist_ui::Folders {
                                roots: &self.library.roots,
                                counts: &self.library.catalog.folder_counts,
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
                    }
                });
            });
    }

    #[cfg(windows_spatial_output)]
    fn draw_spatial_endpoint_capabilities(&self, ui: &mut egui::Ui) {
        let title = tr::endpoints_title();
        let row = form::row(ui);
        let devices = match self.output.spatial_endpoint_catalog() {
            Ok(Some(devices)) => devices,
            Ok(None) => {
                form::Setting::new(&title, &tr::endpoints_checking()).plain(ui, row);
                return;
            }
            Err(error) => {
                form::Setting::new(&title, error)
                    .ink(theme::WARNING)
                    .plain(ui, row);
                return;
            }
        };
        let note = if devices.is_empty() {
            tr::endpoints_none()
        } else {
            tr::endpoints_note()
        };
        form::Setting::new(&title, &note).plain(ui, row);
        for device in devices
            .iter()
            .filter(|d| d.is_default())
            .chain(devices.iter().filter(|d| !d.is_default()))
        {
            let objects = device.max_dynamic_objects().map_or_else(
                || {
                    device
                        .spatial_error()
                        .map_or_else(tr::endpoints_dynamic_unavailable, str::to_owned)
                },
                |count| count.to_string(),
            );
            let mut readings = vec![(tr::endpoints_max_dynamic(), objects)];
            if let Some(format) = &device.active_format {
                let format = match format {
                    Ok(format) => format.label().to_owned(),
                    Err(error) => tr::endpoints_active_format_unavailable(error.as_str()),
                };
                readings.push((tr::endpoints_active_format(), format));
            }
            match &device.native_static_mask {
                Some(Ok(mask)) => {
                    readings.push((tr::endpoints_static_mask(), format!("{:#X}", mask.0)));
                    for (name, supported) in [
                        (tr::endpoints_static_7_1_4(), mask.supports_7_1_4()),
                        (tr::endpoints_static_8_1_4_4(), mask.supports_8_1_4_4()),
                    ] {
                        let supported = if supported {
                            tr::endpoints_supported()
                        } else {
                            tr::endpoints_not_supported()
                        };
                        readings.push((name, supported));
                    }
                }
                Some(Err(error)) => readings.push((tr::endpoints_static_mask(), error.clone())),
                None => readings.push((
                    tr::endpoints_static_mask(),
                    tr::endpoints_static_not_queried(),
                )),
            }
            draw_endpoint(
                ui,
                device.id(),
                device.label(),
                device.is_default(),
                &readings,
            );
        }
        form::end_group(ui);
    }

    fn draw_language_page(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        let mut chosen = self.preferences.language;
        let mut options = vec![(LanguagePreference::System, tr::language_system_short())];
        options.extend(
            Language::ALL.map(|l| (LanguagePreference::Fixed(l), l.native_name().to_owned())),
        );
        let translated = i18n::language() != Language::English;
        let mut cells = form::many(ui, 1 + usize::from(translated));
        let system = tr::language_system_current(Language::system().native_name());
        form::Setting::new(&tr::language_title(), &tr::language_subtitle())
            .hint(&system)
            .choice(ui, cells.next(), &mut chosen, &options, true);
        if translated {
            let title = tr::language_english_title();
            form::Setting::new(&title, &tr::language_english_note()).plain(ui, cells.next());
        }
        form::end_group(ui);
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
