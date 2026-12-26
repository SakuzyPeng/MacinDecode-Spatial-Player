//! Sample the exterior orbit and the view out of the listener independently.
//! Each new flight starts at the visible angle of the previous one. A lens,
//! translation or roll cue does not reset a running orbit's phase.
use super::{
    Resolved,
    model::{CameraAction, Easing, Motion, Palette, View},
    timeline::{Switch, Track, Transition},
};
use crate::{
    export::config::{self, Config},
    scene3d::{
        camera::{Camera, Preset, angle_delta},
        params,
        room::RoomView,
    },
};

#[derive(Clone, Copy)]
enum Movement {
    Hold,
    Orbit {
        period: f64,
        direction: f64,
        pitch: f32,
    },
    Sway {
        period: f64,
        amplitude: [f32; 2],
        curve: config::Curve,
    },
}

impl Movement {
    fn for_action(c: CameraAction, config: &Config) -> Self {
        match c.motion.unwrap_or(Motion::Static) {
            Motion::Static | Motion::Pan => Self::Hold,
            Motion::Orbit => Self::Orbit {
                period: c.period.unwrap_or(f64::from(config.orbit_period)),
                direction: if c.clockwise.unwrap_or(config.clockwise) {
                    1.
                } else {
                    -1.
                },
                pitch: c.orbit_pitch.unwrap_or(config.orbit_pitch),
            },
            Motion::Sway => Self::Sway {
                period: c.period.unwrap_or(f64::from(config.sway_period)),
                amplitude: c.sway.unwrap_or(config.sway),
                curve: config.curve,
            },
        }
    }
    fn offset(self, sec: f64) -> [f64; 2] {
        let tau = std::f64::consts::TAU;
        match self {
            Self::Hold => [0.; 2],
            Self::Orbit {
                period,
                direction,
                pitch,
            } => {
                let cycle = sec / period;
                [
                    direction * cycle * 360.,
                    f64::from(pitch) * (cycle.fract() * tau).sin(),
                ]
            }
            Self::Sway {
                period,
                amplitude,
                curve,
            } => {
                let phase = sec / period * tau;
                let sine = phase.sin();
                let x = match curve {
                    config::Curve::Sine => sine,
                    config::Curve::EaseSquared => sine.signum() * sine * sine,
                    config::Curve::Linear => sine.asin() * 2. / std::f64::consts::PI,
                };
                [
                    f64::from(amplitude[0]) * x,
                    f64::from(amplitude[1]) * (phase * 0.5).sin(),
                ]
            }
        }
    }
}

/// A multiple of 360 that puts the destination nearest to its origin.
/// Choose it once on entry, not again as a moving endpoint passes 180°.
fn align_turn(delta: f64) -> f64 {
    let mut short = delta % 360.;
    if short > 180. {
        short -= 360.;
    } else if short < -180. {
        short += 360.;
    }
    short - delta
}

struct Flight {
    time: Transition,
    from: f64,
    to: f64,
    motion: Movement,
}
struct Angles {
    initial: [f32; 2],
    limit: f32,
    flights: [Vec<Flight>; 2],
}
impl Angles {
    fn new(initial: [f32; 2], limit: f32) -> Self {
        Self {
            initial,
            limit,
            flights: [vec![], vec![]],
        }
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "cycle times are relative to the source sample at the cue"
    )]
    fn value(&self, sample: u64, rate: u32) -> [f64; 2] {
        let [x, y] = std::array::from_fn(|axis| {
            let lane = &self.flights[axis];
            let n = lane.partition_point(|f| f.time.at <= sample);
            if n == 0 {
                return f64::from(self.initial[axis]);
            }
            let f = &lane[n - 1];
            let seconds = (sample - f.time.at) as f64 / f64::from(rate);
            let part = f64::from(f.time.amount(sample));
            (f.to - f.from).mul_add(part, f.from) + f.motion.offset(seconds)[axis]
        });
        let limit = f64::from(self.limit);
        [x, y.clamp(-limit, limit)]
    }

    fn fly(
        &mut self,
        time: Transition,
        rate: u32,
        targets: [Option<f32>; 2],
        motion: Option<Movement>,
    ) {
        let current = self.value(time.at, rate);
        for (axis, target) in targets.into_iter().enumerate() {
            if target.is_none() && motion.is_none() {
                continue;
            }
            let from = current[axis];
            let mut to = target.map_or(from, f64::from);
            if axis == 0 {
                to += align_turn(to - from);
            }
            self.flights[axis].push(Flight {
                time,
                from,
                to,
                motion: motion.unwrap_or(Movement::Hold),
            });
        }
    }
}

