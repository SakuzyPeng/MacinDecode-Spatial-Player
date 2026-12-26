//! How one page of the window gives way to another (`docs/LIBRARY_PLAN.md`,
//! "页面过渡").
//!
//! Two turns have a passage. To and from the stage, whatever the other page
//! is, the scene grows out of the playback bar's thumbnail and the column is
//! uncovered by its own line. To and from an album's page the cover flies
//! between the two places it has. Every other turn is a cut.
//!
//! No page is drawn differently for it. The page being left is the picture of
//! its last pass, and the one being entered is live from its first: it takes
//! input where its widgets will stand. What the two have painted is then
//! faded, clipped and moved here. At either end the result is the page itself,
//! and between passages nothing here runs.
use std::ops::Range;

use super::shell::{BOTTOM_BAND, Page, RAIL_WIDTH, Step, TOP_BAND};
use super::{PlayerApp, egui, theme};
use crate::lyrics::layout::{ease, mix};
use crate::scene_view::SceneViewFrame;
use crate::scene3d::{camera::Camera, thumbnail};
use egui::emath::{GuiRounding as _, TSTransform};
use egui::epaint::{ClippedShape, RectShape, shape_transform::adjust_colors};
use egui::{Color32, LayerId, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

/// Seconds to the stage and back from it. The way back leads to a page one
/// knows already.
const STAGE: [f32; 2] = [0.30, 0.24];
/// Seconds to an album and back from it.
const ALBUM: [f32; 2] = [0.26, 0.22];
/// A slow pass makes a passage longer. It never skips a part of it.
const LONGEST_STEP: f32 = 1. / 30.;

/// Where the next shape of a page goes: all of them paint on one layer.
pub(super) fn here(ctx: &egui::Context) -> usize {
    ctx.graphics(|layers| {
        layers
            .get(LayerId::background())
            .map_or(0, |list| list.next_idx().0)
    })
}

/// The parts of a page among the shapes of its pass, noted as they are drawn.
#[derive(Default)]
pub(super) struct Parts {
    /// Before this is the rail, or the stage's column.
    side: usize,
    /// Before this is all that stands around a library page: the playback bar
    /// and the queue too.
    around: usize,
    /// The library page's own area.
    page: Option<Rect>,
    pub thumbnail: Option<Thumbnail>,
    pub surface: Option<Surface>,
    /// The handle on the column's line.
    pub handle: Range<usize>,
    /// The cover in the stage's column.
    pub mounted: Option<Cover>,
    /// The covers of albums on a library page.
    pub covers: Vec<(egui::Id, Cover)>,
    /// What a list paints over its rows at its ends.
    pub veil: Range<usize>,
}

/// The playback bar's square.
pub(super) struct Thumbnail {
    pub at: Rect,
    pub shapes: Range<usize>,
    /// The cover or the icon in it, unless the scene is running there.
    pub still: Option<Range<usize>>,
}

/// The stage's scene.
pub(super) struct Surface {
    /// With the margin around it.
    pub outer: Rect,
    /// Without the card of the subtitles.
    pub framed: Rect,
    /// What the camera sees: without the margin, the subtitles and a screen
    /// over the scene.
    pub view: Rect,
    /// The ground and the card of the subtitles.
    pub ground: Range<usize>,
    /// The picture from the renderer, if there is one.
    pub picture: Range<usize>,
    /// What is written over it.
    pub notes: Range<usize>,
}

/// A cover, and the shapes it is made of.
pub(super) struct Cover {
    pub at: Rect,
    pub picture: Range<usize>,
    /// The frame under the pointer and the rule over the credits.
    pub trim: Range<usize>,
}

impl Parts {
    /// Scroll areas can paint a whole extra row outside the viewport. Only
    /// a cover with some visible area can be an endpoint of a passage.
    pub fn cover(&mut self, key: &str, cover: Cover, clip: Rect) {
        if cover.at.intersect(clip).is_positive() {
            self.covers.push((egui::Id::new(key), cover));
        }
    }

    fn find(&self, album: egui::Id) -> Option<&Cover> {
        self.covers
            .iter()
            .find_map(|(id, cover)| (*id == album).then_some(cover))
    }

    /// Whether the cover of the album with this key is on the page.
    pub fn shows(&self, key: &str) -> bool {
        self.find(egui::Id::new(key)).is_some()
    }
}

/// What one pass has painted.
struct Picture {
    shapes: Vec<ClippedShape>,
    parts: Parts,
}

impl Picture {
    fn of(ctx: &egui::Context, parts: Parts) -> Self {
        let shapes = ctx.graphics(|layers| {
            layers
                .get(LayerId::background())
                .map_or_else(Vec::new, |list| list.all_entries().cloned().collect())
        });
        Self { shapes, parts }
    }

    fn part(&self, range: &Range<usize>) -> &[ClippedShape] {
        self.shapes.get(range.clone()).unwrap_or_default()
    }

    /// Whether these shapes are a picture and not what stands in for one.
    fn pictured(&self, range: &Range<usize>) -> bool {
        self.part(range).iter().any(
            |s| matches!(&s.shape, Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default()),
        )
    }
}

/// Which page is entered. The other is the one being left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    ToStage,
    FromStage,
    ToAlbum(egui::Id),
    FromAlbum(egui::Id),
}

