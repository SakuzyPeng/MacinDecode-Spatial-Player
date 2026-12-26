//! A room processes its input at the package rate. Convert all Scene elements
//! together, before spatial rendering. The sinc filter needs future samples,
//! so keep the corresponding Scene metadata until its PCM is available.
use super::{Frame, ObjectState, Plane, Update};
use mradm_dsp::resampler::Resampler;
use std::collections::VecDeque;

#[derive(Clone, Copy)]
pub(super) struct Clock {
    pub source: u32,
    pub room: u32,
}

impl Clock {
    /// Round absolute boundaries, including negative preroll, exactly as the
    /// offline clip clock does. Rounding individual block sizes would drift.
    pub fn sample(self, source: i64) -> Result<i64, String> {
        let n = i128::from(source) * i128::from(self.room);
        i64::try_from(-(-n).div_euclid(i128::from(self.source)))
            .map_err(|_| "Room sample position overflow".into())
    }

    fn span(self, frame: &Frame<'_>, turn: Option<[f32; 3]>) -> Result<Option<Span>, String> {
        let at = |offset: u32| {
            self.sample(
                frame
                    .start
                    .checked_add(i64::from(offset))
                    .ok_or("Scene position overflow")?,
            )
        };
        let start = at(0)?;
        let duration =
            u32::try_from(at(frame.duration)? - start).map_err(|_| "Room frame too long")?;
        if duration == 0 {
            return Ok(None);
        }
        let mut updates = Vec::with_capacity(frame.updates.len());
        for &update in frame.updates {
            if update.offset >= frame.duration {
                return Err("Invalid Scene update offset".into());
            }
            let offset = u32::try_from(at(update.offset)? - start)
                .map_err(|_| "Room update offset overflow")?
                .min(duration - 1);
            let ramp = if update.ramp == 0 {
                0
            } else {
                let end = at(update
                    .offset
                    .checked_add(update.ramp)
                    .ok_or("Scene ramp overflow")?)?;
                u32::try_from(end - start - i64::from(offset))
                    .map_err(|_| "Room ramp overflow")?
                    .max(1)
            };
            updates.push(Update {
                offset,
                ramp,
                ..update
            });
        }
        Ok(Some(Span {
            epoch: frame.epoch,
            generation: frame.generation,
            start,
            duration,
            complete: frame.complete,
            turn,
            initial: frame.initial.to_vec(),
            updates,
        }))
    }
}

struct Span {
    epoch: u64,
    generation: u64,
    start: i64,
    duration: u32,
    complete: bool,
    /// Apply this change immediately before sending the converted PCM.
    turn: Option<[f32; 3]>,
    initial: Vec<(u64, ObjectState)>,
    updates: Vec<Update>,
}

pub(super) struct RoomInput {
    clock: Clock,
    ids: Vec<u64>,
    filter: Resampler,
    next: Option<i64>,
    last_pose: Option<[f32; 3]>,
    spans: VecDeque<Span>,
    pcm: VecDeque<f32>,
    input: Vec<f32>,
    scratch: Vec<f32>,
    planar: Vec<f32>,
}

impl RoomInput {
    pub fn new(clock: Clock, ids: Vec<u64>) -> Result<Self, String> {
        let channels = ids.len();
        if channels > u64::BITS as usize {
            return Err("Room input supports up to 64 elements".into());
        }
        Ok(Self {
            clock,
            ids,
            filter: Resampler::new(channels, clock.source, clock.room)
                .map_err(|e| e.to_string())?,
            next: None,
            last_pose: None,
            spans: VecDeque::new(),
            pcm: VecDeque::new(),
            input: Vec::new(),
            scratch: vec![0.; 4096 * channels],
            planar: Vec::new(),
        })
    }

    /// Both sides of the converter must fit before a stateful mix can begin.
    pub fn check_duration(&self, frames: u32) -> Result<(), String> {
        if frames > super::INPUT_QUEUE
            || self
                .filter
                .output_length(frames as usize)
                .map_err(|e| e.to_string())?
                > super::INPUT_QUEUE as usize
        {
            return Err("Scene frame exceeds the room input queue budget".into());
        }
        Ok(())
    }

