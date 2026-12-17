//! The inspector and toolbar edit the same preferences and playback cursor.
//! Opening either must never switch the track or start a second lyrics clock.
use super::{Loader, Picker, PlayerApp, egui};
use crate::i18n::tr;
use crate::lyrics::{self, Assets, Lift, LyricsDocument, Mode, Style, Translation};
use crate::ui_kit::{self, BadgeTone, BannerTone};
use egui::{Align, Layout, RichText};
use std::path::{Path, PathBuf};

const WIDTH: f32 = 368.;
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
            .frame(
                egui::Frame::NONE
                    .fill(crate::theme::BACKGROUND)
                    .stroke(egui::Stroke::new(1., crate::theme::BORDER)),
            )
            .show(root, |ui| {
                ui_kit::compact_controls(ui);
                ui_kit::card_header(ui, &tr::lyrics_inspector(), |ui| {
                    if ui_kit::secondary_button(ui, "×")
                        .on_hover_text(tr::lyrics_close_panel())
                        .clicked()
                    {
                        self.lyrics.open = false;
                        ui.ctx().request_repaint();
                    }
                    if ui_kit::secondary_button(ui, &tr::lyrics_reset())
                        .on_hover_text(tr::lyrics_reset_hint())
                        .clicked()
                    {
                        let defaults = lyrics::Preferences::default();
                        self.preferences.lyrics.style = defaults.style;
                        self.preferences.lyrics.switch_ms = defaults.switch_ms;
                        self.set_lyric_offset(0);
                        self.lyrics
                            .notify(ui.ctx(), BadgeTone::Success, tr::lyrics_reset_done());
                    }
                });
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::NONE.inner_margin(10.).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if let Some(label) = presets(ui, &mut self.preferences.lyrics.style) {
                                self.lyrics.notify(
                                    ui.ctx(),
                                    BadgeTone::Success,
                                    tr::lyrics_preset_applied(label),
                                );
                            }
                            ui_kit::section_title(ui, &tr::lyrics_display_surface());
                            ui_kit::card(ui, |ui| {
                                self.preferences
                                    .lyrics
                                    .style
                                    .display_controls(ui, None, false);
                            });
                            ui_kit::section_title(ui, &tr::lyrics_source_sync());
                            self.lyric_source(ui);
                            let album = self
                                .current_assets()
                                .is_some_and(|a| a.lyrics.is_none() && a.art.is_some());
                            if self.preferences.lyrics.style.mode != Mode::Off {
                                motion(ui, &mut self.preferences.lyrics, album);
                            }
                        });
                    });
            });
    }

    pub(in crate::app) fn lyric_menu(&mut self, ui: &mut egui::Ui) {
        let assets = self.current_assets().cloned();
        let style = self.preferences.lyrics.style;
        let name = if assets.as_ref().is_some_and(|a| a.lyrics.is_some()) {
            match style.mode {
                Mode::Off => tr::lyrics_mode_off(),
                Mode::Subtitles => tr::lyrics_mode_subtitles(),
                Mode::Screen => tr::lyrics_mode_screen(),
                Mode::Wall => tr::lyrics_menu_wall(),
                Mode::Page => tr::lyrics_title(),
            }
        } else if assets.as_ref().is_some_and(|a| a.art.is_some()) && style.cover_on_stage() {
            tr::lyrics_menu_album()
        } else {
            tr::lyrics_title()
        };
        let button = ui.button(name).on_hover_text(tr::lyrics_quick_controls());
        egui::Popup::from_toggle_button_response(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(326.)
            .show(|ui| {
                ui.set_width(312.);
                ui_kit::compact_controls(ui);
                ui.horizontal(|ui| {
                    ui_kit::section_title(ui, &tr::lyrics_title());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        source_badge(ui, &self.lyrics.load);
                    });
                });
                self.preferences
                    .lyrics
                    .style
                    .display_controls(ui, None, true);
                if let Some(doc) = assets.as_ref().and_then(|a| a.lyrics.as_ref()) {
                    ui_kit::hairline(ui);
                    self.lyric_sync(ui, doc, true);
                }
                ui_kit::hairline(ui);
                ui.horizontal(|ui| {
                    if ui_kit::primary_button(ui, &tr::lyrics_full_panel()).clicked() {
                        self.lyrics.open = true;
                        ui.close();
                        ui.ctx().request_repaint();
                    }
                    if let Some(a) = &assets {
                        origin(ui, a, &self.lyrics.load.path, &self.preferences.lyrics);
                    }
                });
            });
    }

    fn lyric_source(&mut self, ui: &mut egui::Ui) {
        let card = ui.scope(|ui| ui_kit::card(ui, |ui| self.source_controls(ui)));
        self.lyric_drop_zone(ui, card.response.rect.intersect(ui.clip_rect()));
        if card.inner {
            self.lyrics.load = Loader::default();
            ui.ctx().request_repaint();
        }
    }

    fn source_controls(&mut self, ui: &mut egui::Ui) -> bool {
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
        ui.horizontal(|ui| {
            source_badge(ui, &self.lyrics.load);
            if let Some(a) = &assets {
                truncate(ui, &a.title);
            }
        });
        if let Some(a) = &assets {
            origin(ui, a, &song, &self.preferences.lyrics);
        }
        if has_track {
            ui.horizontal_wrapped(|ui| {
                if ui_kit::secondary_button(ui, &tr::lyrics_link()).clicked() {
                    self.lyrics.picker = Some(Picker {
                        track: Some(song.clone()),
                        future: Box::pin(
                            rfd::AsyncFileDialog::new()
                                .add_filter(tr::lyrics_title(), &["lrc", "lrcx", "txt"])
                                .pick_file(),
                        ),
                    });
                }
                if linked && ui_kit::danger_button(ui, &tr::lyrics_unlink()).clicked() {
                    self.preferences
                        .lyrics
                        .set_file(song.clone(), PathBuf::new());
                    reload = true;
                }
                reload |= ui_kit::secondary_button(ui, &tr::lyrics_reload()).clicked();
                if ui_kit::secondary_button(ui, &tr::lyrics_reveal())
                    .on_hover_text(tr::lyrics_reveal_hint())
                    .clicked()
                {
                    let file = assets
                        .as_ref()
                        .and_then(|a| a.origin.as_ref())
                        .unwrap_or(&song);
                    self.library.open_containing_folder(file.clone());
                }
            });
            ui.weak(tr::lyrics_drop_here());
        }
        if let Some(doc) = assets.as_ref().and_then(|a| a.lyrics.as_ref()) {
            ui_kit::hairline(ui);
            self.lyric_sync(ui, doc, false);
        }
        ui_kit::hairline(ui);
        let folder = &mut self.preferences.lyrics.folder;
        ui.horizontal(|ui| {
            if ui_kit::secondary_button(ui, &tr::lyrics_folder()).clicked() {
                self.lyrics.picker = Some(Picker {
                    track: None,
                    future: Box::pin(rfd::AsyncFileDialog::new().pick_folder()),
                });
            }
            if !folder.as_os_str().is_empty() {
                if ui_kit::secondary_button(ui, &tr::lyrics_clear()).clicked() {
                    folder.clear();
                    reload = true;
                }
                truncate(ui, &folder.to_string_lossy());
            }
        });
        reload
    }

    fn lyric_sync(&mut self, ui: &mut egui::Ui, doc: &LyricsDocument, quick: bool) {
        if !doc.timed {
            plain_pager(ui, &mut self.lyrics.page, doc.lines.len());
            return;
        }
        let mut offset = self.lyric_offset();
        ui.horizontal(|ui| {
            ui.label(tr::lyrics_offset());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak(tr::lyrics_offset_detail(
                    format!("{:+}", doc.clock(0, offset)),
                    format!("{:+}", doc.offset),
                ));
            });
        })
        .response
        .on_hover_text(tr::lyrics_offset_hint());
        offset_controls(ui, &mut offset);
        if !quick && let Some(ms) = self.lyric_media_ms() {
            let previous = offset;
            live_cues(ui, doc, ms, &mut offset);
            if previous != offset {
                self.lyrics.notify(
                    ui.ctx(),
                    BadgeTone::Success,
                    tr::lyrics_next_aligned(format!("{offset:+}")),
                );
            }
        }
        self.set_lyric_offset(offset);
    }
}