impl Way {
    fn back(self) -> Self {
        match self {
            Self::ToStage => Self::FromStage,
            Self::FromStage => Self::ToStage,
            Self::ToAlbum(id) => Self::FromAlbum(id),
            Self::FromAlbum(id) => Self::ToAlbum(id),
        }
    }

    fn seconds(self) -> f32 {
        match self {
            Self::ToStage => STAGE[0],
            Self::FromStage => STAGE[1],
            Self::ToAlbum(_) => ALBUM[0],
            Self::FromAlbum(_) => ALBUM[1],
        }
    }
}

struct Running {
    way: Way,
    /// Of its seconds, 0 to 1.
    time: f32,
    left: Picture,
    window: Rect,
}

impl Running {
    /// How much of the stage or the album's page is there. Every fade is read
    /// off this, so that a passage can turn round anywhere.
    fn there(&self) -> f32 {
        match self.way {
            Way::ToStage | Way::ToAlbum(_) => travelled(self.time),
            Way::FromStage | Way::FromAlbum(_) => 1. - travelled(self.time),
        }
    }
}

#[derive(Default)]
pub(super) struct Passage {
    /// Of the pass being drawn.
    pub parts: Parts,
    running: Option<Running>,
}

#[cfg(test)]
impl Passage {
    pub fn running(&self) -> bool {
        self.running.is_some()
    }
}

impl PlayerApp {
    /// One pass of the window's page. The page draws the whole of its pass even
    /// when it is left in it: another takes its place afterwards.
    pub(super) fn draw_pages(&mut self, root: &mut egui::Ui, frame: Option<&SceneViewFrame>) {
        let ctx = root.ctx().clone();
        let drawn = self.shell.page.clone();
        self.passage.parts = Parts::default();
        if drawn == Page::Stage {
            self.draw_stage_column(root, frame);
            self.passage.parts.side = here(&ctx);
            self.draw_meter_bank(root, frame);
            self.draw_scene(root, frame);
            self.file_dialog(&ctx);
        } else {
            self.draw_rail(root);
            self.passage.parts.side = here(&ctx);
            self.draw_playback_bar(root, frame);
            self.draw_queue(root);
            self.passage.parts.around = here(&ctx);
            self.passage.parts.page = Some(root.available_rect_before_wrap());
            self.draw_page(root);
        }
        self.turn_page(&ctx, &drawn, frame);
    }

    /// Whether going to and from an album's page is a passage now.
    pub(super) fn cover_flies(&self, ctx: &egui::Context, key: &str) -> bool {
        !self.reduced_motion(ctx) && self.passage.parts.shows(key)
    }

