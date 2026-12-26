//! One playback-only scalar for all sources, after LFE routing. The original
//! samples still feed the object meters. Live changes ramp over one second of submitted media.
use macindecode_macinrender::{Frame, Plane};

#[derive(Clone, Copy)]
struct Ramp {
    start: f32,
    target: f32,
    elapsed: u32,
    rate: u32,
}

impl Ramp {
    #[allow(clippy::cast_precision_loss, reason = "at most one second of audio")]
    fn at(self, offset: u32) -> f32 {
        let pos = self.elapsed.saturating_add(offset);
        if pos >= self.rate {
            self.target
        } else {
            self.start + (self.target - self.start) * (pos as f32 / self.rate as f32)
        }
    }

    fn scale(self, samples: &mut [f32]) {
        if self.elapsed >= self.rate {
            if self.target.to_bits() != 1f32.to_bits() {
                for s in samples {
                    *s *= self.target;
                }
            }
        } else {
            for (s, offset) in samples.iter_mut().zip(1..) {
                *s *= self.at(offset);
            }
        }
    }

    fn unscale(self, samples: &mut [f32]) {
        for (s, offset) in samples.iter_mut().zip(1..) {
            *s /= self.at(offset);
        }
    }

    fn advanced(mut self, frames: u32) -> Self {
        self.elapsed = self.elapsed.saturating_add(frames).min(self.rate);
        self
    }
}

pub(super) struct TrackGain {
    rate: u32,
    previous: Option<Ramp>,
    /// What the last accepted block was scaled with.
    applied: Option<Ramp>,
    scratch: Vec<f32>,
}

impl TrackGain {
    pub(super) fn new(rate: u32) -> Self {
        Self {
            rate,
            previous: None,
            applied: None,
            scratch: Vec::new(),
        }
    }

    fn next(&self, target: f32) -> Ramp {
        match self.previous {
            None => Ramp {
                start: target,
                target,
                elapsed: self.rate,
                rate: self.rate,
            },
            Some(last) if last.target.to_bits() == target.to_bits() => last,
            Some(last) => Ramp {
                start: last.at(0),
                target,
                elapsed: 0,
                rate: self.rate,
            },
        }
    }