    /// On backpressure the previous *converted* block is retried. Never feed
    /// the filter twice or ask the caller to retain a block we already took.
    pub fn submit(
        &mut self,
        frame: &Frame<'_>,
        pose: Option<[f32; 3]>,
        mut send: impl FnMut(&Frame<'_>, Option<[f32; 3]>) -> Result<bool, String>,
    ) -> Result<bool, String> {
        self.check_duration(frame.duration)?;
        if !self.drain(&mut send)? {
            return Ok(false);
        }
        if frame.duration == 0 || self.next.is_some_and(|n| n != frame.start) {
            return Err("Room input has a gap, overlap or empty frame".into());
        }
        let channels = self.ids.len();
        let n = frame.duration as usize;
        self.input.clear();
        self.input
            .resize(n.checked_mul(channels).ok_or("Oversize room input")?, 0.);
        let mut used = 0u64;
        for plane in frame.planes {
            let pos = self
                .ids
                .iter()
                .position(|&id| id == plane.element)
                .ok_or("Unknown room element")?;
            let bit = 1u64 << pos;
            if used & bit != 0 || (!plane.samples.is_empty() && plane.samples.len() != n) {
                return Err("Duplicate or incomplete room input plane".into());
            }
            used |= bit;
            for (sample, value) in self.input[pos..]
                .iter_mut()
                .step_by(channels)
                .zip(plane.samples)
            {
                *sample = *value;
            }
        }
        // A source frame can round to zero samples. Carry its heading to the
        // next nonempty span, without introducing a barrier for a static view.
        let turn = pose.filter(|p| Some(*p) != self.last_pose);
        if let Some(span) = self.clock.span(frame, turn)? {
            self.spans.push_back(span);
            self.last_pose = pose;
        }
        let mut input = self.input.as_slice();
        while !input.is_empty() {
            let p = self
                .filter
                .process(input, &mut self.scratch)
                .map_err(|e| e.to_string())?;
            if p.input_frames == 0 && p.output_frames == 0 {
                return Err("Room resampler made no progress".into());
            }
            input = &input[p.input_frames * channels..];
            self.pcm.extend(&self.scratch[..p.output_frames * channels]);
        }
        self.next = frame.start.checked_add(i64::from(frame.duration));
        self.drain(&mut send)?;
        Ok(true)
    }

    /// Hand on what is converted. Returns false while the consumer has no room.
    pub fn drain(
        &mut self,
        send: &mut impl FnMut(&Frame<'_>, Option<[f32; 3]>) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let channels = self.ids.len();
        while let Some(span) = self.spans.front() {
            let n = span.duration as usize;
            let samples = n * channels;
            if self.pcm.len() < samples {
                break;
            }
            self.planar.resize(samples, 0.);
            for (i, &v) in self.pcm.iter().take(samples).enumerate() {
                self.planar[(i % channels) * n + i / channels] = v;
            }
            let planes: Vec<_> = self
                .ids
                .iter()
                .zip(self.planar.chunks_exact(n))
                .map(|(&element, samples)| Plane { element, samples })
                .collect();
            if !send(
                &Frame {
                    epoch: span.epoch,
                    generation: span.generation,
                    start: span.start,
                    duration: span.duration,
                    complete: span.complete,
                    initial: &span.initial,
                    updates: &span.updates,
                    planes: &planes,
                },
                span.turn,
            )? {
                return Ok(false);
            }
            self.pcm.drain(..samples);
            self.spans.pop_front();
        }
        Ok(true)
    }

    pub fn finish(
        &mut self,
        mut send: impl FnMut(&Frame<'_>, Option<[f32; 3]>) -> Result<bool, String>,
    ) -> Result<bool, String> {
        loop {
            if !self.drain(&mut send)? {
                return Ok(false);
            }
            let n = self
                .filter
                .finish(&mut self.scratch)
                .map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            self.pcm.extend(&self.scratch[..n * self.ids.len()]);
        }
        // ceil(length * ratio) may exceed the difference between two rounded
        // endpoints by one sample for a seek or a generation change.
        if !self.spans.is_empty() || self.pcm.len() > self.ids.len() {
            return Err("Room resampler did not cover the Scene timeline".into());
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_boundaries_include_preroll_and_map_both_ends_of_ramps() {
        let clock = Clock {
            source: 44_100,
            room: 48_000,
        };
        let update = Update {
            element: 7,
            offset: 146,
            ramp: 147,
            changed: 2,
            state: ObjectState::default(),
        };
        let mut frame = Frame {
            epoch: 2,
            generation: 3,
            start: -145,
            duration: 500,
            complete: true,
            initial: &[],
            planes: &[],
            updates: &[update],
        };
        let span = clock.span(&frame, None).unwrap().unwrap();
        assert_eq!(span.start, -157);
        assert_eq!(span.start + i64::from(span.updates[0].offset), 2);
        assert_eq!(span.updates[0].ramp, 160);
        frame.start = 1;
        frame.duration = 1;
        frame.updates = &[];
        let down = Clock {
            source: 96_000,
            room: 48_000,
        };
        assert!(down.span(&frame, None).unwrap().is_none());
        assert!(clock.sample(i64::MAX).is_err());
    }

    #[test]
    fn offline_turns_travel_with_their_pcm_through_retries_and_the_tail() {
        for source in [44_100, 96_000] {
            let clock = Clock {
                source,
                room: 48_000,
            };
            let mut input = RoomInput::new(clock, vec![7]).unwrap();
            let mut received = Vec::new();
            let mut retry = false;
            let mut send = |frame: &Frame<'_>, turn: Option<[f32; 3]>| {
                retry = !retry;
                if retry {
                    return Ok(false);
                }
                received.push((frame.start, turn));
                Ok(true)
            };
            let left = Some([90., 0., 0.]);
            let front = Some([0.; 3]);
            let starts = [0, 1024, 2048, 3072];
            for (start, pose) in starts.into_iter().zip([None, left, left, front]) {
                let frame = Frame {
                    epoch: 1,
                    generation: 1,
                    start,
                    duration: 1024,
                    complete: true,
                    planes: &[Plane {
                        element: 7,
                        samples: &[],
                    }],
                    initial: &[],
                    updates: &[],
                };
                while !input.submit(&frame, pose, &mut send).unwrap() {}
            }
            while !input.finish(&mut send).unwrap() {}
            let expected: Vec<_> = starts
                .into_iter()
                .map(|s| clock.sample(s).unwrap())
                .zip([None, left, None, front])
                .collect();
            assert_eq!(received, expected);
        }
    }

    #[test]
    fn filter_history_and_plane_ids_survive_queue_backpressure_and_short_blocks() {
        for (source, room) in [(44_100, 48_000), (44_100, 96_000), (96_000, 48_000)] {
            let clock = Clock { source, room };
            let mut input = RoomInput::new(clock, vec![7, 3]).unwrap();
            let mut position = 137;
            let mut next = clock.sample(position).unwrap();
            let mut output = Vec::new();
            let mut attempts = 0;
            let mut send = |frame: &Frame<'_>, turn: Option<[f32; 3]>| {
                assert!(turn.is_none());
                assert_eq!(frame.start, next);
                attempts += 1;
                if attempts % 2 == 1 {
                    return Ok(false);
                }
                next += i64::from(frame.duration);
                assert_eq!(frame.planes[0].element, 7);
                assert_eq!(frame.planes[1].element, 3);
                assert!(
                    frame.planes[1]
                        .samples
                        .iter()
                        .all(|s| s.abs() < f32::EPSILON)
                );
                output.extend_from_slice(frame.planes[0].samples);
                Ok(true)
            };
            let mut total = 0;
            for (i, n) in [1024, 141, 1, 2048, 535, 32, 3].into_iter().enumerate() {
                let samples = vec![0.25; n];
                let mut planes = [
                    Plane {
                        element: 7,
                        samples: &samples,
                    },
                    Plane {
                        element: 3,
                        samples: &[],
                    },
                ];
                if i % 2 == 0 {
                    planes.swap(0, 1);
                }
                let frame = Frame {
                    epoch: 1,
                    generation: 1,
                    start: position,
                    duration: u32::try_from(n).unwrap(),
                    complete: true,
                    planes: &planes,
                    initial: &[],
                    updates: &[],
                };
                while !input.submit(&frame, None, &mut send).unwrap() {}
                position += i64::from(frame.duration);
                total += 1;
            }
            while !input.finish(&mut send).unwrap() {}
            assert!(attempts >= total);
            assert_eq!(next, clock.sample(position).unwrap());
            assert_eq!(
                i64::try_from(output.len()).unwrap(),
                next - clock.sample(137).unwrap()
            );
            assert!(
                output[300..output.len() - 300]
                    .iter()
                    .all(|s| (*s - 0.25).abs() < 1e-4)
            );
        }
    }
}
