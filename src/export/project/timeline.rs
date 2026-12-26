//! All times below are source samples. A key stores the value at the instant
//! it takes over. Sampling never depends on the preceding frame, FPS, clip
//! start, wall clock, or which of the export passes is running.
use super::model::{Cue, Easing};
use crate::{export::config::Config, scene3d::camera::angle_delta};

#[derive(Clone, Copy, Debug)]
pub(super) struct Transition {
    pub at: u64,
    pub length: u64,
    pub easing: Easing,
}

impl Transition {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated durations are finite nonnegative seconds on a media sample clock"
    )]
    pub fn new(
        at: u64,
        rate: u32,
        duration: Option<f64>,
        easing: Option<Easing>,
        default: f64,
    ) -> Self {
        // An initial cue sets the starting pose, unless it explicitly asks
        // to move out of the inherited pose over a nonzero duration.
        let seconds = duration.unwrap_or(if at == 0 { 0. } else { default });
        let length = (seconds * f64::from(rate)).round() as u64;
        Self {
            at,
            length,
            easing: easing.unwrap_or(Easing::EaseInOut),
        }
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "only the bounded distance through a transition is narrowed to a graphics value"
    )]
    pub fn amount(self, sample: u64) -> f32 {
        if sample < self.at {
            return 0.;
        }
        let elapsed = sample - self.at;
        if elapsed >= self.length {
            return 1.;
        }
        let t = elapsed as f64 / self.length as f64;
        (match self.easing {
            Easing::Linear => t,
            Easing::EaseIn => t * t,
            Easing::EaseOut => t * (2. - t),
            Easing::EaseInOut => t * t * (3. - 2. * t),
            Easing::Sine => 0.5 - 0.5 * (std::f64::consts::PI * t).cos(),
            Easing::Smootherstep => t * t * t * (10. + t * (-15. + 6. * t)),
        }) as f32
    }
}

pub(super) trait Blend: Copy {
    fn blend(self, to: Self, t: f32) -> Self;
}
impl Blend for f32 {
    fn blend(self, to: Self, t: f32) -> Self {
        if t <= 0. {
            self
        } else if t >= 1. {
            to
        } else {
            (to - self).mul_add(t, self)
        }
    }
}
impl<const N: usize> Blend for [f32; N] {
    fn blend(self, to: Self, t: f32) -> Self {
        std::array::from_fn(|i| self[i].blend(to[i], t))
    }
}

#[derive(Debug)]
struct Key<T> {
    transition: Transition,
    from: T,
    to: T,
}

#[derive(Debug)]
pub(super) struct Track<T> {
    initial: T,
    keys: Vec<Key<T>>,
}
impl<T: Blend> Track<T> {
    pub fn new(initial: T) -> Self {
        Self {
            initial,
            keys: Vec::new(),
        }
    }
    pub fn value(&self, sample: u64) -> T {
        let n = self.keys.partition_point(|k| k.transition.at <= sample);
        if n == 0 {
            return self.initial;
        }
        let key = &self.keys[n - 1];
        key.from.blend(key.to, key.transition.amount(sample))
    }
    pub fn set(&mut self, t: Transition, to: T) {
        let from = self.value(t.at);
        self.keys.push(Key {
            transition: t,
            from,
            to,
        });
    }
}

#[derive(Debug)]
pub(super) struct Switch<T> {
    initial: T,
    keys: Vec<(u64, T)>,
}
impl<T: Copy> Switch<T> {
    pub fn new(initial: T) -> Self {
        Self {
            initial,
            keys: vec![],
        }
    }
    pub fn set(&mut self, at: u64, value: T) {
        self.keys.push((at, value));
    }
    pub fn value(&self, sample: u64) -> T {
        let n = self.keys.partition_point(|(at, _)| *at <= sample);
        if n == 0 {
            self.initial
        } else {
            self.keys[n - 1].1
        }
    }
}

#[derive(Debug)]
pub(super) struct Controls {
    head: [Track<f32>; 3],
    follow: Track<f32>,
    pub(super) labels: Switch<bool>,
    pub(super) trails: Switch<bool>,
}

