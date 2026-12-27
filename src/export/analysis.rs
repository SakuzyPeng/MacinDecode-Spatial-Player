use super::{AUDIO_IO_BUFFER_BYTES, CachedAudio, FrameOutput, Frames, Request, splice};
use crate::backend::{
    OutputSettings,
    offline::{self, Event},
};
use macindecode_video_export::ContentLevels;
use std::{
    fs::File,
    io::{BufReader, BufWriter, Seek as _, Write as _},
    sync::atomic::AtomicBool,
};

#[derive(Default)]
pub(super) struct Measurements {
    pub gain: Option<f32>,
    pub cached_audio: Option<CachedAudio>,
    pub levels: ContentLevels,
}

struct Shot {
    min: [u32; 2],
    max: [u32; 2],
    sum: [u128; 2],
    frames: u64,
}

impl Shot {
    fn new() -> Self {
        Self {
            min: [4095; 2],
            max: [0; 2],
            sum: [0; 2],
            frames: 0,
        }
    }

    fn add_frame(&mut self, bytes: &[u8]) -> Result<(), String> {
        // Each GPU tile contains [min, max, sum] for LMS followed by RGB.
        let tiles: &[[[u32; 3]; 2]] =
            bytemuck::try_cast_slice(bytes).map_err(|_| "Invalid GPU shot statistics")?;
        for tile in tiles {
            for (i, &[lo, hi, sum]) in tile.iter().enumerate() {
                self.min[i] = self.min[i].min(lo);
                self.max[i] = self.max[i].max(hi);
                self.sum[i] += u128::from(sum);
            }
        }
        self.frames += 1;
        Ok(())
    }

    fn levels(&self, expected: u64, [width, height]: [u32; 2]) -> Result<ContentLevels, String> {
        let pixels = u128::from(self.frames) * u128::from(width) * u128::from(height);
        if self.frames != expected || pixels == 0 {
            return Err(format!(
                "Analyzed {} of {expected} Dolby Vision frames",
                self.frames
            ));
        }
        let stats = |i: usize| -> Result<[u16; 3], String> {
            let mean = (self.sum[i] + pixels / 2) / pixels;
            if self.min[i] > self.max[i]
                || self.max[i] > 4095
                || !(u128::from(self.min[i])..=u128::from(self.max[i])).contains(&mean)
            {
                return Err("Invalid Dolby Vision PQ measurements".into());
            }
            Ok([
                self.min[i].try_into().unwrap(),
                self.max[i].try_into().unwrap(),
                mean.try_into().unwrap(),
            ])
        };
        Ok(ContentLevels {
            lms: stats(0)?,
            rgb: stats(1)?,
        })
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "audio samples and gain are f32"
)]
fn normalization_gain(meter: &ebur128::EbuR128) -> Result<f32, String> {
    let loudness = meter.loudness_global().map_err(|e| e.to_string())?;
    if !loudness.is_finite() {
        return Ok(1.0);
    }
    let peak = meter
        .true_peak(0)
        .map_err(|e| e.to_string())?
        .max(meter.true_peak(1).map_err(|e| e.to_string())?);
    Ok(10f64
        .powf((-14.0 - loudness) / 20.0)
        .min(1.0 / peak.max(1e-12)) as f32)
}

pub(super) fn measure(
    job: &Request,
    audio: &OutputSettings,
    rate: u32,
    open_cache: impl FnOnce() -> Option<File>,
    stop: &AtomicBool,
    mut report: impl FnMut(&str, u64),
) -> Result<Measurements, String> {
    let hdr = job.settings.hdr && !job.settings.prores;
    let normalize = job.settings.audio_mode.binaural() && job.settings.normalize;
    let stage = match (hdr, normalize) {
        (true, true) => "Measuring Dolby Vision and stereo loudness",
        (true, false) => "Measuring Dolby Vision",
        (false, true) => "Measuring stereo loudness",
        (false, false) => return Ok(Measurements::default()),
    };
    offline::check_cancel(stop)?;
    report(stage, 0);
    let mut renderer = hdr
        .then(|| Frames::new(job.gpu.clone(), &job.settings, FrameOutput::ShotStatistics))
        .transpose()?;
    let mut shot = Shot::new();
    let mut meter = normalize
        .then(|| ebur128::EbuR128::new(2, rate, ebur128::Mode::I | ebur128::Mode::TRUE_PEAK))
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut cache = normalize
        .then(open_cache)
        .flatten()
        .map(|f| BufWriter::with_capacity(AUDIO_IO_BUFFER_BYTES, f));
    let mut total_frames = 0u64;
    let t = job.timeline;
    let facing = |sample| job.facing(sample);
    let mut splicer = if normalize {
        let (specs, total_binaural_frames) = job.binaural_splices();
        splice::BinauralSplicer::open(specs, rate, t.at_rate(t.start, rate), total_binaural_frames)?
    } else {
        None
    };
    offline::walk(
        job.input(),
        t,
        normalize.then(|| job.binaural(audio, &facing)),
        if hdr {
            job.pictures()
        } else {
            offline::Pictures::Off
        },
        stop,
        |event| {
            match event {
                Event::Stereo(pcm) => {
                    let pcm = match &mut splicer {
                        Some(s) => s.apply(pcm)?,
                        None => pcm,
                    };
                    if let Some(meter) = &mut meter {
                        meter.add_frames_f32(pcm).map_err(|e| e.to_string())?;
                    }
                    if let Some(out) = &mut cache
                        && out.write_all(bytemuck::cast_slice(pcm)).is_err()
                    {
                        // Continue measuring and render audio again if the cache filled up.
                        cache = None;
                    }
                    total_frames += (pcm.len() / 2) as u64;
                }
                Event::Picture(i, frame) => {
                    if let Some(renderer) = &mut renderer {
                        renderer.send(&job.composition(i, frame), |tiles| shot.add_frame(tiles))?;
                    }
                }
                Event::Position(pos) => report(
                    stage,
                    u64::try_from(
                        u128::from(t.frame_count()) * u128::from(pos.saturating_sub(t.start))
                            / u128::from(t.end - t.start),
                    )
                    .expect("bounded clip position"),
                ),
            }
            Ok(())
        },
    )?;
    let levels = if let Some(mut renderer) = renderer {
        renderer.finish(|tiles| shot.add_frame(tiles))?;
        shot.levels(t.frame_count(), job.settings.size)?
    } else {
        ContentLevels::default()
    };
    let gain = meter.as_ref().map(normalization_gain).transpose()?;
    let cached_audio = cache.and_then(|out| {
        let mut file = out.into_inner().ok()?;
        file.rewind().ok()?;
        Some(CachedAudio {
            reader: BufReader::with_capacity(AUDIO_IO_BUFFER_BYTES, file),
            sent_frames: 0,
            total_frames,
            scratch: Vec::new(),
        })
    });
    Ok(Measurements {
        gain,
        cached_audio,
        levels,
    })
}

