//! The scene camera: a free orbit with orthographic and perspective projection.
//!
//! This is an inspection tool, not a fixed diagram — reading an object's
//! position off a single angle is ambiguous, so every angle has to be reachable.
//! Presets exist to get back to a known reading, not to fence the view in.
//!
//! The matrix built here is the single source of truth for projection. The GPU
//! receives it as a uniform and the UI reuses it on the CPU for labels and
//! hit-testing; deriving either side separately guarantees they drift.
//!
//! One view is not an orbit: [`Preset::Listener`] puts the eye in the
//! listener's head ([`super::listener`]). The camera keeps the view outside
//! while it is in there, which is what leaving goes back to.

use eframe::egui::{Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};

use super::listener::{self, Axes, Eye, Listener, ListenerState};
use super::params;

/// Column-major 4x4, matching what the shader expects.
pub type Matrix4 = [f32; 16];

/// Projection used to inspect the same listener-relative scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProjectionMode {
    #[default]
    Orthographic,
    Perspective,
}

impl ProjectionMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Orthographic => "ORTHO",
            Self::Perspective => "PERSP",
        }
    }
}

/// Named viewpoints, offered as a way back to a known reading rather than as a
/// fence around the view.
///
/// These are the true axis-aligned angles. An earlier design avoided them
/// because an axis-aligned view collapses three-tone shading to one tone and
/// drops depth out of the projection — but with a free camera the user reaches
/// them by dragging anyway, so hiding them from the presets would only be
/// inconsistent. A true top view is also the most accurate way to read azimuth,
/// and a true level view the most accurate way to read elevation: they are
/// analytical readings, not mistakes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Iso,
    Top,
    Back,
    Side,
    /// Out of the listener's own head, which is not an angle to look in from.
    Listener,
}

impl Preset {
    /// In the order the toolbar lists them.
    pub const ALL: [Self; 5] = [Self::Iso, Self::Top, Self::Back, Self::Side, Self::Listener];

    /// The angles to look in from, for a view that does.
    pub(crate) fn angles(self) -> Option<(f32, f32)> {
        Some(match self {
            Self::Iso => (params::ISO_AZIMUTH_DEGREES, params::ISO_ELEVATION_DEGREES),
            Self::Top => (0.0, params::MAX_ELEVATION_DEGREES),
            // The listener faces -Z, so an eye on +Z sees their back.
            Self::Back => (0.0, 0.0),
            Self::Side => (90.0, 0.0),
            Self::Listener => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Animation {
    from: (f32, f32, f32, [f32; 3]),
    to: (f32, f32, f32, [f32; 3]),
    elapsed_seconds: f32,
    duration_seconds: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    azimuth_degrees: f32,
    elevation_degrees: f32,
    ortho_height: f32,
    target: [f32; 3],
    projection_mode: ProjectionMode,
    animation: Option<Animation>,
    listener: Listener,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            azimuth_degrees: params::ISO_AZIMUTH_DEGREES,
            elevation_degrees: params::ISO_ELEVATION_DEGREES,
            ortho_height: params::DEFAULT_ORTHO_HEIGHT,
            target: [0.0; 3],
            projection_mode: ProjectionMode::Orthographic,
            animation: None,
            listener: Listener::default(),
        }
    }
}

/// The part of the view worth surviving a restart.
///
/// A separate snapshot rather than serde on [`Camera`] itself, for two
/// reasons. A preset easing is per-session state that has no business on disk.
/// And a value read back has to pass through the same limits the live controls
/// enforce: `eframe`'s store is a plain JSON file, so it can be stale from an
/// older build or edited by hand, and [`Camera::from_state`] therefore treats
/// every field as untrusted rather than as something [`Camera::state`] wrote.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraState {
    azimuth_degrees: f32,
    elevation_degrees: f32,
    ortho_height: f32,
    target: [f32; 3],
    projection_mode: ProjectionMode,
    /// Absent from a store written before there was such a view.
    #[serde(default)]
    listener: ListenerState,
}

#[cfg(all(video_export, feature = "master-export"))]
pub(crate) type FitSample = (Camera, f32, ([f32; 3], [f32; 3]));

impl Camera {
    /// Fit the embedded wall without changing the stored camera. The listener
    /// has the wall in front of them, so this is for the view outside.
    pub(super) fn frame_display(mut self, aspect: f32, extent: [f32; 3], strength: f32) -> Self {
        let direction = self.outside_direction().map(f32::abs);
        let span = extent[0] * direction[2] + extent[2] * direction[0];
        let height =
            extent[1] + direction[1] * (extent[0] * direction[0] + extent[2] * direction[2]);
        let fit =
            ((span / aspect.max(0.1)).max(height) * 1.13 / params::DEFAULT_ORTHO_HEIGHT).max(1.);
        self.ortho_height *= 1. + (fit - 1.) * strength;
        self
    }
    /// Rebuild a camera from a persisted snapshot, forcing every value back
    /// inside the range the live controls hold it to.
    ///
    /// The clamping is load-bearing, not defensive politeness. A non-finite
    /// elevation would carry NaN through the view matrix into every vertex in
    /// the scene, and an `ortho_height` of zero would collapse the projection
    /// outright. Neither is reachable by dragging; both are one hand-edit away
    /// in the store.
    #[must_use]
    pub fn from_state(state: CameraState) -> Self {
        Self {
            // Azimuth wraps rather than clamps, exactly as `orbit` does.
            azimuth_degrees: if state.azimuth_degrees.is_finite() {
                wrap_degrees(state.azimuth_degrees)
            } else {
                params::ISO_AZIMUTH_DEGREES
            },
            elevation_degrees: restored(
                state.elevation_degrees,
                -params::MAX_ELEVATION_DEGREES,
                params::MAX_ELEVATION_DEGREES,
                params::ISO_ELEVATION_DEGREES,
            ),
            ortho_height: restored(
                state.ortho_height,
                params::MIN_ORTHO_HEIGHT,
                params::MAX_ORTHO_HEIGHT,
                params::DEFAULT_ORTHO_HEIGHT,
            ),
            target: state
                .target
                .map(|axis| restored(axis, -params::MAX_PAN, params::MAX_PAN, 0.0)),
            projection_mode: state.projection_mode,
            animation: None,
            listener: Listener::from_state(state.listener),
        }
    }

    /// The view worth writing to the store.
    #[must_use]
    pub fn state(&self) -> CameraState {
        // A preset in flight is on its way somewhere the user asked for, so
        // persist that destination rather than whichever frame of the ease the
        // window happened to close on.
        let (azimuth_degrees, elevation_degrees, ortho_height, target) = self.animation.map_or(
            (
                self.azimuth_degrees,
                self.elevation_degrees,
                self.ortho_height,
                self.target,
            ),
            |animation| animation.to,
        );
        CameraState {
            azimuth_degrees,
            elevation_degrees,
            ortho_height,
            target,
            projection_mode: self.projection_mode,
            listener: self.listener.state(),
        }
    }

    /// Where the eye stands around the scene, or for the listener's view which
    /// way it looks: to the left, as objects are placed.
    #[must_use]
    pub fn azimuth_degrees(&self) -> f32 {
        if self.listener.active {
            self.listener.azimuth_degrees
        } else {
            self.azimuth_degrees
        }
    }

    /// How high the eye stands, or for the listener's view how far up it looks.
    #[must_use]
    pub fn elevation_degrees(&self) -> f32 {
        if self.listener.active {
            self.listener.elevation_degrees
        } else {
            self.elevation_degrees
        }
    }

    /// Whether this is the view out of the listener's head, or the eye is on
    /// its way there.
    #[must_use]
    pub fn is_listener(&self) -> bool {
        self.listener.active
    }

