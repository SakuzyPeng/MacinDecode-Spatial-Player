//! A picture is sampled, not advanced: seeking into the middle of a scan,
//! a word, or a line movement produces exactly the same picture.
#![allow(
    clippy::cast_precision_loss,
    reason = "bounded lyric intervals and viewport coordinates"
)]
use super::{Assets, Effect, LyricLine, LyricsDocument, Mode, Style, Translation};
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

/// A wall or a page moves on by one line in this many milliseconds, and a line
/// that is over gives up its highlight in the same time.
const STEP: f32 = 450.;
/// Where only the current line has a translation, the old one leaves while the
/// new one waits. That arrives when the list does, and there is never more
/// than one to read.
const LEAVE: f32 = 400.;
const WAIT: f32 = 130.;
const ARRIVE: f32 = 320.;
/// A whole line (including its translation) fades within the list.
/// Leave the hairline at the edge of the glass clear.
const EDGE: f32 = 0.006;
const FADE_TOP: f32 = 0.060;
const FADE_BOTTOM: f32 = 0.042;
/// The translation's share of the original's row height and fitted type size.
pub(super) const TRANSLATION_SCALE: f32 = 0.75;
/// The slot of the cover on a screen that also has the lyrics, the space on
/// either side of the names beside it, and where their column ends.
const BESIDE: Rect = Rect {
    min: pos2(0.022, 0.10),
    max: pos2(0.207, 0.90),
};
pub(super) const BESIDE_GAP: f32 = 0.014;
pub(super) const BESIDE_END: f32 = 0.376;
/// The album's share of a portrait page once the list has opened.
pub(super) const ALBUM_HEADER: f32 = 0.345;
/// Objects that made way for the lyrics stay away through a rest shorter than
/// this, in which they would be back for only a moment.
const REST: i64 = 3_000;

/// How much of `span` has gone by at `now` since it began.
fn passed(began: i64, now: i64, span: f32) -> f32 {
    (now.saturating_sub(began) as f32 / span).clamp(0., 1.)
}

/// How the lines of a wall or a page are set. Until `full` is 1 the display is
/// still opening, from the one or two fixed rows of the double display.
#[derive(Clone, Copy)]
struct Setting {
    full: f32,
    /// What an album beside the lines takes from them.
    margin: f32,
    /// What an album above them leaves of the height.
    share: f32,
    /// From one line to the next.
    pitch: f32,
    /// The place of the current line.
    anchor: f32,
}

impl Setting {
    /// The two slots of a display that shows one line at a time.
    const DOUBLE: Self = Self {
        full: 0.,
        margin: 0.,
        share: 1.,
        pitch: 0.,
        anchor: 0.,
    };

    /// The original or the translation of a line, `away` places from the
    /// current one. `room` is how far the original has moved up for the other.
    fn row(self, sub: bool, room: f32, away: f32) -> Rect {
        let (double_y, double_height, offset, scale) = if sub {
            (0.735, 0.39, 0.059, TRANSLATION_SCALE)
        } else {
            (mix(0.5, 0.315, room), mix(0.55, 0.39, room), 0., 1.)
        };
        let y = self.anchor + away * self.pitch + (offset - 0.024 * room) * self.share;
        let h = mix(double_height, 0.066 * self.share, self.full) * scale;
        let padding = mix(0.035, 0.054, self.full);
        let x = padding + self.margin;
        rect(
            x,
            mix(double_y, y, self.full) - h * 0.5,
            1. - x - padding,
            h,
        )
    }

    fn edge_alpha(self, bounds: Rect, top: f32) -> f32 {
        let above = (bounds.top() - top) / self.share;
        let below = (1. - bounds.bottom()) / self.share;
        ease(((above - EDGE) / (FADE_TOP - EDGE)).min((below - EDGE) / (FADE_BOTTOM - EDGE)))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub index: usize,
    pub area: Rect,
    /// The original's slot when this is a secondary row. Its cue may have
    /// ended by the time the translation is drawn.
    pub(super) original_size: Option<Vec2>,
    pub active: bool,
    pub translated: bool,
    pub alpha: f32,
    pub phase: f32,
    pub outgoing: bool,
    /// How much of the highlight it has: all of it while it is sung, and on a
    /// wall or a page less and less of it afterwards.
    pub lit: f32,
}

/// Weights of the three artwork placements in a sampled export. A zero
/// sum hides the cover; intermediate sums fade it independently of text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArtMix {
    pub wall: f32,
    pub layout: f32,
    pub badge: f32,
}