fn presets(ui: &mut egui::Ui, style: &mut Style) -> Option<String> {
    ui_kit::section_title(ui, &tr::lyrics_quick_presets());
    let options = [
        (
            tr::lyrics_preset_minimal(),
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
            tr::lyrics_preset_slate(),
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
            tr::lyrics_preset_immersive(),
            Style {
                mode: Mode::Page,
                pixel: false,
                cover: true,
                translation: Translation::All,
                karaoke: true,
                lift: Lift::Wave,
                dim: true,
                ..*style
            },
        ),
    ];
    ui.horizontal_wrapped(|ui| {
        let mut applied = None;
        for (name, preset) in options {
            if ui_kit::secondary_button(ui, &name).clicked() {
                *style = preset;
                applied = Some(name);
            }
        }
        applied
    })
    .inner
}

fn motion(ui: &mut egui::Ui, prefs: &mut lyrics::Preferences, album: bool) {
    let s = &mut prefs.style;
    let font = if s.pixel {
        tr::lyrics_font_pixel()
    } else {
        tr::lyrics_font_sans()
    };
    let summary = if album {
        font
    } else {
        let lift = if s.karaoke { s.lift } else { Lift::Off };
        format!(
            "{font} · {} · {}",
            lyrics::translation_name(s.translation),
            lyrics::lift_name(lift)
        )
    };
    ui_kit::card_flush(ui, |ui| {
        egui::CollapsingHeader::new(
            RichText::new(format!("{}     {summary}", tr::lyrics_typography()))
                .size(12.)
                .strong(),
        )
        .id_salt("lyric-motion")
        .icon(|ui, openness, response| {
            ui_kit::paint_disclosure_icon(ui, response, response.rect.center(), openness >= 0.5);
        })
        .show_background(true)
        .show_unindented(ui, |ui| {
            egui::Frame::NONE.inner_margin(12.).show(ui, |ui| {
                s.motion_controls(ui, album);
                ui_kit::hairline(ui);
                ui_kit::horizontal_controls(ui, |ui| {
                    ui.label(tr::lyrics_view_transition());
                    // Reserve the four-digit readout even when switching to Off.
                    ui.spacing_mut().interact_size.x = 68.;
                    ui.add(
                        egui::DragValue::new(&mut prefs.switch_ms)
                            .speed(10.)
                            .range(0..=2480)
                            .suffix(" ms"),
                    );
                    let off = tr::lyrics_off();
                    ui_kit::segmented(
                        ui,
                        &mut prefs.switch_ms,
                        &[(0, off.as_str()), (620, "1×"), (1240, "½×")],
                    );
                });
            });
        });
    });
}