    /// How far in the eye has come: `0.0` outside, `1.0` in the listener's head.
    #[must_use]
    pub fn entered(&self) -> f32 {
        self.listener.entered()
    }

    /// How wide a square picture of the listener's view would see.
    #[must_use]
    pub fn listener_field_degrees(&self) -> f32 {
        self.listener.field_degrees
    }

    /// Turn the listener's view the way a head pose reads: yaw to the left,
    /// pitch up, roll toward the right shoulder.
    pub fn look(&mut self, pose: [f32; 3]) {
        self.listener.look(pose);
    }

    /// The head pose that sees this picture, or `None` from outside, where the
    /// view and the listener have nothing to do with each other.
    #[must_use]
    pub fn listener_pose(&self) -> Option<[f32; 3]> {
        self.listener.active.then_some([
            self.listener.azimuth_degrees,
            self.listener.elevation_degrees,
            self.listener.roll_degrees,
        ])
    }

    /// The turn of the head that keeps what is under the pointer there, in the
    /// middle of the picture: `[yaw, pitch]` in degrees for a drag in points.
    #[must_use]
    pub fn listener_turn(&self, drag: Vec2, viewport: Vec2) -> [f32; 2] {
        let slope = self.listener.slope(viewport.x / viewport.y.max(1.0));
        let turn = drag * (2.0 * slope / viewport.y.max(1.0)).to_degrees();
        [turn.x, turn.y]
    }

    #[must_use]
    pub fn ortho_height(&self) -> f32 {
        self.ortho_height
    }

    #[must_use]
    pub fn projection_mode(&self) -> ProjectionMode {
        self.projection_mode
    }

    /// Switch projection without changing the target-plane scale.
    pub fn toggle_projection(&mut self) {
        self.projection_mode = match self.projection_mode {
            ProjectionMode::Orthographic => ProjectionMode::Perspective,
            ProjectionMode::Perspective => ProjectionMode::Orthographic,
        };
    }

    /// Unit vector from the view target toward the eye, which is the way the
    /// eye does not look.
    #[must_use]
    pub fn direction(&self) -> [f32; 3] {
        if self.listener.entered() > 0.0 {
            self.axes()[2]
        } else {
            self.outside_direction()
        }
    }

    fn outside_direction(&self) -> [f32; 3] {
        let azimuth = self.azimuth_degrees.to_radians();
        let elevation = self.elevation_degrees.to_radians();
        [
            elevation.cos() * azimuth.sin(),
            elevation.sin(),
            elevation.cos() * azimuth.cos(),
        ]
    }

    /// How close the view is to looking straight down a world axis: `1.0` when
    /// axis-aligned, `0.0` at a general angle.
    ///
    /// At `1.0` an axis-aligned box shows a single face, so three-tone shading
    /// carries no information and the projection carries no depth. Callers use
    /// this to ramp up the cues that still work.
    #[must_use]
    pub fn degeneracy(&self) -> f32 {
        let direction = self.direction();
        let mut magnitudes = [direction[0].abs(), direction[1].abs(), direction[2].abs()];
        magnitudes.sort_unstable_by(f32::total_cmp);
        // magnitudes[1] is the middle component: it falls to zero exactly when
        // the view collapses onto a plane, and to near zero on a full axis.
        (1.0 - magnitudes[1] * 3.2).clamp(0.0, 1.0)
    }

    /// World units spanned by one egui point at the target plane.
    ///
    /// This is what keeps a hairline the same width on screen at any zoom, and
    /// it is DPI-independent because points and the view height scale together.
    #[must_use]
    pub fn world_units_per_point(&self, viewport_height_points: f32) -> f32 {
        if viewport_height_points <= 0.0 {
            return 0.0;
        }
        self.ortho_height / viewport_height_points
    }

    /// Right, up and back of the eye, wherever it is on the way in. Turning
    /// from one angle to the other rather than cutting straight across lets the
    /// eye swing round the listener as it comes, whatever side it starts on.
    fn axes(&self) -> Axes {
        let entered = self.listener.entered();
        let (azimuth, elevation) = (
            self.listener.azimuth_degrees,
            // Looking up is an eye that would stand below.
            -self.listener.elevation_degrees,
        );
        if entered >= 1.0 {
            return listener::axes(azimuth, elevation, self.listener.roll_degrees);
        }
        #[cfg(all(video_export, feature = "master-export"))]
        if self.listener.sampled.is_some() {
            // The project aligned the moving endpoints at the cue. Taking
            // the shortest arc again here could reverse the flight mid-shot.
            return listener::axes(
                azimuth,
                self.elevation_degrees + (elevation - self.elevation_degrees) * entered,
                self.listener.roll_degrees,
            );
        }
        // Near either pole the outside view takes its up from -Z. Resolve
        // that vector in the orbit's tangent plane so the first step keeps
        // the same horizon, even when the eye is directly over the back wall.
        let [right, up, back] = listener::axes(self.azimuth_degrees, self.elevation_degrees, 0.);
        let reference = outside_up(back);
        let roll = dot(reference, right).atan2(dot(reference, up)).to_degrees();
        listener::axes(
            self.azimuth_degrees + angle_delta(self.azimuth_degrees, azimuth) * entered,
            self.elevation_degrees + (elevation - self.elevation_degrees) * entered,
            roll + angle_delta(roll, self.listener.roll_degrees) * entered,
        )
    }

    /// Where the eye is in a picture of this shape, once it has left its place
    /// outside. `None` while the scene is seen from far away, where one
    /// direction and one scale do for all of it.
    #[must_use]
    pub fn eye(&self, aspect: f32) -> Option<Eye> {
        let entered = self.listener.entered();
        if entered <= 0.0 {
            return None;
        }
        // What the target plane shows shrinks steadily while the lens opens.
        // The distance follows from the two, and the scene never shrinks.
        let half_height = self.ortho_height / 2.0;
        let from = match self.projection_mode {
            ProjectionMode::Orthographic => params::FLAT_DISTANCE,
            ProjectionMode::Perspective => params::CAMERA_DISTANCE,
        };
        let outside = (half_height / from).atan();
        let inside = self.listener.slope(aspect).atan();
        let slope = (outside + (inside - outside) * entered).tan();
        let remaining = 1.0 - entered;
        let distance = half_height * remaining / slope;
        let axes = self.axes();
        Some(Eye {
            position: std::array::from_fn(|axis| {
                self.target[axis] * remaining + axes[2][axis] * distance
            }),
            axes,
            slope,
            distance,
            entered,
            near: self.listener.near(axes, slope, aspect),
        })
    }

    /// The same view for a listener drawn at `unit` world units to a model unit.
    pub(super) fn of_listener(mut self, unit: f32) -> Self {
        self.listener.unit = unit;
        self
    }

    /// Whether a point is in front of the eye. From outside all of them are.
    #[must_use]
    pub fn faces(&self, point: [f32; 3], aspect: f32) -> bool {
        self.eye(aspect)
            .is_none_or(|eye| eye.depth(point) > eye.planes()[0])
    }

