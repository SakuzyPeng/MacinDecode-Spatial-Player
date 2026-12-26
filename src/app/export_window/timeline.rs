//! The trim points are absolute source samples. Only the preview cursor
//! uses clip-relative video frames, just like the offline compositor.
use super::{Config, Timeline, Window, panel, rows, theme, timecode, ui_kit};
use crate::i18n::tr;
use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
enum Target {
    In,
    Out,
    Cursor,
}

fn frame_at(t: Timeline, sample: u64) -> u64 {
    let scaled = u128::from(sample.saturating_sub(t.start)) * u128::from(t.fps);
    let rate = u128::from(t.rate);
    ((scaled + rate / 2) / rate).min(u128::from(t.frame_count().saturating_sub(1))) as u64
}

pub(super) fn elapsed(seconds: f64) -> String {
    let ticks = (seconds * 100.).round() as u64;
    format!(
        "{:02}:{:02}.{:02}",
        ticks / 6000,
        ticks / 100 % 60,
        ticks % 100
    )
}

fn parse_position(text: &str) -> Option<f64> {
    let text = text.trim();
    let value = if let Some((minutes, seconds)) = text.split_once(':') {
        let seconds = seconds.parse::<f64>().ok()?;
        if !(0.0..60.).contains(&seconds) {
            return None;
        }
        f64::from(minutes.parse::<u32>().ok()?) * 60. + seconds
    } else {
        text.parse::<f64>().ok()?
    };
    (value.is_finite() && value >= 0.).then_some(value)
}

const TRANSPORT: f32 = 42.;
const SCRUBBER: f32 = 36.;
const READOUT: f32 = 40.;
const MOTION: f32 = 36.;

pub(super) fn height(width: f32) -> f32 {
    TRANSPORT + SCRUBBER + READOUT + if width < 690. { MOTION } else { 0. }
}

impl Window {
    pub(super) fn retime(&mut self, before: Timeline, c: &Config) {
        let after = self.timeline(c);
        if (before.start, before.end, before.fps) != (after.start, after.end, after.fps) {
            self.frame = frame_at(after, before.sample(self.frame));
            self.carry = 0.;
        }
    }

    fn step(&mut self, t: Timeline, by: i64) {
        self.playing = false;
        self.carry = 0.;
        self.frame = self
            .frame
            .saturating_add_signed(by)
            .min(t.frame_count().saturating_sub(1));
    }

