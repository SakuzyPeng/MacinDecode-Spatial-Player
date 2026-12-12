//! Device-independent, single-consumer Scene rendering.
use super::{HptfProfile, RendererSettings, Session, Shared, SpeakerRenderer, raw};
use mradm_dsp::hptf::{Band, BandKind, PreampMode, Processor, StereoSnapshot, design_stereo};
use mradm_dsp::meter::{Meter, MeterChannel, MeterMode};
use mradm_scene::layouts::{self, Geometry};
use std::sync::Arc;

pub struct OfflineSession {
    producer: Session,
    headphones: Option<Processor>,
    rate: u32,
    channels: Vec<MeterChannel>,
}

/// A pull may temporarily return zero media frames while the renderer is working.
pub struct Pull {
    pub frames: usize,
    pub ended: bool,
}

impl OfflineSession {
    pub fn new(settings: &RendererSettings, input_rate: u32) -> Result<Self, String> {
        let shared = Shared::create_stream(settings, input_rate)?;
        let mut format = raw::OutputFormat {
            size: u32::try_from(size_of::<raw::OutputFormat>()).expect("fixed C ABI header"),
            ..Default::default()
        };
        // SAFETY: the stream is live and format provides the complete writable ABI record.
        shared.error(
            unsafe {
                (shared.api.adm_scene_stream_get_output_format)(shared.stream, &raw mut format)
            },
            1,
        )?;
        let channels = meter_channels(settings)?;
        if format.interleaved == 0
            || format.sample_format != 0
            || format.channels as usize != channels.len()
            || channels.is_empty()
            || format.sample_rate != settings.output_rate(input_rate)
        {
            return Err("Unexpected offline Scene output format".into());
        }
        // SAFETY: this fresh stream is owned exclusively until the epoch is established.
        shared.error(
            unsafe { (shared.api.adm_scene_stream_begin_epoch)(shared.stream, 1, 0) },
            1,
        )?;
        Ok(Self {
            producer: Session {
                inner: Arc::new(shared),
                speaker_renderer: if settings.binaural {
                    SpeakerRenderer::SafVbap
                } else {
                    settings.speaker_renderer
                },
                label_only: Vec::new(),
                silent_bed: Vec::new(),
            },
            headphones: None,
            rate: format.sample_rate,
            channels,
        })
    }

    #[must_use]
    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    pub fn programme_meter(&self) -> Result<Meter, String> {
        Meter::new(
            u32::try_from(self.channels()).expect("validated output count"),
            self.rate,
            MeterMode::IntegratedTruePeak,
            &self.channels,
        )
        .map_err(|e| e.to_string())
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
        if self.channels() != 2 || rate != self.rate {
            return Err("HpTF requires stereo at the renderer output rate".into());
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

    pub fn pull(&mut self, pcm: &mut [f32]) -> Result<Pull, String> {
        let frames =
            u32::try_from(pcm.len() / self.channels()).map_err(|_| "Oversize PCM buffer")?;
        if frames == 0 {
            return Err("Empty PCM pull buffer".into());
        }
        let s = &self.producer.inner;
        let mut result = raw::PullResult {
            size: u32::try_from(size_of::<raw::PullResult>()).expect("fixed C ABI header"),
            ..Default::default()
        };
        // SAFETY: one consumer, with frames bounded by the stream's verified channel count.
        s.error(
            unsafe {
                (s.api.adm_scene_stream_pull)(s.stream, pcm.as_mut_ptr(), frames, &raw mut result)
            },
            1,
        )?;
        if result.flags & 8 != 0 || result.media_frames > frames {
            return Err("Offline Scene stream failed while pulling audio".into());
        }
        let frames = result.media_frames as usize;
        if let Some(processor) = &mut self.headphones {
            processor
                .process_stereo(&mut pcm[..2 * frames], None)
                .map_err(|e| e.to_string())?;
        }
        Ok(Pull {
            frames,
            ended: result.flags & 4 != 0,
        })
    }
}

fn meter_channels(settings: &RendererSettings) -> Result<Vec<MeterChannel>, String> {
    if settings.binaural {
        return Ok(vec![MeterChannel::Left, MeterChannel::Right]);
    }
    let geometry = Geometry::from_preset_id(settings.geometry().cast_unsigned())
        .ok_or("Unknown loudspeaker geometry")?;
    let layout = layouts::find(&settings.layout, &geometry).ok_or("Unknown loudspeaker layout")?;
    // Meter in render order. LFE still counts for peak protection. The meter
    // needs the side/surround class for its 1.41 power weight and unity for
    // every other full-range position, including heights and rear speakers.
    Ok(layout
        .speakers
        .iter()
        .map(|s| {
            if s.is_lfe {
                MeterChannel::Unused
            } else {
                match s.label {
                    "M+060" | "M+070" | "M+090" | "M+110" => MeterChannel::LeftSurround,
                    "M-060" | "M-070" | "M-090" | "M-110" => MeterChannel::RightSurround,
                    _ => MeterChannel::Center,
                }
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speakers(layout: &str) -> RendererSettings {
        RendererSettings {
            binaural: false,
            endpoint_geometry: Some(crate::SpeakerGeometry::Standard),
            speaker_renderer: SpeakerRenderer::SafVbap,
            layout: layout.into(),
            sofa: String::new(),
            split_lfe: false,
            room: None,
        }
    }

    #[test]
    fn meter_maps_every_render_bus_and_excludes_only_lfe_from_loudness() {
        for (id, channels, lfes) in [
            ("0+5+0", 6, 1),
            ("wav71", 8, 1),
            ("2+5+0", 8, 1),
            ("4+5+0", 10, 1),
            ("4+7+0", 12, 1),
            ("8.1.4.4", 17, 1),
            ("9.1.6", 16, 1),
            ("9+10+3", 24, 2),
        ] {
            let map = meter_channels(&speakers(id)).unwrap();
            assert_eq!(map.len(), channels, "{id}");
            assert_eq!(
                map.iter()
                    .filter(|c| matches!(c, MeterChannel::Unused))
                    .count(),
                lfes,
                "{id}"
            );
        }
    }

    #[test]
    fn lfe_only_counts_for_peak_and_height_counts_for_loudness() {
        let session = OfflineSession::new(&speakers("4+7+0"), 48_000).unwrap();
        let mut meter = session.programme_meter().unwrap();
        let mut pcm = vec![0.; session.channels() * 24_000];
        for (i, frame) in pcm.chunks_exact_mut(session.channels()).enumerate() {
            frame[3] = if i % 48 < 24 { 0.75 } else { -0.75 };
        }
        meter.add_frames(&pcm).unwrap();
        assert!(meter.integrated().unwrap().is_infinite());
        assert!(meter.max_true_peak().unwrap() >= 0.75);
        for frame in pcm.chunks_exact_mut(session.channels()) {
            frame.swap(3, 11);
        }
        meter.add_frames(&pcm).unwrap();
        assert!(meter.integrated().unwrap().is_finite());
    }
}