    /// Combined view-projection matrix for a viewport of the given aspect.
    #[must_use]
    pub fn view_projection(&self, aspect: f32) -> Matrix4 {
        if let Some(eye) = self.eye(aspect) {
            let [near, far] = eye.planes();
            let height = 2.0 * params::CAMERA_DISTANCE * eye.slope;
            return multiply(
                perspective(height, aspect.max(f32::EPSILON), near, far),
                view_matrix(eye.axes, eye.position),
            );
        }
        let direction = self.outside_direction();
        let eye = [
            self.target[0] + direction[0] * params::CAMERA_DISTANCE,
            self.target[1] + direction[1] * params::CAMERA_DISTANCE,
            self.target[2] + direction[2] * params::CAMERA_DISTANCE,
        ];
        let up = outside_up(direction);

        let aspect = aspect.max(f32::EPSILON);
        let near = params::CAMERA_DISTANCE - params::DEPTH_HALF_RANGE;
        let far = params::CAMERA_DISTANCE + params::DEPTH_HALF_RANGE;
        let projection = match self.projection_mode {
            ProjectionMode::Orthographic => {
                let half_height = self.ortho_height / 2.0;
                let half_width = half_height * aspect;
                orthographic(
                    -half_width,
                    half_width,
                    -half_height,
                    half_height,
                    near,
                    far,
                )
            }
            ProjectionMode::Perspective => perspective(self.ortho_height, aspect, near, far),
        };
        #[cfg(all(video_export, feature = "master-export"))]
        if self.listener.sampled.is_some() {
            // Scripted elevations stop at ±89°. Keep the moving horizon
            // attached to the azimuth even as we approach a top view.
            let axes = listener::axes(self.azimuth_degrees, self.elevation_degrees, 0.);
            return multiply(projection, view_matrix(axes, eye));
        }
        multiply(projection, look_at(eye, self.target, up))
    }

    /// Project a world point into screen coordinates inside `viewport`.
    ///
    /// Uses the same matrix the GPU gets, so a label and the geometry it names
    /// cannot disagree.
    #[must_use]
    pub fn project(&self, point: [f32; 3], viewport: Rect) -> Pos2 {
        let matrix = self.view_projection(viewport.width() / viewport.height().max(f32::EPSILON));
        let clip = transform(matrix, point);
        Pos2::new(
            viewport.left() + (clip[0] * 0.5 + 0.5) * viewport.width(),
            // Clip space is y-up, screen space is y-down.
            viewport.top() + (0.5 - clip[1] * 0.5) * viewport.height(),
        )
    }

    /// Ease toward a named viewpoint while preserving the room's apparent size.
    pub fn apply_preset(&mut self, preset: Preset, viewport_aspect: f32) {
        let Some((azimuth, elevation)) = preset.angles() else {
            self.enter_listener();
            return;
        };
        let current_span = projected_room_span(
            self.projection_mode,
            self.azimuth_degrees,
            self.elevation_degrees,
            self.target,
            viewport_aspect,
        );
        let target_span = projected_room_span(
            self.projection_mode,
            azimuth,
            elevation,
            [0.0; 3],
            viewport_aspect,
        );
        let current_fill = current_span / self.ortho_height.max(f32::EPSILON);
        let ortho_height = if current_fill > f32::EPSILON {
            (target_span / current_fill).clamp(params::MIN_ORTHO_HEIGHT, params::MAX_ORTHO_HEIGHT)
        } else {
            self.ortho_height
        };
        self.animate_to((azimuth, elevation, ortho_height, [0.0; 3]));
    }

    /// The preset after the one this view is at or on its way to. From an angle
    /// that is none of them, the first.
    #[must_use]
    pub fn next_preset(&self) -> Preset {
        let CameraState {
            azimuth_degrees,
            elevation_degrees,
            ..
        } = self.state();
        let inside = self.listener.active;
        let here = Preset::ALL.iter().position(|preset| match preset.angles() {
            Some((azimuth, elevation)) => {
                !inside
                    && angle_delta(azimuth, azimuth_degrees).abs() < 0.5
                    && (elevation - elevation_degrees).abs() < 0.5
            }
            None => inside,
        });
        Preset::ALL[here.map_or(0, |index| (index + 1) % Preset::ALL.len())]
    }

    /// Restore the canonical Angle composition, including zoom and pan, while
    /// leaving the chosen projection mode intact.
    pub fn reset_view(&mut self) {
        self.animate_to((
            params::ISO_AZIMUTH_DEGREES,
            params::ISO_ELEVATION_DEGREES,
            params::DEFAULT_ORTHO_HEIGHT,
            [0.0; 3],
        ));
    }

    /// Go into the listener's head. From inside this only widens the view back
    /// to where it started.
    fn enter_listener(&mut self) {
        self.listener.active = true;
        self.listener.field_degrees = params::LISTENER_FIELD_DEGREES;
    }

    fn animate_to(&mut self, to: (f32, f32, f32, [f32; 3])) {
        if self.listener.progress > 0.0 {
            // On its way out the eye heads straight for that view. Turning the
            // one it left behind at the same time would send it in a curl.
            self.listener.active = false;
            self.animation = None;
            (
                self.azimuth_degrees,
                self.elevation_degrees,
                self.ortho_height,
                self.target,
            ) = to;
            return;
        }
        self.listener.active = false;
        self.animation = Some(Animation {
            from: (
                self.azimuth_degrees,
                self.elevation_degrees,
                self.ortho_height,
                self.target,
            ),
            to,
            elapsed_seconds: 0.0,
            duration_seconds: params::CAMERA_TRANSITION_SECONDS,
        });
    }

    /// Advance any in-flight easing. Returns `true` while it is still running,
    /// which the caller uses to keep requesting repaints.
    pub fn advance(&mut self, delta_seconds: f32) -> bool {
        let entering = self.advance_listener(delta_seconds);
        self.advance_animation(delta_seconds) || entering
    }

    /// This view once it has arrived, for a copy that nobody will advance.
    #[cfg(any(video_export, test))]
    #[must_use]
    pub fn settled(mut self) -> Self {
        self.advance(1.0);
        self
    }

    fn advance_listener(&mut self, delta_seconds: f32) -> bool {
        let goal = f32::from(u8::from(self.listener.active));
        let step = delta_seconds.max(0.0) / params::LISTENER_TRANSITION_SECONDS;
        let progress = &mut self.listener.progress;
        *progress = if *progress < goal {
            (*progress + step).min(goal)
        } else {
            (*progress - step).max(goal)
        };
        (*progress - goal).abs() > 0.0
    }

    fn advance_animation(&mut self, delta_seconds: f32) -> bool {
        let Some(mut animation) = self.animation else {
            return false;
        };
        animation.elapsed_seconds += delta_seconds.max(0.0);
        let fraction = if animation.duration_seconds <= 0.0 {
            1.0
        } else {
            (animation.elapsed_seconds / animation.duration_seconds).clamp(0.0, 1.0)
        };
        let eased = 1.0 - (1.0 - fraction).powi(3);

        let (from_azimuth, from_elevation, from_height, from_target) = animation.from;
        let (to_azimuth, to_elevation, to_height, to_target) = animation.to;
        self.azimuth_degrees =
            wrap_degrees(from_azimuth + angle_delta(from_azimuth, to_azimuth) * eased);
        self.elevation_degrees = from_elevation + (to_elevation - from_elevation) * eased;
        self.ortho_height = from_height + (to_height - from_height) * eased;
        for axis in 0..3 {
            self.target[axis] = from_target[axis] + (to_target[axis] - from_target[axis]) * eased;
        }

        if fraction >= 1.0 {
            self.animation = None;
            return false;
        }
        self.animation = Some(animation);
        true
    }

    /// Abandon any easing, because the user took hold of the camera.
    pub fn cancel_animation(&mut self) {
        self.animation = None;
    }

    /// Orbit by a pointer drag measured in egui points. The listener's view has
    /// nothing to orbit; see [`Self::listener_turn`].
    pub fn orbit(&mut self, delta: [f32; 2]) {
        self.azimuth_degrees = wrap_degrees(self.azimuth_degrees - delta[0] * 0.4);
        self.elevation_degrees = (self.elevation_degrees + delta[1] * 0.3).clamp(
            -params::MAX_ELEVATION_DEGREES,
            params::MAX_ELEVATION_DEGREES,
        );
    }

