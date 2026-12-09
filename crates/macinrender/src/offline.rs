//! Device-independent, single-consumer Scene rendering.
use super::{HptfProfile, RendererSettings, Session, Shared, SpeakerRenderer, raw};
use mradm_dsp::hptf::{Band, BandKind, PreampMode, Processor, StereoSnapshot, design_stereo};
use std::sync::Arc;

pub struct OfflineSession {
    producer: Session,
    headphones: Option<Processor>,
}

/// A pull may temporarily return zero media frames while the renderer is working.
pub struct Pull {
    pub frames: usize,
    pub ended: bool,
}

impl OfflineSession {
    pub fn new(settings: &RendererSettings, input_rate: u32) -> Result<Self, String> {
        if !settings.binaural {
            return Err("Offline stereo output requires a binaural renderer".into());
        }
        let shared = Shared::create_stream(settings, input_rate)?;
        // SAFETY: this fresh stream is owned exclusively until the epoch is established.
        shared.error(
            unsafe { (shared.api.adm_scene_stream_begin_epoch)(shared.stream, 1, 0) },
            1,
        )?;
        Ok(Self {
            producer: Session {
                inner: Arc::new(shared),
                speaker_renderer: SpeakerRenderer::SafVbap,
                label_only: Vec::new(),
                silent_bed: Vec::new(),
            },
            headphones: None,
        })
    }

    /// Use the same generation, frame submission and end-of-stream methods as playback.
    pub fn producer(&mut self) -> &mut Session {
        &mut self.producer
    }

    pub fn set_headphones(
        &mut self,
        left: &HptfProfile,
        right: &HptfProfile,
        auto_trim: bool,
        rate: u32,
    ) -> Result<(), String> {
        fn bands(profile: &HptfProfile) -> Result<Vec<Band>, String> {
            profile
                .bands
                .iter()
                .map(|b| {
                    Ok(Band {
                        kind: BandKind::try_from(b.kind.code().cast_unsigned())
                            .map_err(|e| e.to_string())?,
                        enabled: b.enabled,
                        frequency: b.fc_hz,
                        q: b.q,
                        gain_db: b.gain_db,
                    })
                })
                .collect()
        }
        let mode = if auto_trim {
            PreampMode::AutoTrim
        } else {
            PreampMode::WarnOnly
        };
        let coefficients = design_stereo(
            [
                (&bands(left)?, left.preamp_db),
                (&bands(right)?, right.preamp_db),
            ],
            rate,
            mode,
        )
        .map_err(|(ear, e)| format!("HpTF ear {}: {e}", ear + 1))?;
        let mut processor = Processor::new(2, rate).map_err(|e| e.to_string())?;
        processor
            .reset_stereo(Some(StereoSnapshot {
                coefficients,
                revision: 1,
                independent: true,
            }))
            .map_err(|e| e.to_string())?;
        self.headphones = Some(processor);
        Ok(())
    }

    pub fn pull(&mut self, stereo: &mut [f32]) -> Result<Pull, String> {
        let frames = u32::try_from(stereo.len() / 2).map_err(|_| "Oversize stereo buffer")?;
        if frames == 0 {
            return Err("Empty stereo pull buffer".into());
        }
        let s = &self.producer.inner;
        let mut result = raw::PullResult {
            size: u32::try_from(size_of::<raw::PullResult>()).expect("fixed C ABI header"),
            ..Default::default()
        };
        // SAFETY: the stream has no device consumer and the buffer holds two floats per frame.
        s.error(
            unsafe {
                (s.api.adm_scene_stream_pull)(
                    s.stream,
                    stereo.as_mut_ptr(),
                    frames,
                    &raw mut result,
                )
            },
            1,
        )?;
        if result.flags & 8 != 0 || result.media_frames > frames {
            return Err("Offline binaural stream failed while pulling audio".into());
        }
        let frames = result.media_frames as usize;
        if let Some(processor) = &mut self.headphones {
            processor
                .process_stereo(&mut stereo[..2 * frames], None)
                .map_err(|e| e.to_string())?;
        }
        Ok(Pull {
            frames,
            ended: result.flags & 4 != 0,
        })
    }
}
