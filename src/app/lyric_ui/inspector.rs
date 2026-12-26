//! The inspector and toolbar edit the same preferences and playback cursor.
//! Opening either must never switch the track or start a second lyrics clock.
use super::{Loader, Picker, PlayerApp, egui};
use crate::app::{
    pages, panel, settings_rows as rows,
    shell::{BOTTOM_BAND, TOP_BAND},
};
use crate::i18n::tr;
use crate::lyrics::{self, Assets, Lift, LyricsDocument, Mode, Style, Translation};
use crate::ui_kit::{self, BadgeTone, BannerTone, menu};
use egui::RichText;
use std::path::{Path, PathBuf};

use crate::theme;
use egui::{Rect, Sense, vec2};
use rows::Style as ButtonStyle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(super) enum Tab {
    #[default]
    Display,
    Type,
    Source,
}
const WIDTH: f32 = 368.;
/// The quick controls under the toolbar's button: the inspector without its
/// line, so that their rows are the same.
const QUICK_WIDTH: f32 = WIDTH - 1.;
/// Half of the 93 pt dock, as every row of a footer.
const DOCK_ROW: f32 = 46.;
const OFFSET_LIMIT: i32 = 600_000;

impl PlayerApp {
    /// Leave room for the camera controls even at the minimum window width.
    pub(in crate::app) fn lyrics_need_space(&self, width_after_sidebar: f32) -> bool {
        self.lyrics.open && width_after_sidebar < WIDTH + 440.
    }

