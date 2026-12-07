//! Object-view export. The worker owns its decoder, renderer and output file.
pub mod composition;
pub mod config;
pub mod preview;
pub mod render;

use crate::{
    backend::{
        OutputSettings, SpatialBackendKind,
        offline::{self, Event, Timeline},
    },
    decoder::PlaybackSource,
};
use composition::{Composition, Stage};
use config::Config;
use render::{Frames, Gpu};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

pub struct Request {
    pub source: PlaybackSource,
    pub timeline: Timeline,
    pub stage: Stage,
    pub settings: Config,
    pub audio: OutputSettings,
    pub output: PathBuf,
    pub replace: bool,
    pub gpu: Gpu,
}
#[derive(Clone, Debug)]
pub struct Progress {
    pub stage: String,
    pub frames: u64,
    pub total: u64,
    pub elapsed: f64,
}
#[allow(
    clippy::cast_possible_truncation,
    reason = "the audio renderer consumes 32-bit floating-point samples"
)]
fn measure(
    source: &PlaybackSource,
    time: Timeline,
    audio: &OutputSettings,
    rate: u32,
    stop: &AtomicBool,
    mut report: impl FnMut(u64),
) -> Result<f32, String> {
    let mut meter = ebur128::EbuR128::new(2, rate, ebur128::Mode::I | ebur128::Mode::TRUE_PEAK)
        .map_err(|e| e.to_string())?;
    offline::walk(source, time, Some(audio), false, stop, |event| {
        match event {
            Event::Stereo(pcm) => meter.add_frames_f32(pcm).map_err(|e| e.to_string())?,
            Event::Position(pos) => report(pos),
            Event::Picture(..) => {}
        }
        Ok(())
    })?;
    let loudness = meter.loudness_global().map_err(|e| e.to_string())?;
    if !loudness.is_finite() {
        return Ok(1.);
    }
    let peak = meter
        .true_peak(0)
        .map_err(|e| e.to_string())?
        .max(meter.true_peak(1).map_err(|e| e.to_string())?);
    Ok((10f64
        .powf((-14.0 - loudness) / 20.0)
        .min(1. / peak.max(1e-12))) as f32)
}
#[allow(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "one file transaction owns analysis, rendering and finalization; UI time is approximate"
)]
pub fn run(
    job: &Request,
    stop: &Arc<AtomicBool>,
    mut report: impl FnMut(Progress),
) -> Result<(), String> {
    let t = job.timeline;
    if t.end <= t.start {
        return Err("Choose a nonempty time range".into());
    }
    if let Some(src) = job.source.path()
        && job
            .output
            .canonicalize()
            .is_ok_and(|dest| src.canonicalize().ok() == Some(dest))
    {
        return Err("Choose a destination different from the source file".into());
    }
    let mut audio = job.audio.clone();
    audio.mode = SpatialBackendKind::SafBinaural;
    audio.headphones.bypassed = !job.settings.headphones;
    let rate = audio.renderer().output_rate(t.rate);
    let total = t.frame_count();
    let mut epoch = Instant::now();
    let mut progress = |stage: &str, frames, epoch: Instant| {
        report(Progress {
            stage: stage.into(),
            frames,
            total,
            elapsed: epoch.elapsed().as_secs_f64(),
        });
    };
    let gain = if job.settings.sound && job.settings.normalize {
        progress("Measuring stereo loudness", 0, epoch);
        measure(&job.source, t, &audio, rate, stop, |pos| {
            progress(
                "Measuring stereo loudness",
                total * pos.saturating_sub(t.start) / (t.end - t.start),
                epoch,
            );
        })?
    } else {
        1.
    };
    offline::check_cancel(stop)?;
    let parent = job
        .output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file = tempfile::Builder::new()
        .prefix(".spatial-export-")
        .tempfile_in(parent)
        .map_err(|e| e.to_string())?
        .into_temp_path();
    progress("Preparing encoder", 0, epoch);
    let mut writer =
        macindecode_video_export::Writer::open(&file, &job.settings.encoder(rate), stop.clone())?;
    let name = writer.encoder.clone();
    let mut renderer = Frames::new(job.gpu.clone(), &job.settings)?;
    epoch = Instant::now();
    let mut adjusted = Vec::new();
    let mut last = Instant::now();
    progress(&name, 0, epoch);
    offline::walk(
        &job.source,
        t,
        job.settings.sound.then_some(&audio),
        true,
        stop,
        |event| {
            match event {
                Event::Stereo(pcm) => {
                    if job.settings.normalize {
                        adjusted.clear();
                        adjusted.extend(pcm.iter().map(|v| v * gain));
                        writer.audio(&adjusted)?;
                    } else {
                        writer.audio(pcm)?;
                    }
                }
                Event::Picture(i, frame) => {
                    let composition = Composition {
                        settings: &job.settings,
                        stage: &job.stage,
                        frame,
                        seconds: i as f64 / f64::from(t.fps),
                        source_seconds: t.sample(i) as f64 / f64::from(t.rate),
                        duration: (t.end - t.start) as f64 / f64::from(t.rate),
                    };
                    renderer.send(&composition, &mut writer)?;
                    if last.elapsed().as_millis() >= 100 {
                        progress(&name, i + 1, epoch);
                        last = Instant::now();
                    }
                }
                Event::Position(pos) => {
                    if pos < t.start && last.elapsed().as_millis() >= 100 {
                        progress("Preparing clip history", 0, epoch);
                        last = Instant::now();
                    }
                }
            }
            Ok(())
        },
    )?;
    progress("Finalizing", total, epoch);
    renderer.finish(&mut writer)?;
    writer.finish()?;
    offline::check_cancel(stop)?;
    if job.replace {
        file.persist(&job.output)
    } else {
        file.persist_noclobber(&job.output)
    }
    .map_err(|e| format!("Save {}: {e}", job.output.display()))?;
    progress("Complete", total, epoch);
    Ok(())
}

#[cfg(test)]
mod tests;
