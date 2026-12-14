//! A picture is sampled, not advanced: seeking into the middle of a scan,
//! a word, or a line movement produces exactly the same picture.
#![allow(
    clippy::cast_precision_loss,
    reason = "bounded lyric intervals and viewport coordinates"
)]
use super::{Assets, Effect, Mode, Style, Translation};
use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::sync::Arc;

/// Homogeneous coordinates for the top-left, top-right and bottom-left.
/// Keep W until rasterization so the screen is correct in perspective.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub corners: [[f32; 4]; 3],
    pub aspect: f32,
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

impl Plane {
    pub fn flat(area: Rect, aspect: f32) -> Self {
        let point = |p: Pos2| [2. * p.x - 1., 1. - 2. * p.y, 0., 1.];
        Self {
            corners: [
                point(area.left_top()),
                point(area.right_top()),
                point(area.left_bottom()),
            ],
            aspect: aspect * area.aspect_ratio(),
        }
    }
    pub fn map(self, p: Pos2) -> [f32; 4] {
        let [a, b, c] = self.corners;
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * p.x + (c[i] - a[i]) * p.y)
    }
    pub fn unproject(self, point: Pos2, stage: Rect) -> Option<Pos2> {
        let [origin, right, bottom] = self.corners;
        let ndc = vec2(
            2. * (point.x - stage.left()) / stage.width() - 1.,
            1. - 2. * (point.y - stage.top()) / stage.height(),
        );
        let f = |q: [f32; 4]| vec2(q[0], q[1]) - ndc * q[3];
        let (p, u, v) = (-f(origin), f(right) - f(origin), f(bottom) - f(origin));
        let det = u.x * v.y - u.y * v.x;
        if det.abs() < 1e-6 {
            return None;
        }
        let hit = pos2((p.x * v.y - p.y * v.x) / det, (p.y * u.x - p.x * u.y) / det);
        rect(0., 0., 1., 1.).contains(hit).then_some(hit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub shown: f32,
    pub physical: f32,
    pub page: f32,
    pub full: f32,
    pub outside: f32,
}
impl Pose {
    pub fn of(s: Style) -> Self {
        Self {
            shown: f32::from(s.mode != Mode::Off),
            physical: f32::from(s.mode.physical()),
            page: f32::from(s.mode == Mode::Page),
            full: f32::from(s.mode.full()),
            outside: f32::from(s.outside),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub index: usize,
    pub area: Rect,
    pub active: bool,
    pub translated: bool,
    pub alpha: f32,
    pub phase: f32,
    pub outgoing: bool,
}

pub struct Frame {
    pub assets: Arc<Assets>,
    pub ms: i64,
    pub style: Style,
    pub pose: Pose,
    pub plane: Plane,
    pub aspect: f32,
    pub rows: Vec<Row>,
    pub cover: Option<Rect>,
    pub badge: Option<Rect>,
    pub visible: bool,
    pub lights: [f32; 3],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Cover,
    Line(usize),
}

pub fn contain(size: [u32; 2], area: Rect, aspect: f32) -> Rect {
    let ratio = size[0] as f32 / size[1].max(1) as f32 / aspect;
    let w = area.width().min(area.height() * ratio);
    Rect::from_center_size(area.center(), vec2(w, w / ratio))
}

impl Frame {
    pub fn new(
        assets: Arc<Assets>,
        style: Style,
        pose: Pose,
        ms: i64,
        page: usize,
        aspect: f32,
    ) -> Self {
        let height = (aspect * 0.13).clamp(0.105, 0.23);
        let page_share = (pose.page / (1. - pose.physical).max(0.00001)).clamp(0., 1.);
        let plane = Plane::flat(
            rect(
                0.,
                (1. - height - 0.052) * (1. - page_share),
                1.,
                mix(height, 1., page_share),
            ),
            aspect,
        );
        let mut frame = Self {
            assets,
            style,
            pose,
            ms,
            plane,
            aspect,
            rows: Vec::new(),
            cover: None,
            badge: None,
            visible: true,
            lights: [1.; 3],
        };
        frame.arrange(page);
        frame
    }
    pub fn hit(&self, point: Pos2, stage: Rect) -> Option<Target> {
        if !self.visible {
            return None;
        }
        let p = self.plane.unproject(point, stage)?;
        if self.cover.is_some_and(|r| r.contains(p)) {
            return Some(Target::Cover);
        }
        self.rows
            .iter()
            .find(|r| r.area.contains(p) && r.alpha > 0.2 && !r.outgoing)
            .map(|r| Target::Line(r.index))
    }
    pub fn active_area(&self) -> Option<Rect> {
        self.rows
            .iter()
            .filter(|r| r.active && !r.outgoing)
            .map(|r| r.area)
            .reduce(Rect::union)
    }
    pub fn protected(&self, stage: Rect) -> Option<Rect> {
        if !self.visible || (!self.style.fade && self.pose.physical > 0.) {
            return None;
        }
        let area = self.active_area()?;
        let mut bounds = Rect::NOTHING;
        for point in [
            area.left_top(),
            area.right_top(),
            area.left_bottom(),
            area.right_bottom(),
        ] {
            let [x, y, _, w] = self.plane.map(point);
            bounds.extend_with(stage.min + vec2(1. + x / w, 1. - y / w) * stage.size() * 0.5);
        }
        Some(bounds)
    }
    fn reserve_cover(&mut self) -> (f32, f32) {
        self.cover = None;
        let full = self.pose.full;
        let aspect = self.plane.aspect;
        let wide = aspect >= 1.12;
        let mut margin = 0.;
        let mut top = 0.;
        if full > 0.
            && self.style.cover
            && let Some(art) = &self.assets.art
        {
            if wide {
                margin = 0.338 * full;
                self.cover = Some(contain(art.size, rect(0.036, 0.12, 0.267, 0.59), aspect));
            } else {
                top = 0.255 * full;
                self.cover = Some(contain(art.size, rect(0.045, 0.035, 0.32, 0.18), aspect));
            }
        }
        (margin, top)
    }
    pub fn arrange(&mut self, page: usize) {
        let (margin, top) = self.reserve_cover();
        self.rows.clear();
        let Some(doc) = &self.assets.lyrics else {
            return;
        };
        if doc.lines.is_empty() || self.pose.shown <= 0. {
            return;
        }
        let full = self.pose.full;
        let cursor = if doc.timed {
            doc.lines
                .partition_point(|l| l.start <= self.ms)
                .saturating_sub(1)
        } else {
            page.min(doc.lines.len() - 1)
        };
        let active = if doc.timed {
            doc.at(self.ms)
        } else {
            Some(cursor)
        };
        let t = self.ms.saturating_sub(doc.lines[cursor].start);
        let mut scroll = if doc.timed && cursor > 0 && self.style.scroll {
            (1. - (t as f32 / 450.).clamp(0., 1.)).powi(3)
        } else {
            0.
        };
        let opacity = |distance: f32| {
            if self.style.dim {
                (0.83 - distance * 0.2).clamp(0.17, 0.72)
            } else {
                0.69
            }
        };
        let tr = self.style.translation;
        let paired = matches!(tr, Translation::All | Translation::Current)
            && doc.lines.iter().any(|l| !l.translation.is_empty());
        let pitch = (if paired { 0.164 } else { 0.111 }) * (1. - top);
        if self.style.pixel {
            let dots = if paired { 37. } else { 25. };
            scroll = (scroll * dots).round() / dots;
        }
        let anchor =
            top + (1. - top) * mix(0.43, 0.30, self.pose.physical * (1. - self.pose.outside));
        let area = |y: f32, sub: bool, pair: bool| {
            let scale = if sub { 0.75 } else { 1. };
            let y = y + if pair {
                if sub { 0.039 } else { -0.024 }
            } else {
                0.
            };
            let double_y = if pair {
                if sub { 0.735 } else { 0.315 }
            } else {
                0.5
            };
            let h = mix(if pair { 0.39 } else { 0.55 }, 0.066 * (1. - top), full) * scale;
            let padding = mix(0.035, 0.054, full);
            let x = padding + margin;
            rect(x, mix(double_y, y, full) - h * 0.5, 1. - x - padding, h)
        };
        if full > 0. {
            for i in cursor.saturating_sub(10)..(cursor + 11).min(doc.lines.len()) {
                let l = &doc.lines[i];
                let on = active == Some(i);
                if l.text.is_empty() {
                    continue;
                }
                let distance = (i as f32 - cursor as f32 + scroll).abs();
                let y = anchor + (i as f32 - cursor as f32 + scroll) * pitch;
                if y < top + 0.035 || y > 0.97 {
                    continue;
                }
                let pair = !l.translation.is_empty() && paired && (tr == Translation::All || on);
                for sub in [false, true] {
                    if sub && !pair {
                        continue;
                    }
                    let alpha = if on {
                        1.
                    } else {
                        opacity(distance) * ease((full - 0.67 - distance.min(5.) * 0.025) / 0.20)
                    };
                    let translated = sub || tr == Translation::Only && !l.translation.is_empty();
                    self.rows.push(Row {
                        index: i,
                        area: area(y, sub, pair),
                        active: on,
                        translated,
                        alpha,
                        phase: 1.,
                        outgoing: false,
                    });
                }
            }
            return;
        }
        self.double_lines(active, paired, area);
    }
    fn double_lines(
        &mut self,
        active: Option<usize>,
        paired: bool,
        area: impl Fn(f32, bool, bool) -> Rect,
    ) {
        let Some(doc) = &self.assets.lyrics else {
            return;
        };
        let tr = self.style.translation;
        for sub in [false, true] {
            if sub && !paired {
                continue;
            }
            let lag = if sub {
                i64::from(self.style.delay.min(600))
            } else {
                0
            };
            let clock = self.ms.saturating_sub(lag);
            let Some(i) = (if doc.timed { doc.at(clock) } else { active }) else {
                continue;
            };
            let l = &doc.lines[i];
            let pair = paired && !l.translation.is_empty();
            if sub && !pair {
                continue;
            }
            let translated = sub || tr == Translation::Only && !l.translation.is_empty();
            let duration = match self.style.effect {
                Effect::Cut => 0.,
                Effect::Slide => 360.,
                Effect::Type => {
                    let chars = if translated { &l.translation } else { &l.text };
                    (chars.chars().count() as f32 * 65.).min(1300.)
                }
                Effect::Wipe => 480.,
                Effect::Dissolve => 450.,
                Effect::Glitch => 300.,
            };
            let duration =
                duration.min(l.end.map_or(duration, |end| (end - l.start) as f32 * 0.75));
            let phase = if doc.timed && duration > 0. {
                ((clock - l.start) as f32 / duration).clamp(0., 1.)
            } else {
                1.
            };
            let row = Row {
                index: i,
                area: area(0., sub, pair),
                active: true,
                translated,
                alpha: 1.,
                phase,
                outgoing: false,
            };
            if phase < 1.
                && i > 0
                && matches!(
                    self.style.effect,
                    Effect::Slide | Effect::Dissolve | Effect::Glitch
                )
                && doc.at(l.start - 1) == Some(i - 1)
            {
                self.rows.push(Row {
                    index: i - 1,
                    active: false,
                    outgoing: true,
                    ..row
                });
            }
            self.rows.push(row);
        }
    }
}

impl Row {
    pub fn text<'a>(&self, frame: &'a Frame) -> &'a str {
        let line = &frame.assets.lyrics.as_ref().unwrap().lines[self.index];
        if self.translated {
            &line.translation
        } else {
            &line.text
        }
    }
    pub fn shift(self, effect: Effect) -> Vec2 {
        if effect == Effect::Slide {
            vec2(
                0.,
                self.area.height()
                    * (1. - (self.phase * 15.).floor() / 15. - f32::from(self.outgoing)),
            )
        } else {
            Vec2::ZERO
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::LyricsDocument;
    #[test]
    fn mid_clip_and_translation_delay_are_absolute() {
        let assets = Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:01]one\n[00:01]a\n[00:03]two\n[00:03]b"),
            ..Assets::default()
        });
        let style = Style::default();
        let sample = |t| Frame::new(assets.clone(), style, Pose::of(style), t, 0, 1.77);
        let f = sample(3100);
        assert_eq!(f.rows.len(), 3);
        assert_eq!(f.rows[1].text(&f), "two");
        assert_eq!(f.rows[2].text(&f), "a");
        assert!(sample(900).rows.is_empty());
        assert_eq!(sample(3700).rows.len(), 2);
    }
    #[test]
    fn keeps_aspect_and_four_square_corners() {
        let p = Plane::flat(rect(0., 0., 1., 1.), 2.);
        let a = contain([40, 30], rect(0., 0., 1., 1.), 2.);
        assert!((a.aspect_ratio() * 2. - 4. / 3.).abs() < 0.001);
        for c in [
            a.left_top(),
            a.left_bottom(),
            a.right_top(),
            a.right_bottom(),
        ] {
            let q = p.map(c);
            let uv = p
                .unproject(pos2(q[0], q[1]), rect(-1., -1., 2., 2.))
                .unwrap();
            assert!((uv.x - c.x).abs() < 0.001);
        }
    }
}
