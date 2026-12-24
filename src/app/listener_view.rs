//! The stage seen out of the listener's own head: which way it looks, what
//! dragging it does, and the plan of what is beside and behind.
//!
//! The picture shows a thing where it is heard, so the two turn together. Which
//! way that works depends on who holds the head:
//!
//! - **This program does.** Dragging the picture turns the listener, exactly
//!   like the puck in the toolbar, and the renderer turns the sound with them.
//! - **A sensor does.** The real head turns in front of a screen that stays put,
//!   and so does everything it hears. The picture stays put with them: turning
//!   it as well would move each thing twice.
//! - **The system does, or nothing can.** What is ahead is ahead.
//!
//! In the last two a drag is a glance to the side. It ends with the drag, so
//! the picture is never left showing something elsewhere than it sounds.
use std::time::{Duration, Instant};

use super::{PlayerApp, Stroke, egui, head_puck, scene3d, theme};
use crate::head_tracking::{Confidence, HeadSource, HeadStatus, Quaternion};
use eframe::egui::{Rect, Shape, pos2, vec2};
use scene3d::{
    camera::{Camera, angle_delta},
    scene::{SceneObject, object_position},
    switch::InRoom,
};

/// How quickly the picture follows a heading it is not being dragged to: a
/// key's step, a recentre, or the way back from a glance.
const FOLLOW_SECONDS: f32 = 0.06;
/// Away for longer than this, the picture is simply where it belongs.
const STALE_SECONDS: f32 = 0.5;
/// The head tracker eases a new pose in on a clock of its own. Keep drawing
/// for as long as that takes, also while nothing plays.
const SETTLE: Duration = Duration::from_millis(300);

/// The side of the plan, in points, and the least that is still one.
const PLAN_SIDE: f32 = 112.0;
const MIN_PLAN_SIDE: f32 = 72.0;
/// The plan's share of the shorter side of a small stage.
const PLAN_SHARE: f32 = 0.24;

/// The listener view's own state, gone as soon as the view is left.
#[derive(Debug, Default)]
pub(super) struct ListenerView {
    /// The yaw, pitch and roll the picture shows.
    shown: Option<[f32; 3]>,
    /// When it last did.
    at: Option<Instant>,
    /// The head was told to turn, and the pose is still on its way.
    settling: Option<Instant>,
}

impl ListenerView {
    pub fn settle(&mut self) {
        self.settling = Some(Instant::now() + SETTLE);
    }

    /// Whether the picture is still moving to where it belongs.
    fn follow(&mut self, goal: [f32; 3], now: Instant) -> bool {
        let elapsed = self.at.map_or(f32::INFINITY, |at| (now - at).as_secs_f32());
        self.at = Some(now);
        let shown = match self.shown {
            Some(shown) if elapsed < STALE_SECONDS => {
                follow(shown, goal, 1.0 - (-elapsed / FOLLOW_SECONDS).exp())
            }
            _ => goal,
        };
        self.shown = Some(shown);
        away(shown, goal) > 0.0 || self.settling.is_some_and(|until| now < until)
    }
}

/// The largest angle between two headings.
fn away(from: [f32; 3], to: [f32; 3]) -> f32 {
    (0..3)
        .map(|axis| angle_delta(from[axis], to[axis]).abs())
        .fold(0.0, f32::max)
}

/// A step of `share` from one heading to another, the short way round.
fn follow(from: [f32; 3], to: [f32; 3], share: f32) -> [f32; 3] {
    if away(from, to) < 0.02 {
        return to;
    }
    std::array::from_fn(|axis| from[axis] + angle_delta(from[axis], to[axis]) * share)
}

impl PlayerApp {
    /// Where the listener faces as far as the picture is concerned, and
    /// whether dragging it turns them.
    pub(super) fn listener_heading(&self) -> ([f32; 3], bool) {
        let head = self.output.head_snapshot();
        let source = self.output.settings().head_source;
        let sensor = head.status.confidence() == Confidence::Tracking
            || matches!(
                source,
                HeadSource::AirPods | HeadSource::PoseBridge | HeadSource::Osc
            );
        // A held pose no longer follows the real head, so it is one more
        // heading this program keeps the listener at.
        let ahead = sensor && head.status != HeadStatus::Held;
        (
            if ahead { [0.0; 3] } else { head.pose.euler() },
            self.owns_head_orientation() && !sensor,
        )
    }

    /// The head pose the stage draws by. While the picture turns the head, that
    /// is the one the picture shows: the tracker reaches it some frames later,
    /// and what is locked to the head would trail behind the view until then.
    pub(super) fn stage_pose(&self) -> Quaternion {
        match self.listener_view.shown {
            Some(shown) if self.camera.is_listener() && self.listener_heading().1 => {
                Quaternion::from_euler(shown)
            }
            _ => self.output.head_snapshot().pose,
        }
    }

