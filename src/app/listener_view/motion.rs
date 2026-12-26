//! Reconstruct smooth motion on the display clock. With a 20 Hz tracker,
//! most of a 10 ms easing step is over by the second frame at 60 Hz. The
//! remaining frames barely move. Averaging over one delivery interval
//! spreads the turn across those frames without extrapolating a stopped head.
use crate::head_tracking::Quaternion;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Bound the added lag to half a window for a steady turn. Fast sensors
/// only need to cover the phase difference between polls and screen refresh.
const MIN_WINDOW: Duration = Duration::from_millis(16);
const MAX_WINDOW: Duration = Duration::from_millis(64);
/// Covers 360 Hz with one sample on the other side of the window boundary.
const HISTORY: usize = 25;

#[derive(Debug, Default)]
pub(super) struct Motion {
    frames: VecDeque<(Instant, Quaternion)>,
}

impl Motion {
    pub(super) fn clear(&mut self) {
        self.frames.clear();
    }

    pub(super) fn sample(
        &mut self,
        now: Instant,
        pose: Quaternion,
        interval: Duration,
    ) -> Quaternion {
        // Holds, expired data and a newly established reference have no
        // delivery interval. Never replay a turn after the stage was hidden.
        if interval.is_zero() {
            self.clear();
            return pose;
        }
        if self
            .frames
            .back()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > MAX_WINDOW)
        {
            self.clear();
        }
        let window = interval.clamp(MIN_WINDOW, MAX_WINDOW).as_secs_f64();
        let mut average = pose;
        let mut newer = pose;
        let mut covered = 0.;
        // Integrate each segment by its midpoint, weighted by its duration.
        // Only the newer part of the oldest segment may be inside the window.
        // Slerp takes the short arc even across the yaw wrap.
        for &(at, older) in self.frames.iter().rev() {
            let age = now.saturating_duration_since(at).as_secs_f64();
            let end = age.min(window);
            if end > covered {
                let span = end - covered;
                let fraction = span / (age - covered);
                let mid = newer.slerp(older, 0.5 * fraction);
                average = average.slerp(mid, span / end);
                covered = end;
            }
            if covered >= window {
                break;
            }
            newer = older;
        }
        if self.frames.len() == HISTORY {
            self.frames.pop_front();
        }
        self.frames.push_back((now, pose));
        average
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::head_tracking::{DeliveryCadence, HeadStatus};

    fn yaw(degrees: f32) -> Quaternion {
        Quaternion::from_euler([degrees, 0., 0.])
    }

    /// A constant turn of 90°/s, 20 Hz radio, 5 ms control ticks and the
    /// default 10 ms audio smoothing. Measure errors in degrees per frame
    /// against that same motion, including the price in visual latency.
    #[test]
    fn twenty_hz_turns_are_even_at_both_display_rates() {
        let start = Instant::now();
        for fps in [60_u32, 120] {
            for delays in [[0_u32; 4], [0, 5, 15, 0]] {
                let mut motion = Motion::default();
                let mut cadence = DeliveryCadence::default();
                let mut interval = Duration::ZERO;
                let (mut control, mut sample) = (0_u32, 0_u32);
                let mut target = yaw(0.);
                let mut pose = target;
                let mut previous = [0.; 2];
                let mut squared = [0_f64; 2];
                let mut lag = 0.;
                for frame in 0..=2 * fps {
                    let at = Duration::from_secs_f64(f64::from(frame) / f64::from(fps));
                    while control * fps <= frame * 1000 {
                        let fresh = control >= sample * 50 + delays[(sample % 4) as usize];
                        if fresh {
                            target = yaw(f32::from(u16::try_from(sample).unwrap()) * 4.5);
                            sample += 1;
                        }
                        pose = pose.slerp(target, 1. - (-0.5_f64).exp());
                        interval = cadence.observe(
                            start + Duration::from_millis(u64::from(control)),
                            HeadStatus::OscActive,
                            fresh,
                        );
                        control += 5;
                    }
                    let shown = motion.sample(start + at, pose, interval);
                    let current = [pose, shown].map(|q| f64::from(q.euler()[0]));
                    if frame > fps {
                        for i in 0..2 {
                            let error = current[i] - previous[i] - 90. / f64::from(fps);
                            squared[i] += error * error;
                        }
                        lag += (current[0] - current[1]) / 90.;
                    }
                    previous = current;
                }
                let [before, after] = squared.map(|sum| (sum / f64::from(fps)).sqrt());
                let ms = lag * 1000. / f64::from(fps);
                eprintln!(
                    "{fps} fps, {delays:?} ms: {before:.4} -> {after:.4} deg/frame RMS, +{ms:.2} ms"
                );
                assert!(after < before * 0.4);
                assert!((23.0..27.0).contains(&ms));
            }
        }
    }

    #[test]
    fn the_window_uses_time_and_the_short_arc_across_the_back() {
        let mut motion = Motion::default();
        let start = Instant::now();
        let mut show = |ms, degrees| {
            motion
                .sample(
                    start + Duration::from_millis(ms),
                    yaw(degrees),
                    Duration::from_millis(50),
                )
                .euler()[0]
        };
        // Uneven frames, one degree per ten milliseconds. The last 50 ms
        // run from 178° to 183° and cut across the oldest segment.
        show(0, 177.);
        show(17, 178.7);
        show(40, -179.);
        assert!((show(60, -177.) + 179.5).abs() < 0.001);
    }

    #[test]
    fn stops_do_not_overshoot_and_holds_and_hidden_frames_reset_history() {
        let mut motion = Motion::default();
        let start = Instant::now();
        let interval = Duration::from_millis(50);
        for (ms, target) in [
            (0, 0.),
            (10, 2.),
            (20, 5.),
            (30, 2.),
            (40, -1.),
            (60, -1.),
            (90, -1.),
        ] {
            let shown = motion
                .sample(start + Duration::from_millis(ms), yaw(target), interval)
                .euler()[0];
            assert!((-1.001..=5.001).contains(&shown));
            if ms == 90 {
                assert!((shown + 1.).abs() < 0.001);
            }
        }
        let mut show =
            |ms, angle, gap| motion.sample(start + Duration::from_millis(ms), yaw(angle), gap);
        assert_eq!(show(100, 30., Duration::ZERO), yaw(30.));
        assert_eq!(show(110, -40., interval), yaw(-40.));
        assert_eq!(show(500, 60., interval), yaw(60.));
    }
}
