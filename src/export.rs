//! Object-view export. The worker owns its decoder, renderer and output file.
mod analysis;
pub mod composition;
pub mod config;
#[cfg(feature = "master-export")]
pub mod master;
pub mod monitor;
mod original;
pub mod preview;
#[cfg(feature = "master-export")]
pub mod project;
pub mod render;
pub(crate) mod splice;

use crate::{
    backend::{
        OutputSettings, SpatialBackendKind,
        offline::{self, Event, Timeline},
    },
    decoder::PlaybackSource,
};
use composition::{Composition, Stage};
use config::Config;
use macindecode_video_export::{ContentLevels, PixelFormat};
use render::{FrameOutput, Frames, Gpu};
use std::{
    fs::File,
    io::{BufReader, Read as _},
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

/// The ADM scene can stand on its own. A companion never substitutes for
/// the scene, and is only consumed by artwork lookup and original-track mux.
pub enum ExportSource {
    Playback(PlaybackSource),
    #[cfg(feature = "master-export")]
    Master {
        path: PathBuf,
        companion: Option<crate::media::MediaSource>,
    },
}

impl From<PlaybackSource> for ExportSource {
    fn from(source: PlaybackSource) -> Self {
        Self::Playback(source)
    }
}

impl ExportSource {
    fn original(&self) -> Option<&crate::media::MediaSource> {
        match self {
            Self::Playback(PlaybackSource::Media(media)) => Some(media),
            Self::Playback(PlaybackSource::Demo) => None,
            #[cfg(feature = "master-export")]
            Self::Master { companion, .. } => companion.as_ref(),
        }
    }
    fn path(&self) -> Option<&Path> {
        match self {
            Self::Playback(source) => source.path(),
            #[cfg(feature = "master-export")]
            Self::Master { path, .. } => Some(path),
        }
    }
}

pub struct Request {
    pub source: ExportSource,
    pub timeline: Timeline,
    /// None for Clip, even if both trim handles happen to be at the extremes.
    pub full_length: Option<u64>,
    pub stage: Stage,
    pub settings: Config,
    pub audio: OutputSettings,
    pub output: PathBuf,
    pub replace: bool,
    pub gpu: Gpu,
}
impl Request {
    fn input(&self) -> offline::Input<'_> {
        match &self.source {
            ExportSource::Playback(source) => source.into(),
            #[cfg(feature = "master-export")]
            ExportSource::Master { path, .. } => offline::Input::Master(path),
        }
    }

    fn composition<'a>(&'a self, index: u64, frame: &'a offline::Picture) -> Composition<'a> {
        Composition {
            settings: &self.settings,
            stage: &self.stage,
            frame,
            timeline: self.timeline,
            index,
        }
    }

    /// Sample the head on the source clock, including the lead-in before
    /// a clip. Only traditional exports use camera direction as head pose.
    #[allow(
        clippy::cast_precision_loss,
        reason = "camera animation uses display time in seconds"
    )]
    fn facing(&self, sample: u64) -> [f32; 3] {
        #[cfg(feature = "master-export")]
        if let Some(program) = &self.stage.program {
            return program.facing(sample);
        }
        let t = self.timeline;
        let seconds = sample.saturating_sub(t.start) as f64 / f64::from(t.rate);
        self.settings
            .camera(self.stage.camera, seconds, t.motion_duration())
            .listener_pose()
            .unwrap_or_default()
    }

    fn pictures(&self) -> offline::Pictures<'_> {
        if self.stage.speakers {
            offline::Pictures::Speakers(&self.audio)
        } else {
            offline::Pictures::Scene
        }
    }

    fn binaural<'a>(
        &self,
        settings: &'a OutputSettings,
        facing: &'a dyn Fn(u64) -> [f32; 3],
    ) -> offline::Binaural<'a> {
        let track = self.stage.listener_visible(&self.settings);
        // Even if frame zero is an exterior shot or a lyric page, later
        // project cues can turn the listener independently of the camera.
        #[cfg(feature = "master-export")]
        let track = self.stage.program.is_some() || track;
        offline::Binaural {
            settings,
            facing: track.then_some(facing),
        }
    }

    pub(super) fn binaural_splices(&self) -> (&[splice::BinauralSpliceSpec], u64) {
        #[cfg(feature = "master-export")]
        if let Some(program) = &self.stage.program {
            return program.binaural_splices();
        }
        (&[], self.timeline.end)
    }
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
    #[allow(
        dead_code,
        reason = "used by lossless video-copy audio remux workflows and tests"
    )]
    fn pump_all_audio(
        &mut self,
        gain: Option<f32>,
        writer: &mut macindecode_video_export::AudioWriter,
    ) -> Result<(), String> {
        while self.sent_frames < self.total_frames {
            let chunk_frames = usize::try_from(
                (self.total_frames - self.sent_frames).min(AUDIO_CHUNK_FRAMES as u64),
            )
            .expect("bounded chunk frame count");
            self.scratch.resize(chunk_frames * 2, 0.0);
            self.reader
                .read_exact(bytemuck::cast_slice_mut(&mut self.scratch))
                .map_err(|e| format!("Read normalized audio cache: {e}"))?;
            if let Some(g) = gain {
                for sample in &mut self.scratch {
                    *sample *= g;
                }
            }
            writer.audio(&self.scratch)?;
            self.sent_frames += chunk_frames as u64;
        }
        Ok(())
    }
}