    #[cfg(any(video_export, test))]
    pub fn with_angles(mut self, azimuth: f32, elevation: f32) -> Self {
        if self.listener.active {
            self.listener.look([azimuth, elevation, 0.0]);
            return self;
        }
        self.cancel_animation();
        self.azimuth_degrees = wrap_degrees(azimuth);
        self.elevation_degrees = elevation.clamp(
            -params::MAX_ELEVATION_DEGREES,
            params::MAX_ELEVATION_DEGREES,
        );
        self
    }

    /// Master orbits start from the saved exterior view, even when the
    /// last interactive export used the listener's point of view.
    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn exterior(mut self) -> Self {
        self.listener = Listener {
            sampled: self.listener.sampled.map(|_| 0.),
            ..Listener::default()
        };
        self
    }

    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn target(&self) -> [f32; 3] {
        self.target
    }

    /// Apply an absolute project sample. No animation timer survives here.
    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn sampled_view(
        mut self,
        [az, el]: [f32; 2],
        height: f32,
        target: [f32; 3],
        look: [f32; 3],
        field: f32,
        entered: f32,
    ) -> Self {
        self.animation = None;
        self.azimuth_degrees = wrap_degrees(az);
        self.elevation_degrees = el.clamp(
            -params::MAX_ELEVATION_DEGREES,
            params::MAX_ELEVATION_DEGREES,
        );
        self.target = target;
        self.ortho_height = height.clamp(params::MIN_ORTHO_HEIGHT, params::MAX_ORTHO_HEIGHT);
        self.listener.look(look);
        self.listener.field_degrees = field;
        self.listener.active = entered >= 1.;
        self.listener.sampled = Some(entered);
        self
    }

    /// Widen a shot once so the same zoom works at every point of a camera path.
    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn fit_path(
        mut self,
        views: impl Iterator<Item = Self>,
        aspect: f32,
        bounds: ([f32; 3], [f32; 3]),
    ) -> Self {
        let samples: Vec<_> = views.map(|camera| (camera, aspect, bounds)).collect();
        let fitted = Self::fit_views(&samples, self.ortho_height, 1.05);
        self.ortho_height = self.ortho_height.max(fitted);
        self
    }

    /// Zoom multiplier needed by this exterior view. In both projections the
    /// eye stays fixed and NDC x and y scale inversely with the target height.
    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn fit_scale(
        &self,
        aspect: f32,
        (low, high): ([f32; 3], [f32; 3]),
        margin: f32,
    ) -> f32 {
        let matrix = self.view_projection(aspect);
        let mut extent = 0.0_f32;
        for corner in 0..8 {
            let point = std::array::from_fn(|axis| {
                if corner & (1 << axis) == 0 {
                    low[axis]
                } else {
                    high[axis]
                }
            });
            let [x, y, _] = transform(matrix, point);
            extent = extent.max(x.abs().max(y.abs()));
        }
        if extent.is_finite() && extent > 1e-4 {
            extent * margin
        } else {
            1.
        }
    }

    /// A single absolute height for a segment with no authored zoom.
    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn fit_views(samples: &[FitSample], initial_height: f32, margin: f32) -> f32 {
        samples
            .iter()
            .map(|&(camera, aspect, bounds)| {
                camera.ortho_height * camera.fit_scale(aspect, bounds, margin)
            })
            .reduce(f32::max)
            .unwrap_or(initial_height)
            .clamp(params::MIN_ORTHO_HEIGHT, params::MAX_ORTHO_HEIGHT)
    }

    /// Zoom by a scroll delta. Multiplicative so each notch feels the same at
    /// every scale. The listener cannot step back, so theirs widens the view.
    pub fn zoom(&mut self, scroll: f32) {
        if self.listener.active {
            self.listener.field_degrees = (self.listener.field_degrees * (scroll * 0.0012).exp())
                .clamp(
                    params::MIN_LISTENER_FIELD_DEGREES,
                    params::MAX_LISTENER_FIELD_DEGREES,
                );
            return;
        }
        self.ortho_height = (self.ortho_height * (scroll * 0.0012).exp())
            .clamp(params::MIN_ORTHO_HEIGHT, params::MAX_ORTHO_HEIGHT);
    }

    /// The orthographic view with this many times its height.
    #[must_use]
    pub fn reaching(mut self, times: f32) -> Self {
        self.ortho_height =
            (self.ortho_height * times).clamp(params::MIN_ORTHO_HEIGHT, params::MAX_ORTHO_HEIGHT);
        self
    }

