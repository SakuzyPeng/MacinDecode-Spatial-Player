//! Batch the cover, dot-grid marker and glyphs using one perspective-correct
//! projection. Only a glyph atlas delta is uploaded as the active line moves.
#![allow(
    clippy::cast_precision_loss,
    reason = "glyph advances and bounded glyph indices use screen units"
)]
use super::{
    Effect, Lift, Translation, fonts,
    layout::{Frame, Plane, Row, contain, ease, mix, rect},
};
use crate::theme;
use eframe::egui::{Color32, Galley, Rect, Vec2, epaint::text::Fonts, pos2, text::LayoutJob, vec2};
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Debug)]
pub struct Vertex {
    pub clip: [f32; 4],
    uv: [f32; 2],
    tint: [f32; 4],
    material: [f32; 4],
    pattern: [f32; 2],
}
// The page can include several long lines and each partially filled glyph
// can emit two quads. Bound the entire batch to 24 MiB, in complete quads.
const MAX_VERTICES: usize = 6 * 65_536;

// Warm architectural palette aligned with the paper-and-ink room theme.
const WHITE: [f32; 3] = [0.988, 0.973, 0.945];
const SUB: [f32; 3] = [0.831, 0.788, 0.729];
const DARK: [f32; 3] = [0.13, 0.105, 0.08];
const SECONDARY: [f32; 3] = [0.38, 0.32, 0.26];
const SLATE: [f32; 3] = [0.227, 0.204, 0.180];

fn srgb(colour: Color32) -> [f32; 3] {
    let [r, g, b, _] = colour.to_normalized_gamma_f32();
    [r, g, b]
}

/// Measured once per caption block, in physical pixels. Wrapped rows keep
/// the same scale and use the actual glyphs for optical centering.
struct Credit {
    galley: Arc<Galley>,
    scale: f32,
    em: f32,
}
impl Credit {
    fn layout(fonts: &mut Fonts, text: &str, pixel: bool, em: f32, width: f32) -> Self {
        Self::layout_rows(fonts, text, pixel, em, width, 2)
    }
    fn layout_rows(
        fonts: &mut Fonts,
        text: &str,
        pixel: bool,
        em: f32,
        width: f32,
        max_rows: usize,
    ) -> Self {
        let face = fonts::face(pixel, fonts::japanese(text));
        let mut view = fonts.with_pixels_per_point(1.);
        let mut scale = em / face.size;
        if pixel && scale >= 1. {
            scale = scale.round();
        }
        let mut wrap = |scale: f32| {
            let mut job = LayoutJob::simple(
                text.trim().into(),
                face.clone(),
                Color32::WHITE,
                width / scale,
            );
            job.wrap.max_rows = max_rows;
            view.layout_job(job)
        };
        let mut galley = wrap(scale);
        // Try a smaller step only if the allowed rows cannot show the whole name.
        // Never sacrifice readability for an arbitrarily long metadata tag.
        let min_pixel = if max_rows > 2 { 1. } else { 2. };
        if galley.elided && (!pixel || scale > min_pixel) {
            let smaller = if pixel { scale - 1. } else { scale * 0.84 };
            let candidate = wrap(smaller);
            if !candidate.elided {
                scale = smaller;
                galley = candidate;
            }
        }
        Self {
            galley,
            scale,
            em: face.size * scale,
        }
    }
    fn height(&self) -> f32 {
        self.galley.mesh_bounds.height().max(0.) * self.scale
    }
}