enum EncodeMsg {
    Audio(Vec<f32>),
    Video(Vec<u8>),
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
        levels: ContentLevels,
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
                        EncodeMsg::Video(pixels) => {
                            writer.video_with_levels(&pixels, levels)?;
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
    fn video(&mut self, pixels: &[u8]) -> Result<(), String> {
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
        if tx.send(EncodeMsg::Video(buf)).is_err() {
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
pub fn run(
    job: &Request,
    stop: &Arc<AtomicBool>,
    report: impl FnMut(Progress),
) -> Result<(), String> {
    run_with_cache(job, stop, report, |dir| tempfile::tempfile_in(dir))
}

#[allow(
    clippy::too_many_lines,
    reason = "one file transaction owns analysis, rendering and finalization"
)]
fn run_with_cache(
    job: &Request,
    stop: &Arc<AtomicBool>,
    mut report: impl FnMut(Progress),
    open_cache: impl FnOnce(&Path) -> std::io::Result<File>,
) -> Result<(), String> {
    let t = job.timeline;
    if t.rate == 0 || t.fps == 0 || t.end <= t.start {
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
    offline::check_cancel(stop)?;
    if job.settings.audio_mode.original() {
        original::validate(&job.source, t, job.full_length)?;
        macindecode_video_export::remux::verify_runtime()?;
    }
    let mut audio = job.audio.clone();
    audio.mode = SpatialBackendKind::SafBinaural;
    audio.headphones.bypassed = !job.settings.headphones;
    // The encoder and the loudness pass consume the rendered stereo clock.
    // Resolve it on this worker, even for a clip starting mid-programme.
    let rate =
        if job.settings.audio_mode.binaural() && audio.room_selected() && !audio.room.is_empty() {
            crate::room_package::RoomGeometry::read(Path::new(&audio.room))?.sample_rate
        } else {
            48_000
        };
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
    let analysis::Measurements {
        gain,
        mut cached_audio,
        levels,
    } = analysis::measure(
        job,
        &audio,
        rate,
        || open_cache(parent).ok(),
        stop,
        |stage, frames| progress(stage, frames, epoch),
    )?;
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
        levels,
        stop.clone(),
    )?;
    let name = writer.encoder.clone();
    let mut renderer = Frames::new(
        job.gpu.clone(),
        &job.settings,
        FrameOutput::Pixels(writer.pixel_format),
    )?;
    epoch = Instant::now();
    let mut last = Instant::now();
    progress(&name, 0, epoch);
    let facing = |sample| job.facing(sample);
    let walk_audio = (job.settings.audio_mode.binaural() && cached_audio.is_none())
        .then(|| job.binaural(&audio, &facing));
    let mut splicer = if walk_audio.is_some() {
        let (specs, total_binaural_frames) = job.binaural_splices();
        splice::BinauralSplicer::open(specs, rate, t.at_rate(t.start, rate), total_binaural_frames)?
    } else {
        None
    };
    offline::walk(job.input(), t, walk_audio, job.pictures(), stop, |event| {
        match event {
            Event::Stereo(pcm) => {
                let pcm = match &mut splicer {
                    Some(s) => s.apply(pcm)?,
                    None => pcm,
                };
                writer.audio(pcm)?;
            }
            Event::Picture(i, frame) => {
                if let Some(cached) = &mut cached_audio {
                    let target = t.at_rate(t.sample(i + 1).saturating_sub(t.start), rate);
                    cached.pump_to(target, &mut writer)?;
                }
                renderer.send(&job.composition(i, frame), |pixels| writer.video(pixels))?;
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
    renderer.finish(|pixels| writer.video(pixels))?;
    writer.finish()?;
    offline::check_cancel(stop)?;
    // Both the GPAC scratch file and its result live beside the destination.
    // Keep the original transaction intact until the extra track is verified.
    let mux_dir;
    let file = if job.settings.audio_mode.original() {
        progress("Muxing original audio", total, Instant::now());
        mux_dir = tempfile::Builder::new()
            .prefix(".spatial-mux-")
            .tempdir_in(parent)
            .map_err(|e| e.to_string())?;
        let result = tempfile::Builder::new()
            .suffix(if job.settings.prores { ".mov" } else { ".mp4" })
            .tempfile_in(mux_dir.path())
            .map_err(|e| e.to_string())?
            .into_temp_path();
        let muxed = original::mux(job, &file, &result, stop);
        offline::check_cancel(stop)?;
        muxed?;
        result
    } else {
        file
    };
    if job.replace {
        file.persist(&job.output)
    } else {
        file.persist_noclobber(&job.output)
    }
    .map_err(|e| format!("Save {}: {e}", job.output.display()))?;
    progress("Complete", total, epoch);
    Ok(())
}

#[cfg(feature = "master-export")]
fn save_snapshot(dest: &Path, [width, height]: [u32; 2], bytes: &[u8]) -> Result<(), String> {
    let img = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width, height, bytes)
        .ok_or("Invalid RGBA8 snapshot buffer dimensions")?;
    let parent = dest.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Save {}: {e}", dest.display()))?;
    img.write_to(file.as_file_mut(), image::ImageFormat::Png)
        .map_err(|e| format!("Save {}: {e}", dest.display()))?;
    // Another process may have created the target since the batch was checked.
    file.persist_noclobber(dest)
        .map_err(|e| format!("Save {}: {e}", dest.display()))?;
    Ok(())
}

#[cfg(feature = "master-export")]
pub fn snapshots(
    job: &Request,
    targets: &[(u64, PathBuf)],
    stop: &Arc<AtomicBool>,
) -> Result<Vec<PathBuf>, String> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let t = job.timeline;
    if t.rate == 0 || t.fps == 0 || t.end <= t.start {
        return Err("Choose a nonempty time range".into());
    }
    let mut renderer = Frames::new(job.gpu.clone(), &job.settings, FrameOutput::Rgba8)?;
    let mut written = Vec::with_capacity(targets.len());
    let mut save = |bytes: &[u8]| -> Result<(), String> {
        let (_, dest) = targets
            .get(written.len())
            .ok_or("Snapshot readback exceeded requested target count")?;
        save_snapshot(dest, job.settings.size, bytes)?;
        written.push(dest.clone());
        Ok(())
    };
    let mut next = 0usize;
    offline::walk(job.input(), t, None, job.pictures(), stop, |event| {
        if let Event::Picture(i, frame) = event {
            while next < targets.len() && targets[next].0 == i {
                renderer.send(&job.composition(i, frame), &mut save)?;
                next += 1;
            }
        }
        Ok(())
    })?;
    renderer.finish(&mut save)?;
    if written.len() != targets.len() {
        return Err(format!(
            "Rendered {} of {} requested snapshots",
            written.len(),
            targets.len()
        ));
    }
    Ok(written)
}

/// Replace all audio tracks on an existing exported MP4/MOV without re-encoding
/// track 1 video (preserving HEVC / Dolby Vision 8.4 RPU / `ProRes` verbatim).
#[allow(
    dead_code,
    reason = "used by lossless video-copy audio remux workflows and tests"
)]
pub struct RemuxAudioRequest {
    pub source: ExportSource,
    pub video: PathBuf,
    pub timeline: Timeline,
    pub full_length: Option<u64>,
    #[cfg(not(feature = "master-export"))]
    pub stage: Stage,
    #[cfg(feature = "master-export")]
    program: project::AudioProgram,
    pub settings: Config,
    pub audio: OutputSettings,
    pub output: PathBuf,
    pub replace: bool,
}

impl RemuxAudioRequest {
    fn input(&self) -> offline::Input<'_> {
        match &self.source {
            ExportSource::Playback(source) => source.into(),
            #[cfg(feature = "master-export")]
            ExportSource::Master { path, .. } => offline::Input::Master(path),
        }
    }

    #[cfg(feature = "master-export")]
    fn facing(&self, sample: u64) -> [f32; 3] {
        self.program.facing(sample)
    }

    #[cfg(not(feature = "master-export"))]
    #[allow(
        dead_code,
        clippy::cast_precision_loss,
        reason = "camera animation uses display time in seconds"
    )]
    fn facing(&self, sample: u64) -> [f32; 3] {
        let t = self.timeline;
        let seconds = sample.saturating_sub(t.start) as f64 / f64::from(t.rate);
        self.settings
            .camera(self.stage.camera, seconds, t.motion_duration())
            .listener_pose()
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    fn binaural<'a>(
        &self,
        settings: &'a OutputSettings,
        facing: &'a dyn Fn(u64) -> [f32; 3],
    ) -> offline::Binaural<'a> {
        #[cfg(not(feature = "master-export"))]
        let track = self.stage.listener_visible(&self.settings);
        #[cfg(feature = "master-export")]
        let track = self.settings.audio_mode.binaural();
        offline::Binaural {
            settings,
            facing: track.then_some(facing),
        }
    }

    fn binaural_splices(&self) -> (&[splice::BinauralSpliceSpec], u64) {
        #[cfg(feature = "master-export")]
        {
            self.program.binaural_splices()
        }
        #[cfg(not(feature = "master-export"))]
        {
            (&[], self.timeline.end)
        }
    }
}

