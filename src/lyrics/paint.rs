//! Batch the cover, dot-grid marker and glyphs using one perspective-correct
//! projection. Only a glyph atlas delta is uploaded as the active line moves.
#![allow(
    clippy::cast_precision_loss,
    reason = "glyph advances and bounded glyph indices use screen units"
)]
use super::{
    Effect, Lift, Translation, fonts,
    layout::{ALBUM_HEADER, FloatingShell, Frame, Plane, Row, contain, ease, mix, rect},
};
use crate::theme;
use eframe::egui::{
    Color32, Galley, Pos2, Rect, Vec2, epaint::text::Fonts, pos2, text::LayoutJob, vec2,
};
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Debug)]
pub struct Vertex {
    pub clip: [f32; 4],
    uv: [f32; 2],
    tint: [f32; 4],
    material: [f32; 4],
    pattern: [f32; 2],
    /// Uncropped glyph texel bounds `[min_x, min_y, max_x, max_y]` in atlas space,
    /// used by the fragment shader's anisotropic minification filter to prevent
    /// bleeding across neighbouring glyphs.
    bounds: [f32; 4],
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
// A cover's window cut into slate: the line around it, the strip inside the
// line, and the four faces of the cut from the top clockwise, lit from above.
const MOUNT_LINE: [f32; 3] = [0.518, 0.467, 0.404];
const MOUNT_STRIP: [f32; 3] = [0.282, 0.251, 0.220];
const MOUNT_CUT: [[f32; 3]; 4] = [
    [0.439, 0.396, 0.345],
    [0.839, 0.796, 0.729],
    [0.933, 0.902, 0.847],
    [0.620, 0.569, 0.502],
];

fn srgb(colour: Color32) -> [f32; 3] {
    let [r, g, b, _] = colour.to_normalized_gamma_f32();
    [r, g, b]
}

fn corners(r: Rect) -> [Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

fn shade(colour: [f32; 3], tone: f32) -> [f32; 3] {
    colour.map(|v| (v * tone).clamp(0., 1.))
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

/// Resolve line wrapping and the artist size before positioning the group.
/// The picture includes its mount when computing the two outer margins.
struct CreditBlock {
    title: Credit,
    artist: Credit,
    gap: f32,
    axis: f32,
    fit: f32,
    y: f32,
    shift: f32,
}

impl CreditBlock {
    fn layout(frame: &Frame, picture: Rect, units: Vec2, fonts: &mut Fonts, beside: bool) -> Self {
        let cover = frame.mount(picture)[0];
        let pixel = frame.style.pixel;
        let (axis, column, limit, top, bottom) = if beside {
            let left = cover.right() + 0.014;
            let right = frame
                .rows
                .first()
                .map_or(0.376, |r| (r.area.left() - 0.014).min(0.376));
            (
                f32::midpoint(left, right),
                (right - left).max(0.01),
                0.145,
                cover.top(),
                cover.bottom(),
            )
        } else if frame.assets.lyrics.is_none() {
            (cover.center().x, 0.84, 0.09, cover.bottom() + 0.025, 0.96)
        } else if frame.album_plane.is_some() {
            (cover.center().x, 0.64, 0.062, cover.bottom() + 0.025, 0.96)
        } else {
            let full = if frame.compact_album() {
                frame.pose.full
            } else {
                1.
            };
            let above = frame.cover_above();
            let column = mix(mix(0.28, 0.305, full), 0.90, above);
            (
                cover.center().x,
                column.min(2. * (cover.center().x - 0.01)),
                mix(mix(0.091, 0.041, full), 0.028, above),
                cover.bottom() + mix(0.025, 0.012, above),
                mix(0.97, 0.326, above),
            )
        };
        let width = units.x * column;
        let width_ratio = if beside { 0.105 } else { 0.078 };
        let nominal = (width * width_ratio).min(units.y * limit);
        let title_rows = if beside { 3 } else { 2 };
        let title = Credit::layout_rows(
            fonts,
            &frame.assets.title,
            pixel,
            nominal,
            width,
            title_rows,
        );
        let artist_em = (title.em * 0.70).max(title.em.min(12.));
        let artist = Credit::layout(fonts, &frame.assets.artist, pixel, artist_em, width);
        let gap = if title.height() > 0. && artist.height() > 0. {
            title.em * 0.38
        } else {
            0.
        };
        let total = title.height() + gap + artist.height();
        // The album owns a column on a wide page, or the band above the
        // list on a narrow page. Without lyrics it owns the entire page.
        let page = if beside || frame.album_plane.is_some() {
            0.
        } else {
            frame.pose.page * (1. - frame.side_credit_amount())
        };
        let region = if frame.assets.lyrics.is_some() {
            mix(1., ALBUM_HEADER, frame.cover_above())
        } else {
            1.
        };
        let separation = if total > 0. { top - cover.bottom() } else { 0. };
        let room = region - cover.height() - separation - 0.04;
        let available = mix(bottom - top, room, page).max(0.) * units.y;
        let prepared = frame.page_credit_fit.filter(|_| !beside);
        let fit = prepared.unwrap_or_else(|| (available / total.max(1.)).min(1.));
        let group = cover.height() + separation + total * fit / units.y;
        let shift = if prepared.is_some() {
            0.
        } else {
            ((region - group) * 0.5 - cover.top()) * page
        };
        let y = if beside {
            cover.center().y * units.y - total * fit * 0.5
        } else {
            (top + shift) * units.y
        };
        Self {
            title,
            artist,
            gap,
            axis,
            fit,
            y,
            shift,
        }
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
    fn quad(
        &mut self,
        area: Rect,
        uv: Rect,
        colour: [f32; 3],
        kind: f32,
        mask: f32,
        bounds: [f32; 4],
    ) {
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
                bounds,
            });
        }
    }
    fn solid(&mut self, r: Rect, colour: [f32; 3]) {
        self.quad(r, Rect::ZERO, colour, 0., 1., [0.; 4]);
    }
    fn poly(&mut self, corners: [Pos2; 4], colour: [f32; 3], alpha: f32) {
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
                bounds: [0.; 4],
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
                bounds: [0.; 4],
            });
        }
    }
    /// The window a cover is set into, cut out of the display's own surface,
    /// and the line around it. The player's column does the same on paper
    /// (`app::mount`).
    fn mount(&mut self, frame: &Frame, picture: Rect, dark: bool) {
        let (ink, plain, faces) = if dark {
            (MOUNT_LINE, MOUNT_STRIP, MOUNT_CUT)
        } else {
            (
                srgb(theme::MUTED),
                srgb(theme::PANEL),
                theme::BOARD_CUT.map(srgb),
            )
        };
        let [line, strip, cut] = frame.mount(picture).map(corners);
        for (outer, inner, tones) in [
            (line, strip, [ink; 4]),
            (strip, cut, [plain; 4]),
            (cut, corners(picture), faces),
        ] {
            for (i, tone) in tones.into_iter().enumerate() {
                let next = (i + 1) % 4;
                self.poly([outer[i], outer[next], inner[next], inner[i]], tone, 1.);
            }
        }
    }
    fn cover(&mut self, r: Rect) {
        self.quad(r, rect(0., 0., 1., 1.), [1.; 3], 3., 1., [0.; 4]);
    }
    fn wall_album(&mut self, frame: &Frame, plane: Plane, cover: Rect, height: f32) {
        let dark = frame.style.dark_screen;
        let mut wall = Batch {
            plane,
            vertices: self.vertices,
            fonts: self.fonts,
            units: vec2(1440., 1440. / plane.aspect),
            alpha: frame
                .art_mix
                .map_or_else(|| frame.pose.subtitle(), |a| a.wall)
                * frame.wall_opacity,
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
        let (primary, secondary) = if dark {
            (WHITE, SUB)
        } else {
            (DARK, SECONDARY)
        };
        wall.album(frame, cover, dark, primary, secondary);
    }

    fn album(&mut self, frame: &Frame, picture: Rect, dark: bool, base: [f32; 3], sub: [f32; 3]) {
        let side = frame.side_credit_amount();
        let below =
            (side < 1.).then(|| CreditBlock::layout(frame, picture, self.units, self.fonts, false));
        let shift = below.as_ref().map_or(0., |block| block.shift);
        let picture = picture.translate(vec2(0., shift));
        self.light = frame.lights[0];
        self.mount(frame, picture, dark);
        if frame.album_plane.is_none() {
            self.album_divider(frame, dark);
        }
        self.light = frame.lights[1];
        self.cover(picture);
        // Crossfade in the two separate slots instead of moving the text
        // across the artwork during a change of display.
        let alpha = self.alpha;
        if let Some(block) = below {
            self.alpha = alpha * (1. - side);
            self.credit_block(frame, block, base, sub);
        }
        if side > 0. {
            self.alpha = alpha * side;
            let beside = CreditBlock::layout(frame, picture, self.units, self.fonts, true);
            self.credit_block(frame, beside, base, sub);
        }
        self.alpha = alpha;
    }
    fn credit_block(&mut self, frame: &Frame, block: CreditBlock, base: [f32; 3], sub: [f32; 3]) {
        let CreditBlock {
            title,
            artist,
            gap,
            axis,
            fit,
            mut y,
            ..
        } = block;
        let pixel = frame.style.pixel;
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
                    let glyph_bounds = [
                        f32::from(uv.min[0]),
                        f32::from(uv.min[1]),
                        f32::from(uv.max[0]),
                        f32::from(uv.max[1]),
                    ];
                    self.quad(
                        area,
                        texels,
                        colour,
                        if pixel { 1. } else { 2. },
                        1.,
                        glyph_bounds,
                    );
                }
            }
            y += (credit.height() + gap) * fit;
        }
    }
    fn album_divider(&mut self, frame: &Frame, dark: bool) {
        let Some(row) = frame.rows.first() else {
            return;
        };
        if self.plane.aspect < 1.12 {
            return;
        }
        let side = frame.side_credit_amount();
        let (x, y, opacity) = if side > 0. {
            (0.388, 0.14, side)
        } else {
            (0.340, 0.11, ease((frame.pose.full - 0.9) / 0.1))
        };
        let width = (1. / self.units.x.max(1.)).max(0.0012);
        // All rows share a left edge. Fade the line in only once the moving
        // lyric column has cleared the full width of the divider.
        let clearance = ease((row.area.left() - x - width) / 0.03);
        let colour = if dark {
            [0.32, 0.29, 0.26]
        } else {
            [0.86, 0.82, 0.76]
        };
        self.poly(
            corners(rect(x, y, width, 1. - 2. * y)),
            colour,
            opacity * clearance,
        );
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
        if frame.pose.floating() <= 0. {
            return;
        }
        let shell = FloatingShell::new(frame.pose, self.plane.aspect, frame.style.depths[1]);
        let (trim, reveal) = if frame.style.dark_screen {
            ([0.478, 0.431, 0.376], [0.165, 0.145, 0.125])
        } else {
            ([0.525, 0.471, 0.400], [0.295, 0.255, 0.215])
        };
        for (area, alpha) in shell.shadows {
            self.poly(corners(area), [0.14, 0.11, 0.08], alpha);
        }

        let front = corners(shell.outer);
        let rear = corners(shell.outer.translate(shell.shift));
        self.poly(
            [front[3], front[2], rear[2], rear[3]],
            shade(trim, 0.54),
            1.,
        );
        self.poly(
            [front[1], rear[1], rear[2], front[2]],
            shade(trim, 0.72),
            1.,
        );
        let dx = vec2(shell.seam.x, 0.);
        let dy = vec2(0., shell.seam.y);
        self.poly(
            [front[2] - dx, front[2] + dy, rear[2] + dy, rear[2] - dx],
            shade(trim, 0.40),
            0.85,
        );

        // Top, right, bottom, left. The inset reverses the rim lighting.
        self.bevel(shell.outer, shell.inner, trim, [1.12, 0.90, 0.82, 1.04]);
        self.bevel(
            shell.inner,
            rect(0., 0., 1., 1.),
            reveal,
            [0.72, 1.12, 1.32, 0.88],
        );
    }

    fn bevel(&mut self, outer: Rect, inner: Rect, colour: [f32; 3], tones: [f32; 4]) {
        let outer = corners(outer);
        let inner = corners(inner);
        for (i, tone) in tones.into_iter().enumerate() {
            let j = (i + 1) % 4;
            self.poly(
                [outer[i], outer[j], inner[j], inner[i]],
                shade(colour, tone),
                1.,
            );
        }
    }
    fn marker(&mut self, area: Rect, colour: [f32; 3], clip: Rect) {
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
                )
                .intersect(clip),
                colour,
            );
        }
    }

    /// Fit the painted glyphs as well as their advances. Side bearings and
    /// snapping can otherwise lose the first or last column of a long line.
    fn fit_text(&self, frame: &Frame, area: Rect, galley: &Galley, font_size: f32) -> (Pos2, Vec2) {
        let style = frame.style;
        let ink = if galley.mesh_bounds.is_positive() {
            galley.mesh_bounds
        } else {
            galley.rect
        };
        let units = self.units;
        let ideal = (area.width() * units.x / galley.size().x.max(ink.width()).max(1.))
            .min(area.height() * units.y / (font_size * 1.25).max(ink.height()));
        let scale = if style.pixel && ideal >= 1. {
            (ideal + 0.001).floor().min(ideal)
        } else {
            ideal
        };
        let unit = vec2(scale / units.x, scale / units.y);
        let centred = if style.display_cover() && frame.assets.art.is_some() {
            1. - frame.pose.full
                * (1. - frame.cover_above())
                * frame.art_mix.map_or(1., |a| a.layout)
        } else {
            1.
        };
        let x = mix(
            area.left(),
            area.center().x - ink.center().x * unit.x,
            centred,
        );
        let y = area.center().y - galley.size().y * unit.y * 0.5;
        let min = area.min - ink.min.to_vec2() * unit;
        let max = area.max - ink.max.to_vec2() * unit;
        let align = |value: f32, axis: f32, lo: f32, hi: f32| {
            if style.pixel {
                let (a, b) = ((lo * axis).ceil(), (hi * axis).floor());
                if a <= b {
                    return (value * axis).round().clamp(a, b) / axis;
                }
            }
            value.max(lo).min(hi)
        };
        let origin = pos2(
            align(x, units.x, min.x, max.x),
            align(y, units.y, min.y, max.y),
        );
        (origin, unit)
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
        let (origin, unit) = self.fit_text(frame, row.area, &galley, font_size);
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
            .intersect(frame.list_clip());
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
        // Without words to light one by one the whole line has the highlight.
        // So does a line that is over, and it cools down from there.
        let warmth = if primary && spans.is_empty() {
            row.lit
        } else {
            0.
        };
        let cool = if primary { base } else { sub };
        let plain = (
            std::array::from_fn(|i| cool[i] * (1. - warmth) + highlight[i] * warmth),
            frame.lights[0] * (1. - warmth) + frame.lights[2] * warmth,
        );
        self.alpha = row.alpha * frame.display_alpha();
        if row.lit > 0. && primary && style.arrow && full > 0. {
            self.light = frame.lights[2];
            self.alpha *= full * row.lit;
            let mut marker = row.area;
            marker.min.x = origin.x;
            self.marker(marker, highlight, frame.list_clip());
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
            for (r, (ink, light)) in [
                (
                    Rect::from_min_max(crop.min, pos2(split.min(crop.right()), crop.bottom())),
                    (highlight, frame.lights[2]),
                ),
                (
                    Rect::from_min_max(pos2(split.max(crop.left()), crop.top()), crop.max),
                    plain,
                ),
            ] {
                if !r.is_positive() {
                    continue;
                }
                self.light = light;
                let texels =
                    Rect::from_min_size(start + (r.min - bounds.min) / unit, r.size() / unit);
                let glyph_bounds = [
                    f32::from(uv.min[0]),
                    f32::from(uv.min[1]),
                    f32::from(uv.max[0]),
                    f32::from(uv.max[1]),
                ];
                self.quad(
                    r,
                    texels,
                    ink,
                    if pixel { 1. } else { 2. },
                    mask,
                    glyph_bounds,
                );
            }
        }
    }
}