struct Batch<'a> {
    vertices: &'a mut Vec<Vertex>,
    fonts: &'a mut Fonts,
    plane: Plane,
    units: Vec2,
    alpha: f32,
    light: f32,
    clip_bottom: f32,
    pattern_offset: Vec2,
    resting_ink: Rect,
}
impl Batch<'_> {
    fn quad(&mut self, area: Rect, uv: Rect, colour: [f32; 3], kind: f32, mask: f32) {
        if !area.is_positive() || self.alpha <= 0. || self.vertices.len() >= MAX_VERTICES {
            return;
        }
        for corner in [0, 1, 2, 2, 3, 0] {
            let select = |r: Rect| match corner {
                0 => r.left_top(),
                1 => r.right_top(),
                2 => r.right_bottom(),
                _ => r.left_bottom(),
            };
            self.vertices.push(Vertex {
                clip: self.plane.map(select(area)),
                uv: select(uv).into(),
                tint: [colour[0], colour[1], colour[2], self.alpha],
                material: [kind, self.light, mask, self.clip_bottom],
                pattern: (select(uv).to_vec2() + self.pattern_offset).into(),
            });
        }
    }
    fn solid(&mut self, r: Rect, colour: [f32; 3]) {
        self.quad(r, Rect::ZERO, colour, 0., 1.);
    }
    fn poly(&mut self, corners: [eframe::egui::Pos2; 4], colour: [f32; 3], alpha: f32) {
        let a = self.alpha * alpha;
        if a <= 0. || self.vertices.len() + 6 > MAX_VERTICES {
            return;
        }
        for idx in [0, 1, 2, 2, 3, 0] {
            self.vertices.push(Vertex {
                clip: self.plane.map(corners[idx]),
                uv: [0., 0.],
                tint: [colour[0], colour[1], colour[2], a],
                material: [0., self.light, 1., self.clip_bottom],
                pattern: [0., 0.],
            });
        }
    }
    fn panel(&mut self, r: Rect, colour: [f32; 3], dark: bool, niche: f32) {
        if !r.is_positive() || self.alpha <= 0. || self.vertices.len() >= MAX_VERTICES {
            return;
        }
        let aspect = self.plane.aspect;
        let dark_flag = f32::from(dark);
        for corner in [0, 1, 2, 2, 3, 0] {
            let select = |rect: Rect| match corner {
                0 => rect.left_top(),
                1 => rect.right_top(),
                2 => rect.right_bottom(),
                _ => rect.left_bottom(),
            };
            let p = select(r);
            self.vertices.push(Vertex {
                clip: self.plane.map(p),
                uv: [p.x, p.y],
                tint: [colour[0], colour[1], colour[2], self.alpha],
                material: [-1.0, self.light, dark_flag, self.clip_bottom],
                pattern: [aspect, niche],
            });
        }
    }
    fn cover_frame(&mut self, r: Rect, dark: bool) {
        let pad = vec2(1.0 / self.units.x.max(1.), 1.0 / self.units.y.max(1.));
        let edge = if dark {
            [0.33, 0.30, 0.27]
        } else {
            [0.82, 0.77, 0.70]
        };
        self.solid(r.expand2(pad), edge);
    }
    fn cover(&mut self, r: Rect) {
        self.quad(r, rect(0., 0., 1., 1.), [1.; 3], 3., 1.);
    }
    fn wall_album(&mut self, frame: &Frame, plane: Plane, cover: Rect, height: f32) {
        let dark = frame.style.dark_screen;
        let mut wall = Batch {
            plane,
            vertices: self.vertices,
            fonts: self.fonts,
            units: vec2(1440., 1440. / plane.aspect),
            alpha: frame.pose.subtitle() * frame.wall_opacity,
            clip_bottom: frame.scene_uv.bottom() * height,
            light: frame.lights[0],
            pattern_offset: Vec2::ZERO,
            resting_ink: Rect::NOTHING,
        };
        wall.panel(
            rect(0., 0., 1., 1.),
            if dark { SLATE } else { srgb(theme::SURFACE) },
            dark,
            1.0,
        );
        wall.cover_frame(cover, dark);
        wall.light = frame.lights[1];
        wall.cover(cover);
        let (primary, secondary) = if dark {
            (WHITE, SUB)
        } else {
            (DARK, SECONDARY)
        };
        wall.credits(frame, cover, primary, secondary);
    }
    fn credits(&mut self, frame: &Frame, cover: Rect, base: [f32; 3], sub: [f32; 3]) {
        let pixel = frame.style.pixel;
        let beside = frame.screen_album_beside();
        let (axis, column, limit, top, bottom) = if beside {
            let left = cover.right() + 0.014;
            let right = 0.376;
            (
                f32::midpoint(left, right),
                (right - left).max(0.06),
                0.145,
                cover.top(),
                cover.bottom(),
            )
        } else if frame.assets.lyrics.is_none() {
            (cover.center().x, 0.84, 0.09, cover.bottom() + 0.025, 0.96)
        } else if frame.album_plane.is_some() {
            (cover.center().x, 0.64, 0.062, cover.bottom() + 0.025, 0.96)
        } else if frame.style.screen_album() {
            (
                cover.center().x,
                mix(0.28, 0.305, frame.pose.full),
                mix(0.091, 0.041, frame.pose.full),
                cover.bottom() + 0.025,
                0.97,
            )
        } else if self.plane.aspect >= 1.12 {
            (cover.center().x, 0.305, 0.041, cover.bottom() + 0.025, 0.97)
        } else {
            (cover.center().x, 0.90, 0.028, cover.bottom() + 0.012, 0.326)
        };
        let width = self.units.x * column;
        let available = (bottom - top).max(0.) * self.units.y;
        let width_ratio = if beside { 0.105 } else { 0.078 };
        let nominal = (width * width_ratio).min(self.units.y * limit);
        let title_rows = if beside { 3 } else { 2 };
        let title = Credit::layout_rows(
            self.fonts,
            &frame.assets.title,
            pixel,
            nominal,
            width,
            title_rows,
        );
        let artist_em = (title.em * 0.70).max(title.em.min(12.));
        let artist = Credit::layout(self.fonts, &frame.assets.artist, pixel, artist_em, width);
        let gap = if title.height() > 0. && artist.height() > 0. {
            title.em * 0.38
        } else {
            0.
        };
        let total = title.height() + gap + artist.height();
        let fit = (available / total.max(1.)).min(1.);
        let mut y = if beside {
            cover.center().y * self.units.y - total * fit * 0.5
        } else {
            top * self.units.y
        };
        self.light = frame.lights[0];
        for (credit, colour) in [(title, base), (artist, sub)] {
            let scale = credit.scale * fit;
            let unit = Vec2::splat(scale) / self.units;
            for line in &credit.galley.rows {
                let bounds = line.visuals.mesh_bounds;
                if !bounds.is_positive() {
                    continue;
                }
                let mut origin = vec2(
                    axis * self.units.x - bounds.center().x * scale,
                    y + (line.pos.y - credit.galley.mesh_bounds.top()) * scale,
                );
                if pixel {
                    origin = origin.round();
                }
                for glyph in &line.glyphs {
                    let uv = glyph.uv_rect;
                    if uv.is_nothing() {
                        continue;
                    }
                    let pos = origin / self.units + (glyph.pos.to_vec2() + uv.offset) * unit;
                    let area = Rect::from_min_size(pos.to_pos2(), uv.size * unit);
                    let texels = Rect::from_min_max(
                        uv.min.map(f32::from).into(),
                        uv.max.map(f32::from).into(),
                    );
                    self.quad(area, texels, colour, if pixel { 1. } else { 2. }, 1.);
                }
            }
            y += (credit.height() + gap) * fit;
        }
    }
    fn video_card(&mut self, card: Rect, viewport: [f32; 2]) {
        let stroke = (viewport[0].min(viewport[1]) / 540.).max(1.);
        self.solid(card, srgb(theme::BORDER));
        self.solid(
            card.shrink2(Vec2::splat(stroke) / self.units),
            srgb(theme::SURFACE),
        );
    }
    fn center_captions(&mut self, frame: &Frame, start: usize) {
        if frame.pose.subtitle() <= 0. || !self.resting_ink.is_positive() {
            return;
        }
        // Keep both slots in place while the translated line is delayed.
        // Do not recenter on a partial reveal, a rolling line or a raised word.
        let mut lines = frame.rows.iter().filter(|r| !r.outgoing);
        if let Some(row) = lines.next()
            && lines.next().is_none()
            && (row.area.center().y - 0.5).abs() > 0.1
        {
            return;
        }
        let mut offset = (0.5 - self.resting_ink.center().y) * frame.pose.subtitle();
        if frame.style.pixel {
            offset = (offset * self.units.y).round() / self.units.y;
        }
        let [top, _, bottom] = self.plane.corners;
        for vertex in &mut self.vertices[start..] {
            for (k, coordinate) in vertex.clip.iter_mut().enumerate() {
                *coordinate += (bottom[k] - top[k]) * offset;
            }
        }
    }
    fn floating_shell(&mut self, frame: &Frame) {
        let strength = frame.pose.floating();
        if strength <= 0. {
            return;
        }
        // Build a stepped architectural slab with oblique 3D thickness,
        // directional bevel lighting, a recessed inner shadow collar, and
        // soft ambient drop shadows so the floating display reads as solid.
        let aspect = self.plane.aspect.max(0.2);
        let full = frame.pose.full;
        let depth_pct = frame.style.depths[1].clamp(0.5, 6.);
        let scale_y = mix(2.2, 1.0, full);
        let extrude_y = (depth_pct * 0.011 * scale_y * strength).min(0.11 * strength);
        let extrude_x = (extrude_y * 0.72) / aspect;

        let outer_y = (0.014 * scale_y * strength).min(0.036 * strength);
        let inner_y = outer_y * 0.48;
        let outer_x = outer_y / aspect;
        let inner_x = inner_y / aspect;

        let scale_col = |c: [f32; 3], k: f32| c.map(|v| (v * k).clamp(0., 1.));
        let (base_trim, base_reveal) = if frame.style.dark_screen {
            ([0.478, 0.431, 0.376], [0.165, 0.145, 0.125])
        } else {
            ([0.525, 0.471, 0.400], [0.295, 0.255, 0.215])
        };

        let outer = [
            pos2(-outer_x, -outer_y),
            pos2(1. + outer_x, -outer_y),
            pos2(1. + outer_x, 1. + outer_y),
            pos2(-outer_x, 1. + outer_y),
        ];
        let shift = vec2(extrude_x, extrude_y);
        let rear = outer.map(|p| p + shift);

        // 1. Soft multi-layer drop shadow cast behind the floating slab.
        let shadow = [0.14, 0.11, 0.08];
        for (spread, alpha) in [(1.45, 0.055), (0.85, 0.085), (0.35, 0.11)] {
            let sx = extrude_x * 0.35 + (outer_x * 0.85 * spread);
            let sy = extrude_y * 0.45 + (outer_y * 0.85 * spread);
            let offset = vec2(
                extrude_x * (0.9 + 0.35 * spread),
                extrude_y * (1.05 + 0.45 * spread),
            );
            let r = Rect::from_min_max(
                outer[0] + offset - vec2(sx * 0.25, sy * 0.15),
                outer[2] + offset + vec2(sx * 0.65, sy * 0.75),
            );
            self.poly(
                [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                ],
                shadow,
                alpha * strength,
            );
        }

        // 2. Extruded 3D thickness faces (shaded underface + right flank).
        self.poly(
            [outer[3], outer[2], rear[2], rear[3]],
            scale_col(base_trim, 0.54),
            1.0,
        );
        self.poly(
            [outer[1], rear[1], rear[2], outer[2]],
            scale_col(base_trim, 0.72),
            1.0,
        );
        // Subtle crisp corner seam along the rear bottom-right bevel.
        let seam_x = (0.002 / aspect).min(extrude_x * 0.25);
        let seam_y = 0.002_f32.min(extrude_y * 0.25);
        self.poly(
            [
                outer[2] - vec2(seam_x, 0.),
                outer[2] + vec2(0., seam_y),
                rear[2] + vec2(0., seam_y),
                rear[2] - vec2(seam_x, 0.),
            ],
            scale_col(base_trim, 0.40),
            0.85,
        );

        // 3. Front mitered architectural surround with directional top-left lighting.
        let inner = [
            pos2(-inner_x, -inner_y),
            pos2(1. + inner_x, -inner_y),
            pos2(1. + inner_x, 1. + inner_y),
            pos2(-inner_x, 1. + inner_y),
        ];
        self.poly(
            [outer[0], outer[1], inner[1], inner[0]],
            scale_col(base_trim, 1.12),
            1.0,
        );
        self.poly(
            [outer[0], inner[0], inner[3], outer[3]],
            scale_col(base_trim, 1.04),
            1.0,
        );
        self.poly(
            [inner[1], outer[1], outer[2], inner[2]],
            scale_col(base_trim, 0.90),
            1.0,
        );
        self.poly(
            [inner[3], inner[2], outer[2], outer[3]],
            scale_col(base_trim, 0.82),
            1.0,
        );

        // 4. Stepped inner recessed shadow collar (inverted lighting: dark top, lit bottom sill).
        let panel = [pos2(0., 0.), pos2(1., 0.), pos2(1., 1.), pos2(0., 1.)];
        self.poly(
            [inner[0], inner[1], panel[1], panel[0]],
            scale_col(base_reveal, 0.72),
            1.0,
        );
        self.poly(
            [inner[0], panel[0], panel[3], inner[3]],
            scale_col(base_reveal, 0.88),
            1.0,
        );
        self.poly(
            [panel[1], inner[1], inner[2], panel[2]],
            scale_col(base_reveal, 1.12),
            1.0,
        );
        self.poly(
            [panel[3], panel[2], inner[2], inner[3]],
            scale_col(base_reveal, 1.32),
            1.0,
        );
    }
    fn marker(&mut self, area: Rect, colour: [f32; 3]) {
        let h = (area.height() / 15.).min(area.left() * self.plane.aspect / 12.);
        let w = h / self.plane.aspect;
        for r in 0..9 {
            let d = (4_i32 - r).abs();
            let lead = if d <= 1 { 0. } else { 3. };
            self.solid(
                rect(
                    area.left() - (11. - lead) * w,
                    area.center().y + (r as f32 - 4.5) * h,
                    (8. - d as f32 - lead) * w,
                    h,
                ),
                colour,
            );
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "clip, word progress and transition all operate on the same positioned glyph"
    )]
    fn text(&mut self, frame: &Frame, row: Row, base: [f32; 3], sub: [f32; 3]) {
        let text = row.text(frame);
        if text.is_empty() || row.alpha <= 0. || self.vertices.len() >= MAX_VERTICES {
            return;
        }
        let style = frame.style;
        let pixel = style.pixel;
        let family = fonts::face(pixel, fonts::japanese(text));
        let font_size = family.size;
        let galley = self.fonts.with_pixels_per_point(1.).layout_no_wrap(
            text.into(),
            family,
            Color32::WHITE,
        );
        let Some(first) = galley.rows.first() else {
            return;
        };
        let glyphs = &first.row.glyphs;
        let units = self.units;
        let ideal = (row.area.width() * units.x / galley.size().x.max(1.))
            .min(row.area.height() * units.y / (font_size * 1.25));
        let scale = if pixel && ideal >= 1. {
            (ideal + 0.001).floor()
        } else {
            ideal
        };
        let unit = vec2(scale / units.x, scale / units.y);
        let beside_cover = style.cover && frame.assets.art.is_some() && self.plane.aspect >= 1.12;
        let centred = if beside_cover {
            1. - frame.pose.full
        } else {
            1.
        };
        // Use the ink centre, so side bearings do not pull short names
        // away from the album's centre line.
        let middle = if galley.mesh_bounds.is_positive() {
            galley.mesh_bounds.center().x
        } else {
            galley.size().x * 0.5
        };
        let x = mix(
            row.area.left(),
            row.area.center().x - middle * unit.x,
            centred,
        );
        let y = row.area.center().y - galley.size().y * unit.y * 0.5;
        let align = |value: f32, axis: f32| {
            if pixel {
                (value * axis).round() / axis
            } else {
                value
            }
        };
        let origin = pos2(align(x, units.x), align(y, units.y));
        if !row.outgoing && galley.mesh_bounds.is_positive() {
            self.resting_ink = self.resting_ink.union(Rect::from_min_max(
                origin + galley.mesh_bounds.min.to_vec2() * unit,
                origin + galley.mesh_bounds.max.to_vec2() * unit,
            ));
        }
        let highlight = srgb(theme::ACCENT);
        let line = frame
            .assets
            .lyrics
            .as_ref()
            .and_then(|d| d.lines.get(row.index));
        // A translation can be the main line, but the word boundaries
        // always index the original text.
        let primary = !row.translated || style.translation == Translation::Only;
        let karaoke = row.active && !row.translated && style.karaoke;
        let spans = line
            .filter(|_| karaoke)
            .map_or(&[][..], |l| l.spans.as_slice());
        let active_index = spans.partition_point(|s| s.end <= frame.ms);
        let progress = spans.get(active_index).map_or(0., |s| {
            ((frame.ms - s.start) as f32 / (s.end - s.start).max(1) as f32).clamp(0., 1.)
        });
        let full = frame.pose.full;
        let fx = if full > 0. { Effect::Cut } else { style.effect };
        let shift = row.shift(fx);
        let mut clip = row
            .area
            .expand2(vec2(0., 0.35 * row.area.height()))
            .intersect(rect(0., 0., 1., 1.));
        if fx == Effect::Slide && row.phase < 1. {
            clip = row.area;
        }
        if fx == Effect::Wipe && row.phase < 1. {
            clip.max.y = row.area.top() + row.area.height() * row.phase;
        }
        let phase = if row.outgoing {
            1. - row.phase
        } else {
            row.phase
        };
        let mask = match fx {
            Effect::Dissolve | Effect::Glitch if row.outgoing => -1. - row.phase,
            Effect::Dissolve | Effect::Glitch => row.phase,
            _ => 1.,
        };
        let whole_line = row.active && primary && spans.is_empty();
        let active_ink = if whole_line {
            highlight
        } else if primary {
            base
        } else {
            sub
        };
        self.alpha = row.alpha * frame.display_alpha();
        if row.active && primary && style.arrow && full > 0. {
            self.light = frame.lights[2];
            self.alpha *= full;
            let mut marker = row.area;
            marker.min.x = origin.x;
            self.marker(marker, highlight);
            self.alpha = row.alpha * frame.display_alpha();
        }
        for (i, glyph) in glyphs.iter().enumerate() {
            let uv = glyph.uv_rect;
            if uv.is_nothing() {
                continue;
            }
            if fx == Effect::Type && (i + 1) as f32 > phase * glyphs.len() as f32 {
                break;
            }
            let span = spans.partition_point(|s| s.chars.end <= i);
            let mut sung = 0.;
            let mut lift = 0.;
            if let Some(s) = spans.get(span)
                && s.chars.contains(&i)
            {
                let phase_in_span =
                    (progress * s.chars.len() as f32 - (i - s.chars.start) as f32).clamp(0., 1.);
                if span < active_index {
                    sung = 1.;
                } else if span == active_index {
                    sung = phase_in_span;
                }
                if let Some(current) = spans.get(active_index)
                    && frame.ms >= current.start
                {
                    let center = current.chars.start as f32 + progress * current.chars.len() as f32;
                    let distance = (i as f32 + 0.5 - center).abs();
                    let strength = match style.lift {
                        Lift::Single if distance < 0.5 => ease((0.5 - distance) / 0.42),
                        Lift::Wave => ease(1. - distance / 1.86),
                        _ => 0.,
                    };
                    let dots = strength * f32::from(style.height.clamp(1, 4));
                    lift = if pixel { dots.round() } else { dots * 4. };
                }
            }
            let mut position =
                origin + shift + ((glyph.pos.to_vec2() + uv.offset - vec2(0., lift)) * unit);
            if fx == Effect::Glitch && phase < 1. {
                let noise = (i as f32 * 13. + (row.phase * 12.).floor() * 43.).sin();
                position.x += noise * row.area.height() * (1. - phase) * 0.55 / self.plane.aspect;
            }
            let bounds = Rect::from_min_size(position, uv.size * unit);
            let crop = bounds.intersect(clip);
            if !crop.is_positive() {
                continue;
            }
            let start = pos2(f32::from(uv.min[0]), f32::from(uv.min[1]));
            // Atlas coordinates depend on what has already played. Seed
            // the mask in glyph-local texels and logical line coordinates.
            self.pattern_offset =
                vec2((i % 1024) as f32 * 17., (row.index % 1024) as f32 * 29.) - start.to_vec2();
            let split = if sung >= 1. {
                bounds.right()
            } else if sung <= 0. {
                bounds.left()
            } else {
                let cut = glyph.advance_width * sung;
                origin.x + (glyph.pos.x + if pixel { cut.floor() } else { cut }) * unit.x
            };
            for (r, ink, hot) in [
                (
                    Rect::from_min_max(crop.min, pos2(split.min(crop.right()), crop.bottom())),
                    highlight,
                    true,
                ),
                (
                    Rect::from_min_max(pos2(split.max(crop.left()), crop.top()), crop.max),
                    active_ink,
                    whole_line,
                ),
            ] {
                if !r.is_positive() {
                    continue;
                }
                self.light = frame.lights[if hot { 2 } else { 0 }];
                let texels =
                    Rect::from_min_size(start + (r.min - bounds.min) / unit, r.size() / unit);
                self.quad(r, texels, ink, if pixel { 1. } else { 2. }, mask);
            }
        }
    }
}

