//! The view out of the listener's own head.
//!
//! Every other view stands far outside and looks in. That is what makes the
//! scene a diagram: one direction and one scale hold for all of it. From the
//! listener's head nothing is shared. Each point is seen in a direction and at
//! a scale of its own, lines run past the eye, and half the scene is behind it.
//! [`Eye`] is what [`super::mesh`] asks for each of those.
//!
//! The picture promises one thing, that something is seen where it is heard.
//! So the eye is the acoustic origin, and [`heard_position`] gives up the box's
//! low ceiling, which is a convention of looking in from outside: the renderers
//! take a direction from the coordinates as they are.
use serde::{Deserialize, Serialize};

use super::mesh::dot;
use super::params;

/// Which way the listener's view looks, how wide, and how far the eye is on
/// its way there.
///
/// The angles are those objects are placed by, so the picture's middle can be
/// read against an object's position: azimuth to the left, elevation up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Listener {
    /// This is the view, or the one the eye is on its way to.
    pub active: bool,
    /// The time gone on the way in, from `0.0` outside to `1.0`.
    pub progress: f32,
    /// A project has already applied its chosen curve to this sample.
    #[cfg(all(video_export, feature = "master-export"))]
    pub sampled: Option<f32>,
    pub azimuth_degrees: f32,
    pub elevation_degrees: f32,
    /// Toward the right shoulder.
    pub roll_degrees: f32,
    /// How wide a square picture sees; see [`Self::slope`].
    pub field_degrees: f32,
    /// World units to a model unit of the listener, as the scene draws them.
    pub unit: f32,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            active: false,
            progress: 0.0,
            #[cfg(all(video_export, feature = "master-export"))]
            sampled: None,
            azimuth_degrees: 0.0,
            elevation_degrees: 0.0,
            roll_degrees: 0.0,
            field_degrees: params::LISTENER_FIELD_DEGREES,
            unit: params::FIGURE_SHOULDER_WIDTH / 16.0,
        }
    }
}

/// The part of the view worth surviving a restart. Read back, every value is
/// untrusted; see [`super::camera::CameraState`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListenerState {
    active: bool,
    azimuth_degrees: f32,
    elevation_degrees: f32,
    field_degrees: f32,
}

impl Default for ListenerState {
    fn default() -> Self {
        Listener::default().state()
    }
}

impl Listener {
    pub fn state(&self) -> ListenerState {
        ListenerState {
            active: self.active,
            azimuth_degrees: self.azimuth_degrees,
            elevation_degrees: self.elevation_degrees,
            field_degrees: self.field_degrees,
        }
    }

    /// The view as it was left, already arrived.
    pub fn from_state(state: ListenerState) -> Self {
        let finite = |value: f32, or: f32| if value.is_finite() { value } else { or };
        let mut listener = Self {
            active: state.active,
            progress: f32::from(u8::from(state.active)),
            field_degrees: finite(state.field_degrees, params::LISTENER_FIELD_DEGREES).clamp(
                params::MIN_LISTENER_FIELD_DEGREES,
                params::MAX_LISTENER_FIELD_DEGREES,
            ),
            ..Self::default()
        };
        listener.look([
            finite(state.azimuth_degrees, 0.0),
            finite(state.elevation_degrees, 0.0),
            0.0,
        ]);
        listener
    }

    /// Look this way: yaw to the left, pitch up, roll to the right shoulder, as
    /// a head pose reads.
    pub fn look(&mut self, [yaw, pitch, roll]: [f32; 3]) {
        self.azimuth_degrees = signed_degrees(yaw);
        self.elevation_degrees = pitch.clamp(
            -params::MAX_LISTENER_PITCH_DEGREES,
            params::MAX_LISTENER_PITCH_DEGREES,
        );
        self.roll_degrees = roll;
    }

    /// The share of the way in the eye has come, eased at both ends. Exactly
    /// `0.0` outside and `1.0` once arrived, so a settled view is drawn from
    /// numbers no transition has touched.
    pub fn entered(&self) -> f32 {
        #[cfg(all(video_export, feature = "master-export"))]
        if let Some(entered) = self.sampled {
            return entered;
        }
        let t = self.progress;
        if t <= 0.0 {
            0.0
        } else if t >= 1.0 {
            1.0
        } else {
            t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
        }
    }