fn display_units(frame: &Frame, viewport_height: f32) -> Vec2 {
    let plane = frame.plane;
    let top = plane.corners[0];
    let bottom = plane.corners[2];
    let h = ((bottom[1] / bottom[3] - top[1] / top[3]).abs() * viewport_height * 0.5).max(1.);
    let h = mix(h, (1440. / plane.aspect).max(240.), frame.pose.inset());
    vec2(h * plane.aspect, h)
}

/// Use the same type, wrapping and physical pixels for the zoom target
/// as for the rendered page. Export can do this directly in the paint pass.
pub fn place_page_album(frame: &mut Frame, viewport_height: f32, fonts: &mut Option<Fonts>) {
    let Some(picture) = frame.cover else { return };
    if frame.pose.page <= 0. || frame.album_plane.is_some() || frame.side_credit_amount() >= 1. {
        return;
    }
    let fonts = fonts.get_or_insert_with(fonts::atlas);
    fonts.begin_pass(fonts::options());
    let units = display_units(frame, viewport_height);
    let block = CreditBlock::layout(frame, picture, units, fonts, false);
    frame.cover = Some(picture.translate(vec2(0., block.shift)));
    frame.page_credit_fit = Some(block.fit);
}

pub fn paint(frame: &Frame, viewport: [f32; 2], fonts: &mut Fonts, vertices: &mut Vec<Vertex>) {
    vertices.clear();
    fonts.begin_pass(fonts::options());
    let plane = frame.plane;
    let viewport_height = viewport[1];
    let mut batch = Batch {
        plane,
        vertices,
        fonts,
        units: display_units(frame, viewport_height),
        alpha: frame.display_alpha(),
        clip_bottom: 0.,
        light: frame.lights[0],
        pattern_offset: Vec2::ZERO,
        resting_ink: Rect::NOTHING,
    };
    if let Some(card) = frame.video_card {
        batch.video_card(card, viewport);
    }
    if let Some(plane) = frame.fading_wall {
        let mut wall = frame.clone();
        wall.mount_album(plane);
        if let Some(cover) = wall.cover {
            batch.wall_album(&wall, plane, cover, viewport_height);
        }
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
            batch.alpha = frame
                .art_mix
                .map_or_else(|| frame.cover_amount(), |a| a.layout)
                * frame.display_alpha();
            batch.album(frame, r, dark, base, sub);
        }
        if let Some(index) = frame.hovered
            && let Some(bounds) = frame
                .rows
                .iter()
                .filter(|row| row.index == index && !row.outgoing && row.alpha > 0.2)
                .map(|row| row.area)
                .reduce(Rect::union)
        {
            // Paint on the display plane so the highlight tracks the wall
            // through perspective, including the translation below the line.
            batch.alpha = frame.display_alpha() * if dark { 0.22 } else { 0.13 };
            batch.solid(
                bounds.expand(0.008).intersect(frame.list_clip()),
                srgb(theme::ACCENT),
            );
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
        batch.alpha = frame.art_mix.map_or(1., |a| a.badge);
        batch.cover(contain(art.size, r, frame.aspect));
    }
    if frame.art_mix.is_some_and(|a| {
        [a.layout, a.wall, a.badge]
            .into_iter()
            .filter(|v| *v > 0.)
            .count()
            > 1
    }) {
        move_artwork(vertices);
    }
}