    pub(in crate::app) fn lyrics_panel(&mut self, root: &mut egui::Ui) {
        if !self.lyrics.open {
            return;
        }
        egui::Panel::right("lyrics-inspector")
            .exact_size(WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SURFACE))
            .show(root, |ui| {
                ui_kit::compact_controls(ui);
                let area = ui.max_rect();
                pages::vline(
                    ui.painter(),
                    area.left() + 1.,
                    area.top(),
                    area.bottom(),
                    theme::RULE,
                );
                let area = area.with_min_x(area.left() + 1.);
                let actions = panel::header(
                    ui,
                    area,
                    &tr::lyrics_title(),
                    &mut self.lyrics.tab,
                    &[
                        (Tab::Display, tr::lyrics_tab_display()),
                        (Tab::Type, tr::lyrics_tab_type()),
                        (Tab::Source, tr::lyrics_tab_source()),
                    ],
                );
                let close =
                    Rect::from_center_size(actions.right_center() - vec2(23., 0.), vec2(30., 30.));
                if pages::button(ui, close, "×", false, true)
                    .on_hover_text(tr::lyrics_close_panel())
                    .clicked()
                {
                    self.lyrics.open = false;
                    ui.ctx().request_repaint();
                }
                let reset =
                    Rect::from_center_size(actions.left_center() + vec2(34., 0.), vec2(54., 30.));
                if pages::button(ui, reset, &tr::lyrics_reset(), false, true)
                    .on_hover_text(tr::lyrics_reset_hint())
                    .clicked()
                {
                    let defaults = lyrics::Preferences::default();
                    self.preferences.lyrics.style = defaults.style;
                    self.preferences.lyrics.switch_ms = defaults.switch_ms;
                    self.set_lyric_offset(0);
                    self.lyrics
                        .notify(ui.ctx(), BadgeTone::Success, tr::lyrics_reset_done);
                }
                let dock = area.with_min_y(area.bottom() - BOTTOM_BAND);
                let mut body = area
                    .with_min_y(area.top() + TOP_BAND)
                    .with_max_y(dock.top());
                if let Some((tone, notice)) = self.lyrics.active_notice(ui.ctx()) {
                    let strip = body.with_max_y(body.top() + 28.);
                    let (fill, ink) = match tone {
                        BadgeTone::Warning => (ui_kit::WARNING_SOFT, theme::WARNING),
                        BadgeTone::Success => (ui_kit::SUCCESS_SOFT, ui_kit::SUCCESS_TEXT),
                        _ => (theme::ACCENT_SOFT, theme::ACCENT_TEXT),
                    };
                    ui.painter().rect_filled(strip, 0., fill);
                    rows::text(ui, strip, &notice, ink);
                    body.min.y = strip.bottom();
                }
                self.lyric_drop_zone(ui, area);
                let mut content = rows::child(ui, body);
                let tab = self.lyrics.tab;
                let scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt(("lyric-tab", tab));
                rows::scroll(&mut content, scroll, |ui| {
                    ui.set_width(body.width());
                    match tab {
                        Tab::Display => {
                            panel::section(ui, &tr::lyrics_display_surface());
                            let style = &mut self.preferences.lyrics.style;
                            style.display_controls(ui, None, false);
                            if let Some(label) = presets(ui, style) {
                                self.lyrics.notify(ui.ctx(), BadgeTone::Success, move || {
                                    tr::lyrics_preset_applied(label())
                                });
                            }
                        }
                        Tab::Type => {
                            let album = self
                                .current_assets()
                                .is_some_and(|a| a.lyrics.is_none() && a.art.is_some());
                            motion(ui, &mut self.preferences.lyrics, album);
                        }
                        Tab::Source => self.lyric_source(ui),
                    }
                });
                self.sync_dock(ui, dock);
            });
    }

    fn pick_lyrics(&mut self) {
        self.lyrics.picker = Some(Picker {
            track: Some(self.lyrics.load.path.clone()),
            future: Box::pin(
                rfd::AsyncFileDialog::new()
                    .add_filter(tr::lyrics_title(), &["lrc", "lrcx", "txt"])
                    .pick_file(),
            ),
        });
    }

    fn sync_dock(&mut self, ui: &mut egui::Ui, dock: Rect) {
        ui.painter().rect_filled(dock, 0., theme::BACKGROUND);
        let dock = dock.with_min_y(dock.top() + 1.);
        pages::hline(
            ui.painter(),
            dock.left(),
            dock.right(),
            dock.top(),
            theme::RULE,
        );
        pages::hline(
            ui.painter(),
            dock.left(),
            dock.right(),
            dock.center().y,
            theme::RULE_SOFT,
        );
        let top = dock.with_max_y(dock.center().y);
        let bottom = dock.with_min_y(dock.center().y);
        let assets = self.current_assets().cloned();
        let Some(doc) = assets.as_ref().and_then(|a| a.lyrics.as_ref()) else {
            panel::inline(ui, top.shrink2(vec2(10., 0.)), |ui| {
                source_badge(ui, &self.lyrics.load);
            });
            let enabled = !self.lyrics.load.path.as_os_str().is_empty();
            let [link, reload] = rows::cut(ui, bottom, bottom.width() / 2.);
            if rows::action(ui, link, &tr::lyrics_link(), ButtonStyle::Primary, enabled).clicked() {
                self.pick_lyrics();
            }
            if rows::action(
                ui,
                reload,
                &tr::lyrics_reload(),
                ButtonStyle::Plain,
                enabled,
            )
            .clicked()
            {
                self.lyrics.load = Loader::default();
                ui.ctx().request_repaint();
            }
            return;
        };
        if !doc.timed {
            let line = doc
                .lines
                .get(self.lyrics.page)
                .map_or("—", |l| l.text.as_str());
            rows::text(ui, top, line, theme::TEXT);
            panel::inline(ui, bottom.shrink2(vec2(10., 0.)), |ui| {
                plain_pager(ui, &mut self.lyrics.page, doc.lines.len());
            });
            return;
        }
        self.timed_dock(ui, top, bottom, doc);
    }

    fn timed_dock(&mut self, ui: &mut egui::Ui, top: Rect, bottom: Rect, doc: &LyricsDocument) {
        let mut offset = self.lyric_offset();
        let ms = self.lyric_media_ms();
        let now = ms
            .and_then(|t| doc.at(doc.clock(t, offset)))
            .map(|i| &doc.lines[i]);
        let next = ms.and_then(|t| next_cue(doc, t, offset));
        let target = next
            .and_then(|(_, delta)| i32::try_from(delta).ok())
            .filter(|v| (-OFFSET_LIMIT..=OFFSET_LIMIT).contains(v));
        let [lines, align] = rows::tail(ui, top, panel::label_width(top.width()));
        let first = lines.with_max_y(lines.center().y);
        let second = lines.with_min_y(lines.center().y);
        let current = now.map_or_else(
            || "—".into(),
            |l| format!("{}   {}", stamp(l.start), l.text),
        );
        rows::text(
            ui,
            first,
            &format!("{}   {current}", tr::lyrics_now()),
            theme::TEXT,
        );
        rows::text(
            ui,
            second,
            &format!(
                "{}   {}",
                tr::lyrics_next(),
                next.map_or("—", |(name, _)| name)
            ),
            theme::LABEL,
        );
        if rows::action(
            ui,
            align,
            &tr::lyrics_align_short(),
            ButtonStyle::Primary,
            target.is_some(),
        )
        .on_hover_text(tr::lyrics_align_hint())
        .clicked()
            && let Some(delta) = target
        {
            offset = delta;
            self.lyrics.notify(ui.ctx(), BadgeTone::Success, move || {
                tr::lyrics_next_aligned(format!("{delta:+}"))
            });
        }
        offset_row(ui, bottom, doc, &mut offset);
        self.set_lyric_offset(offset);
    }

    pub(in crate::app) fn lyric_menu_name(&self) -> String {
        let assets = self.display_assets();
        let style = self.preferences.lyrics.style;
        if assets.is_some_and(|a| a.lyrics.is_some()) {
            match style.mode {
                Mode::Off => tr::lyrics_mode_off(),
                Mode::Subtitles => tr::lyrics_mode_subtitles(),
                Mode::Screen => tr::lyrics_mode_screen(),
                Mode::Wall => tr::lyrics_menu_wall(),
                Mode::Page => tr::lyrics_title(),
            }
        } else if assets.is_some_and(|a| a.art.is_some()) && style.cover_on_stage() {
            tr::lyrics_menu_album()
        } else {
            tr::lyrics_title()
        }
    }

    pub(in crate::app) fn lyric_menu(&mut self, ui: &mut egui::Ui) {
        let assets = self.current_assets().cloned();
        let button = ui
            .button(self.lyric_menu_name())
            .on_hover_text(tr::lyrics_quick_controls());
        // The inspector's own rows, ruled to the edges.
        menu::panel(&button, QUICK_WIDTH, |ui| {
            ui_kit::compact_controls(ui);
            ui.spacing_mut().item_spacing.y = 0.;
            let title = rows::band(ui, DOCK_ROW);
            rows::text(ui, title, &tr::lyrics_title(), theme::TEXT);
            let (status, tone) = source_status(&self.lyrics.load);
            ui.painter().text(
                title.right_center() - vec2(10., 0.5),
                egui::Align2::RIGHT_CENTER,
                status,
                egui::FontId::proportional(11.5),
                match tone {
                    BadgeTone::Success => ui_kit::SUCCESS_TEXT,
                    BadgeTone::Accent => theme::ACCENT_TEXT,
                    _ => theme::LABEL,
                },
            );
            let style = &mut self.preferences.lyrics.style;
            // 46 pt choices with the inset of the text above them.
            let modes = rows::ruled_band(ui, 46. + 16., theme::RULE_SOFT);
            style.mode_buttons(&mut rows::child(ui, modes.shrink2(vec2(10., 8.))), false);
            style.display_controls(ui, None, true);
            if let Some(doc) = assets.as_ref().and_then(|a| a.lyrics.as_ref()) {
                self.lyric_sync(ui, doc);
            }
            let (footer, _) = ui.allocate_exact_size(vec2(QUICK_WIDTH, DOCK_ROW), Sense::hover());
            let label = tr::lyrics_full_panel();
            let open =
                Rect::from_center_size(footer.center(), vec2(pages::button_width(ui, &label), 30.));
            let open = open.translate(vec2(footer.right() - 10. - open.right(), 0.));
            if pages::button(ui, open, &label, true, true).clicked() {
                self.lyrics.open = true;
                ui.close();
                ui.ctx().request_repaint();
            }
            if let Some(a) = &assets {
                let file = footer
                    .with_min_x(footer.left() + 10.)
                    .with_max_x(open.left() - 10.);
                panel::inline(ui, file, |ui| {
                    origin(ui, a, &self.lyrics.load.path, &self.preferences.lyrics);
                });
            }
        });
    }

    fn lyric_source(&mut self, ui: &mut egui::Ui) {
        panel::section(ui, &tr::lyrics_source_sync());
        let song = self.lyrics.load.path.clone();
        let has_track = !song.as_os_str().is_empty();
        let assets = self.current_assets().cloned();
        let linked = self
            .preferences
            .lyrics
            .link(&song)
            .is_some_and(|l| !l.file.as_os_str().is_empty());
        let mut reload = false;
        if assets.as_ref().is_some_and(|a| a.manual_failed) {
            ui_kit::banner(ui, BannerTone::Warning, |ui| {
                ui.label(tr::lyrics_link_unavailable());
            });
        }
        let (_, kind) = panel::row(ui, &tr::lyrics_source_kind());
        panel::inline(ui, kind.shrink2(vec2(7., 0.)), |ui| {
            source_badge(ui, &self.lyrics.load);
        });
        if let Some(a) = &assets {
            let (_, track) = panel::row(ui, &tr::lyrics_source_title());
            rows::text(ui, track, &a.title, theme::TEXT);
            let (_, source) = panel::row(ui, &tr::lyrics_source_file());
            panel::inline(ui, source.shrink2(vec2(10., 0.)), |ui| {
                origin(ui, a, &song, &self.preferences.lyrics);
            });
        }
        panel::section(ui, &tr::lyrics_source_actions());
        let actions = panel::line(ui);
        let [link, refresh] = rows::cut(ui, actions, actions.width() / 2.);
        if rows::action(ui, link, &tr::lyrics_link(), ButtonStyle::Plain, has_track).clicked() {
            self.pick_lyrics();
        }
        reload |= rows::action(
            ui,
            refresh,
            &tr::lyrics_reload(),
            ButtonStyle::Plain,
            has_track,
        )
        .clicked();
        let actions = panel::line(ui);
        let [show, unlink] = rows::cut(ui, actions, actions.width() / 2.);
        if rows::action(
            ui,
            show,
            &tr::lyrics_reveal(),
            ButtonStyle::Plain,
            has_track,
        )
        .on_hover_text(tr::lyrics_reveal_hint())
        .clicked()
        {
            let file = assets
                .as_ref()
                .and_then(|a| a.origin.as_ref())
                .unwrap_or(&song);
            self.library.open_containing_folder(file.clone());
        }
        if rows::action(
            ui,
            unlink,
            &tr::lyrics_unlink(),
            ButtonStyle::Danger,
            linked,
        )
        .clicked()
        {
            self.preferences
                .lyrics
                .set_file(song.clone(), PathBuf::new());
            reload = true;
        }
        let note = panel::line(ui);
        rows::text(ui, note, &tr::lyrics_drop_here(), theme::LABEL);
        if self.folder_row(ui) || reload {
            self.lyrics.load = Loader::default();
            ui.ctx().request_repaint();
        }
    }

    fn folder_row(&mut self, ui: &mut egui::Ui) -> bool {
        let folder = &mut self.preferences.lyrics.folder;
        let (_, cell) = panel::row(ui, &tr::lyrics_source_folder());
        let name = folder.to_string_lossy();
        rows::text(
            ui,
            cell,
            if name.is_empty() { "—" } else { &name },
            theme::TEXT,
        );
        let actions = panel::line(ui);
        let [choose, clear] = rows::cut(ui, actions, actions.width() / 2.);
        if rows::action(ui, choose, &tr::lyrics_folder(), ButtonStyle::Plain, true).clicked() {
            self.lyrics.picker = Some(Picker {
                track: None,
                future: Box::pin(rfd::AsyncFileDialog::new().pick_folder()),
            });
        }
        if rows::action(
            ui,
            clear,
            &tr::lyrics_clear(),
            ButtonStyle::Plain,
            !folder.as_os_str().is_empty(),
        )
        .clicked()
        {
            folder.clear();
            return true;
        }
        false
    }

    fn lyric_sync(&mut self, ui: &mut egui::Ui, doc: &LyricsDocument) {
        let row = rows::band(ui, DOCK_ROW);
        if !doc.timed {
            panel::inline(ui, row.shrink2(vec2(10., 0.)), |ui| {
                plain_pager(ui, &mut self.lyrics.page, doc.lines.len());
            });
            return;
        }
        let mut offset = self.lyric_offset();
        offset_row(ui, row, doc, &mut offset);
        self.set_lyric_offset(offset);
    }
}