#[allow(
    dead_code,
    clippy::too_many_lines,
    reason = "one file transaction owns audio rendering, encoding and video-copy remux"
)]
pub fn remux_audio(
    job: &RemuxAudioRequest,
    stop: &Arc<AtomicBool>,
    mut report: impl FnMut(Progress),
) -> Result<(), String> {
    let t = job.timeline;
    if t.rate == 0 || t.fps == 0 || t.end <= t.start {
        return Err("Choose a nonempty time range".into());
    }
    if !job.video.is_file() {
        return Err(format!("Video source not found: {}", job.video.display()));
    }
    if let Ok(dest) = job.output.canonicalize() {
        if job.video.canonicalize().ok() == Some(dest.clone()) {
            return Err("Choose a destination different from the input video file".into());
        }
        if let Some(src) = job.source.path()
            && src.canonicalize().ok() == Some(dest)
        {
            return Err("Choose a destination different from the source file".into());
        }
    }
    offline::check_cancel(stop)?;
    if job.settings.audio_mode.original() {
        original::validate(&job.source, t, job.full_length)?;
    }
    if job.settings.audio_mode != config::AudioMode::VideoOnly {
        macindecode_video_export::remux::check_video(&job.video, t.end - t.start, t.rate)?;
    }
    let mut audio = job.audio.clone();
    audio.mode = SpatialBackendKind::SafBinaural;
    audio.headphones.bypassed = !job.settings.headphones;
    let rate =
        if job.settings.audio_mode.binaural() && audio.room_selected() && !audio.room.is_empty() {
            crate::room_package::RoomGeometry::read(Path::new(&audio.room))?.sample_rate
        } else {
            48_000
        };
    let total = t.frame_count();
    let epoch = Instant::now();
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
    let mux_dir = tempfile::Builder::new()
        .prefix(".spatial-mux-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let suffix = if job.settings.prores { ".mov" } else { ".mp4" };
    let binaural_file = if job.settings.audio_mode.binaural() {
        let (specs, total_binaural_frames) = job.binaural_splices();
        let (gain, cached_audio) = if job.settings.normalize {
            analysis::measure_audio_only(
                job,
                &audio,
                rate,
                || tempfile::tempfile_in(parent).ok(),
                stop,
                |stage, frames| progress(stage, frames, epoch),
            )?
        } else {
            (None, None)
        };
        offline::check_cancel(stop)?;
        let audio_tmp = tempfile::Builder::new()
            .prefix(".spatial-binaural-")
            .suffix(suffix)
            .tempfile_in(mux_dir.path())
            .map_err(|e| e.to_string())?
            .into_temp_path();
        let encoder_cfg = job.settings.encoder(rate);
        let mut writer = macindecode_video_export::AudioWriter::open(
            &audio_tmp,
            job.settings.prores,
            encoder_cfg.audio,
            rate,
            job.settings.fps,
        )?;
        let render_epoch = Instant::now();
        progress("Rendering binaural audio", 0, render_epoch);
        if let Some(mut cached) = cached_audio {
            cached.pump_all_audio(gain, &mut writer)?;
        } else {
            let facing = |sample| job.facing(sample);
            let mut splicer = splice::BinauralSplicer::open(
                specs,
                rate,
                t.at_rate(t.start, rate),
                total_binaural_frames,
            )?;
            let mut scaled = Vec::new();
            let mut last = Instant::now();
            offline::walk(
                job.input(),
                t,
                Some(job.binaural(&audio, &facing)),
                offline::Pictures::Off,
                stop,
                |event| {
                    match event {
                        Event::Stereo(pcm) => {
                            let pcm = match &mut splicer {
                                Some(s) => s.apply(pcm)?,
                                None => pcm,
                            };
                            if let Some(g) = gain {
                                scaled.clear();
                                scaled.extend(pcm.iter().map(|&s| s * g));
                                writer.audio(&scaled)?;
                            } else {
                                writer.audio(pcm)?;
                            }
                        }
                        Event::Position(pos) if last.elapsed().as_millis() >= 100 => {
                            let done = u64::try_from(
                                u128::from(total) * u128::from(pos.saturating_sub(t.start))
                                    / u128::from(t.end - t.start),
                            )
                            .expect("bounded clip position");
                            progress("Rendering binaural audio", done, render_epoch);
                            last = Instant::now();
                        }
                        Event::Picture(..) | Event::Position(_) => {}
                    }
                    Ok(())
                },
            )?;
        }
        writer.finish()?;
        Some(audio_tmp)
    } else {
        None
    };
    offline::check_cancel(stop)?;
    progress("Muxing replaced audio", total, Instant::now());
    let result = tempfile::TempPath::try_from_path(mux_dir.path().join(format!("result{suffix}")))
        .map_err(|e| e.to_string())?;
    original::replace_audio(
        job.source.original(),
        t,
        &job.settings,
        &job.video,
        binaural_file.as_deref(),
        &result,
        stop,
    )?;
    offline::check_cancel(stop)?;
    if job.replace {
        result.persist(&job.output)
    } else {
        result.persist_noclobber(&job.output)
    }
    .map_err(|e| format!("Save {}: {e}", job.output.display()))?;
    progress("Complete", total, epoch);
    Ok(())
}

#[cfg(test)]
mod tests;