    pub(super) fn submit(
        &mut self,
        frame: &Frame<'_>,
        gain: f32,
        submit: impl FnOnce(&Frame<'_>) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let ramp = self.next(gain);
        let accepted = if ramp.elapsed == self.rate && gain.to_bits() == 1f32.to_bits() {
            submit(frame)?
        } else {
            self.scratch.clear();
            for plane in frame.planes {
                let start = self.scratch.len();
                self.scratch.extend_from_slice(plane.samples);
                ramp.scale(&mut self.scratch[start..]);
            }
            let mut samples = self.scratch.as_slice();
            let planes: Vec<_> = frame
                .planes
                .iter()
                .map(|plane| {
                    let (pcm, rest) = samples.split_at(plane.samples.len());
                    samples = rest;
                    Plane {
                        element: plane.element,
                        samples: pcm,
                    }
                })
                .collect();
            submit(&Frame {
                planes: &planes,
                ..*frame
            })?
        };
        // A full output queue retries the same block. Commit the transition
        // only once the renderer actually accepts it.
        if accepted {
            self.previous = Some(ramp.advanced(frame.duration));
            self.applied = Some(ramp);
        }
        Ok(accepted)
    }

    /// Take the gain back off what became of the last accepted block. Meters
    /// read the level of the content.
    pub(super) fn remove(&self, samples: &mut [f32]) {
        if let Some(ramp) = self.applied {
            ramp.unscale(samples);
        }
    }

    #[cfg(windows_spatial_output)]
    pub(super) fn apply_quantum(
        &mut self,
        mut quantum: macindecode_windows_spatial_audio::RenderQuantum,
        gain: f32,
    ) -> macindecode_windows_spatial_audio::RenderQuantum {
        if quantum.frames_written > 0 {
            let objects = quantum
                .objects
                .iter_mut()
                .map(|object| object.samples.as_mut_slice());
            let lfe = quantum.lfe.iter_mut().map(|lfe| lfe.samples.as_mut_slice());
            self.apply_planar(objects.chain(lfe), gain, quantum.frames_written);
        }
        quantum
    }

    #[cfg(any(windows_spatial_output, test))]
    pub(super) fn apply_planar<'a>(
        &mut self,
        channels: impl Iterator<Item = &'a mut [f32]>,
        gain: f32,
        frames: u32,
    ) {
        let ramp = self.next(gain);
        for channel in channels {
            ramp.scale(&mut channel[..frames as usize]);
        }
        self.previous = Some(ramp.advanced(frames));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_scales_already_metered_pcm_and_folded_lfe() {
        let mut gain = TrackGain::new(4);
        let mut object = [0.125, 0.75, -0.375];
        let mut lfe = [0.25, -0.5, 0.125];
        gain.apply_planar(
            [object.as_mut_slice(), lfe.as_mut_slice()].into_iter(),
            2.0,
            3,
        );
        assert_eq!(
            object.map(f32::to_bits),
            [0.25, 1.5, -0.75].map(f32::to_bits)
        );
        assert_eq!(lfe.map(f32::to_bits), [0.5, -1., 0.25].map(f32::to_bits));
    }

    #[test]
    #[allow(
        clippy::float_cmp,
        reason = "the test uses exactly representable binary fractions"
    )]
    fn ramp_spans_blocks_and_retargets_from_the_last_accepted_sample() {
        let mut gain = TrackGain::new(8);
        gain.apply_planar(std::iter::empty(), 1., 3);
        let mut a = [1.; 4];
        let mut b = [2.; 4];
        gain.apply_planar([a.as_mut_slice(), b.as_mut_slice()].into_iter(), 2., 4);
        assert_eq!(a, [1.125, 1.25, 1.375, 1.5]);
        assert_eq!(b, a.map(|s| s * 2.));
        let mut c = [1.; 9];
        gain.apply_planar(std::iter::once(c.as_mut_slice()), 1., 8);
        assert_eq!(
            c,
            [1.4375, 1.375, 1.3125, 1.25, 1.1875, 1.125, 1.0625, 1., 1.]
        );
    }

    #[test]
    fn scales_all_planes_together_and_commits_ramps_only_when_accepted() {
        let input = [0.25, 0.5, 1., 0.25];
        let lfe = [-0.5; 4];
        let planes = [
            Plane {
                element: 1,
                samples: &input,
            },
            Plane {
                element: 0,
                samples: &lfe,
            },
            Plane {
                element: 2,
                samples: &[],
            },
        ];
        let frame = Frame {
            epoch: 1,
            generation: 0,
            start: 0,
            duration: 4,
            complete: true,
            planes: &planes,
            initial: &[],
            updates: &[],
        };
        let mut gain = TrackGain::new(4);
        gain.submit(&frame, 2., |out| {
            assert_eq!(out.planes[0].samples, [0.5, 1., 2., 0.5]);
            assert_eq!(out.planes[1].samples, [-1.; 4]);
            assert!(out.planes[2].samples.is_empty());
            Ok(true)
        })
        .unwrap();
        for accept in [false, true] {
            let accepted = gain
                .submit(&frame, 1., |out| {
                    assert_eq!(out.planes[1].samples, [-0.875, -0.75, -0.625, -0.5]);
                    Ok(accept)
                })
                .unwrap();
            assert_eq!(accepted, accept);
            // What became of the block can be read without the gain, and a
            // block that is still to come does not count.
            let mut mixed = if accept {
                [-0.875, -0.75, -0.625, -0.5]
            } else {
                [-1.; 4]
            };
            gain.remove(&mut mixed);
            assert_eq!(mixed.map(f32::to_bits), lfe.map(f32::to_bits));
        }
        gain.submit(&frame, 1., |out| {
            assert!(std::ptr::eq(out.planes, frame.planes));
            Ok(true)
        })
        .unwrap();
        let mut mixed = lfe;
        gain.remove(&mut mixed);
        assert_eq!(mixed.map(f32::to_bits), lfe.map(f32::to_bits));
    }
}
