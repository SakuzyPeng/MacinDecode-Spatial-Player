//! Sample the exterior orbit and the view out of the listener independently.
//! Each new flight starts at the visible angle of the previous one. A lens,
//! translation or roll cue does not reset a running orbit's phase.
use super::{
    Resolved,
    model::{CameraAction, Easing, Motion, Palette, View},
    timeline::{Blend, Track, Transition},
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
    #[allow(
        clippy::cast_possible_truncation,
        reason = "bounded phases become display angles"
    )]
    fn offset(self, sec: f64) -> [f32; 2] {
        let tau = std::f64::consts::TAU;
        match self {
            Self::Hold => [0.; 2],
            Self::Orbit {
                period,
                direction,
                pitch,
            } => {
                let cycle = (sec / period).fract();
                [
                    (direction * cycle * 360.) as f32,
                    pitch * (cycle * tau).sin() as f32,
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
                    amplitude[0] * x as f32,
                    amplitude[1] * (phase * 0.5).sin() as f32,
                ]
            }
        }
    }
}

struct Flight {
    time: Transition,
    from: [f32; 2],
    to: [f32; 2],
    motion: Movement,
}
struct Angles {
    initial: [f32; 2],
    limit: f32,
    flights: Vec<Flight>,
}
impl Angles {
    fn new(initial: [f32; 2], limit: f32) -> Self {
        Self {
            initial,
            limit,
            flights: Vec::new(),
        }
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "cycle times are relative to the source sample at the cue"
    )]
    fn value(&self, sample: u64, rate: u32) -> [f32; 2] {
        let n = self.flights.partition_point(|f| f.time.at <= sample);
        if n == 0 {
            return self.initial;
        }
        let f = &self.flights[n - 1];
        let [yaw, pitch] = f.from.blend(f.to, f.time.amount(sample));
        let seconds = (sample - f.time.at) as f64 / f64::from(rate);
        let [x, y] = f.motion.offset(seconds);
        [
            (yaw + x).rem_euclid(360.),
            (pitch + y).clamp(-self.limit, self.limit),
        ]
    }
    fn fly(&mut self, time: Transition, rate: u32, mut to: [f32; 2], motion: Movement) {
        let from = self.value(time.at, rate);
        to[0] = from[0] + angle_delta(from[0], to[0]);
        self.flights.push(Flight {
            time,
            from,
            to,
            motion,
        });
    }
}

pub(super) struct CameraPath {
    rate: u32,
    base: Camera,
    outer: Angles,
    inner: Angles,
    enter: Track<f32>,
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
                lane.fly(t, rate, c.pan[1], Movement::Hold);
                return path;
            }
        };
        let action = CameraAction {
            motion: Some(motion),
            ..Default::default()
        };
        lane.fly(t, rate, lane.initial, Movement::for_action(action, c));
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
            leaving.fly(cut, self.rate, leaving.value(at, self.rate), Movement::Hold);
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
        if c.view.is_some() || c.motion.is_some() || x.is_some() || y.is_some() {
            let [az, el] = c
                .view
                .and_then(preset)
                .unwrap_or_else(|| lane.value(at, self.rate));
            lane.fly(
                travel,
                self.rate,
                [x.unwrap_or(az), y.unwrap_or(el)],
                Movement::for_action(c, config),
            );
        }
        if let Some(roll) = c.roll {
            let current = self.roll.value(at);
            self.roll.set(travel, current + angle_delta(current, roll));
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

    pub fn value(&self, sample: u64) -> Camera {
        let [yaw, pitch] = self.inner.value(sample, self.rate);
        self.base.sampled_view(
            self.outer.value(sample, self.rate),
            self.height.value(sample) * self.scale,
            self.target.value(sample),
            [yaw, pitch, self.roll.value(sample)],
            self.fov.value(sample),
            self.enter.value(sample),
        )
    }
}