    fn turn_page(&mut self, ctx: &egui::Context, drawn: &Page, frame: Option<&SceneViewFrame>) {
        let step = self.shell.turn();
        let turned = self.shell.page != *drawn;
        if turned {
            ctx.request_repaint();
        }
        let mut running = self.passage.running.take();
        if !turned && running.is_none() {
            return;
        }
        let parts = std::mem::take(&mut self.passage.parts);
        let live = Picture::of(ctx, parts);
        let window = ctx.content_rect();
        if let Some(passage) = &mut running {
            let passed = ctx.input(|i| i.stable_dt).clamp(0., LONGEST_STEP);
            passage.time += passed / passage.way.seconds();
        }
        // A passage ends with its time. It is cut short when the window changes
        // under it, or when the other page turns out to have no place for it.
        running = running.filter(|passage| {
            let shown = (passage.time < 1. && passage.window == window)
                .then(|| self.passing(ctx, passage, &live, frame))
                .flatten();
            let Some(shapes) = shown else { return false };
            ctx.graphics_mut(|layers| {
                let list = layers.entry(LayerId::background());
                *list = egui::layers::PaintList::default();
                for shape in shapes {
                    list.add(shape.clip_rect, shape.shape);
                }
            });
            ctx.request_repaint();
            true
        });
        if turned {
            let way = self.way(drawn, step, &live.parts);
            // Turning round begins where the passage is.
            let time = running
                .as_ref()
                .filter(|passage| way == Some(passage.way.back()))
                .map_or(0., |passage| moment(1. - travelled(passage.time)));
            running = way
                .filter(|_| !self.reduced_motion(ctx))
                .map(|way| Running {
                    way,
                    time,
                    left: live,
                    window,
                });
        }
        self.passage.running = running;
    }

    /// The passage from the page just drawn to the one that is next.
    fn way(&self, from: &Page, step: Step, parts: &Parts) -> Option<Way> {
        let detail = step == Step::Detail;
        match (from, &self.shell.page) {
            (_, Page::Stage) => Some(Way::ToStage),
            (Page::Stage, _) => Some(Way::FromStage),
            // The rail goes straight to its pages, except back to the wall
            // that the album has been taken from.
            (_, Page::Album(key)) if detail && parts.shows(key) => {
                Some(Way::ToAlbum(egui::Id::new(key)))
            }
            (Page::Album(key), to) if detail || *to == Page::Albums => {
                Some(Way::FromAlbum(egui::Id::new(key)))
            }
            _ => None,
        }
    }

    /// The window in the middle of a passage.
    fn passing(
        &mut self,
        ctx: &egui::Context,
        passage: &Running,
        live: &Picture,
        frame: Option<&SceneViewFrame>,
    ) -> Option<Vec<ClippedShape>> {
        let there = passage.there();
        let mut sheet = Sheet::new(passage.window);
        match passage.way {
            Way::ToStage | Way::FromStage => {
                let (library, stage) = if passage.way == Way::ToStage {
                    (&passage.left, live)
                } else {
                    (live, &passage.left)
                };
                let plan = StagePlan::new(library, stage, there, ctx.pixels_per_point())?;
                sheet.beside_the_scene(library, stage, &plan);
                sheet.scene(stage, &plan, |view, amount| {
                    self.stage_thumbnail(plan.surface, frame, Some((view, amount)))
                });
                sheet.stage_cover(library, stage, &plan);
            }
            Way::ToAlbum(id) | Way::FromAlbum(id) => {
                let (other, album) = if matches!(passage.way, Way::ToAlbum(_)) {
                    (&passage.left, live)
                } else {
                    (live, &passage.left)
                };
                sheet.album(live, other, album, id, there)?;
            }
        }
        Some(sheet.shapes)
    }
}

/// `cubic-bezier(0.35, 0, 0.25, 1)`: how far a passage has come at `time`. It
/// sets off gently and comes to rest without a stop.
fn travelled(time: f32) -> f32 {
    curve(0., 1., parameter(0.35, 0.25, time))
}

/// The time at which a passage has come that far.
fn moment(way: f32) -> f32 {
    curve(0.35, 0.25, parameter(0., 1., way))
}

/// A cubic Bézier curve from 0 to 1 between two control points.
fn curve(first: f32, second: f32, s: f32) -> f32 {
    let r = 1. - s;
    3. * r * s * (r * first + s * second) + s * s * s
}