    /// The tangent of half the vertical field in a picture of this shape.
    ///
    /// A wide picture gives up height for width and a tall one the reverse, so
    /// that both see as much of the scene as a square one. Holding either side
    /// instead would leave a portrait video a slit, or a wide stage fisheyed.
    pub fn slope(&self, aspect: f32) -> f32 {
        (self.field_degrees.to_radians() / 2.0).tan() / aspect.max(1e-3).sqrt()
    }

    /// The nearest thing worth drawing for an eye that looks along these axes.
    ///
    /// The listener's own shoulders are a level plane under it, and nearest
    /// where the picture looks down the most. Only a large room, which draws
    /// them small, has them nearer than anything else is drawn.
    pub fn near(&self, [right, up, back]: Axes, slope: f32, aspect: f32) -> f32 {
        let down = back[1] + slope * (aspect * right[1].abs() + up[1].abs());
        // During the flight the eye may still be below the head as the
        // body fades in. Keep the entire near plane above the shoulders.
        let clearance = params::LISTENER_SHOULDERS - params::LISTENER_HEAD_LEEWAY;
        params::LISTENER_NEAR.min(clearance * self.unit / down.max(1e-3))
    }
}

/// An angle in `-180.0..=180.0`.
pub(super) fn signed_degrees(degrees: f32) -> f32 {
    let turned = degrees.rem_euclid(360.0);
    if turned > 180.0 {
        turned - 360.0
    } else {
        turned
    }
}

/// Right, up and back of an eye that looks away from `azimuth` and
/// `elevation`, the way the camera outside does, tipped by `roll` toward its
/// own right.
pub(super) fn axes(azimuth_degrees: f32, elevation_degrees: f32, roll_degrees: f32) -> Axes {
    let (sin_azimuth, cos_azimuth) = azimuth_degrees.to_radians().sin_cos();
    let (sin_elevation, cos_elevation) = elevation_degrees.to_radians().sin_cos();
    let (sin_roll, cos_roll) = roll_degrees.to_radians().sin_cos();
    let level = [cos_azimuth, 0.0, -sin_azimuth];
    let upright = [
        -sin_elevation * sin_azimuth,
        cos_elevation,
        -sin_elevation * cos_azimuth,
    ];
    [
        std::array::from_fn(|i| level[i] * cos_roll - upright[i] * sin_roll),
        std::array::from_fn(|i| upright[i] * cos_roll + level[i] * sin_roll),
        [
            cos_elevation * sin_azimuth,
            sin_elevation,
            cos_elevation * cos_azimuth,
        ],
    ]
}

/// Right, up and back, as unit vectors.
pub type Axes = [[f32; 3]; 3];

/// Where the picture is taken from once the view has left its place outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eye {
    pub position: [f32; 3],
    pub axes: Axes,
    /// The tangent of half the vertical field.
    pub slope: f32,
    /// How far the eye still is from what the view outside was aimed at.
    pub distance: f32,
    /// `0.0` far outside, `1.0` in the listener's head.
    pub entered: f32,
    /// The nearest thing it sees, once it is there.
    pub near: f32,
}

impl Eye {
    /// How far ahead a point is, along the way the eye looks. Negative behind.
    #[must_use]
    pub fn depth(&self, point: [f32; 3]) -> f32 {
        dot(self.from(point), self.axes[2])
    }

    /// How far away a point is, whichever way the eye looks.
    #[must_use]
    pub fn away(&self, point: [f32; 3]) -> f32 {
        let from = self.from(point);
        dot(from, from).sqrt()
    }

    /// From a point to the eye.
    #[must_use]
    pub fn from(&self, point: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|axis| self.position[axis] - point[axis])
    }

    /// The clip range. It closes in on the eye as the eye comes in, and the
    /// far side stays just beyond the room.
    #[must_use]
    pub fn planes(&self) -> [f32; 2] {
        [
            (self.distance - params::DEPTH_HALF_RANGE).max(self.near),
            self.distance + params::DEPTH_HALF_RANGE,
        ]
    }

    /// How far a thing this close gives way, so that one flying past the head
    /// does not become a wall across the picture.
    #[must_use]
    pub fn crowding(&self, point: [f32; 3]) -> f32 {
        let near = (params::LISTENER_CLEAR - self.away(point)) / params::LISTENER_CLEAR_SPAN;
        let t = near.clamp(0.0, 1.0);
        self.entered * t * t * (3.0 - 2.0 * t)
    }
}