impl Controls {
    pub(super) fn compile(config: &Config, rate: u32, cues: &[Cue]) -> Self {
        let mut p = Self {
            head: std::array::from_fn(|_| Track::new(0.)),
            follow: Track::new(0.),
            labels: Switch::new(config.labels),
            trails: Switch::new(config.trails),
        };
        for cue in cues {
            let at = cue.at.sample(rate);
            if let Some(head) = cue.head {
                let t = Transition::new(at, rate, head.duration, head.easing, 0.);
                for (i, angle) in [head.yaw, head.pitch, head.roll].into_iter().enumerate() {
                    if let Some(angle) = angle {
                        let track = &mut p.head[i];
                        // Keep the winding before applying the follow weight.
                        // 179 -> -179 is 179 -> 181. Values outside the signed
                        // turn explicitly request an unwrapped destination.
                        let from = track.value(at);
                        let target = if i == 1 || angle.abs() > 180. {
                            angle
                        } else {
                            from + angle_delta(from, angle)
                        };
                        track.set(t, target);
                    }
                }
            }
            if let Some(audio) = cue.binaural {
                p.follow.set(
                    Transition::new(at, rate, audio.duration, audio.easing, 0.),
                    audio.follow,
                );
            }
            if let Some(scene) = cue.scene {
                if let Some(v) = scene.labels {
                    p.labels.set(at, v);
                }
                if let Some(v) = scene.trails {
                    p.trails.set(at, v);
                }
            }
        }
        p
    }
    pub fn head(&self, sample: u64) -> [f32; 3] {
        std::array::from_fn(|i| self.head[i].value(sample))
    }
    pub fn follow(&self, sample: u64) -> f32 {
        self.follow.value(sample)
    }
    pub fn facing(&self, sample: u64) -> [f32; 3] {
        let weight = self.follow.value(sample);
        if weight <= 0. {
            // Always send a neutral pose on release, even if the last
            // submitted block was turned or the visual head still moves.
            return [0.; 3];
        }
        self.head(sample)
            .map(|angle| angle_delta(0., angle * weight))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::offline::Timeline;
    use serde_json::{Value, json};
    fn make(events: Value, rate: u32) -> Controls {
        let cues: Vec<Cue> = serde_json::from_value(events).unwrap();
        super::super::validate::timeline(&cues).unwrap();
        Controls::compile(&Config::default(), rate, &cues)
    }

    #[test]
    fn every_easing_is_bounded_monotonic_and_reaches_its_endpoint() {
        for ease in [
            Easing::EaseInOut,
            Easing::EaseIn,
            Easing::EaseOut,
            Easing::Sine,
            Easing::Smootherstep,
            Easing::Linear,
        ] {
            let key = Transition::new(100, 48000, Some(1.), Some(ease), 0.);
            let mut before = 0.;
            for n in 0..=48100 {
                let amount = key.amount(n);
                assert!((before..=1.).contains(&amount));
                before = amount;
            }
            assert_eq!(key.amount(100).to_bits(), 0);
            assert_eq!(key.amount(48100).to_bits(), 1f32.to_bits());
        }
    }

    #[test]
    fn clips_and_different_video_clocks_recover_the_same_mid_transition() {
        for rate in [44100, 48000, 96000] {
            let p = make(
                json!([
                  {"at":"00:00","head":{"yaw":60}},
                  {"at":"00:10","binaural":{"follow":1.0,"duration":2,"easing":"linear"}},
                  {"at":"00:11","scene":{"labels":false,"trails":false}}
                ]),
                rate,
            );
            for fps in [30, 60, 120] {
                let t = Timeline {
                    rate,
                    fps,
                    start: 0,
                    end: 20 * u64::from(rate),
                };
                let clip = Timeline {
                    start: 11 * u64::from(rate),
                    end: 12 * u64::from(rate),
                    ..t
                };
                let sample = t.sample(11 * u64::from(fps));
                assert_eq!(sample, clip.sample(0));
                assert!((p.facing(sample)[0] - 30.).abs() < 1e-5);
                assert!(p.labels.value(sample - 1));
                assert!(!p.labels.value(sample));
                assert!(!p.trails.value(sample));
                assert!((p.facing(t.sample(12 * u64::from(fps)))[0] - 60.).abs() < 1e-5);
                assert!((p.facing(sample)[0] - 30.).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn interrupt_only_the_addressed_axis_and_preserve_the_other_ramps() {
        let p = make(
            json!([
                {"at":"00:00","head":{"yaw":120,"pitch":40,"duration":4,"easing":"linear"}},
                {"at":"00:01","head":{"roll":-12,"duration":0}},
                {"at":"00:02","head":{"yaw":0,"duration":1,"easing":"linear"}},
                {"at":"00:03","head":{"roll":15,"duration":0}}
            ]),
            48000,
        );
        for (at, expected) in [
            (144_000, [0., 30., 15.]),
            (96000, [60., 20., -12.]),
            (120_000, [30., 25., -12.]),
            (0, [0.; 3]),
        ] {
            for (actual, want) in p.head(at).into_iter().zip(expected) {
                assert!((actual - want).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn partial_follow_does_not_flip_at_the_back_of_the_room() {
        let p = make(
            json!([
                {"at":"00:00","head":{"yaw":179},"binaural":{"follow":0.5}},
                {"at":"00:01","head":{"yaw":-179,"duration":1,"easing":"linear"}},
                {"at":"00:03","head":{"yaw":360,"duration":1}}
            ]),
            48000,
        );
        for (n, yaw) in [(48000, 89.5), (72000, 90.), (96000, 90.5), (192_000, 180.)] {
            assert!((p.facing(n)[0] - yaw).abs() < 1e-5);
        }
    }
}