/// Where the curve, which only rises, has this value.
fn parameter(first: f32, second: f32, value: f32) -> f32 {
    let (mut low, mut high) = (0., 1.);
    for _ in 0..24 {
        let middle = f32::midpoint(low, high);
        if curve(first, second, middle) < value {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}

/// From 0 to 1 while `there` goes from one point to the other.
fn between(there: f32, from: f32, to: f32) -> f32 {
    ease((there - from) / (to - from))
}

/// Multiply the opacity of a shape. The renderer's pictures keep theirs.
fn fade(shape: &mut Shape, alpha: f32) {
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| fade(shape, alpha)),
        Shape::Text(text) => text.opacity_factor *= alpha,
        shape => adjust_colors(shape, move |colour| {
            if *colour != Color32::PLACEHOLDER {
                *colour = colour.gamma_multiply(alpha);
            }
        }),
    }
}

/// Moves and scales what fills one rectangle to where it fills another.
fn onto(from: Rect, to: Rect) -> TSTransform {
    let scaling = to.width() / from.width();
    let origin = to.center() - scaling * from.center().to_vec2();
    TSTransform::new(origin.to_vec2(), scaling)
}

/// Where the parts of the stage are on its way in, and how strong.
struct StagePlan {
    /// The column's line, which starts as the rail's.
    edge: f32,
    /// Where that line belongs.
    line: f32,
    /// The scene's surface, which starts as the thumbnail.
    surface: Rect,
    /// Puts the scene's own picture on it.
    onto: TSTransform,
    /// How much more than the stage's usual view the miniature takes in there.
    reach: f32,
    /// How far from the middle of its surface the stage has its view, there.
    aside: Vec2,
    /// How much of the way has been made.
    there: f32,
    /// The library page, the rail, the column, and all else on the stage.
    library: f32,
    rail: f32,
    column: f32,
    tools: f32,
}

impl StagePlan {
    fn new(library: &Picture, stage: &Picture, there: f32, scale: f32) -> Option<Self> {
        let scene = stage.parts.surface.as_ref()?;
        let outer = scene.outer;
        let small = library.parts.thumbnail.as_ref()?.at;
        let surface = small.lerp_towards(&outer, there);
        // Both pictures of the scene are framed by their height. The larger one
        // starts out with the room as large as in the thumbnail, which takes in
        // more, and ends at its own size.
        let margin = outer.height() / scene.view.height().max(1.);
        let closer = (thumbnail::reach() / margin).powf(1. - there);
        let scaling = surface.height() / outer.height() / closer;
        // Both have the middle of the room in the same place too. It starts in
        // the middle of the surface, which lyrics below or above it take away.
        let aside = (scene.view.center() - outer.center()) * scaling;
        let middle = surface.center() - (1. - there) * aside;
        let placed = Rect::from_center_size(middle, outer.size() * scaling);
        Some(Self {
            edge: mix(RAIL_WIDTH, outer.left(), there).round_to_pixels(scale),
            line: outer.left(),
            surface,
            onto: onto(outer, placed),
            reach: closer * margin,
            aside,
            there,
            library: 1. - between(there, 0., 0.72),
            rail: 1. - between(there, 0., 0.36),
            column: between(there, 0.06, 0.86),
            tools: between(there, 0.62, 0.99),
        })
    }

    /// The thumbnail's view, with the room where the larger picture has it.
    fn view(&self) -> Camera {
        let mut camera = thumbnail::camera_reaching(self.reach);
        let by = self.there * self.aside;
        camera.pan([by.x, by.y], self.surface.height());
        camera
    }

    /// How much of the scene is still the thumbnail's picture of it.
    fn miniature(&self) -> f32 {
        1. - between(self.there, 0.04, 0.42)
    }

    /// What is lost first of a cover or an icon in the thumbnail.
    fn still(&self) -> f32 {
        1. - between(self.there, 0., 0.25)
    }
}

/// The window as a passage shows it, put together from two pages.
struct Sheet {
    window: Rect,
    shapes: Vec<ClippedShape>,
}

impl Sheet {
    fn new(window: Rect) -> Self {
        let mut sheet = Self {
            window,
            shapes: Vec::new(),
        };
        sheet.add(window, Shape::rect_filled(window, 0., theme::BACKGROUND));
        sheet
    }