fn source_badge(ui: &mut egui::Ui, load: &Loader) {
    let Some(assets) = load.get() else {
        ui_kit::badge(
            ui,
            &if load.pending() {
                tr::lyrics_loading()
            } else {
                tr::lyrics_open_track()
            },
            BadgeTone::Neutral,
        );
        return;
    };
    if let Some(doc) = &assets.lyrics {
        let lines = doc.lines.len();
        let (kind, tone) = if !doc.timed {
            (tr::lyrics_plain_text(lines), BadgeTone::Accent)
        } else if doc.lines.iter().any(|l| !l.spans.is_empty()) {
            (tr::lyrics_word_timing(lines), BadgeTone::Success)
        } else {
            (tr::lyrics_line_timing(lines), BadgeTone::Success)
        };
        ui_kit::badge(ui, &kind, tone);
    } else {
        ui_kit::badge(
            ui,
            &if assets.art.is_some() {
                tr::lyrics_album_only()
            } else {
                tr::lyrics_none_found()
            },
            BadgeTone::Neutral,
        );
    }
}

fn truncate(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(text).truncate())
        .on_hover_text(text);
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

pub(in crate::app) fn offset_controls(ui: &mut egui::Ui, offset: &mut i32) {
    ui.horizontal(|ui| {
        let compact = ui.available_width() < 265.;
        ui.spacing_mut().item_spacing.x = if compact { 2. } else { 4. };
        ui.spacing_mut().button_padding.x = if compact { 3. } else { 4. };
        for step in [-500, -100, 100, 500] {
            if step == 100 {
                ui.add_sized(
                    [88., 28.],
                    egui::DragValue::new(offset)
                        .range(-OFFSET_LIMIT..=OFFSET_LIMIT)
                        .speed(10)
                        .suffix(" ms"),
                )
                .on_hover_text(tr::lyrics_offset_drag_hint());
            }
            if ui_kit::secondary_button(ui, &format!("{step:+}")).clicked() {
                *offset = step_offset(*offset, step);
            }
        }
        if ui_kit::secondary_button(ui, "0")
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

fn live_cues(ui: &mut egui::Ui, doc: &LyricsDocument, ms: i64, offset: &mut i32) {
    ui_kit::stage_box(ui, |ui| {
        ui.set_width(ui.available_width());
        let now = doc.at(doc.clock(ms, *offset));
        ui.horizontal(|ui| {
            ui.strong(tr::lyrics_now());
            if let Some(i) = now {
                let line = &doc.lines[i];
                ui.monospace(stamp(line.start));
                truncate(ui, &line.text);
            } else {
                ui.weak("—");
            }
        });
        let next = next_cue(doc, ms, *offset);
        ui.horizontal(|ui| {
            ui.weak(tr::lyrics_next());
            truncate(ui, next.map_or("—", |(text, _)| text));
        });
        let target = next
            .and_then(|(_, delta)| i32::try_from(delta).ok())
            .filter(|v| (-OFFSET_LIMIT..=OFFSET_LIMIT).contains(v));
        ui.add_enabled_ui(target.is_some(), |ui| {
            if ui_kit::primary_button(ui, &tr::lyrics_align())
                .on_hover_text(tr::lyrics_align_hint())
                .clicked()
                && let Some(delta) = target
            {
                *offset = delta;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_controls_align_with_their_labels_and_keep_fixed_bounds() {
        use crate::theme;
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
                            egui::Shape::Text(t) if t.galley.text() == name => {
                                Some(t.pos + t.galley.rect.center().to_vec2())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {name}"))
                };
                let group = |choice: &str| {
                    let point = text(choice);
                    output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if r.fill == theme::STAGE && r.rect.contains(point) =>
                            {
                                Some(r.rect)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing group for {choice}"))
                };
                let switch = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Rect(r) if r.fill == theme::ACCENT_SOFT => Some(r.rect),
                        _ => None,
                    })
                    .unwrap();
                let speed = group("1×");
                for (label, control) in [
                    ("Typeface", group("Fusion Pixel")),
                    ("Highlight timed words", switch),
                    ("Word lift", group("Wave")),
                    ("Height (dots)", group("2")),
                    ("View transition", speed),
                ] {
                    let center = text(label).y;
                    assert!(
                        (center - control.center().y).abs() <= 0.5,
                        "{density}× {label}: {center} / {control:?}"
                    );
                }
                let field = ui_kit::tests::painted_frame_at(&output, text(&ms.to_string()));
                assert_eq!(field.y_range(), speed.y_range());
                assert!((speed.height() - ui_kit::CONTROL_HEIGHT).abs() < 0.5);
                assert!(field.right() < speed.left() && speed.right() <= 346.);
                if let Some(bounds) = previous {
                    assert_eq!((field, speed), bounds, "{density}× {ms} ms");
                }
                previous = Some((field, speed));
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
