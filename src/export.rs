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
use macindecode_video_export::PixelFormat;
use render::{Frames, Gpu};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read as _, Seek as _, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

const ENCODE_POOL_SLOTS: usize = 4;
const ENCODE_QUEUE_DEPTH: usize = 16;
const AUDIO_IO_BUFFER_BYTES: usize = 256 * 1024;
const AUDIO_CHUNK_FRAMES: usize = 4096;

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

struct CachedAudio {
    reader: BufReader<File>,
    sent_frames: u64,
    total_frames: u64,
    scratch: Vec<f32>,
}
impl CachedAudio {
    fn pump_to(&mut self, target_frames: u64, writer: &mut EncoderPipe) -> Result<(), String> {
        let target = target_frames.min(self.total_frames);
        while self.sent_frames < target {
            let chunk_frames =
                usize::try_from((target - self.sent_frames).min(AUDIO_CHUNK_FRAMES as u64))
                    .expect("bounded chunk frame count");
            self.scratch.resize(chunk_frames * 2, 0.0);
            self.reader
                .read_exact(bytemuck::cast_slice_mut(&mut self.scratch))
                .map_err(|e| format!("Read normalized audio cache: {e}"))?;
            writer.audio(&self.scratch)?;
            self.sent_frames += chunk_frames as u64;
        }
        Ok(())
    }
    fn pump_remaining(&mut self, writer: &mut EncoderPipe) -> Result<(), String> {
        self.pump_to(self.total_frames, writer)
    }
}

enum EncodeMsg {
    Audio(Vec<f32>),
    Video { pixels: Vec<u8>, l1: [u16; 3] },
    Finish,
}

