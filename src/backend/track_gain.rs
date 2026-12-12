//! One playback-only scalar for all sources, after LFE routing. The original
//! samples still feed the object meters. A live toggle ramps over one block.
use macindecode_macinrender::{Frame, Plane};

#[derive(Default)]
pub(super) struct TrackGain {
    previous: Option<f32>,
    scratch: Vec<f32>,
}

impl TrackGain {
    pub(super) fn submit(
        &mut self,
        frame: &Frame<'_>,
        gain: f32,
        submit: impl FnOnce(&Frame<'_>) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let from = self.previous.unwrap_or(gain);
        let accepted = if from.to_bits() == 1f32.to_bits() && gain.to_bits() == 1f32.to_bits() {
            submit(frame)?
        } else {
            self.scratch.clear();
            for plane in frame.planes {
                let start = self.scratch.len();
                self.scratch.extend_from_slice(plane.samples);
                scale(&mut self.scratch[start..], from, gain);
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
            self.previous = Some(gain);
        }
        Ok(accepted)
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
            self.apply_planar(objects.chain(lfe), gain);
        }
        quantum
    }

    #[cfg(any(windows_spatial_output, test))]
    pub(super) fn apply_planar<'a>(
        &mut self,
        channels: impl Iterator<Item = &'a mut [f32]>,
        gain: f32,
    ) {
        let from = self.previous.replace(gain).unwrap_or(gain);
        for channel in channels {
            scale(channel, from, gain);
        }
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "one finite frame, at most a few thousand samples"
)]
fn scale(samples: &mut [f32], from: f32, to: f32) {
    if from.to_bits() == to.to_bits() {
        if to.to_bits() != 1f32.to_bits() {
            for s in samples {
                *s *= to;
            }
        }
    } else {
        let step = (to - from) / samples.len().max(1) as f32;
        for (i, sample) in samples.iter_mut().enumerate() {
            *sample *= from + step * (i + 1) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_scales_already_metered_pcm_and_folded_lfe() {
        let mut gain = TrackGain::default();
        let mut object = [0.125, 0.75, -0.375];
        let mut lfe = [0.25, -0.5, 0.125];
        gain.apply_planar([object.as_mut_slice(), lfe.as_mut_slice()].into_iter(), 2.0);
        assert_eq!(
            object.map(f32::to_bits),
            [0.25, 1.5, -0.75].map(f32::to_bits)
        );
        assert_eq!(lfe.map(f32::to_bits), [0.5, -1., 0.25].map(f32::to_bits));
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
        let mut gain = TrackGain::default();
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
        }
        gain.submit(&frame, 1., |out| {
            assert!(std::ptr::eq(out.planes, frame.planes));
            Ok(true)
        })
        .unwrap();
    }
}
