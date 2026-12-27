//! Sample the exterior orbit and the view out of the listener independently.
//! Each new flight starts at the visible angle of the previous one. A lens,
//! translation or roll cue does not reset a running orbit's phase.
use super::{
    Resolved,
    model::{AutoFit, CameraAction, Easing, Motion, Palette, View},
    scene::ScenePath,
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

struct SegmentEvent {
    at: u64,
    transition: Transition,
    inside: bool,
    explicit_height: Option<f32>,
    fit: Option<bool>,
    reframes: bool,
}

impl SegmentEvent {
    fn controls_height(&self) -> bool {
        self.explicit_height.is_some() || self.fit.is_some()
    }
}

const ORDINARY_BOUNDS: ([f32; 3], [f32; 3]) = (
    [
        -params::ROOM_WIDTH * 0.5,
        params::ROOM_FLOOR_Y,
        -params::ROOM_DEPTH * 0.5,
    ],
    [
        params::ROOM_WIDTH * 0.5,
        params::ROOM_CEILING_Y,
        params::ROOM_DEPTH * 0.5,
    ],
);

fn bounds_at(sample: u64, room: Option<&RoomView>, scene: &ScenePath) -> ([f32; 3], [f32; 3]) {
    let Some(room) = room else {
        return ORDINARY_BOUNDS;
    };
    let progress = scene.room(sample);
    if progress <= 0.01 {
        ORDINARY_BOUNDS
    } else if progress >= 0.99 {
        room.bounds()
    } else {
        let (r_low, r_high) = room.bounds();
        (
            std::array::from_fn(|i| ORDINARY_BOUNDS.0[i].min(r_low[i])),
            std::array::from_fn(|i| ORDINARY_BOUNDS.1[i].max(r_high[i])),
        )
    }
}

fn push_segment_event(events: &mut Vec<SegmentEvent>, event: SegmentEvent, has_camera: bool) {
    if let Some(last) = events.last_mut().filter(|e| e.at == event.at) {
        last.inside = event.inside;
        // A height or fit key owns its easing and duration. The other
        // camera axes may have independent transitions at the same sample.
        if event.controls_height() || (has_camera && !last.controls_height()) {
            last.transition = event.transition;
        }
        if event.explicit_height.is_some() {
            last.explicit_height = event.explicit_height;
        }
        if event.fit.is_some() {
            last.fit = event.fit;
        }
        last.reframes |= event.reframes;
    } else {
        events.push(event);
    }
}

impl CameraPath {
    pub(super) fn compile(
        job: &Resolved,
        rate: u32,
        frames: u64,
        room: Option<&RoomView>,
        scene: &ScenePath,
    ) -> Result<Self, String> {
        let mut path = Self::initial(job.camera, &job.video, rate, frames);
        let mut listener = job.camera.is_listener();
        let mut events = vec![SegmentEvent {
            at: 0,
            transition: Transition::new(0, rate, Some(0.), None, 0.),
            inside: listener,
            explicit_height: None,
            fit: None,
            reframes: !listener,
        }];
        for (i, cue) in job.cues.iter().enumerate() {
            let at = cue.at.sample(rate);
            let mut cam_transition = None;
            let mut cam_reframes = false;
            let mut explicit_height = None;
            let mut fit = None;
            if let Some(action) = cue.camera {
                let next = action.view.map_or(listener, |view| view == View::Listener);
                if next && action.fit == Some(true) {
                    return Err(format!(
                        "timeline[{i}].camera.fit: requires an exterior view"
                    ));
                }
                let t = path
                    .apply(at, action, &job.video, listener, next)
                    .map_err(|e| format!("timeline[{i}].camera: {e}"))?;
                let switching = listener != next;
                listener = next;
                cam_transition = Some(t);
                explicit_height = action.height;
                fit = action.fit;
                cam_reframes = !next
                    && (switching
                        || action.view.is_some()
                        || action.motion.is_some()
                        || action.azimuth.is_some()
                        || action.elevation.is_some()
                        || action.target.is_some()
                        || action.height.is_some()
                        || action.fit.is_some());
            }
            let scene_reframes = !listener
                && cue.scene.is_some_and(|s| {
                    s.room.is_some() || s.subtitles.is_some() || s.lyrics.is_some()
                });
            if cam_reframes || scene_reframes || cue.camera.is_some() {
                let transition = cam_transition.unwrap_or_else(|| {
                    let s = cue.scene.unwrap_or_default();
                    let default = if s.room.is_some() {
                        f64::from(params::ROOM_SWITCH_SECONDS)
                    } else {
                        0.62
                    };
                    Transition::new(
                        at,
                        rate,
                        s.duration,
                        s.easing.or(Some(Easing::Smootherstep)),
                        default,
                    )
                });
                push_segment_event(
                    &mut events,
                    SegmentEvent {
                        at,
                        transition,
                        inside: listener,
                        explicit_height,
                        fit,
                        reframes: cam_reframes || scene_reframes,
                    },
                    cam_transition.is_some(),
                );
            }
        }
        let compact = matches!(job.scene.palette, Some(Palette::Amber | Palette::Compact));
        let auto_mode = job.scene.auto_fit.unwrap_or_else(|| {
            if compact
                && !job.cues.iter().any(|c| {
                    c.camera.is_some_and(|a| {
                        a.height.is_some() || a.target.is_some() || a.fit.is_some()
                    })
                })
            {
                AutoFit::Global
            } else {
                AutoFit::Off
            }
        });
        let margin = job.scene.fit_margin.unwrap_or(1.05);
        if auto_mode == AutoFit::PerCue || events.iter().any(|e| e.fit == Some(true)) {
            path.fit_segments(&events, frames, room, scene, job, auto_mode, margin);
        } else if auto_mode == AutoFit::Global {
            path.fit_global(frames, room, scene, job, margin);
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
    ) -> Result<Transition, &'static str> {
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
        // Only the hidden angles cut to their destination on a POV switch.
        // Rebuilding the height track must keep its authored transition.
        Ok(if c.height.is_some() || c.fit.is_some() {
            t
        } else {
            travel
        })
    }

    // Use one scale for the full song, even for a short clip. Only exterior
    // views participate. The eye inside the room cannot see all its corners.
    #[allow(
        clippy::cast_precision_loss,
        reason = "export resolutions fit in a float"
    )]
    fn fit_global(
        &mut self,
        frames: u64,
        room: Option<&RoomView>,
        scene: &ScenePath,
        job: &Resolved,
        margin: f32,
    ) {
        let [width, height] = job.video.size;
        let stage_aspect = width as f32 / height as f32;
        let last = frames.saturating_sub(1);
        let steps = last.min(16_384);
        let uniform = (0..=steps).map(|i| i * last.div_ceil(steps.max(1)));
        let changes = job
            .cues
            .iter()
            .filter_map(|cue| cue.camera.map(|_| cue.at.sample(self.rate)));
        // Preserve the zoom curve by measuring each shot at its own height.
        // One multiplier must accommodate even the tightest shot.
        self.scale = uniform
            .chain(changes)
            .map(|at| at.min(last))
            .filter(|&at| self.enter.value(at) < 0.999)
            .map(|at| {
                self.value(at).exterior().fit_scale(
                    scene.scene_aspect(at, stage_aspect),
                    bounds_at(at, room, scene),
                    margin,
                )
            })
            .fold(1., f32::max);
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::too_many_arguments,
        reason = "export resolutions fit in a float; internal compiler helper"
    )]
    fn fit_segments(
        &mut self,
        events: &[SegmentEvent],
        frames: u64,
        room: Option<&RoomView>,
        scene: &ScenePath,
        job: &Resolved,
        auto_mode: AutoFit,
        margin: f32,
    ) {
        let [width, height] = job.video.size;
        let stage_aspect = width as f32 / height as f32;
        let last = frames.saturating_sub(1);
        let mut rebuilt = Track::new(self.base.ortho_height());
        let mut current = self.base.ortho_height();
        for (idx, ev) in events.iter().enumerate() {
            let next_at = events.get(idx + 1).map_or(frames, |e| e.at);
            if let Some(explicit) = ev.explicit_height {
                if ev.at == 0 && ev.transition.length == 0 {
                    rebuilt = Track::new(explicit);
                } else {
                    rebuilt.set(ev.transition, explicit);
                }
                current = explicit;
                continue;
            }
            if ev.inside || ev.fit == Some(false) {
                continue;
            }
            let should_fit = ev.fit == Some(true) || (auto_mode == AutoFit::PerCue && ev.reframes);
            if !should_fit {
                continue;
            }
            let end = next_at.saturating_sub(1).min(last);
            let start = ev.at.saturating_add(ev.transition.length).min(end);
            let span = end.saturating_sub(start);
            let steps = span.min(96);
            let samples: Vec<_> = (0..=steps)
                .map(|i| start + i * span.div_ceil(steps.max(1)))
                .map(|at| at.min(end))
                .filter(|&at| self.enter.value(at) < 0.999)
                .map(|at| {
                    (
                        self.value(at).exterior(),
                        scene.scene_aspect(at, stage_aspect),
                        bounds_at(at, room, scene),
                    )
                })
                .collect();
            if samples.is_empty() {
                continue;
            }
            let fitted = Camera::fit_views(&samples, current, margin);
            if ev.at == 0 && ev.transition.length == 0 {
                rebuilt = Track::new(fitted);
            } else {
                rebuilt.set(ev.transition, fitted);
            }
            current = fitted;
        }
        self.height = rebuilt;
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
