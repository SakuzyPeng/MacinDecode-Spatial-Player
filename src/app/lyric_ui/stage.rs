//! Interactions in the player only. Previewing nearby lyrics never seeks the
//! decoder or writes a temporary position into the exported song.
use super::{Frame, PlayerApp, PlayerLyrics, egui, inspector};
use crate::decoder::PlaybackKey;
use crate::i18n::tr;
use crate::lyrics::{LyricsDocument, Mode, layout::Target};
use crate::ui_kit::{self, BadgeTone, menu};
use std::time::Duration;

const RETURN_SECONDS: f64 = 4.;
const LINE_STEP: f32 = 28.;

#[derive(Clone, Copy)]
pub(super) struct Browse {
    pub line: usize,
    until: f64,
}

impl PlayerLyrics {
    pub(in crate::app) fn follow_playback(&mut self) {
        self.browse = None;
        self.scroll = 0.;
    }

    /// The media time at which the present run of playback began. A seek
    /// starts another one: what lies before its target has not been heard.
    pub(super) fn began(&mut self, key: PlaybackKey, now: i64) -> i64 {
        let run = self.run.filter(|(seen, _)| *seen == key);
        self.run.insert(run.unwrap_or((key, now))).1
    }

    pub(super) fn expire_browse(&mut self, ctx: &egui::Context, mode: Mode) {
        if let Some(browse) = self.browse {
            let remaining = browse.until - ctx.input(|i| i.time);
            if !mode.full() || remaining <= 0. {
                self.follow_playback();
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            }
        }
    }

    fn wheel(&mut self, ui: &egui::Ui, frame: &Frame, doc: &LyricsDocument) {
        let delta = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        if delta.abs() <= f32::EPSILON {
            return;
        }
        let until = ui.input(|i| i.time) + RETURN_SECONDS;
        if let Some(browse) = &mut self.browse {
            browse.until = until;
        }
        self.scroll += delta;
        if self.scroll.abs() < LINE_STEP {
            return;
        }
        let forward = self.scroll < 0.;
        self.scroll %= LINE_STEP;
        if doc.timed {
            let current = frame.follow_line(doc);
            let from = self.browse.map_or(current, |b| b.line);
            let next = if forward {
                (from + 1..doc.lines.len()).find(|&i| !doc.lines[i].text.is_empty())
            } else {
                (0..from).rev().find(|&i| !doc.lines[i].text.is_empty())
            };
            if let Some(line) = next {
                self.browse = (line != current).then_some(Browse { line, until });
            }
        } else {
            self.page = self
                .page
                .saturating_add_signed(if forward { 1 } else { -1 })
                .min(doc.lines.len().saturating_sub(1));
        }
        ui.ctx().request_repaint();
    }
}

