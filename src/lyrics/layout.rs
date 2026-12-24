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
        // A plane running past the eye also meets the line of sight behind it.
        (rect(0., 0., 1., 1.).contains(hit) && self.map(hit)[3] > 0.).then_some(hit)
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
    pub fn floating(self) -> f32 {
        self.physical * self.outside
    }
    pub fn inset(self) -> f32 {
        self.physical * (1. - self.outside)
    }
    pub fn subtitle(self) -> f32 {
        (self.shown - self.physical - self.page).clamp(0., 1.)
    }
    /// How far a cover's mount reaches beyond the picture, in parts of its
    /// longer side: the cut, the strip outside it, the line around both. A
    /// page shows the cover as large as the player's column (`app::mount`),
    /// the displays in the scene much smaller and so with stronger lines.
    fn mount(self) -> [f32; 3] {
        let (scene, page) = ([0.016, 0.050, 0.0565], [0.010, 0.0235, 0.027]);
        std::array::from_fn(|i| mix(scene[i], page[i], self.page))
    }
    // A front-wall album still follows the subtitle transition even when
    // there is no lyric document and hence no card below the scene.
    fn card_amount(self, assets: &Assets) -> f32 {
        if assets.lyrics.is_some() {
            self.subtitle()
        } else {
            0.
        }
    }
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
    /// The camera's own region in the composite. Captions and floating
    /// displays have independent space, including during instrumental gaps.
    pub scene_uv: Rect,
    /// Video has no egui panel behind the lyrics. Its card is drawn in
    /// the scene pass below the glyphs, using the same paper and border.
    pub video_card: Option<Rect>,
    pub aspect: f32,
    pub rows: Vec<Row>,
    /// Only the live player can pin the viewport or point to a row.
    /// Neither changes the singing clock or the export's static line.
    pub browse: Option<usize>,
    pub hovered: Option<usize>,
    pub cover: Option<Rect>,
    /// Subtitle cards keep their own plane and clock when album details
    /// are projected on the front wall above them.
    pub album_plane: Option<Plane>,
    /// Opacity of the modelled room's front wall at this camera angle.
    pub wall_opacity: f32,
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
    mounted(size, area, aspect, 0.)
}

/// The largest picture whose mount, `reach` of its longer side all around,
/// stays within `area`.
fn mounted(size: [u32; 2], area: Rect, aspect: f32, reach: f32) -> Rect {
    let size = vec2(size[0].max(1) as f32, size[1].max(1) as f32);
    let whole = size + Vec2::splat(2. * reach * size.max_elem());
    let unit = (area.width() * aspect / whole.x).min(area.height() / whole.y);
    Rect::from_center_size(area.center(), size * unit * vec2(1. / aspect, 1.))
}

/// Coordinates relative to the glass. Layout and painting must agree on the
/// entire silhouette, including the translucent part of the shadow.
pub(super) struct FloatingShell {
    pub outer: Rect,
    pub inner: Rect,
    pub shift: Vec2,
    pub seam: Vec2,
    pub shadows: [(Rect, f32); 3],
}

impl FloatingShell {
    pub fn new(pose: Pose, aspect: f32, depth: f32) -> Self {
        let strength = pose.floating();
        let scale = mix(2.2, 1., pose.full) * strength;
        let unit = vec2(1. / aspect.max(0.2), 1.);
        let rim = unit * (0.014 * scale);
        let shift = unit * vec2(0.72, 1.) * (depth.clamp(0.5, Style::MAX_DEPTH) * 0.011 * scale);
        let glass = rect(0., 0., 1., 1.);
        let outer = glass.expand2(rim);
        let shadows = [(1.45, 0.055), (0.85, 0.085), (0.35, 0.11)].map(|(spread, alpha)| {
            let blur = shift * vec2(0.35, 0.45) + rim * (0.85 * spread);
            let offset = shift * vec2(0.9 + 0.35 * spread, 1.05 + 0.45 * spread);
            let area = Rect::from_min_max(
                outer.min + offset - blur * vec2(0.25, 0.15),
                outer.max + offset + blur * vec2(0.65, 0.75),
            );
            (area, alpha * strength)
        });
        Self {
            outer,
            inner: glass.expand2(rim * 0.48),
            shift,
            seam: (unit * 0.002).min(shift * 0.25),
            shadows,
        }
    }

