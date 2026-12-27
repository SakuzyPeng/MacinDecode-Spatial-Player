//! Batch the cover, dot-grid marker and glyphs using one perspective-correct
//! projection. Only a glyph atlas delta is uploaded as the active line moves.
#![allow(
    clippy::cast_precision_loss,
    reason = "glyph advances and bounded glyph indices use screen units"
)]
use super::{
    Effect, Lift, Translation, fonts,
    layout::{
        ALBUM_HEADER, BESIDE_END, BESIDE_GAP, FloatingShell, Frame, Plane, Row, TRANSLATION_SCALE,
        contain, ease, mix, rect,
    },
};
use crate::theme;
use eframe::egui::{
    Color32, Galley, Pos2, Rect, Vec2,
    epaint::text::{Fonts, Glyph, PlacedRow},
    pos2,
    text::LayoutJob,
    vec2,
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
    /// The part of the atlas that belongs to this letter.
    letter: [f32; 4],
}
#[cfg(test)]
impl Vertex {
    /// A smooth glyph for offscreen tests with a synthetic atlas.
    pub(crate) fn test_glyph(clip: [f32; 4], uv: [f32; 2], letter: [f32; 4]) -> Self {
        Self {
            clip,
            uv,
            tint: [1.; 4],
            material: [2., 1., 1., 0.],
            pattern: [0.; 2],
            letter,
        }
    }

    /// Whether this is part of a letter in the pixel face.
    pub fn is_dotted(&self) -> bool {
        (self.material[0] - 1.).abs() < 0.1
    }
}
// The page can include several long lines and each partially filled glyph
// can emit two quads. Bound the entire batch to 30 MiB, in complete quads.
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

/// How the names beside or below a cover are set.
#[derive(Clone, Copy)]
enum Face {
    Smooth,
    /// The pixel face, and into how many steps one size to the next is divided.
    Dots {
        steps: f32,
    },
}
impl Face {
    fn whole(pixel: bool) -> Self {
        if pixel {
            Self::Dots { steps: 1. }
        } else {
            Self::Smooth
        }
    }
    fn halved(self) -> Self {
        match self {
            Self::Dots { steps } => Self::Dots { steps: 2. * steps },
            Self::Smooth => self,
        }
    }
    fn dotted(self) -> bool {
        matches!(self, Self::Dots { .. })
    }
}

/// Measured once per caption block, in physical pixels. Wrapped rows keep
/// the same scale and use the actual glyphs for optical centering.
struct Credit {
    galley: Arc<Galley>,
    scale: f32,
    em: f32,
}
impl Credit {
    /// A name on two rows at most.
    fn layout(fonts: &mut Fonts, text: &str, face: Face, em: f32, width: f32) -> Self {
        let pixel = face.dotted();
        let whole = Self::wrapped(fonts, text, face, em, width, 2);
        // Try a smaller step only if the allowed rows cannot show the whole name.
        // Never sacrifice readability for an arbitrarily long metadata tag.
        if whole.galley.elided && (!pixel || whole.scale > 2.) {
            let step = if pixel { 1. } else { whole.scale * 0.16 };
            let smaller = (whole.scale - step) * whole.em / whole.scale;
            let candidate = Self::wrapped(fonts, text, face, smaller, width, 2);
            if !candidate.galley.elided {
                return candidate;
            }
        }
        whole
    }

    fn wrapped(
        fonts: &mut Fonts,
        text: &str,
        face: Face,
        em: f32,
        width: f32,
        max_rows: usize,
    ) -> Self {
        let id = fonts::face(face.dotted(), fonts::japanese(text));
        let size = id.size;
        let mut scale = em / size;
        if let Face::Dots { steps } = face
            && scale >= 1.
        {
            scale = (scale * steps).round() / steps;
        }
        let mut job = LayoutJob::simple(text.trim().into(), id, Color32::WHITE, width / scale);
        job.wrap.max_rows = max_rows;
        Self {
            galley: fonts.with_pixels_per_point(1.).layout_job(job),
            scale,
            em: size * scale,
        }
    }