#[derive(Clone)]
pub struct Frame {
    pub art_mix: Option<ArtMix>,
    /// Album niche still visible behind a lyric layout during a transfer.
    pub fading_wall: Option<Plane>,
    pub assets: Arc<Assets>,
    pub ms: i64,
    /// Where this run of playback or this clip began. A line that was over by
    /// then has not been heard and has nothing left to give up.
    pub since: i64,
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
    /// The line that a list has reached. The rows of a double line each belong
    /// to their own.
    reached: Option<usize>,
    /// Where the lines of a wall or a page begin: below the cover, if that is
    /// above them.
    list_top: f32,
    /// The place of the current line, and how far objects have to make way for
    /// it. It stays where it is while the lines move through it.
    line_place: Option<(Rect, f32)>,
    /// Only the live player can pin the viewport or point to a row.
    /// Neither changes the singing clock or the export's static line.
    pub browse: Option<usize>,
    pub hovered: Option<usize>,
    pub cover: Option<Rect>,
    /// The live player positions the album before hit testing. Reuse the
    /// resulting credit scale when the GPU paints that same frame.
    pub(super) page_credit_fit: Option<f32>,
    /// Subtitle cards keep their own plane and clock when album details
    /// are projected on the front wall above them.
    pub album_plane: Option<Plane>,
    /// Opacity of the modelled room's front wall at this camera angle.
    pub wall_opacity: f32,
    /// How strongly to fade objects and nameplates over this projection.
    pub fade_strength: f32,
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

#[cfg(all(video_export, feature = "master-export"))]
pub(crate) fn scene_uv_for_video(pose: Pose, card: f32, aspect: f32) -> Rect {
    regions(pose, aspect, card, None).1
}

impl Frame {
    #[cfg(test)]
    pub fn new(
        assets: Arc<Assets>,
        style: Style,
        pose: Pose,
        ms: i64,
        page: usize,
        aspect: f32,
    ) -> Self {
        Self::sample(assets, style, pose, [ms, i64::MIN], page, aspect, None)
    }