    /// Turn the listener, or glance aside where their head is not ours to turn.
    pub(super) fn drive_listener(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let (heading, turns) = self.listener_heading();
        let now = Instant::now();
        if response.dragged() {
            let turned = head_puck::turn(
                self.listener_view.shown.unwrap_or(heading),
                self.camera
                    .listener_turn(response.drag_delta(), response.rect.size()),
            );
            self.listener_view.shown = Some(turned);
            self.listener_view.at = Some(now);
            if turns && response.drag_delta() != egui::Vec2::ZERO {
                self.apply_head_command(head_puck::Command::Turn(turned), ui.ctx());
            }
        } else if self.listener_view.follow(heading, now) {
            ui.ctx().request_repaint();
        }
        self.camera
            .look(self.listener_view.shown.unwrap_or(heading));
    }

    /// Face the front again: where a glance goes back to by itself, and where a
    /// press on the view that is already open goes.
    pub(super) fn face_front(&mut self, context: &egui::Context) {
        if self.owns_head_orientation() {
            self.apply_head_command(head_puck::Command::Recenter, context);
        }
    }
}

/// The plan's longer side on a stage, or `None` on one too small for it.
pub(crate) fn plan_side(stage: Rect) -> Option<f32> {
    let side = (stage.width().min(stage.height()) * PLAN_SHARE).min(PLAN_SIDE);
    (side >= MIN_PLAN_SIDE).then(|| side.round())
}