    /// The title and the artist in the column beside a cover, as large as they
    /// fit. A long title gets more rows before it gets smaller letters: from
    /// across the room the size counts for more than the number of rows. It is
    /// not worth two more rows, though, or a word in two parts.
    fn beside(fonts: &mut Fonts, names: [&str; 2], face: Face, column: Vec2) -> [Self; 2] {
        let dots = fonts::face(true, false).size;
        let largest = (column.x * 0.135).min(column.y * 0.18);
        let sizes: Vec<f32> = match face {
            Face::Dots { steps } if largest >= dots * 0.75 => {
                // Down to two thirds, and the artist to a little less.
                let top = (largest / dots).round();
                let low = top - (top / 3.).floor();
                std::iter::successors(Some(top), |size| Some(size - 1. / steps))
                    .take_while(|size| *size > low - 0.01)
                    .map(|size| size * dots)
                    .collect()
            }
            _ => (0..4).map(|n| largest * 0.86_f32.powi(n)).collect(),
        };
        let smallest = sizes[sizes.len() - 1];
        let set = |fonts: &mut Fonts, em: f32, artist_rows: usize| {
            let below = match face {
                Face::Dots { .. } if em >= dots => (em / dots * 0.6).ceil() * dots,
                _ => em * 0.70,
            };
            let artist = Self::wrapped(fonts, names[1], face, below, column.x, artist_rows);
            let id = fonts::face(face.dotted(), fonts::japanese(names[0]));
            let row = fonts.with_pixels_per_point(1.).row_height(&id) * em / id.size;
            // The block stays a little lower than the cover with its mount,
            // unless the smallest letters need all of it.
            let share = if em > smallest { 0.88 } else { 1. };
            let room = column.y * share - artist.height() - Self::GAP_BESIDE * em;
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a few rows, and at least one"
            )]
            let rows = (room / row).max(1.) as usize;
            let title = Self::wrapped(fonts, names[0], face, em, column.x, rows);
            [title, artist]
        };
        let worth = |[title, artist]: &[Self; 2]| {
            if title.galley.elided {
                return 0.;
            }
            let more = |name: &Self| name.galley.rows.len().saturating_sub(1) as f32;
            let rows = more(title) + 0.5 * more(artist);
            title.em / (1. + 0.18 * rows) * title.wholeness()
        };
        let mut best = set(fonts, smallest, 3);
        for em in sizes.into_iter().rev().skip(1) {
            let larger = set(fonts, em, 3);
            if worth(&larger) > worth(&best) {
                best = larger;
            }
        }
        // Between two long names the title goes first.
        if best[0].galley.elided && best[1].galley.rows.len() > 2 {
            best = set(fonts, smallest, 2);
        }
        best
    }

    /// 1 if every word is whole, and less for each that goes on in the next
    /// row.
    fn wholeness(&self) -> f32 {
        let letter = |c: char| c.is_alphanumeric() && c < '\u{2e80}';
        let split = |rows: &&[PlacedRow]| {
            let ends = [rows[0].glyphs.last(), rows[1].glyphs.first()];
            ends.iter()
                .all(|glyph| glyph.is_some_and(|g| letter(g.chr)))
        };
        let split = self.galley.rows.windows(2).filter(split);
        split.fold(1., |left, _| left * 0.7)
    }

    /// Between the title and the artist, in parts of the title's size. Beside
    /// a cover the title may have many rows, and the artist is as large.
    const GAP: f32 = 0.38;
    const GAP_BESIDE: f32 = 0.62;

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
    /// Both names in the column beside a cover, and how far to scale them.
    fn names_beside(frame: &Frame, column: Vec2, fonts: &mut Fonts) -> ([Credit; 2], f32) {
        let names = [&*frame.assets.title, &*frame.assets.artist];
        let face = Face::whole(frame.style.pixel);
        if face.dotted() && frame.pose.outside >= 0.5 {
            // On a floating screen each dot fills whole pixels.
            return (Credit::beside(fonts, names, face, column), 1.);
        }
        // Elsewhere they are set for a screen of the usual shape and scaled as
        // one block, so that no line breaks anew while the display changes its
        // shape. Half a step between two sizes of the pixel face is as good
        // there as a whole one.
        let usual = frame.usual_column() * WALL;
        let set = Credit::beside(fonts, names, face.halved(), usual);
        (set, (column / usual).min_elem())
    }

    fn layout(frame: &Frame, picture: Rect, units: Vec2, fonts: &mut Fonts, beside: bool) -> Self {
        let cover = frame.mount(picture)[0];
        let (axis, column, limit, top, bottom) = if beside {
            let left = cover.right() + BESIDE_GAP;
            let right = frame
                .rows
                .first()
                .map_or(BESIDE_END, |r| (r.area.left() - BESIDE_GAP).min(BESIDE_END));
            (
                f32::midpoint(left, right),
                (right - left).max(0.01),
                0.,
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
        let ([title, artist], scale) = if beside {
            Self::names_beside(frame, vec2(width, (bottom - top) * units.y), fonts)
        } else {
            let names = [&*frame.assets.title, &*frame.assets.artist];
            let mut face = Face::whole(frame.style.pixel);
            if frame.album_plane.is_some() || frame.pose.inset() >= 0.5 {
                face = face.halved();
            }
            let em = (width * 0.078).min(units.y * limit);
            let title = Credit::layout(fonts, names[0], face, em, width);
            let below = (title.em * 0.70).max(title.em.min(12.));
            let artist = Credit::layout(fonts, names[1], face, below, width);
            ([title, artist], 1.)
        };
        let gap = if title.height() > 0. && artist.height() > 0. {
            title.em
                * if beside {
                    Credit::GAP_BESIDE
                } else {
                    Credit::GAP
                }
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
        let fit = prepared.unwrap_or_else(|| (available / total.max(1.)).min(scale));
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

struct FittedLine {
    galley: Arc<Galley>,
    scale: f32,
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
    letter: [f32; 4],
    /// Seen from any side, and not pixel by pixel.
    on_wall: bool,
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
                letter: self.letter,
            });
        }
    }
    fn solid(&mut self, r: Rect, colour: [f32; 3]) {
        self.quad(r, Rect::ZERO, colour, 0., 1.);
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
                letter: [0.; 4],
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
                letter: [0.; 4],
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
        self.quad(r, rect(0., 0., 1., 1.), [1.; 3], 3., 1.);
    }
    fn wall_album(&mut self, frame: &Frame, plane: Plane, cover: Rect, height: f32) {
        let dark = frame.style.dark_screen;
        let mut wall = Batch {
            plane,
            vertices: self.vertices,
            fonts: self.fonts,
            units: vec2(WALL, WALL / plane.aspect),
            alpha: frame
                .art_mix
                .map_or_else(|| frame.pose.subtitle(), |a| a.wall)
                * frame.wall_opacity,
            clip_bottom: frame.scene_uv.bottom() * height,
            light: frame.lights[0],
            pattern_offset: Vec2::ZERO,
            letter: [0.; 4],
            on_wall: true,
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
            let rim = Vec2::splat(self.rim(pixel, scale));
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
                    self.letter = letter(glyph);
                    let [left, top, right, bottom] = self.letter;
                    let area = Rect::from_min_size(pos.to_pos2(), uv.size * unit);
                    let texels = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
                    let (area, texels) = (area.expand2(rim * unit), texels.expand2(rim));
                    self.quad(area, texels, colour, if pixel { 1. } else { 2. }, 1.);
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
    /// Subtitles are centred by their ink, a line and its translation as one
    /// block. A row keeps the place it has in its own block for as long as it
    /// is there, whether or not the other has come yet or is gone: the
    /// translation changes later than the original.
    fn centre_caption(&mut self, frame: &Frame, line: usize) -> f32 {
        let amount = frame.pose.subtitle() / frame.pose.shown.max(0.00001);
        if amount <= 0. {
            return 0.;
        }
        let mut ink = Rect::NOTHING;
        let mut original = None;
        for (text, area) in frame.caption(line).into_iter().flatten() {
            let fitted = self.fit_line(text, frame.style.pixel, area.size(), original.as_ref());
            let bounds = fitted.galley.mesh_bounds;
            if bounds.is_positive() {
                let (origin, unit) = self.place_line(frame, area, &fitted);
                let place = |corner: Pos2| origin + corner.to_vec2() * unit;
                ink |= Rect::from_min_max(place(bounds.min), place(bounds.max));
            }
            original = Some(fitted);
        }
        if !ink.is_positive() {
            return 0.;
        }
        let mut offset = (0.5 - ink.center().y) * amount;
        if frame.style.pixel {
            offset = (offset * self.units.y).round() / self.units.y;
        }
        offset
    }

    fn rows(&mut self, frame: &Frame, base: [f32; 3], sub: [f32; 3]) {
        let mut leaving: Option<Row> = None;
        for mut row in frame.rows.iter().copied() {
            let offset = self.centre_caption(frame, frame.caption_of(&row));
            row.area = row.area.translate(vec2(0., offset));
            let sliding = frame.style.effect == Effect::Slide && row.phase < 1.;
            // double_lines puts the departing row immediately before its
            // replacement. Originals and delayed translations slide separately.
            if sliding && row.outgoing {
                leaving = Some(row);
                continue;
            }
            let edge = sliding.then(|| {
                let span = leaving.map_or(row.area, |old| old.area.union(row.area));
                let step = (row.phase * 15.).floor() / 15.;
                mix(span.bottom(), span.top(), step)
            });
            if let Some(old) = leaving.take() {
                self.text(frame, old, base, sub, edge);
            }
            self.text(frame, row, base, sub, edge);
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

    /// The empty dots to draw around each letter of the pixel face, so that
    /// its outermost dots can end in the middle of a pixel. They never do on a
    /// flat display, where each fills whole pixels.
    fn rim(&self, pixel: bool, scale: f32) -> f32 {
        let whole = !self.on_wall && (scale - scale.round()).abs() < 0.001;
        if pixel && !whole { 2. } else { 0. }
    }

    /// Both rows use the same base font size. A long original can run out of
    /// width well before it fills its slot, so cap its translation after the
    /// original has been fitted and snapped to the pixel grid.
    fn fit_line(
        &mut self,
        text: &str,
        pixel: bool,
        slot: Vec2,
        original: Option<&FittedLine>,
    ) -> FittedLine {
        let face = fonts::face(pixel, fonts::japanese(text));
        let font_size = face.size;
        let mut view = self.fonts.with_pixels_per_point(1.);
        let galley = view.layout_no_wrap(text.into(), face, Color32::WHITE);
        let ink = galley.mesh_bounds;
        let room = slot * self.units;
        let mut ideal = (room.x / galley.size().x.max(ink.width()).max(1.))
            .min(room.y / (font_size * 1.25).max(ink.height()));
        if let Some(main) = original {
            let limit = main.scale * TRANSLATION_SCALE;
            ideal = ideal.min(limit);
            // CJK letters often fill more of the em than Latin lower case.
            let source = main.galley.mesh_bounds;
            if source.is_positive() && ink.is_positive() {
                ideal = ideal.min(limit * source.height() / ink.height());
            }
        }
        let scale = if pixel && ideal >= 1. {
            (ideal + 0.001).floor().min(ideal)
        } else {
            ideal
        };
        FittedLine { galley, scale }
    }

    /// Keep the first and last columns of ink inside the slot after snapping.
    fn place_line(&self, frame: &Frame, area: Rect, line: &FittedLine) -> (Pos2, Vec2) {
        let style = frame.style;
        let galley = &line.galley;
        let ink = if galley.mesh_bounds.is_positive() {
            galley.mesh_bounds
        } else {
            galley.rect
        };
        let units = self.units;
        let unit = Vec2::splat(line.scale) / units;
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
    fn text(
        &mut self,
        frame: &Frame,
        row: Row,
        base: [f32; 3],
        sub: [f32; 3],
        slide_edge: Option<f32>,
    ) {
        let text = row.text(frame);
        if text.is_empty() || row.alpha <= 0. || self.vertices.len() >= MAX_VERTICES {
            return;
        }
        let style = frame.style;
        let pixel = style.pixel;
        let line = row.line(frame);
        let original = row
            .original_size
            .map(|slot| self.fit_line(&line.text, pixel, slot, None));
        let fitted = self.fit_line(text, pixel, row.area.size(), original.as_ref());
        let Some(first) = fitted.galley.rows.first() else {
            return;
        };
        let glyphs = &first.row.glyphs;
        let (origin, unit) = self.place_line(frame, row.area, &fitted);
        let rim = self.rim(pixel, fitted.scale);
        let highlight = srgb(theme::ACCENT);
        // A translation can be the main line, but the word boundaries
        // always index the original text.
        let primary = !row.translated || style.translation == Translation::Only;
        let karaoke = row.active && !row.translated && style.karaoke;
        let spans = if karaoke { line.spans.as_slice() } else { &[] };
        let active_index = spans.partition_point(|s| s.end <= frame.ms);
        let progress = spans.get(active_index).map_or(0., |s| {
            ((frame.ms - s.start) as f32 / (s.end - s.start).max(1) as f32).clamp(0., 1.)
        });
        let full = frame.pose.full;
        let fx = if full > 0. { Effect::Cut } else { style.effect };
        let (shift, mut clip) = if let Some(edge) = slide_edge {
            row.slide(edge)
        } else {
            let clip = row.area.expand2(vec2(0., 0.35 * row.area.height()));
            (Vec2::ZERO, clip.intersect(frame.list_clip()))
        };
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
                origin + shift + ((glyph.pos.to_vec2() + uv.offset - vec2(rim, lift + rim)) * unit);
            if fx == Effect::Glitch && phase < 1. {
                let noise = (i as f32 * 13. + (row.phase * 12.).floor() * 43.).sin();
                position.x += noise * row.area.height() * (1. - phase) * 0.55 / self.plane.aspect;
            }
            let bounds = Rect::from_min_size(position, (uv.size + Vec2::splat(2. * rim)) * unit);
            let crop = bounds.intersect(clip);
            if !crop.is_positive() {
                continue;
            }
            self.letter = letter(glyph);
            let start = pos2(f32::from(uv.min[0]), f32::from(uv.min[1]));
            // Atlas coordinates depend on what has already played. Seed
            // the mask in glyph-local texels and logical line coordinates.
            self.pattern_offset =
                vec2((i % 1024) as f32 * 17., (row.index % 1024) as f32 * 29.) - start.to_vec2();
            let start = start - Vec2::splat(rim);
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
                self.quad(r, texels, ink, if pixel { 1. } else { 2. }, mask);
            }
        }
    }
}

/// Where a letter begins and ends in the atlas.
fn letter(glyph: &Glyph) -> [f32; 4] {
    let ([left, top], [right, bottom]) = (glyph.uv_rect.min, glyph.uv_rect.max);
    [left, top, right, bottom].map(f32::from)
}

/// Dots across a display on a wall, however large the picture of it is.
const WALL: f32 = 1440.;

fn display_units(frame: &Frame, viewport_height: f32) -> Vec2 {
    let plane = frame.plane;
    let top = plane.corners[0];
    let bottom = plane.corners[2];
    let h = ((bottom[1] / bottom[3] - top[1] / top[3]).abs() * viewport_height * 0.5).max(1.);
    let h = mix(h, (WALL / plane.aspect).max(240.), frame.pose.inset());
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
        letter: [0.; 4],
        on_wall: frame.pose.inset() > 0.,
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
        batch.rows(frame, base, sub);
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
    use std::fmt::Write as _;
    use std::sync::Arc;
    #[test]
    fn moving_cover_uses_one_quad_and_normalizes_perspective_depth() {
        let make = |x: f32, w: f32, a: f32| Vertex {
            clip: [x * w, 0., 0., w],
            tint: [1., 1., 1., a],
            material: [3., 1., 0., 0.],
            uv: [0.; 2],
            pattern: [0.; 2],
            letter: [0.; 4],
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

    /// Two opposite corners of a letter on a flat display, without the empty
    /// rim that its quad may have.
    fn letter_corners(quad: &[Vertex]) -> [[f32; 2]; 2] {
        let (a, b) = (&quad[0], &quad[2]);
        let at = |axis: usize, dot: f32| {
            let way = (dot - a.uv[axis]) / (b.uv[axis] - a.uv[axis]);
            mix(a.clip[axis], b.clip[axis], way.clamp(0., 1.))
        };
        let [left, top, right, bottom] = a.letter;
        [[at(0, left), at(1, top)], [at(0, right), at(1, bottom)]]
    }

    /// Bounds of the actual letters in display pixels, excluding the clear
    /// rim of the wall glyphs and the background of the display.
    fn lyric_ink(vertices: &[Vertex], size: Vec2, colour: [f32; 3]) -> Rect {
        let mut ink = Rect::NOTHING;
        for quad in vertices
            .chunks(6)
            .filter(|q| (0.5..2.5).contains(&q[0].material[0]) && q[0].tint[..3] == colour)
        {
            for [x, y] in letter_corners(quad) {
                ink.extend_with((vec2(1. + x, 1. - y) * size * 0.5).to_pos2());
            }
        }
        ink
    }

    #[test]
    fn a_short_translation_stays_smaller_than_its_width_limited_original() {
        use crate::lyrics::Mode;
        let song = Arc::new(Assets {
            lyrics: LyricsDocument::parse(
                "[00:00]If you believe in father christmas\n[00:00]如果你相信圣诞老人会出现"
                    .as_bytes(),
            ),
            ..Default::default()
        });
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for pixel in [true, false] {
            for translation in [Translation::All, Translation::Current] {
                let style = Style {
                    mode: Mode::Screen,
                    pixel,
                    translation,
                    ..Style::default()
                };
                let mut frame = Frame::new(song.clone(), style, Pose::of(style), 1500, 0, 3.);
                // A front-facing 3:1 screen leaves more room vertically than
                // the longer original can use without running off the sides.
                frame.plane = Plane::flat(rect(0., 0., 1., 1.), 3.);
                let size = vec2(WALL, WALL / 3.);
                paint(&frame, size.into(), &mut atlas, &mut vertices);
                let main = lyric_ink(&vertices, size, srgb(theme::ACCENT));
                let sub = lyric_ink(&vertices, size, SUB);
                assert!(main.is_positive() && sub.is_positive());
                assert!(
                    sub.height() <= 0.75 * main.height() + 0.01,
                    "{pixel}: {main:?} {sub:?}"
                );
                if pixel {
                    // Eleven dots of ink, with the original at 7x and the
                    // translation at 5x. The original keeps all of its width.
                    assert!((main.height() - 77.).abs() < 0.01, "{main:?}");
                    assert!((sub.height() - 55.).abs() < 0.01, "{sub:?}");
                }
            }
        }
    }

    #[test]
    fn a_delayed_translation_keeps_its_own_size_after_the_original_has_gone() {
        use crate::lyrics::Mode;
        let text = format!(
            "[00:00]{}\n[00:00]译文\n[00:02]原文\n[00:02]新的一句",
            "a long original ".repeat(16)
        );
        let song = Arc::new(Assets {
            lyrics: LyricsDocument::parse(text.as_bytes()),
            ..Default::default()
        });
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for mode in [Mode::Subtitles, Mode::Screen] {
            for pixel in [true, false] {
                let style = Style {
                    mode,
                    pixel,
                    effect: Effect::Cut,
                    delay: 600,
                    ..Style::default()
                };
                let mut at = |ms| {
                    let mut frame = Frame::new(song.clone(), style, Pose::of(style), ms, 0, 1.5);
                    let (canvas, _) = frame.fit_player(rect(0., 0., 960., 640.), 19., 0);
                    let size = canvas.size() * 2.;
                    paint(&frame, size.into(), &mut atlas, &mut vertices);
                    let colour = if mode == Mode::Screen { SUB } else { SECONDARY };
                    lyric_ink(&vertices, size, colour)
                };
                let before = at(1999);
                assert!(before.is_positive());
                assert_eq!(before, at(2000));
                assert_eq!(before, at(2599));
                let next = at(2600);
                assert!(
                    next.height() > before.height(),
                    "{mode:?} {pixel}: {before:?} {next:?}"
                );
            }
        }
    }

    #[test]
    fn a_translation_uses_the_full_row_when_shown_alone() {
        use crate::lyrics::Mode;
        let text = format!("[00:00]{}\n[00:00]翻译", "lowercase ".repeat(13));
        let song = Arc::new(Assets {
            lyrics: LyricsDocument::parse(text.as_bytes()),
            ..Default::default()
        });
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        let size = vec2(960., 600.);
        for mode in [Mode::Subtitles, Mode::Screen, Mode::Wall, Mode::Page] {
            for pixel in [true, false] {
                let mut sample = |translation| {
                    let style = Style {
                        mode,
                        pixel,
                        translation,
                        ..Style::default()
                    };
                    let frame = Frame::new(song.clone(), style, Pose::of(style), 1500, 0, 1.6);
                    paint(&frame, size.into(), &mut atlas, &mut vertices);
                    let secondary = if mode.physical() { SUB } else { SECONDARY };
                    (
                        lyric_ink(&vertices, size, srgb(theme::ACCENT)),
                        lyric_ink(&vertices, size, secondary),
                    )
                };
                let (main, sub) = sample(Translation::All);
                assert!(main.is_positive() && sub.is_positive());
                assert!(
                    sub.height() <= 0.75 * main.height() + 0.01,
                    "{mode:?} {pixel}: {main:?} {sub:?}"
                );
                let (only, extra) = sample(Translation::Only);
                assert!(only.height() > sub.height() && !extra.is_positive());
            }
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
                        for quad in vertices.chunks(6).filter(|q| q[0].material[0] > 0.5) {
                            for [x, y] in letter_corners(quad) {
                                ink.extend_with(
                                    canvas.min + vec2(1. + x, 1. - y) * canvas.size() * 0.5,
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
    /// Lines of different heights with their translations, when they begin and
    /// when they end. Two have a rest after them, and one has no translation.
    const LINES: [(&str, &str, i64, i64); 6] = [
        ("If you believe in father", "如果你相信", 1_000, 3_000),
        ("あなたを愛してる", "我爱着你", 4_500, 6_500),
        ("yes, gypsy", "是的……", 6_500, 8_500),
        ("solo", "", 8_500, 10_500),
        ("ACE", "一二三", 10_500, 12_500),
        ("mum", "鬱蒼", 14_000, 16_000),
    ];

    fn song_of_lines() -> Arc<Assets> {
        let stamp = |ms: i64| format!("[00:{:02}.{:03}]", ms / 1000, ms % 1000);
        let mut text = String::new();
        for (line, translation, start, end) in LINES {
            writeln!(text, "{}{line}{}", stamp(start), stamp(end)).unwrap();
            if !translation.is_empty() {
                writeln!(text, "{}{translation}", stamp(start)).unwrap();
            }
        }
        Arc::new(Assets {
            lyrics: LyricsDocument::parse(text.as_bytes()),
            ..Assets::default()
        })
    }

    /// The place in pixels of every letter that a stage of this size shows.
    fn letters(mut frame: Frame, stage: Vec2, density: f32, atlas: &mut Fonts) -> Vec<Rect> {
        let (canvas, _) = frame.fit_player(Rect::from_min_size(Pos2::ZERO, stage), 19., 0);
        let size = canvas.size() * density;
        let mut vertices = Vec::new();
        paint(&frame, size.into(), atlas, &mut vertices);
        let place = |v: &Vertex| pos2(1. + v.clip[0], 1. - v.clip[1]) * 0.5;
        let quads = vertices.chunks(6).map(|quad| {
            let corners: Vec<Pos2> = quad.iter().map(place).collect();
            let area = Rect::from_points(&corners);
            Rect::from_min_max(
                (area.min.to_vec2() * size).to_pos2(),
                (area.max.to_vec2() * size).to_pos2(),
            )
        });
        quads.collect()
    }

    fn holds(all: &[Rect], part: &[Rect]) -> bool {
        let same = |a: &Rect, b: &Rect| {
            (a.min - b.min).abs().max_elem() < 0.02 && (a.max - b.max).abs().max_elem() < 0.02
        };
        part.iter()
            .all(|one| all.iter().any(|other| same(one, other)))
    }

    #[test]
    fn a_row_of_subtitles_stays_where_it_is_from_its_first_moment_to_its_last() {
        let song = song_of_lines();
        let mut atlas = fonts::atlas();
        for (pixel, effect, arrival, delay) in [
            (true, Effect::Slide, 360, 180),
            (false, Effect::Slide, 360, 600),
            (true, Effect::Cut, 0, 600),
            (false, Effect::Dissolve, 450, 180),
        ] {
            let style = Style {
                pixel,
                effect,
                delay,
                ..Style::default()
            };
            let delay = i64::from(delay);
            for (stage, density) in [
                (vec2(850., 640.), 2.),
                (vec2(342., 302.), 1.),
                (vec2(1100., 445.), 1.5),
            ] {
                let mut at = |ms: i64| {
                    let aspect = stage.x / stage.y;
                    let frame = Frame::new(song.clone(), style, Pose::of(style), ms, 0, aspect);
                    letters(frame, stage, density, &mut atlas)
                };
                for (i, (_, translation, start, end)) in LINES.into_iter().enumerate() {
                    // Both rows at rest, the upper and the lower.
                    let whole = at(end - 10);
                    let all = whole.iter().copied().reduce(Rect::union).unwrap();
                    let (upper, lower): (Vec<_>, Vec<_>) = whole.into_iter().partition(|letter| {
                        translation.is_empty() || letter.center().y < all.center().y
                    });
                    assert!(!upper.is_empty() && lower.is_empty() == translation.is_empty());
                    let next = LINES.get(i + 1).filter(|next| next.2 == end);
                    // It still is there when the next one begins to push it out.
                    let pushed = i64::from(next.is_some() && effect == Effect::Slide);
                    for ms in ((start + arrival)..end + pushed).step_by(10) {
                        assert!(holds(&at(ms), &upper), "{style:?} {stage}: {i} at {ms}");
                    }
                    let last = match next {
                        Some(next) if next.1.is_empty() => end,
                        Some(_) => end + delay + pushed,
                        None => end + delay,
                    };
                    for ms in ((start + delay + arrival)..last).step_by(10) {
                        assert!(
                            holds(&at(ms), &lower),
                            "{style:?} {stage}: under {i} at {ms}"
                        );
                    }
                    if next.is_none() && !translation.is_empty() {
                        assert!(at(end + delay).is_empty());
                    }
                }
            }
        }
    }

    #[test]
    fn sliding_between_one_and_two_rows_keeps_the_two_originals_apart() {
        use crate::lyrics::Mode;
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(
                "[00:01]前后左右\n[00:03]歌声依旧\n[00:03]translation\n[00:05]上下左右".as_bytes(),
            ),
            ..Assets::default()
        });
        let mut atlas = fonts::atlas();
        let mut vertices = Vec::new();
        for mode in [Mode::Subtitles, Mode::Screen] {
            for pixel in [true, false] {
                let style = Style {
                    mode,
                    pixel,
                    effect: Effect::Slide,
                    ..Style::default()
                };
                let stage = rect(0., 0., 850., 640.);
                for start in [3000, 5000] {
                    let mut both = false;
                    for ms in (start..start + 360).step_by(24) {
                        let mut frame = Frame::new(
                            data.clone(),
                            style,
                            Pose::of(style),
                            ms,
                            0,
                            stage.aspect_ratio(),
                        );
                        let (canvas, _) = frame.fit_player(stage, 19., 0);
                        paint(
                            &frame,
                            (canvas.size() * 2.).into(),
                            &mut atlas,
                            &mut vertices,
                        );
                        // During a slide the old original has cooled to the base colour,
                        // the new one is lit, and a translation has its own colour.
                        let mut old = Rect::NOTHING;
                        let mut new = Rect::NOTHING;
                        let base = if mode == Mode::Screen { WHITE } else { DARK };
                        for q in vertices.chunks(6).filter(|q| q[0].material[0] > 0.5) {
                            let colour = &q[0].tint[..3];
                            let row = if colour == base {
                                &mut old
                            } else if colour == srgb(theme::ACCENT) {
                                &mut new
                            } else {
                                continue;
                            };
                            for [x, y] in letter_corners(q) {
                                row.extend_with(pos2(x, -y));
                            }
                        }
                        both |= old.is_positive() && new.is_positive();
                        assert!(
                            old.bottom() <= new.top() + 1e-5,
                            "{mode:?} {pixel} {ms}: {old:?} {new:?}"
                        );
                    }
                    assert!(both, "{mode:?} {pixel} {start}");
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
                            // On a wall the pixel face may have an empty rim.
                            let rim = if mode == Mode::Wall && pixel { 2. } else { 0. };
                            for (corner, expected, out) in [(0, uv.min, -1.), (2, uv.max, 1.)] {
                                let actual = quad[corner].uv;
                                assert!(
                                    actual.into_iter().zip(expected).all(|(a, b)| {
                                        (-0.01..rim + 0.01).contains(&((a - f32::from(b)) * out))
                                    }),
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
            let face = Face::whole(pixel);
            let name = Credit::layout(&mut fonts, title, face, 42., 539.);
            let artist = Credit::layout(&mut fonts, "wowaka、初音ミク", face, name.em * 0.70, 539.);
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

    fn frame_of(song: Arc<Assets>, pose: Pose, style: Style) -> (Frame, Rect) {
        let mut frame = Frame::new(song, style, pose, 1000, 0, 1.3);
        let (canvas, _) = frame.fit_player(rect(0., 0., 850., 643.), 19., 0);
        (frame, canvas)
    }

    /// The names beside a cover on a screen that is on its way to another
    /// display: 0 at rest, 1 when it has become that.
    fn names_beside(
        atlas: &mut Fonts,
        names: [&str; 2],
        from: Style,
        to: Style,
        way: f32,
    ) -> Option<(CreditBlock, f32)> {
        let data = Arc::new(Assets {
            title: names[0].into(),
            artist: names[1].into(),
            art: Some(Arc::new(crate::lyrics::TrackArtwork {
                size: [300, 300],
                rgba: Vec::new(),
            })),
            lyrics: LyricsDocument::parse(b"[00:00]line\n[00:00]translation"),
            ..Default::default()
        });
        let (a, b) = (Pose::of(from), Pose::of(to));
        let pose = Pose {
            shown: 1.,
            physical: mix(a.physical, b.physical, way),
            page: mix(a.page, b.page, way),
            full: mix(a.full, b.full, way),
            outside: mix(a.outside, b.outside, way),
        };
        let (mut frame, canvas) = frame_of(data, pose, to);
        let camera = crate::scene3d::camera::Camera::default().with_angles(0., 0.);
        let _ = crate::scene3d::screen::place(camera, None, Some(&mut frame), 0);
        if frame.side_credit_amount() < 0.02 {
            return None;
        }
        atlas.begin_pass(fonts::options());
        let units = display_units(&frame, canvas.height() * 2.);
        let block = CreditBlock::layout(&frame, frame.cover?, units, atlas, true);
        // Everything stays beside the cover, and no wider than its column.
        let cover = frame.mount(frame.cover?)[0];
        let height = block.title.height() + block.gap + block.artist.height();
        assert!(block.y >= (cover.top() - 0.001) * units.y);
        assert!(block.y + height * block.fit <= (cover.bottom() + 0.001) * units.y);
        for name in [&block.title, &block.artist] {
            let wide = name.galley.mesh_bounds.width() * name.scale * block.fit;
            assert!(wide <= (BESIDE_END - cover.right()) * units.x, "{names:?}");
        }
        Some((block, units.x))
    }

    fn screen_with_cover(pixel: bool, outside: bool) -> Style {
        Style {
            mode: crate::lyrics::Mode::Screen,
            screen_cover: true,
            pixel,
            outside,
            ..Style::default()
        }
    }

    #[test]
    fn names_beside_the_cover_of_a_screen_get_more_rows_before_smaller_letters() {
        let mut atlas = fonts::atlas();
        let atlas = &mut atlas;
        let long = "春はゆく (the late spring ver.) ~FANTASONIC IMMERSIVE~";
        for (names, rows) in [
            ([long, "Aimer"], 3..=4),
            (["残響散歌", "Aimer"], 1..=1),
            (["Bohemian Rhapsody (Remastered 2011)", "Queen"], 2..=4),
            (
                ["Somewhere Over the Rainbow", "Israel Kamakawiwo'ole"],
                2..=3,
            ),
            (
                ["Supercalifragilisticexpialidocious", "Julie Andrews"],
                2..=2,
            ),
        ] {
            for pixel in [true, false] {
                for outside in [false, true] {
                    let style = screen_with_cover(pixel, outside);
                    let (block, width) = names_beside(atlas, names, style, style, 0.).unwrap();
                    let CreditBlock { title, artist, .. } = &block;
                    assert!(!title.galley.elided && !artist.galley.elided, "{names:?}");
                    let count = title.galley.rows.len();
                    assert!(
                        rows.contains(&count),
                        "{names:?} {pixel} {outside}: {count}"
                    );
                    // A screen is 1440 of its own dots wide. Letters of 12
                    // were too small to read on it.
                    let least = if names[0].is_ascii() { 21. } else { 23.5 };
                    let size = title.em * block.fit;
                    let shown = size / width * WALL;
                    assert!(shown >= least, "{names:?} {pixel} {outside}: {shown}");
                    assert!(artist.em * block.fit >= 0.55 * size);
                    if pixel && outside {
                        assert!((title.scale * block.fit).fract() < 0.001);
                        assert!((artist.scale * block.fit).fract() < 0.001);
                    }
                }
            }
        }
        // If both are too long, the artist makes way for the title.
        let opus = "Symphony No. 9 in D Minor, Op. 125 \"Choral\": IV. Presto - Allegro assai";
        let all =
            "Berliner Philharmoniker, Herbert von Karajan, Wiener Singverein & Gundula Janowitz";
        let style = screen_with_cover(true, false);
        let (block, _) = names_beside(atlas, [opus, all], style, style, 0.).unwrap();
        assert!(block.artist.galley.elided && block.title.galley.rows.len() >= 3);
    }

    #[test]
    fn the_artist_below_the_cover_on_a_wall_is_not_left_in_the_smallest_letters() {
        let mut atlas = fonts::atlas();
        let song = album_song();
        let artist = |style: Style, atlas: &mut Fonts| {
            let mut frame = frame_of(song.clone(), Pose::of(style), style).0;
            let camera = crate::scene3d::camera::Camera::default().with_angles(0., 0.);
            let _ = crate::scene3d::screen::place(camera, None, Some(&mut frame), 0);
            let units = vec2(WALL, WALL / frame.cover_plane().aspect);
            atlas.begin_pass(fonts::options());
            let block = CreditBlock::layout(&frame, frame.cover.unwrap(), units, atlas, false);
            (block.title.em, block.artist.em)
        };
        for style in [
            Style {
                mode: crate::lyrics::Mode::Wall,
                ..Style::default()
            },
            Style {
                wall_cover: true,
                ..Style::default()
            },
        ] {
            let (title, artist) = artist(style, &mut atlas);
            assert!(artist >= 18. && artist < title, "{title} {artist}");
        }
    }

    #[test]
    fn names_beside_a_cover_keep_their_lines_while_the_wall_opens() {
        use crate::lyrics::Mode;
        let mut atlas = fonts::atlas();
        let atlas = &mut atlas;
        for pixel in [true, false] {
            for mode in [Mode::Wall, Mode::Page] {
                let from = screen_with_cover(pixel, false);
                let to = Style { mode, ..from };
                for names in [
                    [
                        "春はゆく (the late spring ver.) ~FANTASONIC IMMERSIVE~",
                        "Aimer",
                    ],
                    ["Somewhere Over the Rainbow", "Israel Kamakawiwo'ole"],
                ] {
                    let (rest, _) = names_beside(atlas, names, from, from, 0.).unwrap();
                    let lines = |block: &CreditBlock| {
                        [&block.title, &block.artist].map(|name| name.galley.rows.len())
                    };
                    let mut last = rest.title.em * rest.fit;
                    for step in 0..100_u8 {
                        let way = f32::from(step) / 100.;
                        let Some((block, _)) = names_beside(atlas, names, from, to, way) else {
                            assert!(step > 40);
                            break;
                        };
                        assert_eq!(lines(&block), lines(&rest), "{mode:?} {step}");
                        let size = block.title.em * block.fit;
                        assert!(
                            size <= last * 1.001 && size > last * 0.93,
                            "{mode:?} {step}: {last} to {size}"
                        );
                        last = size;
                    }
                }
            }
        }
    }

    #[test]
    fn side_by_side_dual_screen_wraps_long_titles_without_premature_ellipsis() {
        let mut fonts = fonts::atlas();
        let title = "Hortus Regis Alti ~FANTASONIC IMMERSIVE~";
        for face in [
            Face::Dots { steps: 1. },
            Face::Dots { steps: 2. },
            Face::Smooth,
        ] {
            let pixel = face.dotted();
            let [credit, _] = Credit::beside(&mut fonts, [title, ""], face, vec2(180., 150.));
            assert!(
                !credit.galley.elided,
                "pixel={pixel}: title unexpectedly elided at {} rows",
                credit.galley.rows.len()
            );
            assert!(credit.galley.rows.len() <= 4);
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
            glyphs[0].letter.map(f32::to_bits),
            glyphs[6].letter.map(f32::to_bits)
        );
        for v in glyphs {
            let [x0, y0, x1, y1] = v.letter;
            assert!(x1 > x0 && y1 > y0, "invalid glyph bounds {:?}", v.letter);
            assert!(
                v.uv[0] >= x0 - 2. && v.uv[0] <= x1 + 2.,
                "u {} outside [{x0}, {x1}]",
                v.uv[0]
            );
            assert!(
                v.uv[1] >= y0 - 2. && v.uv[1] <= y1 + 2.,
                "v {} outside [{y0}, {y1}]",
                v.uv[1]
            );
        }
    }
}