    /// Pan the view target within the view plane, by a drag in egui points.
    ///
    /// Scaled by the orthographic height so the scene tracks the cursor at any
    /// zoom, then clamped so the room cannot be lost off-screen.
    pub fn pan(&mut self, delta: [f32; 2], viewport_height_points: f32) {
        let scale = self.world_units_per_point(viewport_height_points);
        let azimuth = self.azimuth_degrees.to_radians();
        let elevation = self.elevation_degrees.to_radians();
        let right = [azimuth.cos(), 0.0, -azimuth.sin()];
        let up = [
            -elevation.sin() * azimuth.sin(),
            elevation.cos(),
            -elevation.sin() * azimuth.cos(),
        ];
        for axis in 0..3 {
            let moved =
                self.target[axis] - right[axis] * delta[0] * scale + up[axis] * delta[1] * scale;
            self.target[axis] = moved.clamp(-params::MAX_PAN, params::MAX_PAN);
        }
    }
}

/// Maximum projected room span expressed in vertical-view world units.
///
/// Horizontal span is divided by the viewport aspect so it can be compared
/// directly with vertical span. Holding `span / ortho_height` constant makes
/// the room retain the same dominant on-screen extent across preset angles.
fn projected_room_span(
    projection_mode: ProjectionMode,
    azimuth_degrees: f32,
    elevation_degrees: f32,
    target: [f32; 3],
    aspect: f32,
) -> f32 {
    let azimuth = azimuth_degrees.to_radians();
    let elevation = elevation_degrees.to_radians();
    let direction = [
        elevation.cos() * azimuth.sin(),
        elevation.sin(),
        elevation.cos() * azimuth.cos(),
    ];
    let right = [azimuth.cos(), 0.0, -azimuth.sin()];
    let up = [
        -elevation.sin() * azimuth.sin(),
        elevation.cos(),
        -elevation.sin() * azimuth.cos(),
    ];
    let mut horizontal_min = f32::INFINITY;
    let mut horizontal_max = f32::NEG_INFINITY;
    let mut vertical_min = f32::INFINITY;
    let mut vertical_max = f32::NEG_INFINITY;

    for x in [-params::ROOM_WIDTH / 2.0, params::ROOM_WIDTH / 2.0] {
        for y in [params::ROOM_FLOOR_Y, params::ROOM_CEILING_Y] {
            for z in [-params::ROOM_DEPTH / 2.0, params::ROOM_DEPTH / 2.0] {
                let offset = [x - target[0], y - target[1], z - target[2]];
                let depth_scale = match projection_mode {
                    ProjectionMode::Orthographic => 1.0,
                    ProjectionMode::Perspective => {
                        let eye_distance = params::CAMERA_DISTANCE - dot(offset, direction);
                        params::CAMERA_DISTANCE / eye_distance.max(f32::EPSILON)
                    }
                };
                let horizontal = dot(offset, right) * depth_scale / aspect.max(f32::EPSILON);
                let vertical = dot(offset, up) * depth_scale;
                horizontal_min = horizontal_min.min(horizontal);
                horizontal_max = horizontal_max.max(horizontal);
                vertical_min = vertical_min.min(vertical);
                vertical_max = vertical_max.max(vertical);
            }
        }
    }

    (horizontal_max - horizontal_min).max(vertical_max - vertical_min)
}

/// Signed shortest rotation from `from` to `to`, in degrees.
#[must_use]
pub fn angle_delta(from: f32, to: f32) -> f32 {
    let mut delta = (to - from) % 360.0;
    if delta > 180.0 {
        delta -= 360.0;
    }
    if delta < -180.0 {
        delta += 360.0;
    }
    delta
}

/// Bring one persisted scalar back inside `min..=max`.
///
/// The finite check has to come first: `f32::clamp` passes NaN straight
/// through, which is the whole reason this is a function and not a `clamp`
/// call at each field.
fn restored(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn wrap_degrees(degrees: f32) -> f32 {
    let wrapped = degrees % 360.0;
    if wrapped < 0.0 {
        wrapped + 360.0
    } else {
        wrapped
    }
}

/// Orthographic projection in **WebGPU's** clip convention: depth runs `0.0` at
/// the near plane to `1.0` at the far plane, not OpenGL's `-1.0..=1.0`.
///
/// Getting this wrong is silent and half-invisible rather than obviously broken.
/// The OpenGL form maps the nearer half of the depth range to negative clip z,
/// which WebGPU discards — so roughly half the scene vanishes, and only at the
/// camera angles that happen to push geometry into that half. Everything looked
/// correct from the default isometric angle while the level axis view dropped the
/// listener and every object behind the origin.
fn orthographic(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Matrix4 {
    let mut matrix = [0.0; 16];
    matrix[0] = 2.0 / (right - left);
    matrix[5] = 2.0 / (top - bottom);
    matrix[10] = -1.0 / (far - near);
    matrix[12] = -(right + left) / (right - left);
    matrix[13] = -(top + bottom) / (top - bottom);
    matrix[14] = -near / (far - near);
    matrix[15] = 1.0;
    matrix
}

/// Right-handed perspective projection in WebGPU's `0.0..=1.0` depth range.
/// `target_plane_height` is the world-space height visible at the camera target,
/// which makes its zoom scale directly compatible with orthographic mode.
fn perspective(target_plane_height: f32, aspect: f32, near: f32, far: f32) -> Matrix4 {
    let focal_scale = 2.0 * params::CAMERA_DISTANCE / target_plane_height.max(f32::EPSILON);
    let mut matrix = [0.0; 16];
    matrix[0] = focal_scale / aspect.max(f32::EPSILON);
    matrix[5] = focal_scale;
    matrix[10] = far / (near - far);
    matrix[11] = -1.0;
    matrix[14] = far * near / (near - far);
    matrix
}

/// Keep the reference for up independent of the eye's direction near a pole.
fn outside_up(direction: [f32; 3]) -> [f32; 3] {
    if direction[1].abs() > 0.999 {
        [0.0, 0.0, -1.0]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn look_at(eye: [f32; 3], centre: [f32; 3], up: [f32; 3]) -> Matrix4 {
    let back = normalise([eye[0] - centre[0], eye[1] - centre[1], eye[2] - centre[2]]);
    let right = normalise(cross(up, back));
    view_matrix([right, cross(back, right), back], eye)
}

/// The world as an eye at this place sees it, with its right, up and back.
fn view_matrix([right, true_up, back]: Axes, eye: [f32; 3]) -> Matrix4 {
    let mut matrix = [0.0; 16];
    matrix[0] = right[0];
    matrix[4] = right[1];
    matrix[8] = right[2];
    matrix[12] = -dot(right, eye);
    matrix[1] = true_up[0];
    matrix[5] = true_up[1];
    matrix[9] = true_up[2];
    matrix[13] = -dot(true_up, eye);
    matrix[2] = back[0];
    matrix[6] = back[1];
    matrix[10] = back[2];
    matrix[14] = -dot(back, eye);
    matrix[15] = 1.0;
    matrix
}

fn multiply(a: Matrix4, b: Matrix4) -> Matrix4 {
    let mut out = [0.0; 16];
    for column in 0..4 {
        for row in 0..4 {
            out[column * 4 + row] = a[row] * b[column * 4]
                + a[4 + row] * b[column * 4 + 1]
                + a[8 + row] * b[column * 4 + 2]
                + a[12 + row] * b[column * 4 + 3];
        }
    }
    out
}

/// Transform a point into normalised device coordinates.
fn transform(matrix: Matrix4, point: [f32; 3]) -> [f32; 3] {
    let homogeneous = |row: usize| {
        matrix[row] * point[0]
            + matrix[4 + row] * point[1]
            + matrix[8 + row] * point[2]
            + matrix[12 + row]
    };
    let w = homogeneous(3);
    let divisor = if w.abs() > f32::EPSILON { w } else { 1.0 };
    [
        homogeneous(0) / divisor,
        homogeneous(1) / divisor,
        homogeneous(2) / divisor,
    ]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalise(a: [f32; 3]) -> [f32; 3] {
    let length = dot(a, a).sqrt();
    if length <= f32::EPSILON {
        return [0.0, 0.0, 1.0];
    }
    [a[0] / length, a[1] / length, a[2] / length]
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: Rect = Rect {
        min: Pos2::new(0.0, 0.0),
        max: Pos2::new(800.0, 600.0),
    };

    #[test]
    fn the_default_camera_sits_at_the_locked_iso_angle() {
        let camera = Camera::default();
        assert_eq!(camera.projection_mode(), ProjectionMode::Orthographic);
        assert!((camera.azimuth_degrees() - params::ISO_AZIMUTH_DEGREES).abs() < f32::EPSILON);
        assert!((camera.elevation_degrees() - params::ISO_ELEVATION_DEGREES).abs() < f32::EPSILON);
        assert!((camera.ortho_height() - params::DEFAULT_ORTHO_HEIGHT).abs() < f32::EPSILON);

        // Logic's Angle reference sees the listener from back-left, leaving
        // their -Z-facing profile pointed toward screen-left.
        let head = camera.project([0.0; 3], VIEWPORT);
        let facing = camera.project([0.0, 0.0, -1.0], VIEWPORT);
        assert!(facing.x < head.x, "ISO view was mirrored");
    }

    #[test]
    fn the_back_preset_puts_the_eye_behind_the_listener() {
        let mut camera = Camera::default();
        camera.apply_preset(Preset::Back, VIEWPORT.width() / VIEWPORT.height());
        camera.advance(1.0);

        let direction = camera.direction();
        assert!(direction[0].abs() < 1e-6);
        assert!(direction[1].abs() < 1e-6);
        assert!(direction[2] > 0.999, "eye is not on the +Z/back side");
    }

    #[test]
    fn presets_use_different_zoom_values_to_keep_the_room_the_same_visual_size() {
        let aspect = VIEWPORT.width() / VIEWPORT.height();
        for projection_mode in [ProjectionMode::Orthographic, ProjectionMode::Perspective] {
            let mut camera = Camera {
                projection_mode,
                ..Camera::default()
            };
            let expected_fill = projected_room_span(
                projection_mode,
                camera.azimuth_degrees,
                camera.elevation_degrees,
                camera.target,
                aspect,
            ) / camera.ortho_height;
            let iso_zoom = camera.ortho_height;

            for preset in [Preset::Back, Preset::Top, Preset::Side, Preset::Iso] {
                camera.apply_preset(preset, aspect);
                camera.advance(1.0);
                let fill = projected_room_span(
                    projection_mode,
                    camera.azimuth_degrees,
                    camera.elevation_degrees,
                    camera.target,
                    aspect,
                ) / camera.ortho_height;
                assert!(
                    (fill - expected_fill).abs() < 1e-5,
                    "{projection_mode:?}/{preset:?} changed visual fill from \
                     {expected_fill} to {fill}"
                );
            }

            assert!((camera.ortho_height - iso_zoom).abs() < 1e-5);
        }
    }

    #[test]
    fn iso_preserves_zoom_but_reset_restores_the_complete_default_view() {
        let aspect = VIEWPORT.width() / VIEWPORT.height();
        let mut camera = Camera {
            ortho_height: 1.4,
            ..Camera::default()
        };
        camera.apply_preset(Preset::Iso, aspect);
        camera.advance(1.0);
        assert!((camera.ortho_height - 1.4).abs() < 1e-5);

        camera.azimuth_degrees = 123.0;
        camera.elevation_degrees = -27.0;
        camera.target = [0.4, -0.2, 0.3];
        camera.toggle_projection();
        camera.reset_view();
        camera.advance(1.0);

        assert!((camera.azimuth_degrees - params::ISO_AZIMUTH_DEGREES).abs() < 1e-5);
        assert!((camera.elevation_degrees - params::ISO_ELEVATION_DEGREES).abs() < 1e-5);
        assert!((camera.ortho_height - params::DEFAULT_ORTHO_HEIGHT).abs() < 1e-5);
        assert!(camera.target.iter().all(|axis| axis.abs() < 1e-5));
        assert_eq!(camera.projection_mode, ProjectionMode::Perspective);
    }

    #[test]
    fn projection_toggle_preserves_target_plane_scale_and_adds_foreshortening() {
        let mut camera = Camera::default();
        let azimuth = camera.azimuth_degrees.to_radians();
        let right = [azimuth.cos(), 0.0, -azimuth.sin()];
        let direction = camera.direction();
        let point = [right[0] * 0.5, right[1] * 0.5, right[2] * 0.5];
        let centre = camera.project([0.0; 3], VIEWPORT);
        let orthographic = camera.project(point, VIEWPORT);

        camera.toggle_projection();
        assert_eq!(camera.projection_mode(), ProjectionMode::Perspective);
        let perspective_at_target = camera.project(point, VIEWPORT);
        assert!((orthographic.x - perspective_at_target.x).abs() < 0.01);
        assert!((orthographic.y - perspective_at_target.y).abs() < 0.01);

        let near = [
            point[0] + direction[0],
            point[1] + direction[1],
            point[2] + direction[2],
        ];
        let far = [
            point[0] - direction[0],
            point[1] - direction[1],
            point[2] - direction[2],
        ];
        let near_screen = camera.project(near, VIEWPORT);
        let far_screen = camera.project(far, VIEWPORT);
        assert!((near_screen.x - centre.x).abs() > (far_screen.x - centre.x).abs());

        camera.toggle_projection();
        assert_eq!(camera.projection_mode(), ProjectionMode::Orthographic);
    }

    #[test]
    fn the_origin_projects_to_the_centre_of_the_viewport_from_any_angle() {
        for (azimuth, elevation) in [(45.0, 30.0), (0.0, 0.0), (0.0, 89.0), (217.0, -43.0)] {
            let camera = Camera {
                azimuth_degrees: azimuth,
                elevation_degrees: elevation,
                ..Camera::default()
            };
            let centre = camera.project([0.0; 3], VIEWPORT);
            assert!(
                (centre.x - VIEWPORT.center().x).abs() < 0.01
                    && (centre.y - VIEWPORT.center().y).abs() < 0.01,
                "azimuth {azimuth} elevation {elevation} projected to {centre:?}"
            );
        }
    }

    #[test]
    fn projection_round_trips_through_the_whole_free_camera_range() {
        // A point that projects to a given screen position must keep doing so
        // after the view is rebuilt from the same state — including at the
        // axis-aligned angles a user can always drag to.
        let cases = [(45.0, 30.0, 3.4), (0.0, 0.0, 1.0), (90.0, 89.0, 6.0)];
        for (azimuth, elevation, ortho_height) in cases {
            let mut camera = Camera {
                azimuth_degrees: azimuth,
                elevation_degrees: elevation,
                ortho_height,
                ..Camera::default()
            };
            camera.pan([12.0, -8.0], VIEWPORT.height());

            let point = [0.3, -0.2, 0.7];
            let first = camera.project(point, VIEWPORT);
            let second = camera.project(point, VIEWPORT);
            assert!((first.x - second.x).abs() < 1e-4 && (first.y - second.y).abs() < 1e-4);
            assert!(
                first.x.is_finite() && first.y.is_finite(),
                "{azimuth}/{elevation} produced {first:?}"
            );
        }
    }

    #[test]
    fn a_point_further_along_the_view_direction_projects_the_same_but_reads_nearer() {
        // Orthographic projection: depth must not change screen position.
        let camera = Camera::default();
        let direction = camera.direction();
        let near = camera.project(direction, VIEWPORT);
        let far = camera.project([-direction[0], -direction[1], -direction[2]], VIEWPORT);
        assert!((near.x - far.x).abs() < 0.01 && (near.y - far.y).abs() < 0.01);
    }

    #[test]
    fn elevation_is_clamped_short_of_the_pole_and_azimuth_wraps() {
        let mut camera = Camera::default();
        camera.orbit([0.0, 10_000.0]);
        assert!((camera.elevation_degrees() - params::MAX_ELEVATION_DEGREES).abs() < 1e-3);
        camera.orbit([0.0, -100_000.0]);
        assert!((camera.elevation_degrees() + params::MAX_ELEVATION_DEGREES).abs() < 1e-3);

        camera.orbit([-10_000.0, 0.0]);
        let azimuth = camera.azimuth_degrees();
        assert!(
            (0.0..360.0).contains(&azimuth),
            "azimuth escaped: {azimuth}"
        );
    }

    #[test]
    fn zoom_and_pan_stay_inside_their_limits() {
        let mut camera = Camera::default();
        camera.zoom(100_000.0);
        assert!((camera.ortho_height() - params::MAX_ORTHO_HEIGHT).abs() < 1e-3);
        camera.zoom(-100_000.0);
        assert!((camera.ortho_height() - params::MIN_ORTHO_HEIGHT).abs() < 1e-3);

        camera.pan([100_000.0, 100_000.0], VIEWPORT.height());
        for axis in camera.target {
            assert!(axis.abs() <= params::MAX_PAN + 1e-3, "pan escaped: {axis}");
        }
    }

    #[test]
    fn degeneracy_peaks_on_an_axis_and_vanishes_at_the_iso_angle() {
        let iso = Camera::default();
        assert!(iso.degeneracy() < 0.01, "{}", iso.degeneracy());

        let top = Camera {
            azimuth_degrees: 0.0,
            elevation_degrees: params::MAX_ELEVATION_DEGREES,
            ..Camera::default()
        };
        assert!(top.degeneracy() > 0.9, "{}", top.degeneracy());

        let level = Camera {
            azimuth_degrees: 0.0,
            elevation_degrees: 0.0,
            ..Camera::default()
        };
        assert!(level.degeneracy() > 0.9, "{}", level.degeneracy());
    }

    #[test]
    fn hairline_world_width_halves_when_the_view_zooms_in_twofold() {
        let camera = Camera::default();
        let wide = camera.world_units_per_point(600.0);
        let closer = Camera {
            ortho_height: camera.ortho_height / 2.0,
            ..camera
        };
        let close = closer.world_units_per_point(600.0);
        assert!((wide / close - 2.0).abs() < 1e-4);
    }

    /// Clip-space depth of a world point, in WebGPU's `0.0..=1.0` convention.
    fn clip_depth(camera: &Camera, point: [f32; 3]) -> f32 {
        transform(camera.view_projection(4.0 / 3.0), point)[2]
    }

    #[test]
    fn depth_maps_onto_webgpus_zero_to_one_clip_range() {
        for projection_mode in [ProjectionMode::Orthographic, ProjectionMode::Perspective] {
            let camera = Camera {
                projection_mode,
                ..Camera::default()
            };
            let direction = camera.direction();
            let at = |distance: f32| {
                [
                    direction[0] * distance,
                    direction[1] * distance,
                    direction[2] * distance,
                ]
            };
            // The near plane sits CAMERA_DISTANCE - DEPTH_HALF_RANGE from the
            // eye, which is DEPTH_HALF_RANGE in front of the target.
            let near = clip_depth(&camera, at(params::DEPTH_HALF_RANGE));
            let centre = clip_depth(&camera, [0.0; 3]);
            let far = clip_depth(&camera, at(-params::DEPTH_HALF_RANGE));

            assert!(
                near.abs() < 1e-4,
                "{projection_mode:?} near plane should land on 0.0, got {near}"
            );
            assert!(
                (far - 1.0).abs() < 1e-4,
                "{projection_mode:?} far plane should land on 1.0, got {far}"
            );
            assert!(
                centre > near && centre < far,
                "{projection_mode:?} target depth is not between its planes: {centre}"
            );
            if projection_mode == ProjectionMode::Orthographic {
                assert!((centre - 0.5).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn the_whole_room_stays_inside_the_clip_volume_from_every_angle() {
        // The OpenGL depth convention passes at the isometric default and then
        // silently discards half the scene at an axis-aligned view; sweep the
        // angles rather than trusting one.
        for projection_mode in [ProjectionMode::Orthographic, ProjectionMode::Perspective] {
            for azimuth in [0.0, 45.0, 90.0, 137.0, 180.0, 270.0, 315.0] {
                for elevation in [-89.0, -30.0, 0.0, 15.0, 30.0, 89.0] {
                    let camera = Camera {
                        azimuth_degrees: azimuth,
                        elevation_degrees: elevation,
                        projection_mode,
                        ..Camera::default()
                    };
                    for corner in [-1.0_f32, 1.0] {
                        for point in [
                            [corner, corner, corner],
                            [corner, -corner, corner],
                            [corner, corner, -corner],
                            [0.0, 0.0, 0.0],
                        ] {
                            let depth = clip_depth(&camera, point);
                            assert!(
                                (0.0..=1.0).contains(&depth),
                                "{projection_mode:?} {point:?} fell outside the clip volume at \
                                 {azimuth}/{elevation}: {depth}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_next_preset_goes_round_and_starts_over_from_any_other_angle() {
        use Preset::{Back, Iso, Listener, Side, Top};
        let mut camera = Camera::default();
        let mut seen = Vec::new();
        for _ in 0..6 {
            let next = camera.next_preset();
            camera.apply_preset(next, VIEWPORT.aspect_ratio());
            // Halfway there it already counts, for a second press in a hurry.
            camera.advance(0.02);
            seen.push(next);
        }
        assert_eq!(seen, [Top, Back, Side, Listener, Iso, Top]);

        camera.advance(5.0);
        camera.orbit([40.0, 10.0]);
        assert_eq!(camera.next_preset(), Iso);
        // Where the listener looks is not an angle to look in from.
        camera.apply_preset(Listener, VIEWPORT.aspect_ratio());
        camera.advance(5.0);
        camera.look([90.0, 0.0, 0.0]);
        assert_eq!(camera.next_preset(), Iso);
    }

    #[test]
    fn angle_delta_takes_the_short_way_round() {
        assert!((angle_delta(350.0, 10.0) - 20.0).abs() < 1e-4);
        assert!((angle_delta(10.0, 350.0) + 20.0).abs() < 1e-4);
        assert!((angle_delta(0.0, 180.0).abs() - 180.0).abs() < 1e-4);
    }

    #[test]
    fn a_worked_view_survives_a_round_trip_through_the_store() {
        let mut camera = Camera::default();
        camera.orbit([-140.0, 55.0]);
        camera.zoom(-260.0);
        camera.pan([48.0, -22.0], VIEWPORT.height());
        camera.toggle_projection();

        let encoded = serde_json::to_string(&camera.state()).expect("serialize camera state");
        let decoded: CameraState =
            serde_json::from_str(&encoded).expect("deserialize camera state");
        let reopened = Camera::from_state(decoded);

        assert_eq!(reopened, camera, "the stored view came back changed");
    }

    #[test]
    fn a_corrupt_stored_view_lands_inside_the_live_limits() {
        // Nothing here is reachable by dragging; all of it is one hand-edit
        // away in the JSON, and NaN in particular survives `f32::clamp`.
        let camera = Camera::from_state(CameraState {
            azimuth_degrees: f32::NAN,
            elevation_degrees: 9000.0,
            ortho_height: 0.0,
            target: [f32::INFINITY, -1e30, f32::NAN],
            projection_mode: ProjectionMode::Perspective,
            listener: ListenerState::default(),
        });

        assert!((camera.azimuth_degrees() - params::ISO_AZIMUTH_DEGREES).abs() < 1e-4);
        assert!((camera.elevation_degrees() - params::MAX_ELEVATION_DEGREES).abs() < 1e-4);
        assert!((camera.ortho_height() - params::MIN_ORTHO_HEIGHT).abs() < 1e-4);
        assert_eq!(camera.projection_mode(), ProjectionMode::Perspective);

        // The whole point of the clamp is that no NaN reaches the vertices.
        for value in camera.view_projection(VIEWPORT.aspect_ratio()) {
            assert!(value.is_finite(), "a stored NaN reached the view matrix");
        }
    }

    #[test]
    fn a_view_saved_mid_preset_stores_where_it_was_heading() {
        // Quitting during the 220 ms ease should not freeze the camera on an
        // arbitrary frame of a transition the user already asked to end.
        let aspect = VIEWPORT.aspect_ratio();
        let mut interrupted = Camera::default();
        interrupted.apply_preset(Preset::Top, aspect);
        assert!(interrupted.advance(0.02), "the preset ease ended too early");

        let mut settled = Camera::default();
        settled.apply_preset(Preset::Top, aspect);
        while settled.advance(0.02) {}

        assert_eq!(Camera::from_state(interrupted.state()), settled);
    }

    /// A settled view is drawn from numbers no transition has touched.
    fn same(a: f32, b: f32) -> bool {
        a.to_bits() == b.to_bits()
    }

    /// The listener's view, arrived, facing the front.
    fn inside() -> Camera {
        let mut camera = Camera::default();
        camera.apply_preset(Preset::Listener, VIEWPORT.aspect_ratio());
        while camera.advance(0.02) {}
        camera
    }

    /// A point one unit away, at the angles an object is placed by.
    fn heard_from(azimuth: f32, elevation: f32) -> [f32; 3] {
        let (sin, cos) = azimuth.to_radians().sin_cos();
        let (up, level) = elevation.to_radians().sin_cos();
        [-sin * level, up, -cos * level]
    }

    #[test]
    fn the_listener_sees_a_thing_where_it_is_heard() {
        let mut camera = inside();
        assert!(camera.is_listener());
        assert!(same(camera.entered(), 1.0));
        let aspect = VIEWPORT.aspect_ratio();
        let eye = camera.eye(aspect).unwrap();
        let origin = eye.position.iter().all(|axis| axis.abs() < 1e-9);
        assert!(origin, "the eye is the acoustic origin");
        let place = |camera: &Camera, azimuth, elevation| {
            let at = camera.project(heard_from(azimuth, elevation), VIEWPORT) - VIEWPORT.center();
            [at.x, at.y].map(|v| v / (VIEWPORT.height() / 2.0) * eye.slope)
        };
        let close = |[x, y]: [f32; 2], to: [f32; 2]| {
            assert!(
                (x - to[0]).abs() < 1e-4 && (y - to[1]).abs() < 1e-4,
                "{x} {y}"
            );
        };
        let tan = |degrees: f32| degrees.to_radians().tan();
        close(place(&camera, 0.0, 0.0), [0.0, 0.0]);
        // Left is left and up is up, by as much as the angle says.
        close(place(&camera, 30.0, 0.0), [-tan(30.0), 0.0]);
        close(place(&camera, 0.0, 25.0), [0.0, -tan(25.0)]);

        camera.look([110.0, 20.0, 0.0]);
        close(place(&camera, 110.0, 20.0), [0.0, 0.0]);
        assert_eq!(camera.listener_pose(), Some([110.0, 20.0, 0.0]));
        assert_eq!(Camera::default().listener_pose(), None);
        // Tipped toward the right shoulder, the world leans to the left.
        camera.look([0.0, 0.0, 30.0]);
        let [x, y] = place(&camera, 0.0, 25.0);
        assert!(x < -0.1 && y < 0.0, "{x} {y}");

        camera.look([0.0; 3]);
        for (azimuth, seen) in [(0.0, true), (80.0, true), (100.0, false), (180.0, false)] {
            assert_eq!(
                camera.faces(heard_from(azimuth, 0.0), aspect),
                seen,
                "{azimuth}"
            );
        }
        assert!(Camera::default().faces([0.0, 0.0, 5.0], aspect));
    }

    #[test]
    fn entering_from_either_pole_preserves_the_horizon() {
        let point = [0.7, 0., 0.];
        for azimuth in [0., 90., 180., 270.] {
            for elevation in [-89., 89.] {
                for mode in [ProjectionMode::Orthographic, ProjectionMode::Perspective] {
                    let mut camera = Camera::default().with_angles(azimuth, elevation);
                    camera.projection_mode = mode;
                    let before = camera.project(point, VIEWPORT);
                    camera.apply_preset(Preset::Listener, VIEWPORT.aspect_ratio());
                    camera.advance(1. / 120.);
                    let after = camera.project(point, VIEWPORT);
                    assert!(
                        before.distance(after) < 1.,
                        "{azimuth} {elevation} {mode:?}: {before:?} to {after:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_eye_flies_in_and_out_without_a_jump() {
        // The far end of the room, which stays in the picture all the way.
        let watched = [[0.0, 0.0, -1.0], [0.5, 0.2, -1.0], [-0.5, -0.3, -1.0]];
        for projection_mode in [ProjectionMode::Orthographic, ProjectionMode::Perspective] {
            for preset in [Preset::Iso, Preset::Back, Preset::Side, Preset::Top] {
                let aspect = VIEWPORT.aspect_ratio();
                let mut camera = Camera {
                    projection_mode,
                    ..Camera::default()
                };
                camera.apply_preset(preset, aspect);
                camera.advance(1.0);
                camera.pan([20.0, -10.0], VIEWPORT.height());
                let outside = camera;
                let places = |camera: &Camera| watched.map(|point| camera.project(point, VIEWPORT));
                let mut before = places(&camera);
                let mut flight = |camera: &mut Camera| {
                    let mut frames = 0;
                    loop {
                        let moving = camera.advance(1.0 / 240.0);
                        for value in camera.view_projection(aspect) {
                            assert!(value.is_finite());
                        }
                        let now = places(camera);
                        for (from, to) in before.iter().zip(now) {
                            assert!(
                                from.distance(to) < 24.0,
                                "{projection_mode:?}/{preset:?} jumped {from:?} to {to:?} at {}",
                                camera.entered()
                            );
                        }
                        before = now;
                        frames += 1;
                        if !moving {
                            return frames;
                        }
                    }
                };
                camera.apply_preset(Preset::Listener, aspect);
                assert!(flight(&mut camera) > 60, "it cut straight to the end");
                assert!(same(camera.entered(), 1.0));

                camera.apply_preset(preset, aspect);
                assert!(!camera.is_listener());
                flight(&mut camera);
                assert!(same(camera.entered(), 0.0));
                assert!(
                    camera.eye(aspect).is_none(),
                    "the diagram is a diagram again"
                );
                assert!((camera.azimuth_degrees - outside.azimuth_degrees).abs() < 1e-3);
                assert_eq!(camera.projection_mode, projection_mode);
            }
        }
    }

    #[test]
    fn a_copy_taken_on_the_way_is_the_view_it_was_going_to() {
        for preset in Preset::ALL {
            for start in [Camera::default().with_angles(120.0, 40.0), inside()] {
                let mut camera = start;
                camera.apply_preset(preset, VIEWPORT.aspect_ratio());
                camera.advance(0.05);
                let copy = camera.settled();
                while camera.advance(0.02) {}
                assert_eq!(copy, camera, "{preset:?}");
                assert!(same(
                    copy.entered(),
                    f32::from(u8::from(copy.is_listener()))
                ));
            }
        }
    }

    #[test]
    fn the_scene_never_shrinks_on_the_way_in() {
        let aspect = VIEWPORT.aspect_ratio();
        for projection_mode in [ProjectionMode::Orthographic, ProjectionMode::Perspective] {
            let mut camera = Camera {
                projection_mode,
                ..Camera::default()
            };
            camera.apply_preset(Preset::Back, aspect);
            camera.advance(1.0);
            camera.apply_preset(Preset::Listener, aspect);
            let width = |camera: &Camera| {
                camera.project([1.0, 0.0, -1.0], VIEWPORT).x
                    - camera.project([-1.0, 0.0, -1.0], VIEWPORT).x
            };
            let start = width(&camera);
            while camera.advance(1.0 / 120.0) {
                let now = width(&camera);
                assert!(now >= start - 2.0, "{projection_mode:?}: {start} to {now}");
            }
            assert!(width(&camera) > start);
        }
    }

    #[test]
    fn a_drag_in_the_listeners_view_carries_what_is_under_the_pointer() {
        for size in [Vec2::new(800.0, 600.0), Vec2::new(1280.0, 720.0)] {
            let viewport = Rect::from_min_size(Pos2::ZERO, size);
            let mut camera = Camera::default();
            camera.apply_preset(Preset::Listener, viewport.aspect_ratio());
            camera.advance(1.0);
            let drag = Vec2::new(40.0, -24.0);
            let [yaw, pitch] = camera.listener_turn(drag, size);
            let front = [0.0, 0.0, -1.0];
            let before = camera.project(front, viewport);
            camera.look([yaw, pitch, 0.0]);
            let moved = camera.project(front, viewport) - before;
            assert!((moved - drag).length() < 0.5, "{moved:?} for {drag:?}");
        }
    }

    #[test]
    fn the_listener_widens_the_view_instead_of_stepping_back() {
        let mut camera = inside();
        let outside = camera.ortho_height;
        camera.zoom(100_000.0);
        assert!(same(
            camera.listener_field_degrees(),
            params::MAX_LISTENER_FIELD_DEGREES
        ));
        camera.zoom(-100_000.0);
        assert!(same(
            camera.listener_field_degrees(),
            params::MIN_LISTENER_FIELD_DEGREES
        ));
        assert!(same(camera.ortho_height, outside));
        // The same press again is where the view starts.
        camera.apply_preset(Preset::Listener, VIEWPORT.aspect_ratio());
        assert!(same(
            camera.listener_field_degrees(),
            params::LISTENER_FIELD_DEGREES
        ));
    }

    #[test]
    fn the_listeners_view_survives_a_restart_and_an_older_store_has_none() {
        let mut camera = inside();
        camera.look([-75.0, 12.0, 0.0]);
        camera.zoom(120.0);
        let encoded = serde_json::to_string(&camera.state()).unwrap();
        assert_eq!(
            Camera::from_state(serde_json::from_str(&encoded).unwrap()),
            camera
        );

        let mut older: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        older.as_object_mut().unwrap().remove("listener");
        let older: CameraState = serde_json::from_value(older).unwrap();
        assert!(!Camera::from_state(older).is_listener());
    }
}