    fn bounds(&self) -> Rect {
        let rear = self.outer.translate(self.shift + vec2(0., self.seam.y));
        self.shadows
            .iter()
            .fold(self.outer.union(rear), |bounds, &(r, _)| bounds.union(r))
    }
}

fn floating_region(pose: Pose, aspect: f32, head: f32, flat: Rect) -> (Rect, f32) {
    let h = mix((aspect * 0.14).clamp(0.125, 0.215), 0.455, pose.full);
    let w = (h * mix(5.0, 2.48, pose.full) / aspect).clamp(0.66, 0.92);
    let share = (pose.floating() / (1. - pose.inset()).max(0.00001)).clamp(0., 1.);
    let glass = flat.lerp_towards(&rect((1. - w) * 0.5, head, w, h), share);
    // Reserve the thickest shell so changing thickness never moves the
    // camera or reflows the lyrics. Fit the interpolated glass as well
    // since the page fills the canvas at the start of a transition.
    let bounds = FloatingShell::new(pose, aspect * glass.aspect_ratio(), Style::MAX_DEPTH).bounds();
    let margin = 0.01 * pose.floating();
    let scale = ((1. - 2. * margin) / (glass.width() * bounds.width())).min(1.);
    let size = glass.size() * scale;
    let x = ((1. - size.x) * 0.5).min(1. - margin - size.x * bounds.right());
    let panel = Rect::from_min_size(pos2(x, glass.top() - size.y * bounds.top()), size);
    let top = pose.floating() * (head + h * scale * bounds.height() + 0.008);
    (panel, top)
}

/// Lay out in normalized canvas coordinates, before evaluating the camera.
/// The live player leaves room for the object frame's lower border and
/// camera buttons. Video sizes scale with the shorter edge of the picture.
/// The stage's subtitle band: two lines, original over translation, flush
/// under the scene (`docs/LIBRARY_PLAN.md`, design A).
pub const SUBTITLE_BAND: f32 = 92.;
/// Padding above and below the caption text inside the band.
const CARD_PADDING: f32 = 8.;