/// Where the panner's box shows an object at the direction it is heard from.
///
/// A rotated head-locked source can extend past any wall, even if every
/// original coordinate was in range. Scale the entire ray to the first
/// boundary it meets, including the floor below the ears.
#[must_use]
pub fn heard_position(position: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = position;
    let extent = x.abs().max(z.abs()).max(y).max(y / params::ROOM_FLOOR_Y);
    position.map(|axis| axis / extent.max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::head_tracking::Quaternion;
    use crate::scene3d::figure::Figure;

    #[test]
    fn the_view_looks_exactly_where_the_head_pose_faces() {
        for pose in [
            [0.0, 0.0, 0.0],
            [90.0, 0.0, 0.0],
            [0.0, 40.0, 0.0],
            [0.0, 0.0, 25.0],
            [-130.0, -35.0, 18.0],
            [57.0, 71.0, -44.0],
        ] {
            let head = Figure::from_pose(Quaternion::from_euler(pose)).head_axes();
            let mut listener = Listener::default();
            listener.look(pose);
            let seen = axes(
                listener.azimuth_degrees,
                -listener.elevation_degrees,
                listener.roll_degrees,
            );
            for (axis, (seen, head)) in seen.iter().zip(head).enumerate() {
                for (a, b) in seen.iter().zip(head) {
                    assert!((a - b).abs() < 1e-5, "{pose:?} axis {axis}: {seen:?}");
                }
            }
        }
    }

    #[test]
    fn every_shape_of_picture_sees_as_much_as_a_square_one() {
        let listener = Listener::default();
        let square = listener.slope(1.0);
        assert!((square - 1.0).abs() < 1e-5, "a right angle across a square");
        for aspect in [0.5625, 0.8, 1.42, 16.0 / 9.0] {
            let vertical = listener.slope(aspect);
            assert!((vertical * vertical * aspect - square * square).abs() < 1e-5);
        }
        // The front pair at 30 degrees stays in a portrait picture.
        assert!(listener.slope(0.5625) * 0.5625 > 30.0_f32.to_radians().tan());
    }

    #[test]
    fn an_object_keeps_its_heard_direction_above_and_below_the_ears() {
        for position in [
            [0.4, 1.0, -1.0],
            [-1.0, 0.35, 0.2],
            [0.8, -0.5, -0.6],
            [1.0, -1.0, -1.0],
            [0.6, 0.0, -1.28],
            [-1.3, -0.9, 0.5],
            [0.5, 1.2, 0.7],
        ] {
            let shown = heard_position(position);
            assert!(shown.iter().all(|v| v.abs() <= 1.0));
            assert!(shown[1] >= params::ROOM_FLOOR_Y - 1e-6, "{shown:?}");
            let unit = |v: [f32; 3]| {
                let length = dot(v, v).sqrt();
                v.map(|axis| axis / length)
            };
            for (a, b) in unit(shown).into_iter().zip(unit(position)) {
                assert!((a - b).abs() < 1e-5, "{position:?} was moved to {shown:?}");
            }
        }
    }

    #[test]
    fn turning_past_a_corner_keeps_a_head_locked_source_in_place() {
        use crate::scene3d::camera::{Camera, Preset};
        use eframe::egui::{Pos2, Rect, vec2};
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1920., 1080.));
        let mut camera = Camera::default();
        camera.apply_preset(Preset::Listener, viewport.aspect_ratio());
        camera.advance(1.);
        let source = [1., 0., -1.];
        let expected = camera.project(source, viewport);
        for pose in [[20., 0., 0.], [70., 0., 0.], [74., -58., 10.]] {
            camera.look(pose);
            let world = Quaternion::from_euler(pose)
                .conjugate()
                .rotate_listener(source);
            let seen = camera.project(heard_position(world), viewport);
            assert!(seen.distance(expected) < 0.01, "{pose:?}: {seen:?}");
        }
    }

    #[test]
    fn a_corrupt_stored_view_lands_inside_the_live_limits() {
        let listener = Listener::from_state(ListenerState {
            active: true,
            azimuth_degrees: f32::NAN,
            elevation_degrees: 400.0,
            field_degrees: f32::INFINITY,
        });
        let expected = Listener {
            active: true,
            progress: 1.0,
            elevation_degrees: params::MAX_LISTENER_PITCH_DEGREES,
            ..Listener::default()
        };
        assert_eq!(listener, expected, "a restored view has arrived");
        // A file from before there was such a view has none of this.
        let older: ListenerState = serde_json::from_str("{}").unwrap();
        assert_eq!(Listener::from_state(older), Listener::default());
    }
}