fn presets(ui: &mut egui::Ui, style: &mut Style) -> Option<fn() -> String> {
    panel::section(ui, &tr::lyrics_quick_presets());
    let options: [(fn() -> String, Style); 3] = [
        (
            tr::lyrics_preset_minimal,
            Style {
                mode: Mode::Subtitles,
                wall_cover: false,
                pixel: false,
                translation: Translation::Current,
                karaoke: true,
                lift: Lift::Off,
                ..*style
            },
        ),
        (
            tr::lyrics_preset_slate,
            Style {
                mode: Mode::Wall,
                outside: false,
                dark_screen: true,
                pixel: true,
                cover: true,
                translation: Translation::All,
                karaoke: true,
                lift: Lift::Single,
                dim: true,
                ..*style
            },
        ),
        (
            tr::lyrics_preset_immersive,
            Style {
                mode: Mode::Page,
                pixel: false,
                page_cover: Some(true),
                translation: Translation::All,
                karaoke: true,
                lift: Lift::Wave,
                dim: true,
                ..*style
            },
        ),
    ];
    let cells = panel::line(ui);
    let mut applied = None;
    for (index, (name, preset)) in options.into_iter().enumerate() {
        let slot = rows::part(cells, index, 3);
        if rows::action(ui, slot, &name(), ButtonStyle::Plain, true).clicked() {
            *style = preset;
            applied = Some(name);
        }
    }
    applied
}