fn regions(p: Pose, aspect: f32, card: f32, player: Option<(f32, f32)>) -> (Plane, Rect) {
    let (caption, gap, head, foot) = if let Some((height, separation)) = player {
        let h = height.max(1.);
        (
            // A very short stage still keeps most of its height for objects.
            (SUBTITLE_BAND - 2. * CARD_PADDING).min(h * 0.30) / h,
            (separation / h).min(0.5),
            (36. / h).min(0.18),
            0.,
        )
    } else {
        let margin = 0.018 * aspect.min(1.);
        (
            (aspect * 0.117).clamp(0.10, 0.21),
            2. * margin,
            0.084 * aspect.min(1.),
            margin,
        )
    };
    let bottom = 1. - card * (caption + gap);
    let flat = rect(0., 1. - caption - foot, 1., caption).lerp_towards(
        &rect(0., 0., 1., 1.),
        (p.page / (1. - p.physical).max(0.00001)).clamp(0., 1.),
    );
    if p.floating() <= 0. {
        return (Plane::flat(flat, aspect), rect(0., 0., 1., bottom));
    }
    let (floating, top) = floating_region(p, aspect, head, flat);
    let scene = rect(0., top, 1., bottom - top);
    (Plane::flat(floating, aspect), scene)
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
        let style = style.for_assets(Some(&assets));
        let amount = pose.card_amount(&assets);
        let (plane, scene_uv) = regions(pose, aspect, amount, None);
        let video_card = (amount >= 1.).then(|| {
            let dx = 0.018 / aspect.max(1.);
            rect(dx, 0., 1. - 2. * dx, 1.)
        });
        let mut frame = Self {
            assets,
            style,
            pose,
            ms,
            plane,
            scene_uv,
            video_card,
            aspect,
            rows: Vec::new(),
            browse: None,
            hovered: None,
            cover: None,
            album_plane: None,
            wall_opacity: 1.,
            badge: None,
            visible: true,
            lights: [1.; 3],
        };
        frame.arrange(page);
        frame
    }
    /// Fit the player's stage: the scene above, and under it the subtitle
    /// band, full width and flush, with no gap for a separate card.
    pub fn fit_player(&mut self, outer: Rect, inset: f32, page: usize) -> (Rect, Option<Rect>) {
        let amount = self.pose.card_amount(&self.assets);
        let mut canvas = outer.shrink(inset);
        // The object frame and the caption card have different insets.
        // Give the text the same padding above and below its own plane.
        canvas.max.y += (inset - CARD_PADDING) * amount;
        self.aspect = canvas.aspect_ratio();
        self.video_card = None;
        let separation = inset + CARD_PADDING;
        (self.plane, self.scene_uv) = regions(
            self.pose,
            self.aspect,
            amount,
            Some((canvas.height(), separation)),
        );
        if self.pose.full > 0. || self.compact_album() {
            self.arrange(page);
        }
        let card = (amount > 0.)
            .then(|| {
                let top = self.scene_rect(canvas).bottom() + inset;
                Rect::from_min_max(pos2(outer.left(), top), outer.max)
            })
            .filter(|r| r.height() >= 1.);
        (canvas, card)
    }
    #[cfg(video_export)]
    pub fn add_badge(&mut self, badge: Rect) {
        self.badge = Some(badge);
        if self.pose.floating() <= 0. {
            return;
        }
        let shell = FloatingShell::new(self.pose, self.plane.aspect, self.style.depths[1]);
        let [x, y, _, _] = self.plane.map(shell.bounds().min);
        if f32::midpoint(1., x) < badge.right() + 0.012 {
            let advance = (badge.bottom() + 0.02 - 0.5 * (1. - y)).max(0.);
            for pt in &mut self.plane.corners {
                pt[1] -= 2. * advance;
            }
            self.scene_uv.min.y += advance;
        }
    }
    pub fn scene_rect(&self, canvas: Rect) -> Rect {
        Rect::from_min_size(
            canvas.min + canvas.size() * self.scene_uv.min.to_vec2(),
            canvas.size() * self.scene_uv.size(),
        )
    }
    pub fn hit(&self, point: Pos2, stage: Rect) -> Option<Target> {
        if !self.visible || self.display_alpha() < 0.2 {
            return None;
        }
        if let Some(cover) = self.cover
            && self.wall_opacity >= 0.2
            && (self.album_plane.is_none() || self.scene_rect(stage).contains(point))
            && self
                .cover_plane()
                .unproject(point, stage)
                .is_some_and(|p| cover.contains(p))
        {
            return Some(Target::Cover);
        }
        let p = self.plane.unproject(point, stage)?;
        self.rows
            .iter()
            .find(|r| r.area.contains(p) && r.alpha > 0.2 && !r.outgoing)
            .map(|r| Target::Line(r.index))
    }
    pub fn can_browse(&self, point: Pos2, stage: Rect) -> bool {
        self.style.mode.full()
            && self.assets.lyrics.is_some()
            && self.visible
            && self.display_alpha() >= 0.2
            && self.plane.unproject(point, stage).is_some()
    }
    pub fn cover_plane(&self) -> Plane {
        self.album_plane.unwrap_or(self.plane)
    }
    /// The mount around a picture on its plane, from the outside in: where the
    /// line, the strip and the cut end.
    pub(super) fn mount(&self, picture: Rect) -> [Rect; 3] {
        let aspect = self.cover_plane().aspect;
        let side = picture.height().max(picture.width() * aspect);
        let [cut, strip, line] = self.pose.mount();
        [line, strip, cut].map(|reach| picture.expand2(vec2(1. / aspect, 1.) * side * reach))
    }
    pub fn display_alpha(&self) -> f32 {
        // The caption under an album wall and floating screens stay legible.
        self.pose.shown * mix(1., self.wall_opacity, self.pose.inset())
    }
    pub fn cover_amount(&self) -> f32 {
        if self.compact_album() || self.album_plane.is_some() {
            1.
        } else {
            self.pose.full
        }
    }
    pub fn mount_album(&mut self, plane: Plane) {
        if let Some(art) = &self.assets.art {
            self.album_plane = Some(plane);
            self.cover = Some(mounted(
                art.size,
                rect(0.16, 0.06, 0.68, 0.56),
                plane.aspect,
                self.pose.mount()[2],
            ));
        }
    }
    fn active_area(&self) -> Option<Rect> {
        let cover = self.cover.map(|r| self.mount(r)[0]);
        if self.assets.lyrics.is_none() {
            return cover.map(|r| r.union(rect(0.08, r.bottom(), 0.84, 0.96 - r.bottom())));
        }
        if self.album_plane.is_some() {
            return cover.map(|r| r.union(rect(0.18, r.bottom(), 0.64, 0.25)));
        }
        self.rows
            .iter()
            .filter(|r| r.active && !r.outgoing)
            .map(|r| r.area)
            .reduce(Rect::union)
    }
    pub fn protected(&self, stage: Rect) -> Option<Rect> {
        self.protected_quad(stage)
            .map(|quad| Rect::from_points(&quad))
    }
    /// Clockwise in screen coordinates. Use the same projection for the
    /// object's fade and the bounding box reserved by the nameplates.
    pub fn protected_quad(&self, stage: Rect) -> Option<[Pos2; 4]> {
        if !self.visible
            || (!self.style.fade && (self.pose.physical > 0. || self.album_plane.is_some()))
        {
            return None;
        }
        let area = self.active_area()?;
        let corners = [
            area.left_top(),
            area.right_top(),
            area.right_bottom(),
            area.left_bottom(),
        ];
        let seen = corners.map(|point| self.cover_plane().map(point));
        // A corner beside or behind the eye has no place on the stage.
        if seen.iter().any(|[.., w]| *w < 1e-3) {
            return None;
        }
        Some(seen.map(|[x, y, _, w]| stage.min + vec2(1. + x / w, 1. - y / w) * stage.size() * 0.5))
    }
    pub(super) fn compact_album(&self) -> bool {
        // The style already names the destination. Keep the compact cover
        // on stage on the return trip too. Physical + page includes Screen,
        // Wall and Page, while full accounts for just Wall and Page.
        self.style.screen_album()
            || (self.style.mode.full()
                && self.style.cover
                && self.style.screen_cover
                && self.pose.physical + self.pose.page > self.pose.full)
    }
    fn compact_side(&self) -> f32 {
        // A morphing display can cross the wide-screen breakpoint. Taper
        // the blend range to zero so a settled screen has one layout.
        const WIDE: f32 = 2.2;
        if self.pose.full <= 0. {
            f32::from(self.plane.aspect >= WIDE)
        } else {
            let span = 1.2 * (self.pose.full / 0.1).min(1.);
            ease(0.5 + (self.plane.aspect - WIDE) / span)
        }
    }
    pub(super) fn side_credit_amount(&self) -> f32 {
        if self.assets.lyrics.is_none() || self.album_plane.is_some() || !self.compact_album() {
            return 0.;
        }
        self.compact_side() * ease((0.7 - self.pose.full) / 0.4)
    }
    pub(super) fn cover_above(&self) -> f32 {
        let full = self.pose.full;
        if !self.compact_album() || full >= 1. {
            return f32::from(self.plane.aspect < 1.12);
        }
        // A portrait page ends with the album above the lyrics. Move it
        // there after the side credits have faded and the rows have shrunk.
        ease((full - 0.7) / 0.3) * ease((1.12 - self.plane.aspect) / (1. - full))
    }
    fn reserve_cover(&mut self) -> (f32, f32) {
        self.cover = None;
        let full = self.pose.full;
        let aspect = self.plane.aspect;
        let compact = self.compact_album();
        let Some(art) = self.assets.art.as_ref().filter(|_| self.style.cover) else {
            return (0., 0.);
        };
        if !compact && full <= 0. {
            return (0., 0.);
        }
        let reach = self.pose.mount()[2];
        let fit = |area| mounted(art.size, area, aspect, reach);
        if self.assets.lyrics.is_none() {
            self.cover = Some(fit(rect(0.08, 0.06, 0.84, 0.56)));
            return (0., 0.);
        }
        let mut cover = fit(rect(0.036, 0.12, 0.267, 0.59));
        let mut margin = 0.338 * full;
        if compact {
            let side = self.compact_side();
            let stacked = fit(rect(0.02, 0.065, 0.26, 0.50));
            let slot = rect(0.022, 0.10, 0.185, 0.80);
            let fitted = fit(slot);
            // Its mount stands against the left end of the slot.
            let left = self.mount(fitted)[0].left();
            let beside = fitted.translate(vec2(slot.left() - left, 0.));
            cover = stacked
                .lerp_towards(&beside, side)
                .lerp_towards(&cover, full);
            margin += mix(0.30, 0.39, side) * (1. - full);
        }
        let above = self.cover_above();
        if above > 0. {
            let header = fit(rect(0.18, 0.025, 0.64, 0.185));
            cover = cover.lerp_towards(&header, above);
        }
        self.cover = Some(cover);
        (margin * (1. - above), 0.345 * full * above)
    }
    pub fn follow_line(&self, doc: &super::LyricsDocument) -> usize {
        if self.pose.floating() > 0. {
            doc.context_line(self.ms)
        } else {
            doc.lines
                .partition_point(|l| l.start <= self.ms)
                .saturating_sub(1)
        }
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
            self.browse
                .unwrap_or_else(|| self.follow_line(doc))
                .min(doc.lines.len() - 1)
        } else {
            page.min(doc.lines.len() - 1)
        };
        let active = if doc.timed {
            doc.at(self.ms)
        } else {
            Some(cursor)
        };
        let t = self.ms.saturating_sub(doc.lines[cursor].start);
        let mut scroll = if doc.timed && self.browse.is_none() && cursor > 0 && self.style.scroll {
            (1. - (t as f32 / 450.).clamp(0., 1.)).powi(3)
        } else {
            0.
        };
        let opacity = |distance: f32| {
            if self.style.dim {
                (0.85 - distance * 0.18).clamp(0.24, 0.76)
            } else {
                0.72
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
        let keep = self.pose.floating() > 0.;
        let cue = |clock, current: Option<usize>| {
            current.or_else(|| keep.then(|| doc.context_line(clock)))
        };
        let has_translation = |i: usize| !doc.lines[i].translation.is_empty();
        let main = cue(self.ms, active);
        let delayed_ms = self.ms.saturating_sub(i64::from(self.style.delay.min(600)));
        let delayed = if paired && doc.timed {
            doc.at(delayed_ms)
        } else {
            active
        };
        let secondary = if paired {
            cue(delayed_ms, delayed).filter(|&i| has_translation(i))
        } else {
            None
        };
        // Both rows share the two slots until the previous translation has
        // left. Reserve them early for a translation that has yet to arrive.
        let pair = secondary.is_some() || (paired && main.is_some_and(has_translation));
        for (sub, clock, current, index) in [
            (false, self.ms, active, main),
            (true, delayed_ms, delayed, secondary),
        ] {
            let Some(i) = index else { continue };
            let l = &doc.lines[i];
            let use_translation = |index| sub || tr == Translation::Only && has_translation(index);
            let translated = use_translation(i);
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
            let previous = doc.at(l.start - 1);
            let mut phase =
                if doc.timed && duration > 0. && current.is_some() && (!keep || previous.is_some())
                {
                    ((clock - l.start) as f32 / duration).clamp(0., 1.)
                } else {
                    1.
                };
            if keep {
                phase = match self.style.effect {
                    Effect::Type => phase.max(
                        1. / (if translated { &l.translation } else { &l.text })
                            .chars()
                            .count()
                            .max(1) as f32,
                    ),
                    Effect::Wipe => phase.max(0.25),
                    _ => phase,
                };
            }
            let row = Row {
                index: i,
                area: area(0., sub, pair),
                active: current.is_some(),
                translated,
                alpha: if current.is_some() { 1. } else { 0.65 },
                phase,
                outgoing: false,
            };
            if phase < 1.
                && matches!(
                    self.style.effect,
                    Effect::Slide | Effect::Dissolve | Effect::Glitch
                )
                && let Some(previous) = previous
                && (!sub || has_translation(previous))
            {
                self.rows.push(Row {
                    index: previous,
                    translated: use_translation(previous),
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
    fn captions_have_their_own_click_area_outside_the_camera_and_its_border() {
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]song\n[00:00]translation"),
            ..Default::default()
        });
        for (w, h) in [(291., 260.), (780., 410.), (1200., 330.), (1080., 1920.)] {
            let outer = rect(20., 46., w, h);
            let style = Style::default();
            let mut frame = Frame::new(
                data.clone(),
                style,
                Pose::of(style),
                1300,
                0,
                outer.aspect_ratio(),
            );
            for inset in [0., 19.] {
                let canvas = if inset > 0. {
                    let (canvas, card) = frame.fit_player(outer, inset, 0);
                    let card = card.unwrap();
                    let bottom = frame.scene_rect(canvas).bottom() + inset;
                    // Flush under the scene, full width, and 92 px wherever
                    // the stage is tall enough to spare it.
                    assert!((card.top() - bottom).abs() < 0.001);
                    assert!((card.width() - outer.width()).abs() < 0.001);
                    if canvas.height() * 0.30 >= SUBTITLE_BAND - 2. * CARD_PADDING {
                        assert!((card.height() - SUBTITLE_BAND).abs() < 0.001, "{h}");
                    }
                    let center = frame.plane.map(pos2(0.5, 0.5));
                    let y = canvas.top() + canvas.height() * (1. - center[1]) * 0.5;
                    assert!((card.center().y - y).abs() < 0.001);
                    canvas
                } else {
                    outer
                };
                let border = frame.scene_rect(canvas).bottom() + inset;
                for r in &frame.rows {
                    let [x, y, _, _] = frame.plane.map(r.area.center());
                    let p = canvas.min + vec2(x + 1., 1. - y) * canvas.size() * 0.5;
                    assert!(p.y > border && p.y < canvas.bottom());
                    assert_eq!(frame.hit(p, canvas), Some(Target::Line(0)));
                }
                assert_eq!(frame.hit(frame.scene_rect(canvas).center(), canvas), None);
            }
        }
    }
    #[test]
    fn only_the_floating_screen_retains_context_across_rests() {
        let data = Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:01]first[00:02]\n[00:03]\n[00:04]next[00:05]"),
            ..Default::default()
        });
        for mode in [Mode::Wall, Mode::Screen] {
            let style = Style {
                mode,
                outside: true,
                ..Default::default()
            };
            for (t, idx) in [(0, 0), (2300, 0), (3750, 0), (5300, 2)] {
                let frame = Frame::new(data.clone(), style, Pose::of(style), t, 0, 1.6);
                assert!(
                    frame
                        .rows
                        .iter()
                        .any(|row| row.index == idx && row.alpha > 0.)
                );
                assert!(frame.rows.iter().all(|row| !row.active));
            }
        }
        let style = Style::default();
        assert!(
            Frame::new(data, style, Pose::of(style), 2300, 0, 1.6)
                .rows
                .is_empty()
        );
    }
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
    fn partially_translated_song() -> Arc<Assets> {
        Arc::new(Assets {
            lyrics: LyricsDocument::parse(
                b"[00:00]first\n[00:00]one\n[00:03]solo\n[00:06]third\n[00:06]three",
            ),
            ..Default::default()
        })
    }

    #[test]
    fn delayed_translation_keeps_its_slot_across_a_line_without_translation() {
        let assets = partially_translated_song();
        for mode in [Mode::Subtitles, Mode::Screen] {
            for effect in [Effect::Cut, Effect::Slide] {
                let style = Style {
                    mode,
                    effect,
                    ..Default::default()
                };
                let sample = |ms| Frame::new(assets.clone(), style, Pose::of(style), ms, 0, 1.6);
                for ms in [3000, 3100, 3179] {
                    let f = sample(ms);
                    let sub = f.rows.iter().find(|r| r.translated).unwrap();
                    assert_eq!(sub.text(&f), "one");
                    assert!(f.rows.iter().any(|r| r.text(&f) == "solo"));
                    assert!(
                        f.rows
                            .iter()
                            .filter(|r| !r.translated)
                            .all(|r| r.area.bottom() < sub.area.top())
                    );
                }
                let solo = sample(3180);
                assert!(
                    solo.rows
                        .iter()
                        .all(|r| !r.translated && (r.area.center().y - 0.5).abs() < 1e-6)
                );
                let waiting = sample(6100);
                assert!(
                    waiting
                        .rows
                        .iter()
                        .all(|r| !r.translated && r.area.center().y < 0.5)
                );
                let both = sample(6280);
                assert!(both.rows.iter().any(|r| r.text(&both) == "three"));
                assert!(both.rows.iter().all(|r| !r.text(&both).is_empty()));
            }
        }
    }

    #[test]
    fn outgoing_text_uses_the_previous_lines_own_translation_or_fallback() {
        let assets = partially_translated_song();
        for effect in [Effect::Slide, Effect::Dissolve, Effect::Glitch] {
            let style = Style {
                effect,
                translation: Translation::Only,
                ..Default::default()
            };
            for (ms, old, new) in [(3100, "one", "solo"), (6100, "solo", "three")] {
                let f = Frame::new(assets.clone(), style, Pose::of(style), ms, 0, 1.6);
                assert_eq!(f.rows.len(), 2);
                assert!(f.rows[0].outgoing);
                assert_eq!(f.rows[0].text(&f), old);
                assert_eq!(f.rows[1].text(&f), new);
            }
        }
    }

    #[test]
    fn a_cover_and_its_mount_keep_to_their_slot_on_every_display() {
        use crate::lyrics::{Mode, TrackArtwork};
        let glass = rect(0., 0., 1., 1.);
        for size in [[300, 300], [300, 500], [500, 300]] {
            for lyrics in [false, true] {
                let data = Arc::new(Assets {
                    art: Some(Arc::new(TrackArtwork {
                        size,
                        rgba: Vec::new(),
                    })),
                    lyrics: lyrics
                        .then(|| LyricsDocument::parse(b"[00:00]song"))
                        .flatten(),
                    ..Default::default()
                });
                let check = |frame: &Frame, slot: Rect| {
                    let aspect = frame.cover_plane().aspect;
                    let cover = frame.cover.unwrap();
                    let [line, strip, cut] = frame.mount(cover);
                    let ratio = cover.aspect_ratio() * aspect * size[1] as f32 / size[0] as f32;
                    assert!((ratio - 1.).abs() < 0.001, "{ratio}");
                    assert!(slot.expand(0.0001).contains_rect(line), "{line:?} {slot:?}");
                    for (outer, inner) in [(line, strip), (strip, cut), (cut, cover)] {
                        // As wide at the sides as above and below, in the
                        // display's own proportions.
                        let sides = (outer.width() - inner.width()) * aspect;
                        let ends = outer.height() - inner.height();
                        assert!(ends > 0. && (sides - ends).abs() < 0.0001);
                    }
                    assert!(frame.rows.iter().all(|r| !r.area.intersects(line)));
                };
                for (mode, aspect) in [Mode::Screen, Mode::Wall, Mode::Page]
                    .into_iter()
                    .flat_map(|m| [0.5625, 1., 1.6, 2.4].map(|a| (m, a)))
                {
                    for outside in [false, true] {
                        let style = Style {
                            mode,
                            outside,
                            screen_cover: true,
                            ..Style::default()
                        };
                        let pose = Pose::of(style);
                        check(
                            &Frame::new(data.clone(), style, pose, 900, 0, aspect),
                            glass,
                        );
                    }
                }
                let style = Style {
                    mode: Mode::Subtitles,
                    wall_cover: true,
                    ..Style::default()
                };
                let mut frame = Frame::new(data, style, Pose::of(style), 900, 0, 1.6);
                frame.rows.clear();
                for aspect in [1.1, 2.1, 3.] {
                    frame.mount_album(Plane::flat(glass, aspect));
                    check(&frame, rect(0.16, 0.06, 0.68, 0.56));
                }
            }
        }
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