    fn toggle_playback(&mut self) {
        self.playing = !self.playing;
        self.last = std::time::Instant::now();
        self.carry = 0.;
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context, c: &mut Config) {
        if self.job.is_some() || egui::Popup::is_any_open(ctx) || ctx.egui_wants_keyboard_input() {
            return;
        }
        if self.editing_pan.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.finish_pan(c, false);
            }
        } else if self.total > 0
            && ctx.input_mut(|i| {
                i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: egui::Key::Space,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                }) && i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
            })
        {
            self.toggle_playback();
        }
    }

    fn set_position(&mut self, c: &Config, target: Target, sample: u64, minimum: u64) {
        let t = self.timeline(c);
        self.playing = false;
        self.carry = 0.;
        let gap = minimum.min(t.end - t.start);
        match target {
            Target::Cursor => self.frame = frame_at(t, sample),
            Target::In => self.bounds[0] = sample.min(t.end - gap),
            Target::Out => self.bounds[1] = sample.clamp(t.start + gap, self.total),
        }
        self.retime(t, c);
    }

    fn set_buttons(&mut self, ui: &mut Ui, c: &Config) {
        for (label, target) in [
            (tr::export_set_out(), Target::Out),
            (tr::export_set_in(), Target::In),
        ] {
            if ui_kit::secondary_button(ui, &label)
                .on_hover_text(tr::export_set_hint())
                .clicked()
            {
                let sample = self.timeline(c).sample(self.frame);
                self.set_position(c, target, sample, u64::from(self.rate).div_ceil(2));
            }
        }
    }

    pub(super) fn transport(&mut self, ui: &mut Ui, c: &Config, page: bool) -> bool {
        let narrow = ui.available_width() < 580.;
        let separate_motion = ui.available_width() < 690.;
        let mut trimming = false;
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let controls = rows::ruled_band(ui, TRANSPORT, theme::RULE_SOFT);
            panel::inline(ui, controls.shrink2(vec2(10., 0.)), |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.spacing_mut().button_padding.x = 4.;
                let t = self.timeline(c);
                if ui_kit::secondary_button(ui, "−1f")
                    .on_hover_text(tr::export_previous_frame())
                    .clicked()
                {
                    self.step(t, -1);
                }
                ui.allocate_ui_with_layout(
                    vec2(56., ui_kit::CONTROL_HEIGHT),
                    Layout::top_down_justified(Align::Center),
                    |ui| {
                        if self.editing_pan.is_some() {
                            ui.disable();
                        }
                        let label = if self.playing {
                            tr::export_pause()
                        } else {
                            tr::export_play()
                        };
                        if ui_kit::primary_button(ui, &label)
                            .on_hover_text(tr::export_play_hint())
                            .clicked()
                        {
                            self.toggle_playback();
                        }
                    },
                );
                if ui_kit::secondary_button(ui, "+1f")
                    .on_hover_text(tr::export_next_frame())
                    .clicked()
                {
                    self.step(t, 1);
                }
                if ui_kit::secondary_button(ui, &tr::export_reset())
                    .on_hover_text(tr::export_reset_hint())
                    .clicked()
                {
                    self.frame = 0;
                    self.carry = 0.;
                }
                ui.monospace(timecode(
                    t.sample(self.frame) as f64 / f64::from(t.rate),
                    c.fps,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.clip && !narrow {
                        self.set_buttons(ui, c);
                    }
                    let (clip, full) = (tr::export_clip(), tr::export_full());
                    if ui_kit::segmented(
                        ui,
                        &mut self.clip,
                        &[(true, clip.as_str()), (false, full.as_str())],
                    ) {
                        self.retime(t, c);
                    }
                });
            });
            let scrub = rows::ruled_band(ui, SCRUBBER, theme::RULE_SOFT);
            let mut timeline = rows::child(ui, scrub.shrink2(vec2(10., 4.)));
            trimming = self.trim_timeline(&mut timeline, c);
            let summary = rows::ruled_band(ui, READOUT, theme::RULE_SOFT);
            let (fields, motion) = if separate_motion {
                (summary, rows::ruled_band(ui, MOTION, theme::RULE_SOFT))
            } else {
                let [fields, motion] = rows::cut(ui, summary, 430.);
                (fields, motion)
            };
            trimming |= self.readouts(ui, fields, c);
            panel::inline(ui, motion.shrink2(vec2(9., 0.)), |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.spacing_mut().button_padding.x = 4.;
                if !page {
                    self.motion_readout(ui, c, self.timeline(c));
                }
                if self.clip && narrow {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.set_buttons(ui, c);
                    });
                }
            });
        });
        trimming
    }

    /// Slot sizes do not change while an endpoint is being edited.
    fn readouts(&mut self, ui: &mut Ui, area: Rect, c: &Config) -> bool {
        let [first, rest] = rows::cut(ui, area, 112.);
        let [second, rest] = rows::cut(ui, rest, 112.);
        let mut trimming = false;
        for (cell, target) in [(first, Target::In), (second, Target::Out)] {
            trimming |= panel::inline(ui, cell.shrink2(vec2(6., 0.)), |ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                ui.spacing_mut().button_padding.x = 2.;
                ui.spacing_mut().interact_size.x = 0.;
                self.trim_field(ui, c, target)
            });
        }
        let t = self.timeline(c);
        let duration = tr::export_duration(elapsed((t.end - t.start) as f64 / f64::from(t.rate)));
        let value = if self.clip {
            let [value, clear] = rows::tail(ui, rest, 86.);
            if rows::action(
                ui,
                clear,
                &tr::export_reset_clip(),
                rows::Style::Plain,
                true,
            )
            .clicked()
            {
                self.bounds = [0, self.total];
                self.retime(t, c);
            }
            value
        } else {
            rest
        };
        rows::text(ui, value, &duration, theme::LABEL);
        trimming
    }

    fn trim_field(&mut self, ui: &mut Ui, c: &Config, target: Target) -> bool {
        let t = self.timeline(c);
        let (name, sample) = if target == Target::In {
            (tr::export_in(), t.start)
        } else {
            (tr::export_out(), t.end)
        };
        ui.label(RichText::new(name).size(12.).color(theme::MUTED));
        let seconds = sample as f64 / f64::from(t.rate);
        if !self.clip {
            ui.monospace(elapsed(seconds));
            return false;
        }
        let mut value = seconds;
        let id = ui.next_auto_id();
        let editing = ui.memory(|m| m.has_focus(id));
        let response = ui
            .add(
                egui::DragValue::new(&mut value)
                    .speed(0.01)
                    .max_decimals(6)
                    .update_while_editing(false)
                    .custom_formatter(move |s, _| {
                        if editing {
                            format!("{s:.6}")
                        } else {
                            elapsed(s)
                        }
                    })
                    .custom_parser(parse_position),
            )
            .on_hover_text(tr::export_position_hint(format!("{seconds:.6}")));
        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // egui reports lost focus for two passes. Discard the draft before
            // DragValue can commit it on the pass after Escape.
            ui.data_mut(|data| data.remove::<String>(id));
        } else if !editing && response.clicked() {
            // DragValue selects the length of the compact clock on click.
            // The text editor opens with the full-precision seconds instead.
            use egui::text::{CCursor, CCursorRange};
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::default(),
                CCursor::new(format!("{seconds:.6}").len()),
            )));
            state.store(ui.ctx(), id);
            self.playing = false;
        }
        // TextEdit also marks intermediate keystrokes as changed. Only move
        // the playhead when a drag or a committed edit changes the sample.
        let updated = (value * f64::from(t.rate)).round() as u64;
        if response.changed() && updated != sample {
            self.set_position(c, target, updated, 1);
        }
        response.dragged()
    }

    fn trim_timeline(&mut self, ui: &mut Ui, c: &Config) -> bool {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click_and_drag());
        let track = rect.shrink2(vec2(7., 8.));
        let total = self.total;
        let x = |sample: u64| track.left() + track.width() * (sample as f64 / total as f64) as f32;
        let t = self.timeline(c);
        let handle_at = |p: egui::Pos2| {
            let left = x(t.start);
            let right = x(t.end);
            let near = (p.x - left).abs().min((p.x - right).abs()) <= 7.;
            if !self.clip || !near {
                Target::Cursor
            } else if p.x <= left.midpoint(right) {
                Target::In
            } else {
                Target::Out
            }
        };
        if let Some(p) = response.hover_pos() {
            ui.ctx().set_cursor_icon(if handle_at(p) == Target::Cursor {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::ResizeHorizontal
            });
        }
        let id = response.id.with("trim-target");
        if response.drag_started()
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            ui.data_mut(|d| d.insert_temp(id, handle_at(pos)));
        }
        let mut trimming = false;
        if (response.clicked() || response.dragged() || response.drag_stopped())
            && let Some(p) = response.interact_pointer_pos()
        {
            let target = if response.clicked() {
                Target::Cursor
            } else {
                ui.data(|d| d.get_temp::<Target>(id))
                    .unwrap_or(Target::Cursor)
            };
            let fraction = ((p.x - track.left()) / track.width()).clamp(0., 1.);
            let sample = (f64::from(fraction) * total as f64).round() as u64;
            self.set_position(c, target, sample, u64::from(t.rate).div_ceil(2));
            trimming = response.dragged() && target != Target::Cursor;
        }
        let t = self.timeline(c);
        let painter = ui.painter();
        painter.rect(
            rect,
            0.,
            theme::STAGE,
            Stroke::new(1., ui_kit::BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        painter.rect_filled(track, 0., ui_kit::BORDER_STRONG);
        let range = Rect::from_min_max(
            pos2(x(t.start), track.top() - 1.),
            pos2(x(t.end), track.bottom() + 1.),
        );
        painter.rect(
            range,
            0.,
            theme::ACCENT_SOFT,
            Stroke::new(1., theme::ACCENT),
            egui::StrokeKind::Inside,
        );
        for boundary in [t.start, t.end] {
            painter.vline(
                x(boundary),
                rect.y_range(),
                Stroke::new(
                    4.,
                    if self.clip {
                        theme::ACCENT
                    } else {
                        ui_kit::BORDER_STRONG
                    },
                ),
            );
        }
        let playhead = x(t.sample(self.frame));
        painter.vline(playhead, rect.y_range(), Stroke::new(2., theme::INK));
        painter.rect_filled(
            Rect::from_center_size(pos2(playhead, rect.top() + 3.), vec2(9., 6.)),
            0.,
            theme::INK,
        );
        trimming
    }

    fn motion_readout(&self, ui: &mut Ui, c: &Config, t: Timeline) {
        let duration = t.motion_duration();
        let camera = |time| {
            if self.editing_pan.is_some() {
                self.stage.camera
            } else {
                c.camera(self.stage.camera, time, duration)
            }
        };
        let seconds = self.frame as f64 / f64::from(c.fps);
        let current = camera(seconds);
        let (wave, _) = ui.allocate_exact_size(
            vec2((ui.available_width() - 156.).clamp(62., 120.), 22.),
            Sense::hover(),
        );
        let painter = ui.painter();
        painter.hline(
            wave.x_range(),
            wave.center().y,
            Stroke::new(1., ui_kit::BORDER_STRONG),
        );
        let points = (0..=80)
            .map(|i| {
                let fraction = i as f32 / 80.;
                let pose = camera(duration * f64::from(fraction));
                let delta = crate::scene3d::camera::angle_delta(
                    self.stage.camera.azimuth_degrees(),
                    pose.azimuth_degrees(),
                );
                pos2(
                    wave.left() + wave.width() * fraction,
                    wave.center().y - (delta / 90.).clamp(-1., 1.) * 9.,
                )
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.5, theme::ACCENT)));
        painter.vline(
            wave.left() + wave.width() * (seconds / duration.max(1e-9)) as f32,
            wave.y_range(),
            Stroke::new(1., theme::INK),
        );
        ui.label(
            RichText::new(format!(
                "Az {:+.1}° · El {:+.1}°",
                current.azimuth_degrees(),
                current.elevation_degrees()
            ))
            .monospace()
            .size(11.5),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::export_window::{PanEdit, tests::window};
    use crate::export::config::Motion;
    use eframe::egui_wgpu::hdr::HdrState;
    use egui::{Event, Pos2};

    #[test]
    fn frame_steps_and_trim_use_the_source_clock_at_fractional_samples_per_frame() {
        let mut w = window();
        let mut c = Config {
            fps: 120,
            ..Config::default()
        };
        let t = w.timeline(&c);
        for frame in 0..t.frame_count() {
            assert_eq!(frame_at(t, t.sample(frame)), frame);
        }
        w.step(t, -1);
        assert_eq!(w.frame, 0);
        w.playing = true;
        w.step(t, 123);
        assert!(!w.playing);
        let position = t.sample(w.frame);
        w.clip = true;
        w.set_position(&c, Target::In, position, 1);
        assert_eq!(w.bounds[0], position);
        assert_eq!(w.frame, 0);
        w.step(w.timeline(&c), 120);
        let trimmed = w.timeline(&c);
        c.fps = 30;
        w.retime(trimmed, &c);
        assert_eq!(w.frame, 30);
        assert_eq!(w.timeline(&c).sample(w.frame), position + 44_100);
        w.set_position(&c, Target::Out, position + 44_100, 1);
        assert_eq!(w.frame, 29);
        w.step(w.timeline(&c), 1);
        assert_eq!(w.frame, 29);
        w.set_position(&c, Target::Out, 0, 1);
        assert_eq!(w.timeline(&c).frame_count(), 1);
        w.set_position(&c, Target::In, u64::MAX, 22050);
        assert_eq!(w.bounds, [position, position + 1]);
        assert_eq!(elapsed(59.999), "01:00.00");
        assert_eq!(parse_position("01:02.125"), Some(62.125));
        assert_eq!(parse_position("63.004001"), Some(63.004_001));
        for invalid in ["1:62", "NaN", "inf", "-1", ""] {
            assert_eq!(parse_position(invalid), None);
        }
    }

    fn key(key: egui::Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn typing_a_trim_replaces_the_whole_value_and_retimes_once_on_commit() {
        for (input, commit, end, frame) in [
            ("2", egui::Key::Enter, 2, 119),
            ("00:30.00", egui::Key::Enter, 30, 900),
            ("12", egui::Key::Escape, 42, 900),
        ] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut w = window();
            let c = Config::default();
            w.clip = true;
            w.frame = 900;
            let draw = |w: &mut Window, events| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui_kit::compact_controls(ui);
                        w.transport(ui, &c, false);
                    },
                );
                out.textures_delta.clear();
                out
            };
            let pos = draw(&mut w, vec![])
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "00:42.00" => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                draw(
                    &mut w,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            draw(&mut w, vec![]);
            for ch in input.chars() {
                draw(&mut w, vec![Event::Text(ch.to_string())]);
                assert_eq!((w.bounds[1], w.frame), (w.total, 900));
            }
            draw(&mut w, vec![key(commit, true)]);
            draw(&mut w, vec![key(commit, false)]);
            assert_eq!((w.bounds[1], w.frame), (end * 44_100, frame), "{input}");
        }
    }

    #[test]
    fn space_respects_text_focus_and_escape_discards_the_whole_draft() {
        let mut w = window();
        let mut c = Config {
            motion: Motion::Pan,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let frame = |w: &mut Window, c: &mut Config, events, typing| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    if typing {
                        ui.text_edit_singleline(&mut String::new()).request_focus();
                    }
                    w.shortcuts(ui.ctx(), c);
                },
            );
            out.textures_delta.clear();
        };
        frame(&mut w, &mut c, vec![key(egui::Key::Space, true)], false);
        assert!(w.playing);
        frame(&mut w, &mut c, vec![key(egui::Key::Space, false)], true);
        frame(&mut w, &mut c, vec![key(egui::Key::Space, true)], true);
        assert!(w.playing);
        let original = w.stage.camera;
        let endpoints = c.pan;
        w.begin_pan(&c, 0);
        w.stage.camera.zoom(220.);
        w.stage.camera.orbit([43., -75.]);
        frame(&mut w, &mut c, vec![], false);
        frame(&mut w, &mut c, vec![key(egui::Key::Escape, true)], false);
        assert!(w.editing_pan.is_none());
        assert_eq!(w.stage.camera, original);
        assert_eq!(c.pan, endpoints);
        w.begin_pan(&c, 1);
        w.stage.camera = w.stage.camera.with_angles(72., 17.);
        w.finish_pan(&mut c, true);
        assert_eq!(c.pan, [endpoints[0], [72., 17.]]);
        assert_eq!(w.stage.camera, original);
    }

    #[test]
    fn transport_clicks_and_fast_handle_drags_keep_the_other_endpoint() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut w = window();
        let c = Config::default();
        w.frame = 300;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(640., 180.));
        let mut time = 0.;
        let mut draw = |w: &mut Window, events| {
            time += 0.05;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    ui_kit::compact_controls(ui);
                    w.transport(ui, &c, false);
                },
            );
            output.textures_delta.clear();
            output
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut click = |w: &mut Window, name| {
            let output = draw(w, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"));
            draw(w, vec![Event::PointerMoved(pos), button(pos, true)]);
            draw(w, vec![button(pos, false)]);
        };
        click(&mut w, "Clip");
        assert!(w.clip);
        click(&mut w, "+1f");
        assert_eq!(w.frame, 301);
        click(&mut w, "−1f");
        click(&mut w, "Set In");
        assert_eq!(w.bounds[0], 5 * 44_100);
        assert_eq!(w.frame, 0);
        w.frame = 720;
        click(&mut w, "Set Out");
        assert_eq!(w.bounds[1], 17 * 44_100);
        assert_eq!(w.frame, 719);
        click(&mut w, "Reset clip");
        assert_eq!(w.bounds, [0, w.total]);
        let output = draw(&mut w, vec![]);
        let track = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill == ui_kit::BORDER_STRONG && r.rect.width() > 500. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap();
        for (from, to) in [(0., 0.25), (1., 0.75)] {
            let start = pos2(track.left() + track.width() * from, track.center().y);
            let end = pos2(track.left() + track.width() * to, track.center().y);
            draw(
                &mut w,
                vec![Event::PointerMoved(start), button(start, true)],
            );
            draw(&mut w, vec![Event::PointerMoved(end)]);
            draw(&mut w, vec![button(end, false)]);
        }
        assert_eq!(w.bounds, [w.total / 4, w.total * 3 / 4]);
        assert!(!w.playing);
    }

    #[test]
    fn monitor_and_trim_tools_fit_even_during_pan_edits() {
        for (width, height, density) in [(750., 517., 2.), (900., 620., 1.25), (1170., 780., 1.)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut w = window();
            w.clip = true;
            w.bounds = [1, w.total - 1];
            w.frame = 119;
            let mut c = Config {
                motion: Motion::Pan,
                fps: 120,
                hdr: true,
                ..Config::default()
            };
            w.editing_pan = Some(PanEdit {
                endpoint: 0,
                original: w.stage.camera,
            });
            let area = Rect::from_min_size(
                Pos2::ZERO,
                vec2(
                    width - (width * 0.4_f32).min(430.),
                    height - crate::app::shell::BOTTOM_BAND,
                ),
            );
            let mut raw = egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut output = ctx.run_ui(raw, |ui| {
                let (picture, _) = w.preview_layout(ui, &mut c, HdrState::Unsupported).unwrap();
                assert!(area.contains_rect(picture) && picture.height() >= 90.);
                assert!((picture.aspect_ratio() - 16. / 9.).abs() < 0.001);
                assert!(
                    ui.min_rect().right() <= area.right() + 1.
                        && ui.min_rect().bottom() <= area.bottom() + 1.,
                    "overflow at {width}: {:?} / {area:?}",
                    ui.min_rect()
                );
            });
            output.textures_delta.clear();
            let find = |name: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == name => {
                            Some(t.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {name} at {width}"))
            };
            for label in [
                "Set In",
                "Set Out",
                "Reset clip",
                "−1f",
                "+1f",
                "Play",
                "Full",
                "Clip",
                "Cancel",
                "Use this angle",
            ] {
                assert!(
                    area.expand(1.).contains_rect(find(label)),
                    "{label} at {width}"
                );
            }
            assert!(find("Set In").right() < find("Set Out").left());
            assert!(find("Full").right() < find("Clip").left());
        }
    }
}