/// Measure loudness and optionally cache stereo binaural PCM without touching
/// the GPU or video pipeline (used for lossless video-copy audio replacement).
#[allow(
    dead_code,
    reason = "used by lossless video-copy audio remux workflows and tests"
)]
pub(super) fn measure_audio_only(
    job: &super::RemuxAudioRequest,
    audio: &OutputSettings,
    rate: u32,
    open_cache: impl FnOnce() -> Option<File>,
    stop: &AtomicBool,
    mut report: impl FnMut(&str, u64),
) -> Result<(Option<f32>, Option<CachedAudio>), String> {
    let stage = "Measuring stereo loudness";
    offline::check_cancel(stop)?;
    report(stage, 0);
    let timeline = job.timeline;
    let (specs, total_binaural_frames) = job.binaural_splices();
    let mut splicer = super::splice::BinauralSplicer::open(
        specs,
        rate,
        timeline.at_rate(timeline.start, rate),
        total_binaural_frames,
    )?;
    let mut meter = ebur128::EbuR128::new(2, rate, ebur128::Mode::I | ebur128::Mode::TRUE_PEAK)
        .map_err(|e| e.to_string())?;
    let mut cache = open_cache().map(|f| BufWriter::with_capacity(AUDIO_IO_BUFFER_BYTES, f));
    let mut total_frames = 0u64;
    let facing = |sample| job.facing(sample);
    offline::walk(
        job.input(),
        timeline,
        Some(job.binaural(audio, &facing)),
        offline::Pictures::Off,
        stop,
        |event| {
            match event {
                Event::Stereo(pcm) => {
                    let pcm = match &mut splicer {
                        Some(s) => s.apply(pcm)?,
                        None => pcm,
                    };
                    meter.add_frames_f32(pcm).map_err(|e| e.to_string())?;
                    if let Some(out) = &mut cache
                        && out.write_all(bytemuck::cast_slice(pcm)).is_err()
                    {
                        cache = None;
                    }
                    total_frames += (pcm.len() / 2) as u64;
                }
                Event::Picture(..) => {}
                Event::Position(pos) => report(
                    stage,
                    u64::try_from(
                        u128::from(timeline.frame_count())
                            * u128::from(pos.saturating_sub(timeline.start))
                            / u128::from(timeline.end - timeline.start),
                    )
                    .expect("bounded clip position"),
                ),
            }
            Ok(())
        },
    )?;
    let gain = Some(normalization_gain(&meter)?);
    let cached_audio = cache.and_then(|out| {
        let mut file = out.into_inner().ok()?;
        file.rewind().ok()?;
        Some(CachedAudio {
            reader: BufReader::with_capacity(AUDIO_IO_BUFFER_BYTES, file),
            sent_frames: 0,
            total_frames,
            scratch: Vec::new(),
        })
    });
    Ok((gain, cached_audio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shot_includes_late_highlights_and_weights_every_pixel() {
        let mut shot = Shot::new();
        // Two tiles per frame. The second tile has just one pixel.
        for tiles in [
            [
                [4, 100, 3 * 100 + 4, 5, 200, 3 * 200 + 5],
                [50, 50, 50, 80, 80, 80],
            ],
            [
                [3, 100, 3 * 100 + 3, 4, 200, 3 * 200 + 4],
                [2500, 2500, 2500, 2850, 2850, 2850],
            ],
        ] {
            shot.add_frame(bytemuck::cast_slice::<[u32; 6], u8>(&tiles))
                .unwrap();
        }
        assert_eq!(
            shot.levels(2, [5, 1]).unwrap(),
            ContentLevels {
                lms: [3, 2500, 316],
                rgb: [4, 2850, 414],
            }
        );
        assert!(shot.levels(3, [5, 1]).is_err());
    }
}