    fn add(&mut self, clip_rect: Rect, shape: Shape) {
        self.shapes.push(ClippedShape { clip_rect, shape });
    }

    /// Shapes of a page at a part of their strength, moved and within `clip`.
    fn lay(&mut self, shapes: &[ClippedShape], alpha: f32, clip: Rect, by: TSTransform) {
        if alpha <= 0. {
            return;
        }
        for ClippedShape { clip_rect, shape } in shapes {
            let mut shape = shape.clone();
            if alpha < 1. {
                fade(&mut shape, alpha);
            }
            if by != TSTransform::IDENTITY {
                shape.transform(by);
            }
            self.add((by * *clip_rect).intersect(clip), shape);
        }
    }

    fn rule(&mut self, from: Pos2, to: Pos2) {
        let stroke = Stroke::new(1., theme::RULE);
        self.add(self.window, Shape::line_segment([from, to], stroke));
    }

    /// The library page as it goes, and the column and the tools as they come.
    fn beside_the_scene(&mut self, library: &Picture, stage: &Picture, plan: &StagePlan) {
        let still = TSTransform::IDENTITY;
        let window = self.window;
        let (shown, rest) = (window.with_max_x(plan.edge), window.with_min_x(plan.edge));
        if let Some(taken) = &library.parts.thumbnail {
            // What the thumbnail holds is on its way.
            for part in [
                library.parts.side..taken.shapes.start,
                taken.shapes.end..library.shapes.len(),
            ] {
                self.lay(library.part(&part), plan.library, rest, still);
            }
        }

        // The column is a sheet that its line uncovers. What stands on it does
        // not move.
        let ground = theme::SIDE.lerp_to_gamma(theme::PANEL, plan.there);
        self.add(window, Shape::rect_filled(shown, 0., ground));
        self.lay(
            library.part(&(0..library.parts.side)),
            plan.rail,
            shown,
            still,
        );
        let end = stage.parts.side;
        let away = flown(library, stage).map_or(end..end, |cover| cover.picture.clone());
        self.lay(stage.part(&(0..away.start)), plan.column, shown, still);
        self.lay(stage.part(&(away.end..end)), plan.column, shown, still);

        // The bands of both pages end at the same heights.
        let (top, foot) = (TOP_BAND - 0.5, window.bottom() - BOTTOM_BAND + 0.5);
        self.rule(pos2(window.left(), top), pos2(window.right(), top));
        self.rule(pos2(window.left(), foot), pos2(plan.edge, foot));
        let edge = plan.edge - 0.5;
        self.rule(pos2(edge, window.top()), pos2(edge, window.bottom()));

        let Some(surface) = &stage.parts.surface else {
            return;
        };
        let after = stage.parts.handle.end.max(surface.notes.end);
        for part in [end..surface.ground.start, after..stage.shapes.len()] {
            self.lay(stage.part(&part), plan.tools, rest, still);
        }
    }

    /// The scene, from the thumbnail's picture of it to its own.
    fn scene(
        &mut self,
        stage: &Picture,
        plan: &StagePlan,
        mut miniature: impl FnMut(Camera, f32) -> Option<Shape>,
    ) {
        let Some(surface) = &stage.parts.surface else {
            return;
        };
        let at = plan.surface;
        self.add(self.window, Shape::rect_filled(at, 0., theme::STAGE));
        // The card of the subtitles has the rest of the surface, down from the
        // last line of the scene's frame.
        let card = if surface.ground.len() > 1 {
            ((plan.onto * surface.framed).bottom() - 1.).min(at.bottom())
        } else {
            at.bottom()
        };
        if card < at.bottom() {
            let ground = Shape::rect_filled(at.with_min_y(card), 0., theme::SURFACE);
            self.add(at, ground);
            let line = card + 0.5;
            self.rule(pos2(at.left(), line), pos2(at.right(), line));
        }
        let amount = plan.miniature();
        let small = (amount > 0.)
            .then(|| miniature(plan.view(), amount))
            .flatten();
        // Under a whole miniature there is nothing to see of the other.
        if small.is_none() || amount < 1. {
            self.lay(stage.part(&surface.picture), 1., at, plan.onto);
        }
        if let Some(shape) = small {
            self.add(at, shape);
        }
        // The frame goes round all of the thumbnail, and on the stage only down
        // to the card.
        let ink = theme::RULE.lerp_to_gamma(theme::BORDER, plan.there);
        self.frame(at, at.with_max_y(card), ink);
        self.frame(at, at.with_min_y(card), ink.gamma_multiply(amount));
        self.lay(stage.part(&surface.notes), plan.tools, at, plan.onto);
        // The handle stays on the line.
        let along = TSTransform::from_translation(vec2(plan.edge - plan.line, 0.));
        let handle = stage.part(&stage.parts.handle);
        self.lay(handle, plan.tools, self.window, along);
    }