impl PlayerApp {
    pub(in crate::app) fn interact_lyrics(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        canvas: egui::Rect,
        frame: &mut Frame,
    ) {
        menu::context(response, |ui| self.lyric_context_menu(ui, frame));
        let Some(pos) = response.hover_pos() else {
            return;
        };
        if response.dragged() || response.context_menu_opened() {
            return;
        }
        let doc = frame.assets.lyrics.as_ref();
        if let Some(doc) = doc
            && (frame.can_browse(pos, canvas) || (!doc.timed && ui.input(|i| i.modifiers.alt)))
        {
            self.lyrics.wheel(ui, frame, doc);
        }
        match (frame.hit(pos, canvas), doc) {
            (Some(Target::Cover), _) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
                if response.clicked() {
                    self.lyrics.origin = self.lyrics.projected_cover;
                    self.lyrics.zoom = true;
                }
            }
            (Some(Target::Line(i)), Some(doc)) => {
                frame.hovered = Some(i);
                let start = doc.lines[i]
                    .start
                    .saturating_sub(doc.clock(0, self.lyric_offset()))
                    .max(0);
                let target = doc.timed.then(|| self.lyric_seek_target(start)).flatten();
                let tooltip = match (doc.timed, target) {
                    (false, _) => tr::lyrics_go_to_line(i + 1),
                    (true, Some(_)) => tr::lyrics_seek_to(inspector::stamp(start)),
                    (true, None) => tr::lyrics_seek_unavailable(inspector::stamp(start)),
                };
                if !doc.timed || target.is_some() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                egui::Tooltip::for_widget(response)
                    .at_pointer()
                    .gap(12.)
                    .show(|ui| {
                        ui.monospace(tooltip);
                    });
                if response.clicked() {
                    if let Some((sample, rate)) = target {
                        self.seek_to_frame(sample, rate);
                    } else if !doc.timed {
                        self.lyrics.page = i;
                    }
                }
            }
            _ => {}
        }
    }

    fn lyric_seek_target(&self, start: i64) -> Option<(u64, u32)> {
        let metrics = self.decoder.snapshot().metrics()?;
        let rate = metrics.sample_rate();
        let sample = u64::try_from(start)
            .ok()?
            .saturating_mul(u64::from(rate))
            .div_ceil(1000);
        metrics.can_seek_to(sample).then_some((sample, rate))
    }

    pub(in crate::app) fn lyric_return_button(&mut self, ui: &mut egui::Ui, canvas: egui::Rect) {
        if self.lyrics.browse.is_none() {
            return;
        }
        let area = egui::Rect::from_min_max(
            egui::pos2(canvas.left(), canvas.bottom() - 48.),
            canvas.right_bottom(),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::right_to_left(egui::Align::Min)),
            |ui| {
                if ui_kit::primary_button(ui, &tr::lyrics_back())
                    .on_hover_text(tr::lyrics_back_hint())
                    .clicked()
                {
                    self.lyrics.follow_playback();
                    ui.ctx().request_repaint();
                }
            },
        );
    }

    fn lyric_context_menu(&mut self, ui: &mut egui::Ui, frame: &Frame) {
        let style = &mut self.preferences.lyrics.style;
        if style.mode.physical() || style.album_wall() {
            let surface = if style.dark_screen {
                tr::lyrics_use_white()
            } else {
                tr::lyrics_use_slate()
            };
            if menu::item(ui, &surface).clicked() {
                style.dark_screen = !style.dark_screen;
                ui.close();
            }
            if style.mode.physical() {
                let mount = if style.outside {
                    tr::lyrics_mount_in_front()
                } else {
                    tr::lyrics_float()
                };
                if menu::item(ui, &mount).clicked() {
                    style.outside = !style.outside;
                    ui.close();
                }
            }
            if style.embedded() {
                let objects = if style.hide_objects {
                    tr::lyrics_show_objects()
                } else {
                    tr::lyrics_hide_objects()
                };
                if menu::item(ui, &objects).clicked() {
                    style.hide_objects = !style.hide_objects;
                    ui.close();
                }
            }
            menu::rule(ui);
        }
        if let Some(doc) = &frame.assets.lyrics {
            let current = if doc.timed {
                for (label, step) in [(tr::lyrics_delay(), -100), (tr::lyrics_advance(), 100)] {
                    if menu::item(ui, &label).clicked() {
                        let offset = inspector::step_offset(self.lyric_offset(), step);
                        self.set_lyric_offset(offset);
                        self.lyrics.notify(ui.ctx(), BadgeTone::Accent, move || {
                            tr::lyrics_offset_now(format!("{offset:+}"))
                        });
                        ui.close();
                    }
                }
                doc.at(frame.ms)
            } else {
                Some(self.lyrics.page)
            };
            let line = current.and_then(|i| doc.lines.get(i));
            if menu::item_enabled(ui, &tr::lyrics_copy_line(), line.is_some()).clicked()
                && let Some(line) = line
            {
                ui.ctx().copy_text(line.text.clone());
                self.lyrics
                    .notify(ui.ctx(), BadgeTone::Success, tr::lyrics_line_copied);
                ui.close();
            }
        }
        if frame.assets.art.is_some() && menu::item(ui, &tr::lyrics_enlarge_cover()).clicked() {
            self.lyrics.origin = self
                .lyrics
                .projected_cover
                .or_else(|| self.lyrics.dock.map(super::corners));
            self.lyrics.zoom = true;
            ui.close();
        }
        if menu::item(ui, &tr::lyrics_open_inspector()).clicked() {
            self.lyrics.open = true;
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, Style, layout::Pose};
    use crate::preferences::DataDirectory;
    use egui::{Event, Pos2, Rect, pos2, vec2};
    use std::sync::Arc;

    fn song(text: &[u8], mode: Mode) -> Frame {
        let style = Style {
            mode,
            ..Default::default()
        };
        Frame::new(
            Arc::new(Assets {
                lyrics: LyricsDocument::parse(text),
                ..Default::default()
            }),
            style,
            Pose::of(style),
            1250,
            0,
            1.6,
        )
    }

    #[test]
    fn a_run_of_playback_begins_where_a_seek_lands() {
        let mut lyrics = PlayerLyrics::default();
        let epoch = |epoch| PlaybackKey::new(1, epoch);
        assert_eq!(lyrics.began(epoch(0), 40), 40);
        assert_eq!(lyrics.began(epoch(0), 9_000), 40);
        assert_eq!(lyrics.began(epoch(1), 5_000), 5_000);
        assert_eq!(lyrics.began(epoch(1), 5_016), 5_000);
        assert_eq!(lyrics.began(PlaybackKey::new(2, 0), 0), 0);
    }

    #[test]
    fn lyric_wheel_on_the_projected_wall_browses_without_moving_the_camera_or_clock() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = PlayerApp::from_storage(
            &ctx,
            None,
            false,
            DataDirectory::at(directory.path().into()).unwrap(),
        );
        let mut frame = song(
            b"[00:00]First\n[00:02]\n[00:03]Next\n[00:07]Last",
            Mode::Wall,
        );
        let canvas = Rect::from_min_size(Pos2::ZERO, vec2(800., 500.));
        app.camera = app.camera.with_angles(19., 6.);
        app.camera.toggle_projection();
        crate::scene3d::screen::place(app.camera, None, Some(&mut frame), 0);
        let [x, y, _, w] = frame.plane.map(frame.rows[0].area.center());
        let inside = canvas.min + vec2(1. + x / w, 1. - y / w) * canvas.size() * 0.5;
        let outside = pos2(8., 8.);
        assert!(frame.can_browse(inside, canvas));
        assert!(!frame.can_browse(outside, canvas));
        let pass = |app: &mut PlayerApp, frame: &mut Frame, time, pos, scroll| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    time: Some(time),
                    events: vec![Event::PointerMoved(pos)],
                    ..Default::default()
                },
                |ui| {
                    app.lyrics.expire_browse(&ctx, frame.style.mode);
                    frame.browse = app.lyrics.browse.map(|b| b.line);
                    frame.hovered = None;
                    frame.arrange(app.lyrics.page);
                    let response = ui.interact(
                        canvas,
                        ui.id().with("camera"),
                        egui::Sense::click_and_drag(),
                    );
                    ui.input_mut(|i| i.smooth_scroll_delta.y = scroll);
                    app.zoom_camera(ui, &response, canvas, Some(frame));
                    app.interact_lyrics(ui, &response, canvas, frame);
                },
            );
            output.textures_delta.clear();
        };
        let initial = app.camera.ortho_height();
        pass(&mut app, &mut frame, 0., inside, 0.);
        pass(&mut app, &mut frame, 0.1, inside, -32.);
        assert_eq!(frame.hovered, Some(0));
        assert_eq!(app.lyrics.browse.unwrap().line, 2);
        assert_eq!(app.lyrics.page, 0);
        assert!((app.camera.ortho_height() - initial).abs() < f32::EPSILON);
        pass(&mut app, &mut frame, 0.2, inside, 0.);
        assert!(frame.rows.iter().any(|r| r.active && r.index == 0));
        let anchor = frame.rows.iter().find(|r| r.index == 2).unwrap().area;
        frame.ms = 3100;
        pass(&mut app, &mut frame, 3.9, inside, 0.);
        assert_eq!(frame.rows.iter().find(|r| r.active).unwrap().area, anchor);
        assert!(app.lyrics.browse.is_some());
        pass(&mut app, &mut frame, 4.11, outside, -32.);
        assert!(app.lyrics.browse.is_none());
        assert!(app.camera.ortho_height() > initial);
        assert_eq!(frame.ms, 3100);
    }

    #[test]
    fn plain_paging_is_persistent_and_switching_to_subtitles_releases_a_timed_preview() {
        let ctx = egui::Context::default();
        let mut player = PlayerLyrics::default();
        let frame = song(b"One\nTwo\nThree", Mode::Page);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for delta in [-12., -18.] {
                ui.input_mut(|i| i.smooth_scroll_delta.y = delta);
                player.wheel(ui, &frame, frame.assets.lyrics.as_ref().unwrap());
            }
        });
        output.textures_delta.clear();
        assert_eq!(player.page, 1);
        assert!(player.browse.is_none());
        player.browse = Some(Browse {
            line: 3,
            until: 10.,
        });
        player.expire_browse(&ctx, Mode::Subtitles);
        assert!(player.browse.is_none());
        assert_eq!(player.page, 1);
    }
}