struct EncoderPipe {
    encoder: String,
    pixel_format: PixelFormat,
    encoded_frames: Arc<AtomicU64>,
    available: Vec<Vec<u8>>,
    msg_tx: Option<mpsc::SyncSender<EncodeMsg>>,
    free_rx: mpsc::Receiver<Vec<u8>>,
    handle: Option<thread::JoinHandle<Result<(), String>>>,
}
impl EncoderPipe {
    fn spawn(
        path: PathBuf,
        config: macindecode_video_export::Config,
        audio_gain: Option<f32>,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let image_bytes =
            config.width as usize * config.height as usize * if config.prores { 4 } else { 3 };
        let (msg_tx, msg_rx) = mpsc::sync_channel::<EncodeMsg>(ENCODE_QUEUE_DEPTH);
        let (free_tx, free_rx) = mpsc::channel::<Vec<u8>>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(String, PixelFormat), String>>(1);
        let encoded_frames = Arc::new(AtomicU64::new(0));
        let counter = encoded_frames.clone();
        let handle = thread::Builder::new()
            .name("video-export-encode".into())
            .spawn(move || {
                let mut writer = match macindecode_video_export::Writer::open(&path, &config, stop)
                {
                    Ok(writer) => {
                        let _ = ready_tx.send(Ok((writer.encoder.clone(), writer.pixel_format())));
                        writer
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.clone()));
                        return Err(e);
                    }
                };
                while let Ok(msg) = msg_rx.recv() {
                    match msg {
                        EncodeMsg::Audio(mut pcm) => {
                            if let Some(gain) = audio_gain {
                                for sample in &mut pcm {
                                    *sample *= gain;
                                }
                            }
                            writer.audio(&pcm)?;
                        }
                        EncodeMsg::Video { pixels, l1 } => {
                            writer.video(&pixels, l1)?;
                            counter.fetch_add(1, Ordering::Relaxed);
                            let _ = free_tx.send(pixels);
                        }
                        EncodeMsg::Finish => return writer.finish(),
                    }
                }
                Ok(())
            })
            .map_err(|e| format!("Start encoder thread: {e}"))?;
        let (encoder, pixel_format) = match ready_rx.recv() {
            Ok(Ok(info)) => info,
            Ok(Err(e)) => {
                let _ = handle.join();
                return Err(e);
            }
            Err(_) => {
                let err = handle
                    .join()
                    .unwrap_or_else(|_| Err("Encoder thread panicked".into()));
                return Err(err.err().unwrap_or_else(|| "Encoder thread exited".into()));
            }
        };
        let available = (0..ENCODE_POOL_SLOTS)
            .map(|_| vec![0u8; image_bytes])
            .collect();
        Ok(Self {
            encoder,
            pixel_format,
            encoded_frames,
            available,
            msg_tx: Some(msg_tx),
            free_rx,
            handle: Some(handle),
        })
    }
    fn encoded_frames(&self) -> u64 {
        self.encoded_frames.load(Ordering::Relaxed)
    }
    fn take_error(&mut self) -> String {
        drop(self.msg_tx.take());
        match self.handle.take() {
            Some(handle) => match handle.join() {
                Ok(Err(e)) => e,
                Ok(Ok(())) => "Encoder thread exited unexpectedly".into(),
                Err(_) => "Encoder thread panicked".into(),
            },
            None => "Encoder thread already stopped".into(),
        }
    }
    fn audio(&mut self, pcm: &[f32]) -> Result<(), String> {
        let Some(tx) = &self.msg_tx else {
            return Err("Encoder pipe is closed".into());
        };
        if tx.send(EncodeMsg::Audio(pcm.to_vec())).is_err() {
            return Err(self.take_error());
        }
        Ok(())
    }
    fn video(&mut self, pixels: &[u8], l1: [u16; 3]) -> Result<(), String> {
        let mut buf = if let Some(buf) = self.available.pop() {
            buf
        } else {
            match self.free_rx.recv() {
                Ok(buf) => buf,
                Err(_) => return Err(self.take_error()),
            }
        };
        buf.copy_from_slice(pixels);
        let Some(tx) = &self.msg_tx else {
            return Err("Encoder pipe is closed".into());
        };
        if tx.send(EncodeMsg::Video { pixels: buf, l1 }).is_err() {
            return Err(self.take_error());
        }
        Ok(())
    }
    fn finish(mut self) -> Result<(), String> {
        if let Some(tx) = self.msg_tx.take() {
            let _ = tx.send(EncodeMsg::Finish);
        }
        match self.handle.take() {
            Some(handle) => handle
                .join()
                .unwrap_or_else(|_| Err("Encoder thread panicked".into())),
            None => Ok(()),
        }
    }
}
impl Drop for EncoderPipe {
    fn drop(&mut self) {
        drop(self.msg_tx.take());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
#[allow(
    clippy::cast_possible_truncation,
    reason = "the audio renderer consumes 32-bit floating-point samples"
)]
fn measure_and_cache(
    source: &PlaybackSource,
    time: Timeline,
    audio: &OutputSettings,
    rate: u32,
    cache_file: Option<File>,
    stop: &AtomicBool,
    mut report: impl FnMut(u64),
) -> Result<(f32, Option<CachedAudio>), String> {
    let mut meter = ebur128::EbuR128::new(2, rate, ebur128::Mode::I | ebur128::Mode::TRUE_PEAK)
        .map_err(|e| e.to_string())?;
    let mut cache = cache_file.map(|file| BufWriter::with_capacity(AUDIO_IO_BUFFER_BYTES, file));
    let mut total_frames = 0u64;
    offline::walk(source, time, Some(audio), false, stop, |event| {
        match event {
            Event::Stereo(pcm) => {
                meter.add_frames_f32(pcm).map_err(|e| e.to_string())?;
                if let Some(out) = &mut cache
                    && out.write_all(bytemuck::cast_slice(pcm)).is_err()
                {
                    // Release the partial file. The meter still needs the rest of the clip.
                    cache = None;
                }
                total_frames += (pcm.len() / 2) as u64;
            }
            Event::Position(pos) => report(pos),
            Event::Picture(..) => {}
        }
        Ok(())
    })?;
    let loudness = meter.loudness_global().map_err(|e| e.to_string())?;
    let gain = if loudness.is_finite() {
        let peak = meter
            .true_peak(0)
            .map_err(|e| e.to_string())?
            .max(meter.true_peak(1).map_err(|e| e.to_string())?);
        (10f64
            .powf((-14.0 - loudness) / 20.0)
            .min(1. / peak.max(1e-12))) as f32
    } else {
        1.0
    };
    let cached = cache.and_then(|out| {
        let mut file = out.into_inner().ok()?;
        file.rewind().ok()?;
        Some(CachedAudio {
            reader: BufReader::with_capacity(AUDIO_IO_BUFFER_BYTES, file),
            sent_frames: 0,
            total_frames,
            scratch: Vec::new(),
        })
    });
    Ok((gain, cached))
}
pub fn run(
    job: &Request,
    stop: &Arc<AtomicBool>,
    report: impl FnMut(Progress),
) -> Result<(), String> {
    run_with_cache(job, stop, report, |dir| tempfile::tempfile_in(dir))
}