fn motion(ui: &mut egui::Ui, prefs: &mut lyrics::Preferences, album: bool) {
    panel::section(ui, &tr::lyrics_typography());
    prefs.style.motion_controls(ui, album);
    let (_, cell) = panel::row(ui, &tr::lyrics_view_transition());
    let [field, steps] = rows::cut(ui, cell, 74.);
    let mut editor = rows::child(ui, field);
    editor.spacing_mut().interact_size.x = 0.;
    editor.spacing_mut().button_padding.x = 1.;
    editor.put(
        field.shrink(3.),
        egui::DragValue::new(&mut prefs.switch_ms)
            .speed(10.)
            .range(0..=2480)
            .suffix(" ms"),
    );
    rows::choices(
        ui,
        steps,
        "switch-ms",
        &mut prefs.switch_ms,
        &[
            (0, tr::lyrics_off()),
            (620, "1×".into()),
            (1240, "½×".into()),
        ],
        true,
    );
}

fn source_badge(ui: &mut egui::Ui, load: &Loader) {
    let (status, tone) = source_status(load);
    ui_kit::badge(ui, &status, tone);
}

/// What the current track has in the way of lyrics.
fn source_status(load: &Loader) -> (String, BadgeTone) {
    let Some(assets) = load.get() else {
        let status = if load.pending() {
            tr::lyrics_loading()
        } else {
            tr::lyrics_open_track()
        };
        return (status, BadgeTone::Neutral);
    };
    let Some(doc) = &assets.lyrics else {
        let status = if assets.art.is_some() {
            tr::lyrics_album_only()
        } else {
            tr::lyrics_none_found()
        };
        return (status, BadgeTone::Neutral);
    };
    let lines = doc.lines.len();
    if !doc.timed {
        (tr::lyrics_plain_text(lines), BadgeTone::Accent)
    } else if doc.lines.iter().any(|l| !l.spans.is_empty()) {
        (tr::lyrics_word_timing(lines), BadgeTone::Success)
    } else {
        (tr::lyrics_line_timing(lines), BadgeTone::Success)
    }
}