    /// A thumbnail without a running scene shows the cover, which goes to its
    /// mount in the column, or an icon.
    fn stage_cover(&mut self, library: &Picture, stage: &Picture, plan: &StagePlan) {
        let Some(thumbnail) = &library.parts.thumbnail else {
            return;
        };
        let Some(still) = &thumbnail.still else {
            return;
        };
        let still = library.part(still);
        let square = thumbnail.at;
        let Some(cover) = flown(library, stage) else {
            // It goes with the scene that takes its place.
            let at = plan.surface;
            let size = square.size() * (at.size() / square.size()).min_elem();
            let whole = Rect::from_center_size(at.center(), size);
            self.lay(still, plan.still(), at, onto(square, whole));
            return;
        };
        let size = cover.at.size() * (square.size() / cover.at.size()).min_elem();
        let start = Rect::from_center_size(square.center(), size);
        let at = start.lerp_towards(&cover.at, plan.there);
        // The small copy is square. What it adds to the picture goes along.
        let whole = Rect::from_center_size(at.center(), square.size() * at.width() / size.x);
        if (square.size() - size).max_elem() > 1. {
            self.lay(still, plan.still(), self.window, onto(square, whole));
        }
        let picture = stage.part(&cover.picture);
        self.lay(picture, 1., self.window, onto(cover.at, at));
        let framed = 1. - between(plan.there, 0., 0.35);
        self.frame(whole, self.window, theme::RULE.gamma_multiply(framed));
    }

    fn frame(&mut self, at: Rect, clip: Rect, ink: Color32) {
        let stroke = Stroke::new(1., ink);
        let shape = RectShape::stroke(at, 0., stroke, StrokeKind::Inside);
        self.add(clip, Shape::Rect(shape));
    }

    /// An album's cover between its place on another page and the head of its
    /// own. `None` when it is not to be seen on both.
    fn album(
        &mut self,
        live: &Picture,
        other: &Picture,
        album: &Picture,
        id: egui::Id,
        there: f32,
    ) -> Option<()> {
        let still = TSTransform::IDENTITY;
        let area = live.parts.page?;
        let (from, head) = (other.parts.find(id)?, album.parts.find(id)?);
        self.lay(live.part(&(0..live.parts.around)), 1., self.window, still);

        let gone = 1. - between(there, 0., 0.55);
        // What the list paints over its ends belongs over the cover as well.
        let veil = &other.parts.veil;
        let end = other.shapes.len();
        let (veiled, rest) = if veil.is_empty() {
            (end, end)
        } else {
            (veil.start, veil.end)
        };
        for part in [
            other.parts.around..from.picture.start,
            from.trim.end..veiled,
            rest..end,
        ] {
            self.lay(other.part(&part), gone, area, still);
        }
        let come = between(there, 0.35, 0.97);
        for part in [
            album.parts.around..head.picture.start,
            head.picture.end..album.shapes.len(),
        ] {
            self.lay(album.part(&part), come, area, still);
        }
        let top = area.top() + TOP_BAND - 0.5;
        self.rule(pos2(area.left(), top), pos2(area.right(), top));

        let at = from.at.lerp_towards(&head.at, there);
        let body = area.with_min_y(area.top() + TOP_BAND);
        let unclipped = |shapes: &[ClippedShape]| -> Vec<ClippedShape> {
            shapes
                .iter()
                .map(|s| ClippedShape {
                    clip_rect: Rect::EVERYTHING,
                    shape: s.shape.clone(),
                })
                .collect()
        };
        // Prefer the larger copy when it has loaded. Without either copy
        // only the background grows. The icon has one size on both pages.
        if let Some((source, cover)) = [(album, head), (other, from)]
            .into_iter()
            .find(|(page, cover)| page.pictured(&cover.picture))
        {
            self.lay(
                &unclipped(source.part(&cover.picture)),
                1.,
                body,
                onto(cover.at, at),
            );
        } else {
            self.add(body, Shape::rect_filled(at, 0., theme::STAGE));
            for square in super::shell::album_icon(at.center(), theme::LABEL) {
                self.add(body, square);
            }
        }
        let trim = 1. - between(there, 0., 0.35);
        self.lay(
            &unclipped(other.part(&from.trim)),
            trim,
            body,
            onto(from.at, at),
        );
        self.lay(other.part(veil), gone, area, still);
        Some(())
    }
}