    /// Resolve the clock and browsing position before the first layout.
    pub fn sample(
        assets: Arc<Assets>,
        style: Style,
        pose: Pose,
        [ms, since]: [i64; 2],
        page: usize,
        aspect: f32,
        browse: Option<usize>,
    ) -> Self {
        let style = style.for_assets(Some(&assets));
        let amount = pose.card_amount(&assets);
        let (plane, scene_uv) = regions(pose, aspect, amount, None);
        let video_card = (amount >= 1.).then(|| {
            let dx = 0.018 / aspect.max(1.);
            rect(dx, 0., 1. - 2. * dx, 1.)
        });
        let mut frame = Self {
            art_mix: None,
            fading_wall: None,
            assets,
            style,
            pose,
            ms,
            since,
            plane,
            scene_uv,
            video_card,
            aspect,
            rows: Vec::new(),
            reached: None,
            list_top: 0.,
            line_place: None,
            browse,
            hovered: None,
            cover: None,
            page_credit_fit: None,
            album_plane: None,
            wall_opacity: 1.,
            fade_strength: 1.,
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
    pub(super) fn list_clip(&self) -> Rect {
        rect(0., self.list_top, 1., 1. - self.list_top)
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
        if !self.list_clip().contains(p) {
            return None;
        }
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
    /// What is read on a display, the current line or the album, and how far
    /// objects have to make way for it.
    fn reading(&self) -> Option<(Rect, f32)> {
        let cover = self.cover.map(|r| self.mount(r)[0]);
        let album = if self.assets.lyrics.is_none() {
            cover.map(|r| r.union(rect(0.08, r.bottom(), 0.84, 0.96 - r.bottom())))
        } else if self.album_plane.is_some() {
            cover.map(|r| r.union(rect(0.18, r.bottom(), 0.64, 0.25)))
        } else {
            return self.line_place;
        };
        album.map(|area| (area, 1.))
    }
    pub fn protected(&self, stage: Rect) -> Option<(Rect, f32)> {
        self.protected_quad(stage)
            .map(|(quad, amount)| (Rect::from_points(&quad), amount))
    }
    /// Clockwise in screen coordinates. Use the same projection for the
    /// object's fade and the bounding box reserved by the nameplates.
    pub fn protected_quad(&self, stage: Rect) -> Option<([Pos2; 4], f32)> {
        if !self.visible
            || self.fade_strength <= 0.
            || (!self.style.fade && (self.pose.physical > 0. || self.album_plane.is_some()))
        {
            return None;
        }
        let (area, amount) = self.reading().filter(|(_, amount)| *amount > 0.)?;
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
        let quad =
            seen.map(|[x, y, _, w]| stage.min + vec2(1. + x / w, 1. - y / w) * stage.size() * 0.5);
        Some((quad, amount * self.fade_strength))
    }
    pub(super) fn compact_album(&self) -> bool {
        // The style already names the destination. Keep the compact cover
        // on stage on the return trip too. Physical + page includes Screen,
        // Wall and Page, while full accounts for just Wall and Page.
        self.style.screen_album()
            || (self.style.mode.full()
                && self.style.display_cover()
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
        self.page_credit_fit = None;
        let full = self.pose.full;
        let aspect = self.plane.aspect;
        let compact = self.compact_album();
        let Some(art) = self
            .assets
            .art
            .as_ref()
            .filter(|_| self.style.display_cover())
        else {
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
            let fitted = fit(BESIDE);
            // Its mount stands against the left end of the slot.
            let left = self.mount(fitted)[0].left();
            let beside = fitted.translate(vec2(BESIDE.left() - left, 0.));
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
        let space = self.art_mix.map_or(1., |a| a.layout);
        (
            margin * (1. - above) * space,
            ALBUM_HEADER * full * above * space,
        )
    }
    /// The column that a cover leaves for the names beside it on a screen of
    /// the usual shape, and the height of the cover with its mount, both in
    /// parts of the screen's width.
    pub(super) fn usual_column(&self) -> Vec2 {
        const ASPECT: f32 = 5.;
        let picture = self.assets.art.as_ref().map_or([1; 2], |art| art.size);
        let reach = Pose {
            page: 0.,
            ..self.pose
        }
        .mount()[2];
        let cover = mounted(picture, BESIDE, ASPECT, reach);
        let longer = cover.height().max(cover.width() * ASPECT);
        let whole = cover.size() + vec2(1. / ASPECT, 1.) * 2. * longer * reach;
        let left = BESIDE.left() + whole.x + BESIDE_GAP;
        vec2(BESIDE_END - left, whole.y / ASPECT)
    }

    /// What is left at `now` of a step the list began at some time. It sets
    /// off quickly and settles.
    fn ahead(&self, began: i64, now: i64) -> f32 {
        if self.style.scroll {
            (1. - passed(began, now, STEP)).powi(3)
        } else {
            f32::from(now < began)
        }
    }

    /// Sum only the unfinished steps between lines with text. The first
    /// line is already in place before it starts.
    fn scroll(&self, doc: &LyricsDocument, cursor: usize) -> f32 {
        if !doc.timed || !self.style.scroll || self.browse.is_some() {
            return 0.;
        }
        (1..=cursor)
            .rev()
            .map(|slot| self.ahead(doc.lines[doc.nonempty[slot]].start, self.ms))
            .take_while(|ahead| *ahead > 0.)
            .sum()
    }

    /// How far a line has made room for its translation, and how much of the
    /// translation there is. If only one line has it, that is the one the list
    /// has reached, and it keeps it through a rest.
    fn pairing(&self, line: &LyricLine, next: Option<i64>) -> [f32; 2] {
        if self.style.translation == Translation::All {
            return [1.; 2];
        }
        // A closing stamp may precede the next line by an entire rest.
        if line.end.is_some_and(|end| end <= self.since) {
            return [0.; 2];
        }
        let began = line.start;
        let until = next.map_or(self.ms, |next| next.min(self.ms));
        let room = 1. - self.ahead(began, until);
        let part = ease((until.saturating_sub(began) as f32 - WAIT) / ARRIVE);
        next.map_or([room, part], |next| {
            let gone = ease(passed(next, self.ms, LEAVE));
            [room * self.ahead(next, self.ms), part * (1. - gone)]
        })
    }

    pub fn arrange(&mut self, page: usize) {
        let (margin, top) = self.reserve_cover();
        self.list_top = top;
        self.line_place = None;
        self.reached = None;
        self.rows.clear();
        let Some(doc) = &self.assets.lyrics else {
            return;
        };
        if doc.nonempty.is_empty() || self.pose.shown <= 0. {
            return;
        }
        let cursor = if doc.timed {
            self.browse.map_or_else(
                || doc.started(self.ms).saturating_sub(1),
                |line| doc.nonempty.partition_point(|&i| i < line),
            )
        } else {
            page
        }
        .min(doc.nonempty.len() - 1);
        let active = if doc.timed {
            doc.at(self.ms)
        } else {
            Some(doc.nonempty[cursor])
        };
        let paired = matches!(
            self.style.translation,
            Translation::All | Translation::Current
        ) && doc.has_translations;
        let share = 1. - top;
        let embedded = self.pose.physical * (1. - self.pose.outside);
        let setting = Setting {
            full: self.pose.full,
            margin,
            share,
            // The embedded wall shows one more pair below the current line.
            // Keep the type size and fit the last translation by tightening
            // the space between lines.
            pitch: share
                * if paired {
                    mix(0.156, 0.148, embedded)
                } else {
                    mix(0.111, 0.102, embedded)
                },
            anchor: top + share * mix(0.43, 0.30, embedded),
        };
        // In a song with translations it has room for one, whether or not the
        // line does, so that nothing changes from line to line.
        let place = if paired {
            setting.row(false, 1., 0.).union(setting.row(true, 1., 0.))
        } else {
            setting.row(false, 0., 0.)
        };
        let delay = if paired && self.pose.full <= 0. {
            i64::from(self.style.delay.min(600))
        } else {
            0
        };
        // Keep a small margin for the ink as it moves between pixel rows.
        // Tightening a pair must not let a cube cover the last few dots.
        let place = place.expand2(vec2(0., EDGE * share * setting.full));
        self.line_place = Some((place, self.kept_clear(doc, delay)));
        if self.pose.full > 0. {
            self.reached = Some(doc.nonempty[cursor]);
            self.rows = self.list(doc, cursor, active, paired, setting);
        } else {
            self.double_lines(active, paired, setting, delay);
        }
    }

    /// How far objects have to make way for the current line: altogether while
    /// one is sung and through a short rest. In a longer one they come back,
    /// and are out of the way again when the next line begins.
    fn kept_clear(&self, doc: &LyricsDocument, delay: i64) -> f32 {
        if !doc.timed || doc.at(self.ms).is_some() {
            return 1.;
        }
        let (begun, coming) = doc.nonempty.split_at(doc.started(self.ms));
        // A delayed translation leaves that much later than its line.
        let over = begun.last().and_then(|&i| {
            let line = &doc.lines[i];
            let late = if line.translation.is_empty() {
                0
            } else {
                delay
            };
            line.end.map(|end| end + late)
        });
        let next = coming.first().map(|&i| doc.lines[i].start);
        if let (Some(over), Some(next)) = (over, next)
            && next.saturating_sub(over) < REST
        {
            return 1.;
        }
        let after = over.map_or(0., |over| 1. - ease(passed(over, self.ms, STEP)));
        let before = next.map_or(0., |next| 1. - ease(passed(self.ms, next, STEP)));
        after.max(before)
    }

    /// The lines around the cursor on a wall or a page. A line lights up at
    /// once when it is sung. What it loses afterwards it loses gradually, by
    /// the lyric clock, while the list moves on.
    fn list(
        &self,
        doc: &LyricsDocument,
        cursor: usize,
        active: Option<usize>,
        paired: bool,
        setting: Setting,
    ) -> Vec<Row> {
        let on_dots = |value: f32, dots: f32| {
            if self.style.pixel {
                (value * dots).round() / dots
            } else {
                value
            }
        };
        let opacity = |distance: f32| {
            if self.style.dim {
                (0.85 - distance * 0.18).clamp(0.24, 0.76)
            } else {
                0.72
            }
        };
        // Limit the combined scroll by the lowest possible extent of the
        // active line, even before it has made room for its translation.
        let bottom = setting.row(paired, 0., 0.).bottom();
        let travel = (1. - bottom - FADE_BOTTOM * setting.share).max(0.);
        let scroll = on_dots(self.scroll(doc, cursor), if paired { 35. } else { 25. })
            .min(travel / setting.pitch);
        let mut rows = Vec::new();
        for slot in cursor.saturating_sub(10)..(cursor + 11).min(doc.nonempty.len()) {
            let index = doc.nonempty[slot];
            let line = &doc.lines[index];
            let active = active == Some(index);
            let away = slot as f32 - cursor as f32 + scroll;
            let distance = away.abs();
            let (lit, alpha) = if active {
                (1., 1.)
            } else {
                let lit = line
                    .end
                    .filter(|end| *end > self.since && *end <= self.ms)
                    .map_or(0., |end| 1. - ease(passed(end, self.ms, STEP)));
                let arrived = ease((setting.full - 0.67 - distance.min(5.) * 0.025) / 0.20);
                (lit, arrived * (opacity(distance) * (1. - lit) + lit))
            };
            let [room, part] = if paired && !line.translation.is_empty() {
                let next = doc.nonempty.get(slot + 1).map(|&i| doc.lines[i].start);
                self.pairing(line, next)
            } else {
                [0.; 2]
            };
            // Making room is a step of five dots, much like those of the scroll.
            let room = on_dots(room, 5.);
            let main = setting.row(false, room, away);
            let sub = setting.row(true, room, away);
            let bounds = if part > 0. { main.union(sub) } else { main };
            let edge = setting.edge_alpha(bounds, self.list_top);
            if edge <= 0. {
                continue;
            }
            for (sub, area) in [(false, main), (true, sub)] {
                let part = if sub { part } else { 1. };
                if part <= 0. {
                    continue;
                }
                rows.push(Row {
                    index,
                    area,
                    original_size: sub.then(|| main.size()),
                    active,
                    translated: sub
                        || self.style.translation == Translation::Only
                            && !line.translation.is_empty(),
                    alpha: alpha * part * edge,
                    phase: 1.,
                    outgoing: false,
                    lit,
                });
            }
        }
        rows
    }

    fn double_lines(&mut self, active: Option<usize>, paired: bool, setting: Setting, delay: i64) {
        let Some(doc) = &self.assets.lyrics else {
            return;
        };
        let tr = self.style.translation;
        let keep = self.pose.floating() > 0.;
        let cue = |clock, current: Option<usize>| {
            current.or_else(|| keep.then(|| doc.context_line(clock)))
        };
        let has_translation = |i: usize| !doc.lines[i].translation.is_empty();
        // Every row has the slot of its own line from its first moment to its
        // last. The other row changes before it or after it.
        let slot = |sub, i| setting.row(sub, f32::from(paired && has_translation(i)), 0.);
        let main = cue(self.ms, active);
        let delayed_ms = self.ms.saturating_sub(delay);
        let delayed = if paired && doc.timed {
            doc.at(delayed_ms)
        } else {
            active
        };
        // A line without a translation has both slots to itself. The last
        // translation makes way for it at once.
        let alone_since = |i: usize| {
            let begun = &doc.nonempty[..doc.started(self.ms)];
            let mut later = begun.iter().rev().take_while(|&&later| later > i);
            doc.timed && later.any(|&later| !has_translation(later))
        };
        let secondary = if paired {
            cue(delayed_ms, delayed).filter(|&i| has_translation(i) && !alone_since(i))
        } else {
            None
        };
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
                area: slot(sub, i),
                original_size: sub.then(|| slot(false, i).size()),
                active: current.is_some(),
                translated,
                alpha: if current.is_some() { 1. } else { 0.65 },
                phase,
                outgoing: false,
                lit: f32::from(current.is_some()),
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
                    area: slot(sub, previous),
                    original_size: sub.then(|| slot(false, previous).size()),
                    translated: use_translation(previous),
                    active: false,
                    outgoing: true,
                    lit: 0.,
                    ..row
                });
            }
            self.rows.push(row);
        }
    }
}

impl Frame {
    /// What a line of subtitles says while it is sung, each text with its slot.
    pub(super) fn caption(&self, line: usize) -> [Option<(&str, Rect)>; 2] {
        let Some(line) = self.assets.lyrics.as_ref().map(|doc| &doc.lines[line]) else {
            return [None; 2];
        };
        let (text, translation) = (line.text.as_str(), line.translation.as_str());
        let slot = |sub, room| Setting::DOUBLE.row(sub, room, 0.);
        match self.style.translation {
            _ if translation.is_empty() => [Some((text, slot(false, 0.))), None],
            Translation::None => [Some((text, slot(false, 0.))), None],
            Translation::Only => [Some((translation, slot(false, 0.))), None],
            Translation::All | Translation::Current => [
                Some((text, slot(false, 1.))),
                Some((translation, slot(true, 1.))),
            ],
        }
    }