fn origin(ui: &mut egui::Ui, assets: &Assets, song: &Path, prefs: &lyrics::Preferences) {
    let path = assets.origin.as_deref().unwrap_or(song);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let source = if assets.manual_failed {
        tr::lyrics_origin_failed(name)
    } else if prefs.link(song).is_some_and(|link| link.file == path) {
        tr::lyrics_origin_linked(name)
    } else if assets.origin.is_some() {
        tr::lyrics_origin_file(name)
    } else if assets.lyrics.is_some() {
        tr::lyrics_origin_embedded(name)
    } else {
        tr::lyrics_origin_track(name)
    };
    ui.add(egui::Label::new(RichText::new(source).weak()).truncate())
        .on_hover_text(path.display().to_string());
}

pub(in crate::app) fn plain_pager(ui: &mut egui::Ui, page: &mut usize, count: usize) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr::lyrics_line());
        let mut line = page.saturating_add(1);
        if ui_kit::secondary_button(ui, &tr::lyrics_previous_line()).clicked() {
            line = line.saturating_sub(1);
        }
        ui.add(egui::DragValue::new(&mut line).range(1..=count));
        ui.weak(format!("/ {count}"));
        if ui_kit::secondary_button(ui, &tr::lyrics_next_line()).clicked() {
            line += 1;
        }
        *page = line.saturating_sub(1).min(count.saturating_sub(1));
    });
}