#[allow(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "one file transaction owns analysis, rendering and finalization; UI time is approximate"
)]
fn run_with_cache(
    job: &Request,
    stop: &Arc<AtomicBool>,
    mut report: impl FnMut(Progress),
    open_cache: impl FnOnce(&Path) -> std::io::Result<File>,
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
    let parent = job
        .output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let (gain, mut cached_audio) = if job.settings.sound && job.settings.normalize {
        progress("Measuring stereo loudness", 0, epoch);
        let (gain, cache) = measure_and_cache(
            &job.source,
            t,
            &audio,
            rate,
            open_cache(parent).ok(),
            stop,
            |pos| {
                progress(
                    "Measuring stereo loudness",
                    total * pos.saturating_sub(t.start) / (t.end - t.start),
                    epoch,
                );
            },
        )?;
        (Some(gain), cache)
    } else {
        (None, None)
    };
    offline::check_cancel(stop)?;
    let file = tempfile::Builder::new()
        .prefix(".spatial-export-")
        .tempfile_in(parent)
        .map_err(|e| e.to_string())?
        .into_temp_path();
    progress("Preparing encoder", 0, epoch);
    let mut writer = EncoderPipe::spawn(
        file.to_path_buf(),
        job.settings.encoder(rate),
        gain,
        stop.clone(),
    )?;
    let name = writer.encoder.clone();
    let mut renderer = Frames::new(job.gpu.clone(), &job.settings, writer.pixel_format)?;
    let mut l1 = macindecode_video_export::SteadyL1::new(job.settings.peak, job.settings.fps);
    epoch = Instant::now();
    let mut last = Instant::now();
    progress(&name, 0, epoch);
    let walk_audio = (job.settings.sound && cached_audio.is_none()).then_some(&audio);
    offline::walk(&job.source, t, walk_audio, true, stop, |event| {
        match event {
            Event::Stereo(pcm) => {
                writer.audio(pcm)?;
            }
            Event::Picture(i, frame) => {
                if let Some(cached) = &mut cached_audio {
                    let target = t.at_rate(t.sample(i + 1).saturating_sub(t.start), rate);
                    cached.pump_to(target, &mut writer)?;
                }
                let composition = Composition {
                    settings: &job.settings,
                    stage: &job.stage,
                    frame,
                    seconds: i as f64 / f64::from(t.fps),
                    source_seconds: t.sample(i) as f64 / f64::from(t.rate),
                    duration: t.motion_duration(),
                };
                renderer.send(&composition, |pixels, stats| {
                    writer.video(pixels, l1.next(stats))
                })?;
                if last.elapsed().as_millis() >= 100 {
                    progress(&name, writer.encoded_frames(), epoch);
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
    })?;
    if let Some(mut cached) = cached_audio {
        cached.pump_remaining(&mut writer)?;
    }
    progress("Finalizing", total, epoch);
    renderer.finish(|pixels, stats| writer.video(pixels, l1.next(stats)))?;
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