pub(super) struct CameraPath {
    rate: u32,
    base: Camera,
    outer: Angles,
    inner: Angles,
    enter: Track<f32>,
    alignment: Switch<[f64; 2]>,
    roll: Track<f32>,
    fov: Track<f32>,
    height: Track<f32>,
    target: Track<[f32; 3]>,
    scale: f32,
}

fn preset(view: View) -> Option<[f32; 2]> {
    let preset = match view {
        View::Iso => Preset::Iso,
        View::Back => Preset::Back,
        View::Top => Preset::Top,
        View::Side => Preset::Side,
        View::Front => return Some([180., 0.]),
        View::Listener | View::Exterior => return None,
    };
    preset.angles().map(|(a, b)| [a, b])
}

impl CameraPath {
    pub(super) fn compile(
        job: &Resolved,
        rate: u32,
        frames: u64,
        room: Option<&RoomView>,
    ) -> Result<Self, String> {
        let mut path = Self::initial(job.camera, &job.video, rate, frames);
        let mut listener = job.camera.is_listener();
        for (i, cue) in job.cues.iter().enumerate() {
            if let Some(action) = cue.camera {
                let next = action.view.map_or(listener, |view| view == View::Listener);
                path.apply(cue.at.sample(rate), action, &job.video, listener, next)
                    .map_err(|e| format!("timeline[{i}].camera: {e}"))?;
                listener = next;
            }
        }
        let compact = matches!(job.scene.palette, Some(Palette::Amber | Palette::Compact));
        let auto = job.scene.auto_fit.unwrap_or_else(|| {
            compact
                && !job.cues.iter().any(|c| {
                    c.camera
                        .is_some_and(|a| a.height.is_some() || a.target.is_some())
                })
        });
        if auto {
            path.fit(frames, room, job);
        }
        Ok(path)
    }

    fn initial(camera: Camera, c: &Config, rate: u32, frames: u64) -> Self {
        let [yaw, pitch, roll] = camera.listener_pose().unwrap_or_default();
        let base = camera.exterior();
        let mut path = Self {
            rate,
            base,
            outer: Angles::new(
                [base.azimuth_degrees(), base.elevation_degrees()],
                params::MAX_ELEVATION_DEGREES,
            ),
            inner: Angles::new([yaw, pitch], params::MAX_LISTENER_PITCH_DEGREES),
            enter: Track::new(camera.entered()),
            alignment: Switch::new([0.; 2]),
            roll: Track::new(roll),
            fov: Track::new(camera.listener_field_degrees()),
            height: Track::new(camera.ortho_height()),
            target: Track::new(camera.target()),
            scale: 1.,
        };
        let lane = if camera.is_listener() {
            &mut path.inner
        } else {
            &mut path.outer
        };
        let mut t = Transition::new(0, rate, None, None, 0.);
        let motion = match c.motion {
            config::Motion::Static => return path,
            config::Motion::Sway => Motion::Sway,
            config::Motion::Orbit => Motion::Orbit,
            config::Motion::Pan => {
                lane.initial = c.pan[0];
                t.length = frames.saturating_sub(1);
                lane.fly(t, rate, c.pan[1].map(Some), Some(Movement::Hold));
                return path;
            }
        };
        let action = CameraAction {
            motion: Some(motion),
            ..Default::default()
        };
        lane.fly(t, rate, [None; 2], Some(Movement::for_action(action, c)));
        path
    }