pub(super) fn step_offset(offset: i32, step: i32) -> i32 {
    offset
        .saturating_add(step)
        .clamp(-OFFSET_LIMIT, OFFSET_LIMIT)
}

/// The offset and what it comes to with the file's own, then its controls.
fn offset_row(ui: &mut egui::Ui, row: Rect, doc: &LyricsDocument, offset: &mut i32) {
    let [readout, adjust] = rows::cut(ui, row, panel::label_width(row.width()));
    let effective = format!("{:+}", doc.clock(0, *offset));
    let hint = tr::lyrics_offset_detail(effective.clone(), format!("{:+}", doc.offset));
    rows::text(
        ui,
        readout.with_max_y(readout.center().y),
        &tr::lyrics_offset(),
        theme::TEXT,
    )
    .on_hover_text(tr::lyrics_offset_hint());
    rows::text(
        ui,
        readout.with_min_y(readout.center().y),
        &tr::lyrics_effective_short(effective),
        theme::LABEL,
    )
    .on_hover_text(hint);
    // Boxed buttons stand 10 pt from the lines around them.
    panel::inline(ui, adjust.shrink2(vec2(10., 0.)), |ui| {
        offset_controls(ui, offset);
    });
}

pub(in crate::app) fn offset_controls(ui: &mut egui::Ui, offset: &mut i32) {
    ui.horizontal(|ui| {
        let room = ui.available_width();
        let (gap, padding) = if room < 265. { (2., 3.) } else { (4., 4.) };
        ui.spacing_mut().item_spacing.x = gap;
        ui.spacing_mut().button_padding.x = padding;
        // Fixed widths around the value, which takes what they and the five
        // gaps leave: in a dock both ends of the row then keep to the lines.
        let [minus, plus, reset] = [25., 27., 8.].map(|text| text + 2. * padding);
        let value = (room - 2. * (minus + plus) - reset - 5. * gap).clamp(64., 88.);
        let button = |ui: &mut egui::Ui, width: f32, label: &str| {
            ui.add_sized([width, 28.], |ui: &mut egui::Ui| {
                ui_kit::secondary_button(ui, label)
            })
        };
        for step in [-500, -100, 100, 500] {
            if step == 100 {
                ui.add_sized(
                    [value, 28.],
                    egui::DragValue::new(offset)
                        .range(-OFFSET_LIMIT..=OFFSET_LIMIT)
                        .speed(10)
                        .suffix(" ms"),
                )
                .on_hover_text(tr::lyrics_offset_drag_hint());
            }
            let width = if step < 0 { minus } else { plus };
            if button(ui, width, &format!("{step:+}")).clicked() {
                *offset = step_offset(*offset, step);
            }
        }
        if button(ui, reset, "0")
            .on_hover_text(tr::lyrics_offset_reset_hint())
            .clicked()
        {
            *offset = 0;
        }
    });
}

fn next_cue(doc: &LyricsDocument, ms: i64, offset: i32) -> Option<(&str, i64)> {
    let now = doc.clock(ms, offset);
    let first = doc.lines.partition_point(|line| line.start <= now);
    let cue = doc.lines[first..]
        .iter()
        .find(|line| !line.text.is_empty())?;
    Some((&cue.text, cue.start.saturating_sub(doc.clock(ms, 0))))
}