    /// The line by which a row is centred on the card of the subtitles.
    pub(super) fn caption_of(&self, row: &Row) -> usize {
        self.reached.unwrap_or(row.index)
    }
}

impl Row {
    pub(super) fn line<'a>(&self, frame: &'a Frame) -> &'a LyricLine {
        &frame
            .assets
            .lyrics
            .as_ref()
            .expect("a row belongs to a lyric document")
            .lines[self.index]
    }

    pub fn text<'a>(&self, frame: &'a Frame) -> &'a str {
        let line = self.line(frame);
        if self.translated {
            &line.translation
        } else {
            &line.text
        }
    }
    /// A slide divides the display at one moving edge. Each row moves only
    /// while that edge crosses its own slot, even if the slots differ in size.
    pub(super) fn slide(self, edge: f32) -> (Vec2, Rect) {
        let edge = edge.clamp(self.area.top(), self.area.bottom());
        if self.outgoing {
            (
                vec2(0., edge - self.area.bottom()),
                self.area.with_max_y(edge),
            )
        } else {
            (vec2(0., edge - self.area.top()), self.area.with_min_y(edge))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn a_line_without_a_translation_has_both_slots_from_the_start() {
        let assets = partially_translated_song();
        for mode in [Mode::Subtitles, Mode::Screen] {
            for effect in [Effect::Cut, Effect::Slide] {
                let style = Style {
                    mode,
                    effect,
                    ..Default::default()
                };
                let sample = |ms| Frame::new(assets.clone(), style, Pose::of(style), ms, 0, 1.6);
                let first = sample(2999);
                assert!(first.rows.iter().any(|r| r.text(&first) == "one"));
                for ms in [3000, 3100, 3179, 3180, 5000] {
                    let f = sample(ms);
                    assert!(f.rows.iter().all(|r| !r.translated), "{ms}");
                    let solo = f.rows.iter().find(|r| !r.outgoing).unwrap();
                    assert_eq!(solo.text(&f), "solo");
                    assert!((solo.area.center().y - 0.5).abs() < 1e-6);
                    // The line before it leaves from where it was.
                    for old in f.rows.iter().filter(|r| r.outgoing) {
                        assert_eq!(old.text(&f), "first");
                        assert_eq!(old.area, first.rows[0].area);
                    }
                }
                let waiting = sample(6100);
                let mut old = waiting.rows.iter().filter(|r| r.outgoing);
                assert!(old.all(|r| r.area == sample(5000).rows[0].area));
                assert!(
                    waiting
                        .rows
                        .iter()
                        .filter(|r| !r.outgoing)
                        .all(|r| !r.translated && r.area.center().y < 0.5)
                );
                let both = sample(6280);
                assert!(both.rows.iter().any(|r| r.text(&both) == "three"));
                assert!(both.rows.iter().all(|r| !r.text(&both).is_empty()));
            }
        }
    }

    #[test]
    fn a_translation_does_not_come_back_after_a_short_line_without_one() {
        let assets = Arc::new(Assets {
            lyrics: LyricsDocument::parse(
                b"[00:01]one\n[00:01]eins\n[00:02]la\n[00:02.100]two\n[00:02.100]zwei",
            ),
            ..Default::default()
        });
        let style = Style {
            delay: 600,
            effect: Effect::Cut,
            ..Default::default()
        };
        for ms in (1_600..4_000).step_by(20) {
            let f = Frame::new(assets.clone(), style, Pose::of(style), ms, 0, 1.6);
            let translation = f.rows.iter().find(|r| r.translated).map(|r| r.text(&f));
            let expected = match ms {
                ..2_000 => Some("eins"),
                2_000..2_700 => None,
                _ => Some("zwei"),
            };
            assert_eq!(translation, expected, "{ms}");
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

    fn frame(assets: &Arc<Assets>, style: Style, ms: i64, aspect: f32) -> Frame {
        Frame::new(assets.clone(), style, Pose::of(style), ms, 0, aspect)
    }

    /// Lines with rests, an empty cue, three in quick succession and one that
    /// has no translation. The cover stands above them on a narrow page.
    fn changing_song() -> Arc<Assets> {
        let lyrics = "[00:00]one[00:01.500]\n[00:00]eins\n[00:02]two[00:03]\n[00:02]zwei\n\
            [00:04]three[00:05]\n[00:04]drei\n[00:05.200]\n\
            [00:07]four[00:07.200]\n[00:07]vier\n[00:07.200]five[00:07.400]\n[00:07.200]fuenf\n\
            [00:07.400]six[00:09]\n[00:07.400]sechs\n[00:10]seven[00:11]\n\
            [00:11]eight[00:13]\n[00:11]acht\n[00:13]nine\n[00:13]neun\n[00:15]ten";
        Arc::new(Assets {
            lyrics: LyricsDocument::parse(lyrics.as_bytes()),
            art: Some(Arc::new(crate::lyrics::TrackArtwork {
                size: [300, 300],
                rgba: Vec::new(),
            })),
            ..Default::default()
        })
    }

    #[test]
    fn nothing_jumps_or_vanishes_while_the_lines_of_a_list_change() {
        const TICK: i64 = 5;
        let song = changing_song();
        let displays = [
            (Mode::Page, false, 1.6),
            (Mode::Page, false, 0.8),
            (Mode::Wall, false, 1.6),
            (Mode::Wall, true, 1.6),
        ];
        for (mode, outside, aspect) in displays {
            for translation in [Translation::All, Translation::Current, Translation::Only] {
                let style = Style {
                    mode,
                    outside,
                    translation,
                    ..Default::default()
                };
                let mut before = frame(&song, style, 0, aspect).rows;
                for ms in (1..3_000).map(|tick| tick * TICK) {
                    let current = frame(&song, style, ms, aspect);
                    let clip = current.list_clip();
                    let now = current.rows;
                    for row in &now {
                        assert!(clip.contains_rect(row.area), "{mode:?} {ms} {row:?}");
                        if translation == Translation::All
                            && !row.translated
                            && !song.lyrics.as_ref().unwrap().lines[row.index]
                                .translation
                                .is_empty()
                        {
                            let sub = now.iter().find(|r| r.index == row.index && r.translated);
                            assert!(
                                sub.is_some_and(|r| (r.alpha - row.alpha).abs() < 0.001),
                                "{mode:?} {ms} {row:?} {sub:?}"
                            );
                        }
                    }
                    let same =
                        |a: &Row, b: &Row| a.index == b.index && a.translated == b.translated;
                    for old in &before {
                        let new = now.iter().find(|new| same(old, new));
                        let seen = (
                            new.map_or(0., |new| new.alpha),
                            new.map_or(0., |new| new.lit),
                        );
                        assert!(
                            old.alpha - seen.0 < 0.12 && (new.is_none() || old.lit - seen.1 < 0.03),
                            "{mode:?} {outside} {translation:?} {ms}: {old:?} {new:?}"
                        );
                        if let Some(new) = new {
                            let step = new.area.center().y - old.area.center().y;
                            assert!(
                                step.abs() < 0.02,
                                "{mode:?} {translation:?} {ms}: {old:?} {new:?}"
                            );
                        }
                    }
                    for new in &now {
                        let old = before.iter().find(|old| same(old, new));
                        // Only the line that begins may light up at once.
                        let begins = new.active
                            && before
                                .iter()
                                .all(|old| !old.active || old.index != new.index);
                        assert!(
                            begins || new.alpha - old.map_or(0., |old| old.alpha) < 0.12,
                            "{mode:?} {outside} {translation:?} {ms}: {old:?} {new:?}"
                        );
                    }
                    before = now;
                }
            }
        }
    }

    #[test]
    fn a_list_at_rest_shows_whole_lines_each_in_its_place() {
        let song = |translated: bool| {
            let text = (0..16)
                .flat_map(|i| [(i, "line"), (i, "Zeile")])
                .filter(|(_, word)| translated || *word == "line")
                .map(|(i, word)| format!("[00:{:02}]{word} {i}\n", 2 * i))
                .collect::<Vec<_>>()
                .concat();
            Arc::new(Assets {
                lyrics: LyricsDocument::parse(text.as_bytes()),
                art: changing_song().art.clone(),
                ..Default::default()
            })
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.0001;
        // The last page is so narrow that the cover stands above the lines.
        for (mode, aspect, translated, places, anchor, pitch) in [
            (Mode::Page, 1.6, true, -2_isize..=3, 0.43_f32, 0.156_f32),
            (Mode::Page, 1.6, false, -3..=4, 0.43, 0.111),
            (Mode::Wall, 1.6, true, -1..=4, 0.30, 0.148),
            (Mode::Wall, 1.6, false, -2..=6, 0.30, 0.102),
            (Mode::Page, 0.6, true, -2..=3, 0.43, 0.156),
            (Mode::Page, 0.6, false, -3..=4, 0.43, 0.111),
        ] {
            for translation in [Translation::All, Translation::Current] {
                let style = Style {
                    mode,
                    translation,
                    ..Default::default()
                };
                let shown = frame(&song(translated), style, 13_000, aspect);
                let top = if aspect < 1. { 0.345 } else { 0. };
                assert!(near(shown.list_top, top));
                let mut rows = shown.rows.iter();
                for place in places.clone() {
                    let pair = translated && (translation == Translation::All || place == 0);
                    let y = anchor + place as f32 * pitch;
                    let alpha = if place == 0 {
                        1.
                    } else {
                        (0.85 - place.abs() as f32 * 0.18).clamp(0.24, 0.76)
                    };
                    for (sub, y) in [
                        (false, y - if pair { 0.024 } else { 0. }),
                        (true, y + 0.035),
                    ] {
                        if sub && !pair {
                            continue;
                        }
                        let row = rows.next().unwrap();
                        assert_eq!(
                            (6_usize.checked_add_signed(place), sub),
                            (Some(row.index), row.translated)
                        );
                        let y = top + (1. - top) * y;
                        assert!(near(row.area.center().y, y), "{mode:?} {place} {row:?}");
                        assert!(near(row.alpha, alpha), "{mode:?} {place} {row:?}");
                        assert!(near(row.lit, f32::from(place == 0)));
                        assert!(row.area.top() > top && row.area.bottom() < 1.);
                    }
                }
                assert!(rows.next().is_none());
            }
        }
    }

    #[test]
    fn a_translation_stands_much_closer_to_its_own_line_than_to_the_next() {
        let song = changing_song();
        for (mode, outside, aspect, above) in [
            (Mode::Page, false, 1.6, false),
            (Mode::Page, false, 0.6, true),
            (Mode::Wall, false, 1.6, false),
            (Mode::Wall, true, 1.6, false),
        ] {
            let style = Style {
                mode,
                outside,
                ..Default::default()
            };
            let shown = frame(&song, style, 4_900, aspect);
            assert_eq!(shown.list_top > 0.3, above);
            let text = |row: &Row| row.area.scale_from_center2(vec2(1., 0.8));
            let mut pairs = 0;
            for three in shown.rows.windows(3) {
                let [own, translation, next] = three else {
                    unreachable!()
                };
                if !translation.translated || own.translated || next.translated {
                    continue;
                }
                let near = text(translation).top() - text(own).bottom();
                let far = text(next).top() - text(translation).bottom();
                assert!(
                    near > 0. && far > 3. * near,
                    "{mode:?} {aspect}: {near} {far}"
                );
                pairs += 1;
            }
            assert!(pairs > 1, "{mode:?} {aspect}");
        }
    }

    #[test]
    fn a_translation_stays_through_a_rest_and_leaves_before_the_next_arrives() {
        let song = changing_song();
        let style = Style {
            mode: Mode::Page,
            translation: Translation::Current,
            ..Default::default()
        };
        let row = |ms, line, sub| {
            let shown = frame(&song, style, ms, 1.6).rows;
            shown
                .into_iter()
                .find(|r| r.index == line && r.translated == sub)
        };
        // "two" is sung from 2 s to 3 s, and "three" begins at 4 s.
        for sub in [false, true] {
            let [active, rest] = [2_900, 3_900].map(|ms| row(ms, 1, sub).unwrap());
            assert_eq!(active.area, rest.area);
            assert!((active.alpha - 1.).abs() < 0.001 && (rest.alpha - 0.76).abs() < 0.001);
            assert!(active.active && !rest.active && rest.lit <= 0.);
        }
        let leaving = row(4_200, 1, true).unwrap();
        assert!((0.2..0.6).contains(&leaving.alpha) && leaving.area.top() < 0.4);
        assert!(row(4_400, 1, true).is_none() && row(4_400, 1, false).is_some());
        for ms in (4_000..4_600).step_by(5) {
            let legible = [1, 2].map(|line| row(ms, line, true).is_some_and(|r| r.alpha > 0.4));
            assert_ne!(legible, [true; 2], "{ms}");
        }
        assert!((row(4_450, 2, true).unwrap().alpha - 1.).abs() < 0.001);
    }

    #[test]
    fn empty_stamps_end_the_highlight_but_add_no_steps_to_the_list() {
        use std::fmt::Write as _;
        let mut text = String::from("[00:00]\n[00:01]one\n[00:01]eins\n");
        for ms in 2_000..6_000 {
            writeln!(text, "[00:0{}.{:03}]", ms / 1000, ms % 1000).unwrap();
        }
        text.push_str("[00:06]two\n[00:06]zwei");
        let song = Arc::new(Assets {
            lyrics: LyricsDocument::parse(text.as_bytes()),
            ..Default::default()
        });
        for (mode, outside) in [(Mode::Page, false), (Mode::Wall, false), (Mode::Wall, true)] {
            let style = Style {
                mode,
                outside,
                translation: Translation::Current,
                ..Default::default()
            };
            let before = frame(&song, style, 500, 1.6);
            let rest = frame(&song, style, 5_999, 1.6);
            assert_eq!(before.rows[0].index, 1);
            assert!(rest.rows.iter().all(|r| !r.active && r.lit <= 0.));
            assert!(
                rest.rows
                    .iter()
                    .any(|r| r.translated && r.index == 1 && r.alpha > 0.7)
            );
            let next = rest.rows.iter().find(|r| r.index == 4_002).unwrap();
            for ms in (6_000..=6_450).step_by(5) {
                let shown = frame(&song, style, ms, 1.6);
                let active = shown
                    .rows
                    .iter()
                    .find(|r| r.active && !r.translated)
                    .unwrap();
                assert_eq!(active.index, 4_002);
                assert!(active.alpha > 0.99);
                if ms == 6_000 {
                    assert_eq!(next.area, active.area);
                }
            }
        }
    }

    #[test]
    fn starting_in_a_rest_leaves_the_previous_translation_behind() {
        for following in ["", "\n[00:05]next", "\n[00:02]\n[00:05]next"] {
            let text = format!("[00:00]one[00:02]\n[00:00]eins{following}");
            let song = Arc::new(Assets {
                lyrics: LyricsDocument::parse(text.as_bytes()),
                ..Default::default()
            });
            let style = Style {
                mode: Mode::Page,
                translation: Translation::Current,
                ..Default::default()
            };
            for since in [1_999, 2_000, 3_000] {
                for ms in [3_000, 5_100] {
                    let shown = Frame::sample(
                        song.clone(),
                        style,
                        Pose::of(style),
                        [ms, since],
                        0,
                        1.6,
                        None,
                    );
                    let old = shown.rows.iter().any(|r| r.index == 0 && r.translated);
                    assert_eq!(old, since < 2_000, "{ms} {since} {following}");
                }
            }
        }
    }

    #[test]
    fn a_list_without_scrolling_changes_in_place() {
        let lyrics = "[00:00]\n[00:02]one[00:03]\n[00:02]eins\n[00:04]two\n[00:04]zwei";
        let song = Arc::new(Assets {
            lyrics: LyricsDocument::parse(lyrics.as_bytes()),
            ..Default::default()
        });
        for (mode, outside) in [(Mode::Page, false), (Mode::Wall, true)] {
            let style = Style {
                mode,
                outside,
                translation: Translation::Current,
                scroll: false,
                ..Default::default()
            };
            for ms in (0..5_000).step_by(5) {
                let shown = frame(&song, style, ms, 1.6);
                for row in shown.rows.iter().filter(|r| !r.translated) {
                    // Between the places there is only the step that makes
                    // room for a translation.
                    let y = (row.area.center().y - 0.43) / 0.156;
                    let room = y - y.round();
                    assert!(
                        room.abs() < 0.001 || (room + 0.024 / 0.156).abs() < 0.001,
                        "{ms}"
                    );
                }
                // The first line waits on the floating display.
                if outside && ms < 2_000 {
                    assert!((shown.rows[0].area.center().y - 0.43).abs() < 0.001);
                }
            }
            let row = |ms| {
                let rows = frame(&song, style, ms, 1.6).rows;
                rows.into_iter().find(|r| r.index == 1 && r.translated)
            };
            assert!((row(3_000).unwrap().lit - 1.).abs() < 0.001);
            assert!((0.4..0.6).contains(&row(3_225).unwrap().lit));
            assert!((0.2..0.5).contains(&row(4_200).unwrap().alpha));
            assert!(row(4_400).is_none());
        }
    }

    #[test]
    fn a_line_that_was_not_heard_leaves_no_highlight_or_translation() {
        let song = changing_song();
        for (mode, outside) in [(Mode::Page, false), (Mode::Wall, true)] {
            let style = Style {
                mode,
                outside,
                translation: Translation::Current,
                ..Default::default()
            };
            // "five" ends at 7.4 s, where "six" begins.
            let five = |since: i64, ms: i64| {
                let mut shown = frame(&song, style, ms, 1.6);
                shown.since = since;
                shown.arrange(0);
                let rows = shown.rows.iter().filter(|r| r.index == 5);
                rows.map(|r| (r.lit, r.translated)).collect::<Vec<_>>()
            };
            for ms in [7_400, 7_450] {
                let heard = five(7_300, ms);
                assert!(heard[0].0 > 0.8, "{heard:?}");
                assert_eq!(five(7_400, ms), [(0., false)]);
            }
            assert_eq!(five(i64::MIN, 7_450), five(7_300, 7_450));
        }
    }

    #[test]
    fn a_line_that_is_over_stays_out_of_the_way_while_the_display_opens() {
        let song = changing_song();
        let style = Style {
            mode: Mode::Page,
            ..Default::default()
        };
        // Up to here every line of the list is still where the captions are.
        for full in [0.05, 0.3, 0.6] {
            let pose = Pose {
                page: full,
                full,
                ..Pose::of(style)
            };
            let opening = Frame::new(song.clone(), style, pose, 7_450, 0, 1.6);
            let mut seen = opening.rows.iter().filter(|r| r.alpha > 0.);
            assert!(seen.all(|r| r.active), "{full}");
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