    fn apply(
        &mut self,
        at: u64,
        c: CameraAction,
        config: &Config,
        was_inside: bool,
        inside: bool,
    ) -> Result<(), &'static str> {
        if inside && (c.azimuth.is_some() || c.elevation.is_some()) {
            return Err("use yaw and pitch in listener view");
        }
        if !inside && (c.yaw.is_some() || c.pitch.is_some() || c.roll.is_some() || c.fov.is_some())
        {
            return Err("yaw, pitch, roll and fov require listener view");
        }
        let switching = was_inside != inside;
        let default = if switching {
            params::LISTENER_TRANSITION_SECONDS
        } else {
            params::CAMERA_TRANSITION_SECONDS
        };
        let easing = if switching {
            c.easing.or(Some(Easing::Smootherstep))
        } else {
            c.easing
        };
        let t = Transition::new(at, self.rate, c.duration, easing, f64::from(default));
        let cut = Transition { length: 0, ..t };
        let entered = self.enter.value(at);
        if switching {
            // Freeze the side we are leaving at the exact visible angle.
            let leaving = if inside {
                &mut self.outer
            } else {
                &mut self.inner
            };
            leaving.fly(cut, self.rate, [None; 2], Some(Movement::Hold));
            self.enter.set(t, f32::from(inside));
        }
        let lane = if inside {
            &mut self.inner
        } else {
            &mut self.outer
        };
        // When the destination is fully hidden, turn toward it as part of
        // the existing camera flight rather than easing the angles twice.
        let hidden = switching && ((inside && entered <= 0.) || (!inside && entered >= 1.));
        let travel = if hidden { cut } else { t };
        let [x, y] = if inside {
            [c.yaw, c.pitch]
        } else {
            [c.azimuth, c.elevation]
        };
        let angles = c.view.and_then(preset);
        let motion =
            (c.view.is_some() || c.motion.is_some()).then(|| Movement::for_action(c, config));
        lane.fly(
            travel,
            self.rate,
            [
                x.or_else(|| angles.map(|a| a[0])),
                y.or_else(|| angles.map(|a| a[1])),
            ],
            motion,
        );
        if let Some(roll) = c.roll {
            let current = self.roll.value(at);
            self.roll.set(travel, current + angle_delta(current, roll));
        }
        if hidden {
            let delta = self.inner.value(at, self.rate)[0] - self.outer.value(at, self.rate)[0];
            self.alignment.set(
                at,
                [
                    align_turn(delta),
                    align_turn(f64::from(self.roll.value(at))),
                ],
            );
        }
        if let Some(field) = c.fov {
            self.fov.set(travel, field);
        }
        if let Some(height) = c.height {
            self.height.set(t, height);
        }
        if let Some(target) = c.target {
            self.target.set(t, target);
        }
        Ok(())
    }

    // Use one scale for the full song, even for a short clip. Only exterior
    // views participate. The eye inside the room cannot see all its corners.
    #[allow(
        clippy::cast_precision_loss,
        reason = "export resolutions fit in a float"
    )]
    fn fit(&mut self, frames: u64, room: Option<&RoomView>, job: &Resolved) {
        let [width, height] = job.video.size;
        let bounds = room.map_or(([-1., -1., -1.], [1., 1., 1.]), RoomView::bounds);
        let last = frames.saturating_sub(1);
        let steps = last.min(16_384);
        let uniform = (0..=steps).map(|i| i * last.div_ceil(steps.max(1)));
        let changes = job
            .cues
            .iter()
            .filter_map(|cue| cue.camera.map(|_| cue.at.sample(self.rate)));
        let views = uniform
            .chain(changes)
            .map(|at| self.value(at.min(last)).exterior());
        self.scale = self
            .base
            .fit_path(views, width as f32 / height as f32, bounds)
            .ortho_height()
            / self.base.ortho_height();
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "bounded display angles are rounded after aligning whole revolutions"
    )]
    pub fn value(&self, sample: u64) -> Camera {
        let [az, el] = self.outer.value(sample, self.rate);
        let [yaw, pitch] = self.inner.value(sample, self.rate);
        let roll = f64::from(self.roll.value(sample));
        let entered = self.enter.value(sample);
        let [turn, tilt] = self.alignment.value(sample);
        let heading = (yaw + turn - az).mul_add(f64::from(entered), az);
        let bank = (roll + tilt) * f64::from(entered);
        self.base.sampled_view(
            [az.rem_euclid(360.) as f32, el as f32],
            self.height.value(sample) * self.scale,
            self.target.value(sample),
            [
                heading.rem_euclid(360.) as f32,
                pitch as f32,
                (bank % 360.) as f32,
            ],
            self.fov.value(sample),
            entered,
        )
    }
}