pub(super) fn stamp(ms: i64) -> String {
    let ms = ms.max(0);
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_controls_align_with_their_labels_and_keep_fixed_bounds() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let mut prefs = lyrics::Preferences::default();
        prefs.style.lift = Lift::Wave;
        for density in [1., 1.25, 2.] {
            let mut previous = None;
            for ms in [620, 0, 1240, 2480] {
                prefs.switch_ms = ms;
                let mut raw = egui::RawInput::default();
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(density);
                let mut output = ctx.run_ui(raw, |ui| {
                    ui.set_width(346.);
                    ui_kit::compact_controls(ui);
                    motion(ui, &mut prefs, false);
                });
                output.textures_delta.clear();
                let text = |name: &str| {
                    output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == name && !t.galley.elided => {
                                Some(t.visual_bounding_rect())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {name}"))
                };
                let speed = text("1×");
                // Off and on slide at the right end of the row.
                let words = egui::pos2(346. - 30., text("Highlight timed words").center().y);
                let words = ui_kit::tests::painted_frame_at(&output, words);
                for (label, control) in [
                    ("Typeface", text("Fusion Pixel")),
                    ("Highlight timed words", words),
                    ("Word lift", text("Wave")),
                    ("Height (dots)", text("2")),
                    ("View transition", speed),
                ] {
                    let caption = text(label);
                    assert!(
                        (caption.center().y - control.center().y).abs() <= 1.5,
                        "{density} {label} {caption:?} {control:?}"
                    );
                    assert!(caption.right() < control.left() && control.right() <= 346.);
                }
                let field =
                    ui_kit::tests::painted_frame_at(&output, text(&ms.to_string()).center());
                assert!((field.center().y - speed.center().y).abs() <= 1.5);
                assert!(field.right() < speed.left());
                if let Some(bounds) = previous {
                    assert_eq!((field, speed), bounds, "{density}× {ms} ms");
                }
                previous = Some((field, speed));
            }
        }
    }

    #[test]
    fn offset_buttons_keep_ten_points_from_the_lines_around_them() {
        let doc = LyricsDocument::parse(b"[00:00]line").unwrap();
        let ctx = egui::Context::default();
        theme::install(&ctx);
        for mut offset in [0, OFFSET_LIMIT, -OFFSET_LIMIT] {
            let row = Rect::from_min_size(egui::Pos2::ZERO, vec2(QUICK_WIDTH, DOCK_ROW));
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui_kit::compact_controls(ui);
                offset_row(ui, row, &doc, &mut offset);
            });
            output.textures_delta.clear();
            let boxes = ui_kit::tests::boxes(&output, row, 28.);
            assert_eq!(boxes.len(), 6, "{boxes:?}");
            let line = panel::label_width(row.width());
            assert!((boxes[0].left() - line - 10.).abs() < 0.01, "{boxes:?}");
            assert!(
                (row.right() - boxes[5].right() - 10.).abs() < 0.01,
                "{boxes:?}"
            );
            for pair in boxes.windows(2) {
                assert!((pair[1].left() - pair[0].right() - 2.).abs() < 0.01);
            }
            for label in ["-500", "+500", "0", &offset.to_string(), " ms"] {
                let text = ui_kit::tests::label_box(&output, label);
                assert!(
                    boxes.iter().any(|r| r.contains_rect(text)),
                    "{label} {text:?} in {boxes:?}"
                );
            }
        }
    }

    #[test]
    fn tap_sync_seeks_the_next_sung_cue_without_adding_an_old_adjustment_twice() {
        let doc =
            LyricsDocument::parse(b"[offset:200]\n[00:01.00]First\n[00:02.00]\n[00:04.00]Second")
                .unwrap();
        for (ms, old, text, delta) in [
            (0, 0, "First", 800),
            (1100, 450, "Second", 2700),
            (2700, -200, "Second", 1100),
        ] {
            assert_eq!(next_cue(&doc, ms, old), Some((text, delta)));
            let index = doc
                .at(doc.clock(ms, i32::try_from(delta).unwrap()))
                .unwrap();
            assert_eq!(doc.lines[index].text, text);
        }
        assert_eq!(next_cue(&doc, 3900, -100), None);
        assert_eq!(step_offset(599_900, 500), OFFSET_LIMIT);
        assert_eq!(step_offset(-600_000, -100), -OFFSET_LIMIT);
    }
}
