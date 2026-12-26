//! The stage seen out of the listener's head. The camera and head-locked
//! objects share one interpolated pose per frame. Dragging adds a camera
//! offset without changing the sensor reference or the sound. With manual
//! control a drag turns the listener too. With system audio or no output,
//! only the camera can turn.
use std::time::{Duration, Instant};

mod motion;

use super::{PlayerApp, Stroke, egui, head_puck, scene3d, theme};
use crate::head_tracking::{Confidence, HeadSnapshot, HeadSource, HeadStatus, Quaternion};
use crate::i18n::tr;
use eframe::egui::{Rect, Shape, pos2, vec2};
use scene3d::{
    camera::{Camera, angle_delta},
    scene::{SceneObject, object_position},
    switch::InRoom,
};

/// Ease a step from the keys or a manual recentre.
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
    /// A camera adjustment belongs to one sensor and one visit to POV.
    sensor: Option<HeadSource>,
    motion: motion::Motion,
    offset: [f32; 2],
    /// The yaw, pitch and roll of a manually controlled listener.
    shown: Option<[f32; 3]>,
    /// Time of the last manual adjustment or easing step.
    at: Option<Instant>,
    /// The head was told to turn, and the pose is still on its way.
    settling: Option<Instant>,
}

impl ListenerView {
    pub fn settle(&mut self) {
        self.settling = Some(Instant::now() + SETTLE);
    }

    pub fn align(&mut self) {
        self.offset = [0.; 2];
        self.motion.clear();
    }

    fn tracked(&mut self, source: HeadSource, head: HeadSnapshot, now: Instant) -> Quaternion {
        if self.sensor != Some(source) {
            *self = Self {
                sensor: Some(source),
                ..Self::default()
            };
        }
        self.motion.sample(now, head.pose, head.delivery_interval)
    }

    /// Apply mouse movement after interpolation so the pointer always
    /// responds immediately. Only accumulate the available pitch.
    fn adjusted(&mut self, head: [f32; 3], by: [f32; 2]) -> [f32; 3] {
        let shown = head_puck::turn(head, self.offset);
        if by[0] == 0. && by[1] == 0. {
            return shown;
        }
        let turned = head_puck::turn(shown, by);
        self.offset[0] = angle_delta(head[0], turned[0]);
        if by[1] != 0. {
            self.offset[1] = turned[1] - head[1];
        }
        turned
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
    /// Automatic can acquire `AirPods` after entering POV. Keep the same
    /// reference through a hold or a gap in the sample stream.
    fn listener_sensor(&self, status: HeadStatus) -> Option<HeadSource> {
        let source = self.output.settings().head_source;
        match source {
            HeadSource::AirPods | HeadSource::PoseBridge | HeadSource::Osc => Some(source),
            HeadSource::Automatic
                if status.confidence() == Confidence::Tracking
                    || self.listener_view.sensor == Some(source) =>
            {
                Some(source)
            }
            _ => None,
        }
    }

    pub(super) fn listener_hint(&self) -> String {
        if !self.owns_head_orientation() {
            tr::camera_listener_hint_view()
        } else if self
            .listener_sensor(self.output.head_snapshot().status)
            .is_some()
        {
            tr::camera_listener_hint_tracking()
        } else {
            tr::camera_listener_hint_turns()
        }
    }

    /// Live samples must not keep resetting the preference save timer.
    /// Keep the preset and field of view. Only a camera independent of the
    /// renderer needs its own angles on disk. Manual head angles already
    /// have a preference of their own.
    pub(super) fn stored_camera(&self) -> scene3d::camera::CameraState {
        let mut camera = self.camera;
        if self.owns_head_orientation() || self.listener_view.sensor.is_some() {
            camera.look([0.; 3]);
        }
        camera.state()
    }

    /// Return the pose that places head-locked sources. A camera-only drag
    /// must not turn those sources or reach the audio controller.
    pub(super) fn drive_listener(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
    ) -> Quaternion {
        let head = self.output.head_snapshot();
        let delta = response.drag_delta();
        let by = self.camera.listener_turn(delta, response.rect.size());
        if !self.owns_head_orientation() {
            if self.listener_view.sensor.is_some() {
                self.camera.look([0.; 3]);
            }
            self.listener_view = ListenerView::default();
            if delta != egui::Vec2::ZERO {
                let shown = self.camera.listener_pose().unwrap_or_default();
                self.camera.look(head_puck::turn(shown, by));
            }
            return head.pose;
        }
        if let Some(source) = self.listener_sensor(head.status) {
            let pose = self.listener_view.tracked(source, head, Instant::now());
            let shown = self.listener_view.adjusted(pose.euler(), by);
            self.camera.look(shown);
            // Follow the sensor even while paused. A stale feed may resume
            // before the next ordinary idle repaint.
            match head.status.confidence() {
                Confidence::Tracking => ui.ctx().request_repaint(),
                Confidence::Degraded => ui.ctx().request_repaint_after(Duration::from_millis(100)),
                Confidence::Held => {}
            }
            return pose;
        }

        if self.listener_view.sensor.is_some() {
            self.listener_view = ListenerView::default();
        }
        let heading = self
            .output
            .manual_heading()
            .unwrap_or_else(|| head.pose.euler());
        let now = Instant::now();
        if delta != egui::Vec2::ZERO {
            let turned = head_puck::turn(self.listener_view.shown.unwrap_or(heading), by);
            self.listener_view.shown = Some(turned);
            self.listener_view.at = Some(now);
            self.apply_head_command(head_puck::Command::Turn(turned), ui.ctx());
        } else if self.listener_view.follow(heading, now) {
            ui.ctx().request_repaint();
        }
        let shown = self.listener_view.shown.unwrap_or(heading);
        self.camera.look(shown);
        Quaternion::from_euler(shown)
    }

    /// A double-click or a second press on POV realigns the view. Only
    /// the explicit head recenter command changes a sensor's reference.
    pub(super) fn reset_listener_view(&mut self, context: &egui::Context) {
        let head = self.output.head_snapshot();
        if !self.owns_head_orientation() {
            self.camera.look([0.; 3]);
        } else if self.listener_sensor(head.status).is_some() {
            self.listener_view.align();
            self.camera.look(head.pose.euler());
        } else {
            self.apply_head_command(head_puck::Command::Recenter, context);
        }
        context.request_repaint();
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
    fn a_tracked_drag_wraps_across_the_back_and_only_adds_the_available_pitch() {
        let mut view = ListenerView::default();
        let check = |got, wanted| assert!(away(got, wanted) < 0.001, "{got:?} vs {wanted:?}");
        let now = Instant::now();
        view.tracked(HeadSource::PoseBridge, HeadSnapshot::default(), now);
        check(
            view.adjusted([175., 80., 15.], [12., 20.]),
            [-173., 85., 15.],
        );
        check(
            view.adjusted([-179., 65., -10.], [0.; 2]),
            [-167., 70., -10.],
        );
        view.align();
        check(view.adjusted([42., -3., 4.], [0.; 2]), [42., -3., 4.]);
        view.adjusted([0.; 3], [120., -45.]);
        view.tracked(HeadSource::AirPods, HeadSnapshot::default(), now);
        check(view.adjusted([8., 5., 1.], [0.; 2]), [8., 5., 1.]);
    }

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