/// Everything round the listener, from above, in the corner of `area`: what the
/// picture shows, and what it cannot because it is beside or behind.
///
/// It is the part of the scene the first-person view gives up, so it names
/// nothing and measures nothing. Which object it is and how loud is the meter
/// bank's to say.
#[allow(
    clippy::too_many_arguments,
    reason = "the corner, the picture it belongs to and what is in it"
)]
pub(crate) fn plan(
    painter: &egui::Painter,
    area: Rect,
    longer: f32,
    camera: &Camera,
    stage: Rect,
    objects: &[SceneObject<'_>],
    room: Option<InRoom<'_>>,
    scale: f32,
) {
    let entered = camera.entered();
    let Some(eye) = camera.eye(stage.aspect_ratio()) else {
        return;
    };
    let (low, high) = room.map_or(([-1.0; 3], [1.0; 3]), |room| room.view.bounds());
    let extent = vec2(high[0] - low[0], high[2] - low[2]);
    let frame = Rect::from_min_max(area.max - extent * (longer / extent.max_elem()), area.max);
    let mut painter = painter.with_clip_rect(frame.intersect(painter.clip_rect()));
    painter.multiply_opacity(entered);
    painter.rect_filled(frame, 0.0, theme::SURFACE);
    let at = |[x, _, z]: [f32; 3]| {
        frame.min + vec2((x - low[0]) / extent.x, (z - low[2]) / extent.y) * frame.size()
    };

    // The field of view, as wide as the picture and turned the way it looks.
    let ear = at([0.0; 3]);
    let half = (eye.slope * stage.aspect_ratio()).atan();
    let heading = camera.azimuth_degrees().to_radians();
    let edge = |angle: f32| ear + vec2(-angle.sin(), -angle.cos()) * longer * 2.0;
    let edges = [heading + half, heading - half].map(edge);
    painter.add(Shape::convex_polygon(
        vec![ear, edges[0], edges[1]],
        theme::ACCENT_SOFT.gamma_multiply(0.6),
        Stroke::NONE,
    ));
    for edge in edges {
        painter.line_segment(
            [ear, edge],
            Stroke::new(scale, theme::ACCENT.gamma_multiply(0.5)),
        );
    }
    // A long, narrow room can be thinner than one ordinary marker. Fit the
    // markers to the short side and allow their centres to share one axis.
    let marker_scale = scale.min(frame.size().min_elem() / 8.0);
    let inside = Rect::from_center_size(
        frame.center(),
        (frame.size() - egui::Vec2::splat(8.0 * marker_scale)).max(egui::Vec2::ZERO),
    );
    let mark = |centre, points: f32, colour| {
        painter.rect_filled(
            Rect::from_center_size(centre, egui::Vec2::splat(points * marker_scale)),
            0.0,
            colour,
        );
    };
    mark(ear, 7.0, theme::INK);
    for object in objects
        .iter()
        .filter(|object| object.active && object.lfe_slot.is_none())
    {
        let place = object_position(object, object.position, room, entered);
        let alpha = super::plate_alpha(object.loudness == 0.0, object.presence);
        if alpha <= 0.0 {
            continue;
        }
        let seen = camera.faces(place, stage.aspect_ratio())
            && stage.contains(camera.project(place, stage));
        let colour = if seen { theme::ACCENT } else { theme::MUTED };
        // Whole on the wall it stands at, not cut in half by the frame.
        let centre = at(place).clamp(inside.min, inside.max);
        mark(centre, 6.0, colour.gamma_multiply(alpha));
    }
    painter.rect_stroke(
        frame,
        0.0,
        Stroke::new(scale, theme::RULE),
        egui::StrokeKind::Inside,
    );
}

/// The readout in the corner of the stage: which way the view looks, by the
/// angles objects are placed at. Each value has room for its longest, so that
/// turning moves none of the others.
pub(super) fn readout(camera: &Camera) -> String {
    // Adding zero turns a rounded `-0` into a plain one.
    let angle = |degrees: f32| format!("{:+.0}°", degrees.round() + 0.0);
    format!(
        "POV   az {:<5}   el {:<4}   field {:<4}",
        angle(camera.azimuth_degrees()),
        angle(camera.elevation_degrees()),
        format!("{:.0}°", camera.listener_field_degrees()),
    )
}

/// The corner of the stage the plan leaves to a button.
pub(super) fn beside_plan(canvas: Rect, stage: Rect, camera: &Camera) -> Rect {
    match plan_side(stage) {
        Some(side) if camera.is_listener() => Rect::from_min_max(
            canvas.min,
            pos2(canvas.right() - side - 12.0, canvas.bottom()),
        ),
        _ => canvas,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_room_keeps_the_object_inside_the_plan() {
        use crate::room_package::{BUILTIN_MANIFEST, RoomGeometry};
        let mut geometry = RoomGeometry::parse(BUILTIN_MANIFEST).unwrap();
        let ctx = egui::Context::default();
        let stage = Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 600.));
        let mut camera = Camera::default();
        camera.apply_preset(scene3d::camera::Preset::Listener, stage.aspect_ratio());
        camera.advance(1.);
        let object = SceneObject {
            active: true,
            loudness: 1.,
            presence: 1.,
            position: [0., 0., -0.8],
            ..Default::default()
        };
        for (length, width) in [(32., 2.), (2., 32.)] {
            geometry.dimensions = [length, width, 3.];
            geometry.listener = [length / 2., width / 2., 1.2];
            let room = scene3d::room::RoomView::new(&geometry, None);
            for scale in [1., 2.5] {
                let side = PLAN_SIDE * scale;
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    plan(
                        ui.painter(),
                        stage,
                        side,
                        &camera,
                        stage,
                        &[object],
                        Some(InRoom::settled(&room)),
                        scale,
                    );
                });
                output.textures_delta.clear();
                let footprint = if width < length {
                    vec2(side / 16., side)
                } else {
                    vec2(side, side / 16.)
                };
                let bounds = Rect::from_min_max(stage.max - footprint, stage.max);
                assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                    Shape::Rect(r) if r.fill == theme::ACCENT && bounds.contains_rect(r.rect))));
            }
        }
    }

    #[test]
    fn turning_moves_nothing_in_the_readout_but_the_digits() {
        let mut camera = Camera::default();
        camera.apply_preset(scene3d::camera::Preset::Listener, 1.4);
        camera.advance(5.0);
        assert_eq!(
            readout(&camera).split_whitespace().collect::<Vec<_>>(),
            ["POV", "az", "+0°", "el", "+0°", "field", "90°"]
        );
        let columns = |camera: &Camera| {
            let text = readout(camera);
            let at = |name| text[..text.find(name).unwrap()].chars().count();
            [at("az"), at("el"), at("field"), text.chars().count()]
        };
        let front = columns(&camera);
        for (pose, scroll) in [
            ([-0.4, -0.4, 0.0], 0.0),
            ([-179.6, 85.0, 0.0], 9_000.0),
            ([12.0, -85.0, 0.0], -9_000.0),
        ] {
            camera.look(pose);
            camera.zoom(scroll);
            assert_eq!(columns(&camera), front, "{}", readout(&camera));
        }
    }

    #[test]
    fn the_picture_follows_the_short_way_round_and_arrives() {
        let mut view = ListenerView::default();
        let start = Instant::now();
        assert!(!view.follow([170.0, 0.0, 0.0], start), "it opens in place");
        let goal = [-170.0, 10.0, 0.0];
        let mut now = start;
        let mut travelled = Vec::new();
        for _ in 0..60 {
            now += Duration::from_millis(16);
            let moving = view.follow(goal, now);
            travelled.push(view.shown.unwrap()[0]);
            if !moving {
                break;
            }
        }
        assert_eq!(view.shown, Some(goal));
        assert!(travelled.len() < 40, "it takes {} frames", travelled.len());
        assert!(
            travelled.iter().all(|yaw| yaw.abs() >= 169.0),
            "it swung through the front: {travelled:?}"
        );
        // The stage was hidden for a while: no swing left over from before.
        assert!(!view.follow([0.0; 3], now + Duration::from_secs(5)));
        assert_eq!(view.shown, Some([0.0; 3]));
    }
}