/// A cover may be moving between a projected wall, a lyric page and a
/// flat badge. Blend the actual laid-out corners (including credit shifts)
/// instead of painting multiple translucent copies of the same artwork.
/// Normalize each homogeneous quad by one W, preserving its perspective.
fn move_artwork(vertices: &mut [Vertex]) {
    let (quads, _) = vertices.as_chunks_mut::<6>();
    let mut total = 0.;
    let mut destination = None;
    let mut position = [[0.; 4]; 6];
    for (i, q) in quads.iter_mut().enumerate() {
        if q[0].material[0].to_bits() != 3f32.to_bits() || q[0].tint[3] <= 0. {
            continue;
        }
        let w = f32::midpoint(q[0].clip[3], q[2].clip[3]);
        if w <= 0.001 {
            continue;
        }
        let weight = q[0].tint[3];
        for (out, vertex) in position.iter_mut().zip(q.iter_mut()) {
            for (x, y) in out.iter_mut().zip(vertex.clip) {
                *x += y * (weight / w);
            }
            vertex.tint[3] = 0.;
        }
        total += weight;
        destination = Some(i);
    }
    if let Some(i) = destination {
        for (v, clip) in quads[i].iter_mut().zip(position) {
            v.clip = clip.map(|n| n / total);
            v.tint[3] = total.min(1.);
            v.material[3] = 0.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, LyricsDocument, Style, layout::Pose};
    use std::sync::Arc;
    #[test]
    fn moving_cover_uses_one_quad_and_normalizes_perspective_depth() {
        let make = |x: f32, w: f32, a: f32| Vertex {
            clip: [x * w, 0., 0., w],
            tint: [1., 1., 1., a],
            material: [3., 1., 0., 0.],
            uv: [0.; 2],
            pattern: [0.; 2],
            bounds: [0.; 4],
        };
        let mut data = vec![make(-0.5, 7., 0.75); 6];
        data.extend([make(0.5, 1., 0.25); 6]);
        move_artwork(&mut data);
        assert!(data[..6].iter().all(|v| v.tint[3] <= 0.));
        for v in &data[6..] {
            assert!((v.clip[0] / v.clip[3] + 0.25).abs() < 1e-6);
            assert!((v.tint[3] - 1.).abs() < 1e-6);
        }
    }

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
    fn ttml_with_translation_and_syllable_times_matches_lrc_after_random_seeks() {
        let documents = [
            "[00:01]<00:01.250>左<00:02>转<00:03>\n[00:01]Turn left",
            r#"<tt><body><p begin="1s" end="3s"><span begin="250ms" end="1s">左</span><span begin="1s" end="2s">转</span><span role="x-translation">Turn left</span></p></body></tt>"#,
        ].map(|text| Arc::new(Assets {
            lyrics: Some(LyricsDocument::parse(text.as_bytes()).unwrap()),
            ..Default::default()
        }));
        let mut atlas = fonts::atlas();
        for mode in [crate::lyrics::Mode::Subtitles, crate::lyrics::Mode::Page] {
            let style = Style {
                mode,
                effect: Effect::Cut,
                ..Style::default()
            };
            for ms in [2725, 1200, 1999, 2000, 1500, 3000] {
                let [legacy, ttml] = documents.each_ref().map(|assets| {
                    let mut frame = Frame::new(assets.clone(), style, Pose::of(style), ms, 0, 1.6);
                    frame.lights[2] = 2.;
                    let mut vertices = Vec::new();
                    paint(&frame, [960., 600.], &mut atlas, &mut vertices);
                    bytemuck::cast_slice::<_, u8>(&vertices).to_vec()
                });
                if ms < 3000 {
                    assert!(!ttml.is_empty());
                }
                assert!(legacy == ttml, "{mode:?} at {ms} ms");
            }
        }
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
    fn a_line_that_is_over_cools_down_in_ink_light_and_arrow() {
        use crate::lyrics::Mode;
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for (karaoke, line) in [
            (true, "[00:00]o[00:00.500]o[00:01]"),
            (false, "[00:00]oo[00:01]"),
        ] {
            let song = Arc::new(Assets {
                lyrics: LyricsDocument::parse(format!("{line}\n[00:09]next").as_bytes()),
                ..Default::default()
            });
            let style = Style {
                mode: Mode::Page,
                karaoke,
                ..Default::default()
            };
            // The last glyph's ink with its opacity and light, and the arrow's
            // opacity if there is one.
            let mut look = |ms| {
                let mut frame = Frame::new(song.clone(), style, Pose::of(style), ms, 0, 1.6);
                frame.lights[2] = 2.;
                frame.rows.retain(|r| r.index == 0);
                paint(&frame, [960., 600.], &mut atlas, &mut vertices);
                let last = |kind: f32| {
                    let is = |v: &&Vertex| (v.material[0] - kind).abs() < 0.1;
                    vertices.iter().rfind(is)
                };
                let ink = last(1.).unwrap();
                let [r, g, b, a] = ink.tint;
                [
                    r,
                    g,
                    b,
                    a,
                    ink.material[1],
                    last(0.).map_or(0., |arrow| arrow.tint[3]),
                ]
            };
            let accent = srgb(theme::ACCENT);
            let half = std::array::from_fn(|i| f32::midpoint(DARK[i], accent[i]));
            for (ms, [r, g, b], a, light, arrow) in [
                (999, accent, 1., 2., 1.),
                (1_000, accent, 1., 2., 1.),
                (1_225, half, 0.88, 1.5, 0.44),
                (1_450, DARK, 0.76, 1., 0.),
            ] {
                let (seen, expected) = (look(ms), [r, g, b, a, light, arrow]);
                let near = seen
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() < 0.001);
                assert!(near, "{ms} {karaoke}: {seen:?} {expected:?}");
            }
        }
    }

    #[test]
    fn long_lines_keep_every_glyph_even_when_the_origin_snaps_to_pixels() {
        use crate::lyrics::{Mode, TrackArtwork};
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for text in [
            "jazz / café / fjord / 2026 — 異なる文字と小さな句読点。",
            "《雨の街》　暖黄的窗光 / quiet windows / jiffy",
        ] {
            let song = Arc::new(Assets {
                lyrics: LyricsDocument::parse(text.as_bytes()),
                art: Some(Arc::new(TrackArtwork {
                    size: [1, 1],
                    rgba: vec![255; 4],
                })),
                ..Default::default()
            });
            for (mode, width, height) in [
                (Mode::Page, 439., 680.),
                (Mode::Page, 1037., 649.),
                (Mode::Wall, 1097., 615.),
            ] {
                for pixel in [true, false] {
                    for cover in [true, false] {
                        let style = Style {
                            mode,
                            cover,
                            pixel,
                            arrow: false,
                            ..Default::default()
                        };
                        let frame =
                            Frame::new(song.clone(), style, Pose::of(style), 0, 0, width / height);
                        paint(&frame, [width, height], &mut atlas, &mut vertices);
                        // A clipped glyph samples only part of its atlas rectangle.
                        let (quads, tail) = vertices.as_chunks::<6>();
                        assert!(tail.is_empty());
                        let mut quads = quads
                            .iter()
                            .filter(|q| (0.5..2.5).contains(&q[0].material[0]));
                        let galley = atlas.with_pixels_per_point(1.).layout_no_wrap(
                            text.into(),
                            fonts::face(pixel, fonts::japanese(text)),
                            Color32::WHITE,
                        );
                        for glyph in &galley.rows[0].row.glyphs {
                            let uv = glyph.uv_rect;
                            if uv.is_nothing() {
                                continue;
                            }
                            let quad = quads.next().unwrap();
                            for (corner, expected) in [(0, uv.min), (2, uv.max)] {
                                let actual = quad[corner].uv;
                                assert!(
                                    actual
                                        .into_iter()
                                        .zip(expected)
                                        .all(|(a, b)| (a - f32::from(b)).abs() < 0.01),
                                    "{mode:?} {pixel} {cover}: {actual:?} vs {expected:?}"
                                );
                            }
                        }
                        assert!(quads.next().is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn lines_leaving_a_narrow_page_never_run_into_the_cover_above_them() {
        use crate::lyrics::{Mode, TrackArtwork};
        // A burst of short lines carries an arrow past the top while lit.
        let lyrics = (0..9)
            .map(|i| 60 * i)
            .chain((1..9).map(|i| 2000 * i))
            .map(|ms| {
                let stamp = format!("[00:{:02}.{:03}]", ms / 1000, ms % 1000);
                format!("{stamp}line {ms}\n{stamp}Zeile {ms}\n")
            })
            .collect::<Vec<_>>()
            .concat();
        let song = Arc::new(Assets {
            title: "A long title for the narrow page".into(),
            artist: "Artist".into(),
            lyrics: LyricsDocument::parse(lyrics.as_bytes()),
            art: Some(Arc::new(TrackArtwork {
                size: [300, 300],
                rgba: Vec::new(),
            })),
            ..Default::default()
        });
        let style = Style {
            mode: Mode::Page,
            ..Default::default()
        };
        let mut atlas = fonts::atlas();
        let (mut whole, mut bare) = (Vec::new(), Vec::new());
        let canvas = rect(0., 0., 600., 1000.);
        for ms in (0..700).chain(8_000..8_500).step_by(5) {
            let mut frame = Frame::new(song.clone(), style, Pose::of(style), ms, 0, 0.6);
            let below = frame.list_clip().top();
            assert!(
                frame
                    .rows
                    .iter()
                    .all(|r| frame.list_clip().contains_rect(r.area))
            );
            frame.hovered = frame.rows.iter().find(|r| r.alpha > 0.2).map(|r| r.index);
            let y = below * canvas.height() - 1.;
            assert_eq!(frame.hit(pos2(canvas.center().x, y), canvas), None);
            paint(&frame, [600., 1000.], &mut atlas, &mut whole);
            frame.rows.clear();
            paint(&frame, [600., 1000.], &mut atlas, &mut bare);
            assert!((0.3..0.4).contains(&below) && whole.len() > bare.len());
            for v in &whole[bare.len()..] {
                assert!(
                    (1. - v.clip[1]) * 0.5 >= below - 0.0001,
                    "{ms}: {:?}",
                    v.clip
                );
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
        for aspect in [0.28, 0.5625, 1.0, 1.78, 2.4] {
            let style = Style {
                mode: Mode::Screen,
                outside: true,
                screen_cover: true,
                ..Style::default()
            };
            let frame = Frame::new(data.clone(), style, Pose::of(style), 1400, 0, aspect);
            let art = frame.mount(frame.cover.unwrap())[0];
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
                if frame.side_credit_amount() > 0. {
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
    fn album_song() -> Arc<Assets> {
        Arc::new(Assets {
            title: "Title".into(),
            artist: "Artist".into(),
            art: Some(Arc::new(crate::lyrics::TrackArtwork {
                size: [800, 800],
                rgba: Vec::new(),
            })),
            lyrics: LyricsDocument::parse(
                "[00:00]这是一行歌词用来检查布局切换时的分隔线".as_bytes(),
            ),
            ..Default::default()
        })
    }

    fn page_transition(style: Style, full: f32) -> Pose {
        Pose {
            full,
            page: full,
            physical: 1. - full,
            ..Pose::of(style)
        }
    }

    #[test]
    fn album_credits_crossfade_in_both_directions_without_moving_onto_the_cover() {
        use crate::lyrics::Mode;
        let data = album_song();
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for mode in [Mode::Screen, Mode::Wall] {
            let style = Style {
                mode,
                outside: true,
                screen_cover: true,
                ..Default::default()
            };
            for full in [0.4999, 0.5001] {
                let pose = Pose {
                    full,
                    ..Pose::of(style)
                };
                let mut frame = Frame::new(data.clone(), style, pose, 1000, 0, 16. / 9.);
                let (canvas, _) = frame.fit_player(rect(0., 0., 1318., 758.), 19., 0);
                let cover = frame.mount(frame.cover.unwrap())[0];
                assert!(frame.cover_amount() >= 1.);
                paint(&frame, canvas.size().into(), &mut atlas, &mut vertices);
                for ink in [WHITE, SUB] {
                    let mut below = 0_f32;
                    let mut beside = 0_f32;
                    for v in vertices.iter().filter(|v| v.tint[..3] == ink) {
                        let p = pos2(f32::midpoint(1., v.clip[0]), (1. - v.clip[1]) * 0.5);
                        let local = frame.plane.unproject(p, rect(0., 0., 1., 1.)).unwrap();
                        if local.y > cover.bottom() {
                            below = below.max(v.tint[3]);
                        } else {
                            assert!(local.x > cover.right() && local.x < frame.rows[0].area.left());
                            beside = beside.max(v.tint[3]);
                        }
                    }
                    assert!((below - 0.5).abs() < 0.01, "{mode:?} {full} below={below}");
                    assert!(
                        (beside - 0.5).abs() < 0.01,
                        "{mode:?} {full} beside={beside}"
                    );
                }
            }
        }
    }

    #[test]
    fn compact_credits_reach_the_portrait_page_header_continuously() {
        use crate::lyrics::Mode;
        let data = album_song();
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for mode in [Mode::Screen, Mode::Page] {
            let style = Style {
                mode,
                outside: true,
                screen_cover: true,
                dark_screen: false,
                ..Default::default()
            };
            let mut last: Option<Rect> = None;
            for step in 0..=100_u16 {
                let full = f32::from(step) / 100.;
                let pose = page_transition(style, full);
                let frame = Frame::new(data.clone(), style, pose, 1000, 0, 9. / 16.);
                let art = frame.cover.unwrap();
                if let Some(previous) = last {
                    assert!(
                        previous.center().distance(art.center()) < 0.055,
                        "{mode:?} step={step}"
                    );
                }
                last = Some(art);
                if step >= 99 {
                    paint(&frame, [1080., 1920.], &mut atlas, &mut vertices);
                    let mut bounds = Rect::NOTHING;
                    for v in vertices
                        .iter()
                        .filter(|v| v.tint[..3] == DARK || v.tint[..3] == SECONDARY)
                    {
                        bounds.extend_with(pos2(v.clip[0], v.clip[1]));
                    }
                    assert!(bounds.is_positive() && bounds.center().x.abs() < 0.01);
                    assert!(bounds.min.y > frame.plane.map(frame.rows[0].area.left_top())[1]);
                }
            }
        }
    }

    #[test]
    fn album_divider_clears_the_lyric_column_throughout_page_transitions() {
        use crate::lyrics::Mode;
        let data = album_song();
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for screen_cover in [false, true] {
            let style = Style {
                mode: Mode::Page,
                outside: true,
                dark_screen: false,
                screen_cover,
                ..Default::default()
            };
            for step in 0..=100_u16 {
                let full = f32::from(step) / 100.;
                let pose = page_transition(style, full);
                let frame = Frame::new(data.clone(), style, pose, 1000, 0, 16. / 9.);
                paint(&frame, [1280., 720.], &mut atlas, &mut vertices);
                let divider = vertices
                    .iter()
                    .filter(|v| v.tint[..3] == [0.86, 0.82, 0.76]);
                if step == 100 || (step == 0 && screen_cover) {
                    assert!(divider.clone().next().is_some());
                }
                let left = frame.plane.map(frame.rows[0].area.left_top())[0];
                for v in divider {
                    assert!(v.clip[0] < left, "full={full}, screen_cover={screen_cover}");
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
    fn page_centres_the_entire_album_and_uses_the_painted_cover_for_clicks() {
        use crate::lyrics::{Mode, TrackArtwork, layout::Target};
        let mut atlas = fonts::atlas();
        let mut hit_fonts = None;
        let (mut live, mut video) = (Vec::new(), Vec::new());
        for (width, height) in [(1896., 1554.), (960., 600.), (600., 960.)] {
            for (title, artist, size) in [
                ("Short title", "Artist", [300, 300]),
                (
                    "Long title · 長い曲名 〜 Night Version 〜",
                    "歌手名",
                    [300, 400],
                ),
                ("Song without an artist", "", [400, 220]),
                ("", "", [300, 300]),
            ] {
                for lyrics in [None, LyricsDocument::parse(b"[00:00]song")] {
                    let data = Arc::new(Assets {
                        title: title.into(),
                        artist: artist.into(),
                        lyrics,
                        art: Some(Arc::new(TrackArtwork {
                            size,
                            rgba: Vec::new(),
                        })),
                        ..Default::default()
                    });
                    for pixel in [false, true] {
                        let style = Style {
                            mode: Mode::Page,
                            pixel,
                            ..Style::default()
                        };
                        let mut frame = Frame::new(
                            data.clone(),
                            style,
                            Pose::of(style),
                            1000,
                            0,
                            width / height,
                        );
                        paint(&frame, [width, height], &mut atlas, &mut video);
                        place_page_album(&mut frame, height, &mut hit_fonts);
                        paint(&frame, [width, height], &mut atlas, &mut live);
                        assert_eq!(video.len(), live.len());
                        let mut picture = Rect::NOTHING;
                        let mut credits = Rect::NOTHING;
                        for (rendered, drawn) in video.iter().zip(&live) {
                            let point = |v: &Vertex| {
                                pos2(f32::midpoint(1., v.clip[0]), 0.5 * (1. - v.clip[1]))
                            };
                            let p = point(drawn);
                            assert!((p - point(rendered)).length() * height < 0.01);
                            if drawn.material[0] > 2.5 {
                                picture.extend_with(p);
                            } else if drawn.material[0] > 0.5
                                && (drawn.tint[..3] == DARK || drawn.tint[..3] == SECONDARY)
                            {
                                credits.extend_with(p);
                            }
                        }
                        let area = rect(0., 0., 1., 1.);
                        for p in [picture.center_top(), picture.center_bottom()] {
                            assert_eq!(
                                frame.hit(p.lerp(picture.center(), 0.001), area),
                                Some(Target::Cover)
                            );
                        }
                        let mount = frame.mount(picture)[0];
                        let region = if frame.list_clip().top() > 0. {
                            frame.list_clip().top()
                        } else {
                            1.
                        };
                        let group = mount.union(credits);
                        assert!(
                            (group.top() - (region - group.bottom())).abs() * height <= 1.,
                            "{width}x{height} {pixel} {title} {group:?} region={region}"
                        );
                        assert!(group.top() > 0. && group.bottom() < region);
                        if !title.is_empty() {
                            assert!(credits.is_positive() && credits.top() > mount.bottom());
                        }
                    }
                }
            }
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
                    cover: !show,
                    page_cover: Some(show),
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
    fn floating_shell_and_shadow_stay_inside_their_own_region() {
        use crate::lyrics::Mode;
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]sample"),
            ..Default::default()
        });
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for mode in [Mode::Wall, Mode::Screen] {
            // Include the narrow video stage left by right-hand meters.
            for (w, h) in [
                (1080., 1920.),
                (648., 1920.),
                (1080., 1080.),
                (1920., 1080.),
            ] {
                for player in [None, Some(0.15), Some(0.5), Some(0.8), Some(1.)] {
                    let style = Style {
                        mode,
                        outside: true,
                        depths: [3., 6.],
                        ..Default::default()
                    };
                    let mut pose = Pose::of(style);
                    if let Some(progress) = player {
                        pose.physical = progress;
                        pose.page = 1. - progress;
                        pose.full = mix(1., pose.full, progress);
                    }
                    let mut frame = Frame::new(data.clone(), style, pose, 500, 0, w / h);
                    if player.is_some() {
                        frame.fit_player(rect(0., 0., w + 38., h + 38.), 19., 0);
                    }
                    paint(&frame, [w, h], &mut atlas, &mut vertices);
                    // While leaving the page the display can still cover the scene.
                    let bottom = if pose.page > 0. {
                        -1.
                    } else {
                        1. - 2. * frame.scene_uv.top()
                    };
                    for v in &vertices {
                        let [x, y, _, _] = v.clip;
                        assert!(
                            x.abs() <= 1. && y <= 1. && y > bottom,
                            "{mode:?} {w}x{h} player={player:?} {:?} crosses canvas or scene at {bottom}",
                            v.clip
                        );
                    }
                }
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
        let mut vertices = Vec::new();
        for mode in [Mode::Screen, Mode::Wall] {
            let mut last = (f32::NEG_INFINITY, f32::INFINITY);
            let mut layout = None;
            for step in 5_u16..=60 {
                let depth = f32::from(step) / 10.;
                let style = Style {
                    mode,
                    outside: true,
                    depths: [3., depth],
                    ..Default::default()
                };
                let f = Frame::new(data.clone(), style, Pose::of(style), 500, 0, 9. / 16.);
                let current = (f.plane.corners, f.scene_uv);
                assert_eq!(*layout.get_or_insert(current), current);
                paint(&f, [1080., 1920.], &mut atlas, &mut vertices);
                let shell = vertices
                    .iter()
                    .filter(|v| v.material[0] == 0. && v.tint[3] > 0.9);
                let right = shell
                    .clone()
                    .map(|v| v.clip[0])
                    .fold(f32::NEG_INFINITY, f32::max);
                let bottom = shell.map(|v| v.clip[1]).fold(f32::INFINITY, f32::min);
                assert!(
                    right > last.0 && bottom < last.1,
                    "{mode:?} stopped extruding at {depth}%"
                );
                assert!(
                    vertices
                        .iter()
                        .any(|v| v.material[0] == 0. && v.tint[3] < 0.2)
                );
                last = (right, bottom);
            }
        }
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

    #[test]
    fn glyph_quads_carry_full_atlas_bounds_across_karaoke_splits() {
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]A[00:01]B[00:02]"),
            ..Default::default()
        });
        let style = Style {
            mode: crate::lyrics::Mode::Wall,
            pixel: false,
            karaoke: true,
            ..Default::default()
        };
        let frame = Frame::new(data, style, Pose::of(style), 500, 0, 16. / 9.);
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        paint(&frame, [1920., 1080.], &mut atlas, &mut vertices);
        let glyphs: Vec<_> = vertices.iter().filter(|v| v.material[0] > 1.5).collect();
        // 'A' is split into sung + unsung halves at 500 ms (25% through 2-char span).
        assert_eq!(glyphs.len(), 18, "expected split glyph quads");
        // The two halves of 'A' must share identical full glyph atlas bounds.
        assert_eq!(
            glyphs[0].bounds.map(f32::to_bits),
            glyphs[6].bounds.map(f32::to_bits)
        );
        for v in glyphs {
            let [x0, y0, x1, y1] = v.bounds;
            assert!(x1 > x0 && y1 > y0, "invalid glyph bounds {:?}", v.bounds);
            assert!(
                v.uv[0] >= x0 - 1e-3 && v.uv[0] <= x1 + 1e-3,
                "u {} outside [{x0}, {x1}]",
                v.uv[0]
            );
            assert!(
                v.uv[1] >= y0 - 1e-3 && v.uv[1] <= y1 + 1e-3,
                "v {} outside [{y0}, {y1}]",
                v.uv[1]
            );
        }
    }
}