/// The cover that flies between the thumbnail and the column, if both show one.
fn flown<'a>(library: &Picture, stage: &'a Picture) -> Option<&'a Cover> {
    let still = library.parts.thumbnail.as_ref()?.still.as_ref()?;
    let cover = stage.parts.mounted.as_ref()?;
    (library.pictured(still) && stage.pictured(&cover.picture)).then_some(cover)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passage_can_turn_round_at_any_point_of_its_way() {
        let mut last = 0.;
        for i in 0..=100_u8 {
            let time = f32::from(i) / 100.;
            let way = travelled(time);
            assert!((0.0..=1.0).contains(&way) && way >= last);
            assert!((moment(way) - time).abs() < 0.002, "{time}");
            last = way;
        }
        assert!(travelled(0.) < 0.001 && travelled(1.) > 0.999);
    }

    /// The two pictures of the scene dissolve into each other as one, though
    /// the stage has its own margins, and lyrics below or above the room.
    #[test]
    fn both_pictures_have_the_room_in_the_same_place() {
        let outer = Rect::from_min_max(pos2(330., 57.), pos2(1180., 760.));
        let inside = outer.shrink(19.);
        let small = Rect::from_center_size(pos2(134., 713.), Vec2::splat(60.));
        for view in [
            inside,
            inside.with_max_y(648.),
            inside.with_min_y(250.),
            inside.with_min_y(220.).with_max_y(648.),
        ] {
            let thumbnail = Thumbnail {
                at: small,
                shapes: 0..0,
                still: None,
            };
            let surface = Surface {
                outer,
                framed: outer,
                view,
                ground: 0..0,
                picture: 0..0,
                notes: 0..0,
            };
            let library = Picture {
                shapes: Vec::new(),
                parts: Parts {
                    thumbnail: Some(thumbnail),
                    ..Parts::default()
                },
            };
            let stage = Picture {
                shapes: Vec::new(),
                parts: Parts {
                    surface: Some(surface),
                    ..Parts::default()
                },
            };
            for step in 0..=20_u8 {
                let there = f32::from(step) / 20.;
                let plan = StagePlan::new(&library, &stage, there, 2.).unwrap();
                for point in [[0.; 3], [1., 1., 1.], [-1., 0., 1.], [1., 0.5, -1.]] {
                    let one = plan.view().project(point, plan.surface);
                    let other = plan.onto * Camera::default().project(point, view);
                    assert!(one.distance(other) < 0.1, "{there}: {one:?} {other:?}");
                }
            }
            // At its ends the picture is the thumbnail's own, or the stage's.
            let start = StagePlan::new(&library, &stage, 0., 2.).unwrap();
            assert_eq!(start.surface, small);
            let [a, b] = [start.view(), thumbnail::camera()]
                .map(|camera| camera.project([1., 0., 1.], small));
            assert!(a.distance(b) < 0.01);
            let end = StagePlan::new(&library, &stage, 1., 2.).unwrap();
            assert!((end.onto * outer.min).distance(outer.min) < 0.01);
            assert!((end.onto * outer.max).distance(outer.max) < 0.01);
        }
    }
}