pub fn paint(frame: &Frame, viewport: [f32; 2], fonts: &mut Fonts, vertices: &mut Vec<Vertex>) {
    vertices.clear();
    fonts.begin_pass(fonts::options());
    let plane = frame.plane;
    let viewport_height = viewport[1];
    let top = plane.corners[0];
    let bottom = plane.corners[2];
    let h = ((bottom[1] / bottom[3] - top[1] / top[3]).abs() * viewport_height * 0.5).max(1.);
    let h = mix(h, (1440. / plane.aspect).max(240.), frame.pose.inset());
    let mut batch = Batch {
        plane,
        vertices,
        fonts,
        units: vec2(h * plane.aspect, h),
        alpha: frame.display_alpha(),
        clip_bottom: 0.,
        light: frame.lights[0],
        pattern_offset: Vec2::ZERO,
        resting_ink: Rect::NOTHING,
    };
    if let Some(card) = frame.video_card {
        batch.video_card(card, viewport);
    }
    if let (Some(wall), Some(cover)) = (frame.album_plane, frame.cover) {
        batch.wall_album(frame, wall, cover, viewport_height);
    }
    let dark = frame.style.dark_screen && frame.pose.physical >= 0.5;
    let base = if dark { WHITE } else { DARK };
    let sub = if dark { SUB } else { SECONDARY };
    if frame.visible
        && frame.display_alpha() > 0.
        && (!frame.rows.is_empty() || frame.pose.page > 0. || frame.pose.physical > 0.)
    {
        let solid = (frame.pose.page + frame.pose.physical).min(1.);
        let light_paper = if frame.pose.physical >= 0.5 {
            srgb(theme::SURFACE)
        } else {
            srgb(theme::STAGE)
        };
        let ink = if dark { SLATE } else { light_paper };
        let area = rect(0., 0., 1., 1.);
        batch.alpha *= solid;
        batch.floating_shell(frame);
        batch.panel(area, ink, dark, frame.pose.physical);
        if let Some(r) = frame.cover
            && frame.album_plane.is_none()
        {
            batch.light = frame.lights[0];
            batch.alpha = frame.cover_amount() * frame.display_alpha();
            batch.cover_frame(r, dark);
            let rule_x = if !frame.rows.is_empty() && frame.screen_album_beside() {
                Some((0.388, 0.14, 0.72))
            } else if !frame.rows.is_empty() && frame.pose.full > 0.5 && batch.plane.aspect >= 1.12
            {
                Some((0.340, 0.11, 0.78))
            } else {
                None
            };
            if let Some((x, y, h)) = rule_x {
                let rule_w = (1.0 / batch.units.x.max(1.)).max(0.0012);
                let rule_col = if dark {
                    [0.32, 0.29, 0.26]
                } else {
                    [0.86, 0.82, 0.76]
                };
                batch.solid(rect(x, y, rule_w, h), rule_col);
            }
            batch.light = frame.lights[1];
            batch.cover(r);
            batch.credits(frame, r, base, sub);
        }
        let start = batch.vertices.len();
        for &row in &frame.rows {
            batch.text(frame, row, base, sub);
        }
        batch.center_captions(frame, start);
    }
    if let Some(r) = frame.badge
        && let Some(art) = &frame.assets.art
    {
        batch.plane = Plane::flat(rect(0., 0., 1., 1.), frame.aspect);
        batch.light = frame.lights[1];
        batch.alpha = 1.;
        batch.cover(contain(art.size, r, frame.aspect));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, LyricsDocument, Style, layout::Pose};
    use std::sync::Arc;
    #[test]
    fn dense_pages_stop_at_a_complete_quad_before_the_gpu_upload() {
        let text = format!("{}\n", "X".repeat(crate::lyrics::MAX_LINE_BYTES)).repeat(6);
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(text.as_bytes()),
            ..Default::default()
        });
        let style = Style {
            mode: crate::lyrics::Mode::Page,
            ..Default::default()
        };
        let frame = Frame::new(data, style, Pose::of(style), 0, 0, 1.6);
        let mut vertices = Vec::new();
        paint(&frame, [960., 600.], &mut fonts::atlas(), &mut vertices);
        assert_eq!(vertices.len(), MAX_VERTICES);
        let bytes = std::mem::size_of_val(vertices.as_slice()).next_power_of_two();
        assert!(bytes as u64 <= eframe::wgpu::Limits::default().max_buffer_size);
    }

    #[test]
    fn leading_rest_and_open_final_word_follow_their_onsets_after_seeks() {
        let assets = Arc::new(Assets {
            lyrics: LyricsDocument::parse("[00:01]<00:02>甲<00:03>乙".as_bytes()),
            ..Default::default()
        });
        let style = Style {
            effect: Effect::Cut,
            ..Style::default()
        };
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for (ms, expected) in [(9000, 2), (1999, 0), (2500, 1), (3000, 2)] {
            let mut frame = Frame::new(assets.clone(), style, Pose::of(style), ms, 0, 1.6);
            frame.lights[2] = 2.;
            paint(&frame, [960., 600.], &mut atlas, &mut vertices);
            let (quads, remainder) = vertices.as_chunks::<6>();
            assert!(remainder.is_empty());
            let hot = quads.iter().filter(|q| q[0].material[1] > 1.).count();
            assert_eq!(hot, expected, "at {ms} ms");
        }
    }

    #[test]
    fn subtitle_ink_is_centered_as_one_block_in_player_and_video_cards() {
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for text in ["[00:00]Somewhere", "[00:00]星が見える\n[00:00]看得见星星"] {
            let data = Arc::new(Assets {
                lyrics: LyricsDocument::parse(text.as_bytes()),
                ..Assets::default()
            });
            for pixel in [true, false] {
                let style = Style {
                    pixel,
                    ..Default::default()
                };
                for (width, height, density) in [
                    (960., 530., 2.),
                    (342., 302., 1.),
                    (1100., 445., 1.5),
                    (1080., 1920., 1.),
                ] {
                    let outer = rect(0., 0., width, height);
                    let mut f = Frame::new(
                        data.clone(),
                        style,
                        Pose::of(style),
                        1500,
                        0,
                        outer.aspect_ratio(),
                    );
                    for player in [false, true] {
                        let (canvas, card) = if player {
                            let (canvas, card) = f.fit_player(outer, 19., 0);
                            (canvas, card.unwrap())
                        } else {
                            let r = f.video_card.unwrap();
                            let pos = |p| {
                                let [x, y, _, _] = f.plane.map(p);
                                pos2(f32::midpoint(1., x) * width, (1. - y) * 0.5 * height)
                            };
                            (outer, Rect::from_min_max(pos(r.min), pos(r.max)))
                        };
                        paint(
                            &f,
                            [canvas.width() * density, canvas.height() * density],
                            &mut atlas,
                            &mut vertices,
                        );
                        let mut ink = Rect::NOTHING;
                        for v in &vertices {
                            if v.material[0] > 0.5 {
                                ink.extend_with(
                                    canvas.min
                                        + vec2(1. + v.clip[0], 1. - v.clip[1])
                                            * canvas.size()
                                            * 0.5,
                                );
                            }
                        }
                        assert!(ink.is_positive() && card.contains_rect(ink));
                        assert!(
                            (card.center().y - ink.center().y).abs() * density <= 0.55,
                            "player={player} pixel={pixel} card={card:?} ink={ink:?}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn badge_accent_is_shared_by_timed_ink_whole_lines_and_cues() {
        use crate::lyrics::Mode;
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for mode in [Mode::Subtitles, Mode::Screen, Mode::Page, Mode::Wall] {
            for words in ["[00:00]one[00:01]two[00:02]", "[00:00]line"] {
                let data = Arc::new(Assets {
                    lyrics: LyricsDocument::parse(words.as_bytes()),
                    ..Assets::default()
                });
                let style = Style {
                    mode,
                    ..Style::default()
                };
                let mut frame = Frame::new(data, style, Pose::of(style), 1250, 0, 1.6);
                frame.lights[2] = 2.;
                paint(&frame, [960., 600.], &mut atlas, &mut vertices);
                let hot = vertices
                    .iter()
                    .filter(|v| v.material[1] > 1.)
                    .collect::<Vec<_>>();
                assert!(hot.iter().any(|v| v.material[0] > 0.5));
                assert_eq!(hot.iter().any(|v| v.material[0] < 0.5), mode.full());
                for v in hot {
                    assert_eq!(
                        v.tint.map(f32::to_bits),
                        theme::ACCENT.to_normalized_gamma_f32().map(f32::to_bits)
                    );
                }
            }
        }
    }
    #[test]
    fn translation_only_lights_the_entire_main_row_and_its_page_arrow() {
        use crate::lyrics::Mode;
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse("[00:00]a<00:01>b<00:02>\n[00:00]译文一行".as_bytes()),
            ..Default::default()
        });
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for mode in [Mode::Subtitles, Mode::Screen, Mode::Wall, Mode::Page] {
            for karaoke in [true, false] {
                let style = Style {
                    mode,
                    karaoke,
                    translation: Translation::Only,
                    ..Default::default()
                };
                let mut frame = Frame::new(data.clone(), style, Pose::of(style), 600, 0, 1.6);
                frame.lights[2] = 2.;
                paint(&frame, [960., 600.], &mut atlas, &mut vertices);
                let mut glyphs = vertices.iter().filter(|v| v.material[0] > 0.5);
                assert_eq!(glyphs.clone().count(), 4 * 6);
                assert!(glyphs.all(|v| v.material[1] > 1. && v.tint[..3] == srgb(theme::ACCENT)));
                let arrow = vertices
                    .iter()
                    .any(|v| v.material[0] < 0.5 && v.material[1] > 1.);
                assert_eq!(arrow, mode.full());
            }
        }
    }

    #[test]
    fn screen_preferences_survive_reload_and_only_hide_objects_when_embedded() {
        use crate::lyrics::Mode;
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]song"),
            ..Assets::default()
        });
        let old: Style = serde_json::from_str("{}").unwrap();
        assert!(old.dark_screen && !old.hide_objects);
        for mode in [Mode::Screen, Mode::Wall, Mode::Page, Mode::Subtitles] {
            for outside in [false, true] {
                for dark_screen in [true, false] {
                    let style = Style {
                        mode,
                        outside,
                        hide_objects: true,
                        dark_screen,
                        ..old
                    };
                    let stored: Style =
                        serde_json::from_str(&serde_json::to_string(&style).unwrap()).unwrap();
                    assert_eq!(stored.hides_objects(), mode.physical() && !outside);
                    let frame = Frame::new(data.clone(), stored, Pose::of(stored), 1200, 0, 1.6);
                    paint(&frame, [960., 600.], &mut atlas, &mut vertices);
                    let paper = vertices
                        .iter()
                        .filter(|v| v.material[0] < -0.5)
                        .any(|v| v.tint[..3] == SLATE && v.material[2] > 0.5);
                    assert_eq!(paper, dark_screen && mode.physical());
                    if !dark_screen && mode.physical() {
                        assert!(
                            vertices.iter().any(
                                |v| v.material[0] < -0.5 && v.tint[..3] == srgb(theme::SURFACE)
                            )
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn dual_screen_keeps_both_credit_lines_in_the_art_column() {
        use crate::lyrics::Mode;
        let mut atlas = fonts::atlas();
        let mut output = Vec::new();
        let data = Arc::new(Assets {
            title: "A very long track title · いつかまた会う日まで".into(),
            artist: "A musician".into(),
            art: Some(Arc::new(crate::lyrics::TrackArtwork {
                size: [200, 200],
                rgba: Vec::new(),
            })),
            lyrics: LyricsDocument::parse(b"[00:00]line\n[00:00]translation"),
            ..Default::default()
        });
        for aspect in [0.5625, 1.0, 1.78, 2.4] {
            let style = Style {
                mode: Mode::Screen,
                outside: true,
                screen_cover: true,
                ..Style::default()
            };
            let frame = Frame::new(data.clone(), style, Pose::of(style), 1400, 0, aspect);
            let art = frame.cover.unwrap();
            paint(&frame, [1000. * aspect, 1000.], &mut atlas, &mut output);
            let ink = output
                .iter()
                .filter(|v| v.material[0] > 0.5 && v.material[0] < 2.5);
            for colour in [WHITE, SUB] {
                let mut bounds = Rect::NOTHING;
                for v in ink.clone().filter(|v| v.tint[..3] == colour) {
                    let p = pos2(f32::midpoint(1., v.clip[0]), (1. - v.clip[1]) * 0.5);
                    let Some(local) = frame.plane.unproject(p, rect(0., 0., 1., 1.)) else {
                        panic!("glyph outside screen")
                    };
                    if local.x < frame.rows[0].area.left() {
                        bounds.extend_with(local);
                    }
                }
                if frame.screen_album_beside() {
                    let expected_axis = f32::midpoint(art.right() + 0.014, 0.376);
                    assert!(bounds.is_positive() && bounds.left() > art.right());
                    assert!(bounds.right() < frame.rows[0].area.left());
                    assert!((bounds.center().x - expected_axis).abs() < 0.005);
                    assert!(
                        bounds.top() >= art.top() - 0.02 && bounds.bottom() <= art.bottom() + 0.02
                    );
                } else {
                    assert!(bounds.is_positive() && bounds.top() > art.bottom());
                    assert!((bounds.center().x - art.center().x).abs() < 0.005);
                    assert!(bounds.right() < 0.30);
                }
            }
        }
    }
    #[test]
    fn long_mixed_title_wraps_at_a_larger_size_than_the_artist() {
        let mut fonts = fonts::atlas();
        let title = "アンノウン・マザーグース ～FANTASONIC IMMERSIVE～";
        for pixel in [true, false] {
            let name = Credit::layout(&mut fonts, title, pixel, 42., 539.);
            let artist =
                Credit::layout(&mut fonts, "wowaka、初音ミク", pixel, name.em * 0.70, 539.);
            assert!(!name.galley.elided);
            assert_eq!(name.galley.rows.len(), 2);
            assert_eq!(artist.galley.rows.len(), 1);
            assert!(
                name.em > artist.em && name.em >= 30.,
                "{} vs {}",
                name.em,
                artist.em
            );
        }
    }
    #[test]
    fn both_credit_lines_share_the_cover_axis_in_wide_and_tall_frames() {
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for (width, height, lyrics) in [(960., 600.), (600., 960.), (600., 600.)]
            .into_iter()
            .flat_map(|(w, h)| [(w, h, None), (w, h, LyricsDocument::parse(b"[00:00]song"))])
        {
            let data = Arc::new(Assets {
                title: "Long title · 長い曲名 〜 Night Version 〜".into(),
                artist: "歌手名".into(),
                lyrics,
                art: Some(Arc::new(crate::lyrics::TrackArtwork {
                    size: [400, 300],
                    rgba: Vec::new(),
                })),
                ..Assets::default()
            });
            for pixel in [false, true] {
                let style = Style {
                    mode: crate::lyrics::Mode::Page,
                    pixel,
                    arrow: false,
                    ..Style::default()
                };
                let frame = Frame::new(
                    data.clone(),
                    style,
                    Pose::of(style),
                    1000,
                    0,
                    width / height,
                );
                let cover = frame.cover.unwrap();
                paint(&frame, [width, height], &mut atlas, &mut vertices);
                let center = frame.plane.map(cover.center())[0];
                if data.lyrics.is_none() {
                    assert!(center.abs() < 0.001);
                    assert!(frame.rows.is_empty());
                }
                for ink in [DARK, SECONDARY] {
                    let mut bounds = Rect::NOTHING;
                    for v in &vertices {
                        if v.tint[..3] == ink {
                            bounds.extend_with(pos2(v.clip[0], v.clip[1]));
                        }
                    }
                    assert!(bounds.is_positive());
                    assert!(
                        (bounds.center().x - center).abs() * width * 0.5 <= 1.,
                        "{bounds:?} vs {center}"
                    );
                    assert!(bounds.bottom() <= frame.plane.map(cover.left_bottom())[1]);
                }
            }
        }
    }
    #[test]
    fn page_centres_each_unaccompanied_line_and_uses_the_same_face_for_credits() {
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for art in [false, true] {
            for show in [false, true] {
                let data = Arc::new(Assets {
                    title: "A night".into(),
                    artist: "歌手".into(),
                    lyrics: LyricsDocument::parse("[00:00]晴天\n[00:00]blue sky".as_bytes()),
                    art: art.then(|| {
                        Arc::new(crate::lyrics::TrackArtwork {
                            size: [1, 1],
                            rgba: vec![255; 4],
                        })
                    }),
                    ..Default::default()
                });
                let style = Style {
                    mode: crate::lyrics::Mode::Page,
                    cover: show,
                    arrow: false,
                    ..Default::default()
                };
                let frame = Frame::new(data, style, Pose::of(style), 800, 0, 1.6);
                paint(&frame, [960., 600.], &mut atlas, &mut vertices);
                let glyphs = vertices
                    .iter()
                    .filter(|v| v.material[0] > 0.5 && v.material[0] < 2.5)
                    .collect::<Vec<_>>();
                assert!(glyphs.iter().all(|v| v.material[0] < 1.5));
                if art && show {
                    assert!(glyphs.iter().any(|v| v.clip[0] < -0.38));
                } else {
                    for text in [srgb(theme::ACCENT), SECONDARY] {
                        let mut bounds = Rect::NOTHING;
                        for v in glyphs.iter().filter(|v| v.tint[..3] == text) {
                            bounds.extend_with(pos2(v.clip[0], v.clip[1]));
                        }
                        assert!(
                            bounds.is_positive() && bounds.center().x.abs() < 0.012,
                            "{bounds:?}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn effects_are_independent_of_prior_frames_and_atlas_placement() {
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(
                "[00:01]前奏\n[00:03]日[00:04]本語[00:05]\n[00:06]一二三".as_bytes(),
            ),
            ..Default::default()
        });
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        let mut picture = |style, ms| {
            let f = Frame::new(data.clone(), style, Pose::of(style), ms, 0, 16. / 9.);
            paint(&f, [1920., 1080.], &mut atlas, &mut vertices);
            vertices
                .iter()
                .map(|v| (v.clip, v.material, v.pattern))
                .collect::<Vec<_>>()
        };
        for pixel in [true, false] {
            for effect in [
                Effect::Cut,
                Effect::Type,
                Effect::Wipe,
                Effect::Glitch,
                Effect::Dissolve,
                Effect::Slide,
            ] {
                let style = Style {
                    pixel,
                    effect,
                    ..Default::default()
                };
                let expected = picture(style, 3150);
                assert!(expected.len() > 6, "{effect:?}");
                let _ = picture(style, 6820);
                let _ = picture(style, 1200);
                assert_eq!(expected, picture(style, 3150));
            }
        }
    }

    #[test]
    fn floating_shell_extrudes_with_thickness_and_shades_bevel_faces() {
        use crate::lyrics::Mode;
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]sample"),
            ..Default::default()
        });
        let mut atlas = fonts::atlas();
        let mut thin = Vec::new();
        let mut thick = Vec::new();
        for (depth, out) in [(1.0, &mut thin), (5.0, &mut thick)] {
            let style = Style {
                mode: Mode::Wall,
                outside: true,
                depths: [3.0, depth],
                ..Default::default()
            };
            let f = Frame::new(data.clone(), style, Pose::of(style), 500, 0, 16. / 9.);
            paint(&f, [1280., 720.], &mut atlas, out);
        }
        let lowest = |vs: &[Vertex]| {
            vs.iter()
                .filter(|v| v.material[0] == 0. && v.tint[3] > 0.9)
                .map(|v| v.clip[1])
                .fold(f32::INFINITY, f32::min)
        };
        let rightmost = |vs: &[Vertex]| {
            vs.iter()
                .filter(|v| v.material[0] == 0. && v.tint[3] > 0.9)
                .map(|v| v.clip[0])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        assert!(lowest(&thick) < lowest(&thin));
        assert!(rightmost(&thick) > rightmost(&thin));
        assert!(thin.iter().any(|v| v.material[0] == 0. && v.tint[3] < 0.2));
    }

    #[test]
    fn side_by_side_dual_screen_wraps_long_titles_without_premature_ellipsis() {
        let mut fonts = fonts::atlas();
        let title = "Hortus Regis Alti ~FANTASONIC IMMERSIVE~";
        for pixel in [true, false] {
            let credit = Credit::layout_rows(&mut fonts, title, pixel, 24., 180., 3);
            assert!(
                !credit.galley.elided,
                "pixel={pixel}: title unexpectedly elided at {} rows",
                credit.galley.rows.len()
            );
            assert!(credit.galley.rows.len() <= 3);
        }
    }
}
