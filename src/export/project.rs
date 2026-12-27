//! File-driven, device-independent video export. The project owns the
//! timeline and resolves all paths before the first frame is rendered.
mod camera;
mod input;
mod model;
mod scene;
mod settings;
mod timeline;
mod validate;

/// Only the source-clock controls and splices are needed to replace audio.
pub(super) struct AudioProgram {
    controls: timeline::Controls,
    binaural_splices: Vec<super::splice::BinauralSpliceSpec>,
    binaural_total_frames: u64,
}

impl AudioProgram {
    pub(super) fn facing(&self, sample: u64) -> [f32; 3] {
        self.controls.facing(sample)
    }

    pub(super) fn binaural_splices(&self) -> (&[super::splice::BinauralSpliceSpec], u64) {
        (&self.binaural_splices, self.binaural_total_frames)
    }
}

pub(crate) struct Program {
    camera: camera::CameraPath,
    scene: scene::ScenePath,
    controls: timeline::Controls,
    binaural_splices: Vec<super::splice::BinauralSpliceSpec>,
    binaural_total_frames: u64,
}

impl Program {
    pub(super) fn room(&self, sample: u64) -> f32 {
        self.scene.room(sample)
    }
    pub(super) fn stages(&self, sample: u64) -> crate::scene3d::switch::Stages {
        self.scene.stages(sample)
    }
    pub(super) fn display(
        &self,
        sample: u64,
    ) -> (
        crate::lyrics::Style,
        crate::lyrics::layout::Pose,
        crate::lyrics::layout::ArtMix,
    ) {
        self.scene.display(sample)
    }
    pub(super) fn subtitles_shown(&self, sample: u64) -> f32 {
        self.scene.subtitles_shown(sample)
    }
    pub(super) fn subtitles_style(&self) -> crate::lyrics::Style {
        self.scene.subtitles_style()
    }
    pub(super) fn subtitles_offset(&self) -> i32 {
        self.scene.subtitles_offset()
    }
    pub(super) fn camera(&self, sample: u64) -> Camera {
        self.camera.value(sample)
    }
    pub(super) fn head(&self, sample: u64) -> crate::head_tracking::Quaternion {
        crate::head_tracking::Quaternion::from_euler(self.controls.head(sample))
    }
    pub(super) fn facing(&self, sample: u64) -> [f32; 3] {
        self.controls.facing(sample)
    }
    pub(super) fn follow(&self, sample: u64) -> f32 {
        self.controls.follow(sample)
    }
    pub(super) fn binaural_splices(&self) -> (&[super::splice::BinauralSpliceSpec], u64) {
        (&self.binaural_splices, self.binaural_total_frames)
    }
    pub(super) fn labels(&self, sample: u64) -> bool {
        self.controls.labels.value(sample)
    }
    pub(super) fn trails(&self, sample: u64) -> bool {
        self.controls.trails.value(sample)
    }
}

use super::Config;
use crate::{backend::OutputSettings, preferences, scene3d::camera::Camera};
use model::{Cue, Output, Palette, Project, Scene, Source, SourceKind};
use std::{fs, io::Read as _, path::Path};

const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug)]
struct Resolved {
    source: Source,
    kind: SourceKind,
    output: Output,
    video: Config,
    audio: OutputSettings,
    binaural_splices: Vec<model::BinauralSplice>,
    camera: Camera,
    scene: Scene,
    cues: Vec<Cue>,
}

fn parse_file(file: &Path) -> Result<Project, String> {
    let mut buf = Vec::new();
    fs::File::open(file)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut buf))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    if buf.len() as u64 > MAX_BYTES {
        return Err(format!("{}: project exceeds 16 MiB", file.display()));
    }
    let mut de = serde_json::Deserializer::from_slice(&buf);
    let project: Project = serde_path_to_error::deserialize(&mut de)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    de.end().map_err(|e| format!("{}: {e}", file.display()))?;
    if project.version != 1 {
        return Err(format!("version: expected 1, found {}", project.version));
    }
    Ok(project)
}

fn resolve_paths(
    root: &Path,
    source: &mut Source,
    output: &mut Output,
    allow_existing_output: bool,
) -> Result<SourceKind, String> {
    source.path = settings::input(root, &source.path, "source.path")?;
    let kind = source.kind.unwrap_or_else(|| {
        if source
            .path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|ext| {
                ["wav", "bwf", "rf64", "bw64"]
                    .iter()
                    .any(|x| ext.eq_ignore_ascii_case(x))
            })
        {
            SourceKind::Adm
        } else {
            SourceKind::Media
        }
    });
    output.path = settings::path(root, &output.path, "output.path")?;
    if !allow_existing_output {
        if output.path.try_exists().map_err(|e| e.to_string())? {
            return Err(format!(
                "output.path: file already exists: {}",
                output.path.display()
            ));
        }
        if let Some(parent) = output
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            && !parent.is_dir()
        {
            return Err(format!(
                "output.path: directory does not exist: {}",
                parent.display()
            ));
        }
    }
    if let Some(end) = output.end
        && output.start.unwrap_or(model::Time(0)) >= end
    {
        return Err("output.end: must be later than output.start".into());
    }
    Ok(kind)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Render,
    Snapshot,
    Remux { override_output: bool },
}

fn resolve(file: &Path) -> Result<Resolved, String> {
    resolve_for(file, Purpose::Render)
}

fn resolve_for(file: &Path, purpose: Purpose) -> Result<Resolved, String> {
    let allow_existing_output = matches!(
        purpose,
        Purpose::Snapshot
            | Purpose::Remux {
                override_output: true
            }
    );
    let audio_only = matches!(purpose, Purpose::Remux { .. });
    let Project {
        inherit,
        mut source,
        mut output,
        video,
        audio,
        scene,
        timeline,
        ..
    } = parse_file(file)?;
    let root = file.parent().unwrap_or(Path::new("."));
    validate::timeline(&timeline)?;
    let prefs = if let Some(path) = &inherit {
        preferences::read_document(&settings::input(root, path, "inherit")?)
            .map_err(|e| format!("inherit: {e}"))?
    } else {
        preferences::AppPreferences::default()
    };
    let kind = resolve_paths(root, &mut source, &mut output, allow_existing_output)?;
    let clip = output.start.is_some() || output.end.is_some();
    let mut config = prefs.video_export;
    let mut sound = prefs.output;
    let mut camera = Camera::from_state(config.base_camera.unwrap_or(prefs.camera));
    let mut video = video.unwrap_or_default();
    if audio_only {
        video = model::Video {
            fps: video.fps,
            ..Default::default()
        };
    }
    settings::video(&mut config, &output.path, video)?;
    let binaural_splices = settings::audio(
        root,
        &mut config,
        &mut sound,
        audio.unwrap_or_default(),
        clip,
    )?;
    if kind == SourceKind::Adm {
        if audio_only && !config.audio_mode.original() {
            source.companion = None;
        } else if let Some(path) = &mut source.companion {
            *path = settings::input(root, path, "source.companion")?;
        }
        if config.audio_mode.original() && source.companion.is_none() {
            return Err(
                "source.companion: ADM original or dual audio requires a matching spatial track"
                    .into(),
            );
        }
        // Defaults for dense scenes must not overwrite a settings document.
        if inherit.is_none() {
            config.meters = false;
            config.db = false;
            config.plan = false;
            config.lyrics.fade = false;
        }
    } else if source.companion.is_some() {
        return Err("source.companion: only ADM uses a separate original track".into());
    }
    let scene = scene.unwrap_or_default();
    if !audio_only {
        if kind != SourceKind::Adm
            && matches!(scene.palette, Some(Palette::Amber | Palette::Compact))
        {
            return Err("scene.palette: compact and amber require ADM object names".into());
        }
        resolve_visuals(
            root,
            &mut source,
            &scene,
            &timeline,
            &mut config,
            &mut camera,
        )?;
    }
    Ok(Resolved {
        source,
        kind,
        output,
        video: config,
        audio: sound,
        binaural_splices,
        camera,
        scene,
        cues: timeline,
    })
}

fn resolve_visuals(
    root: &Path,
    source: &mut Source,
    scene: &Scene,
    timeline: &[Cue],
    config: &mut Config,
    camera: &mut Camera,
) -> Result<(), String> {
    for (name, path) in [
        ("source.cover", &mut source.cover),
        ("source.lyrics", &mut source.lyrics),
        ("source.subtitles", &mut source.subtitles),
    ] {
        if let Some(path) = path {
            *path = settings::input(root, path, name)?;
        }
    }
    if source.subtitles.is_none()
        && (scene.subtitles == Some(true)
            || timeline
                .iter()
                .any(|c| c.scene.is_some_and(|s| s.subtitles == Some(true))))
    {
        return Err("source.subtitles: scene.subtitles requires a subtitle file".into());
    }
    if scene.lyrics.is_none() {
        if source.subtitles.is_some()
            && source.lyrics.is_some()
            && matches!(
                config.lyrics.mode,
                crate::lyrics::Mode::Off | crate::lyrics::Mode::Subtitles
            )
        {
            config.lyrics.mode = crate::lyrics::Mode::Screen;
        } else if (source.lyrics.is_some() || scene.cover == Some(model::Cover::Wall))
            && config.lyrics.mode == crate::lyrics::Mode::Off
        {
            config.lyrics.mode = crate::lyrics::Mode::Subtitles;
        }
    }
    if scene.fit_margin.is_some_and(|m| !(1.0..=1.5).contains(&m)) {
        return Err("scene.fit_margin: expected 1.0..1.5".into());
    }
    settings::scene(config, camera, scene);
    config.lyric_offset = source.lyrics_offset_ms.unwrap_or(0);
    Ok(())
}

fn audio_warnings(job: &Resolved) -> Vec<String> {
    let mut out = Vec::new();
    if job.video.audio_mode == super::config::AudioMode::Dual
        && !job.video.prores
        && job.video.mp4_audio == super::config::Sound::Flac
        && job.video.first_audio == super::config::AudioTrack::Original
    {
        out.push(
            "audio.first is \"original\" with a dual FLAC binaural track; many streaming platforms inspect only stream 0:a:0 for stereo/Hi-Res and ignore stream 0:a:1. Set \"first\": \"binaural\" to put 24-bit FLAC first."
                .into(),
        );
    }
    out
}

fn warnings(job: &Resolved, program: &Program, rate: u32, frames: u64) -> Vec<String> {
    let mut out = audio_warnings(job);
    let step = u64::from(rate / 2).max(1);
    let mut exterior_follow_ticks = 0u32;
    let mut sample = 0u64;
    while sample < frames {
        if program.camera(sample).entered() <= 0.001 && program.follow(sample) > 0.01 {
            exterior_follow_ticks += 1;
            if exterior_follow_ticks >= 2 {
                out.push(
                    "timeline enables binaural.follow > 0 during an exterior view; head motion is subtle from afar and rotates the exterior soundstage. Prefer enabling binaural.follow only during listener (POV) segments."
                        .into(),
                );
                break;
            }
        } else {
            exterior_follow_ticks = 0;
        }
        sample = sample.saturating_add(step);
    }
    out
}

const USAGE: &str = "Usage: --export-project PROJECT.json | --check-project PROJECT.json | --snapshot-project PROJECT.json [--at MM:SS[,...]] --out-dir DIR | --remux-audio PROJECT.json --video EXISTING.mp4 [--output OUT.mp4] | --project-schema";

struct SnapshotArgs {
    project: std::path::PathBuf,
    out_dir: std::path::PathBuf,
    times: Vec<model::Time>,
}

fn parse_snapshot_args(args: &[std::ffi::OsString]) -> Result<SnapshotArgs, String> {
    let Some(project) = args.first() else {
        return Err(USAGE.into());
    };
    let mut out_dir = None;
    let mut times = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].to_str() {
            Some("--out-dir") => {
                let value = args
                    .get(i + 1)
                    .ok_or("--out-dir requires a directory path")?;
                out_dir = Some(std::path::PathBuf::from(value));
                i += 2;
            }
            Some("--at") => {
                let value = args
                    .get(i + 1)
                    .and_then(|v| v.to_str())
                    .ok_or("--at requires one or more MM:SS[.sss] timestamps")?;
                for token in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    times.push(
                        model::Time::parse(token).map_err(|e| format!("--at ({token}): {e}"))?,
                    );
                }
                i += 2;
            }
            _ => return Err(USAGE.into()),
        }
    }
    let out_dir = out_dir.ok_or("--snapshot-project requires --out-dir DIR")?;
    Ok(SnapshotArgs {
        project: std::path::PathBuf::from(project),
        out_dir,
        times,
    })
}

type SnapshotPlan = (
    Vec<(u64, std::path::PathBuf)>,
    crate::backend::offline::Timeline,
);

fn snapshot_targets(
    times: &[model::Time],
    rate: u32,
    fps: u32,
    source_frames: u64,
    out_dir: &Path,
) -> Result<SnapshotPlan, String> {
    if times.is_empty() {
        return Err("snapshot: no timestamps to render".into());
    }
    if rate == 0 || fps == 0 || source_frames == 0 {
        return Err("snapshot: invalid source or video clock".into());
    }
    let mut timeline = crate::backend::offline::Timeline {
        start: 0,
        end: source_frames,
        rate,
        fps,
    };
    let last = timeline.frame_count() - 1;
    let mut entries = Vec::with_capacity(times.len());
    for (idx, &t) in times.iter().enumerate() {
        let sample = t.sample(rate);
        if sample >= source_frames {
            return Err(format!(
                "--at[{}]: timestamp {} ms exceeds source length ({} samples @ {} Hz)",
                idx, t.0, source_frames, rate
            ));
        }
        // The first frame on or after the cue includes an instantaneous cut.
        // A timestamp inside the final frame has no later frame to sample.
        let frame = timeline.at_rate(sample, fps).min(last);
        let total_secs = t.0 / 1000;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        let ms = t.0 % 1000;
        let name = format!("snapshot_{idx:02}_{mins:02}m{secs:02}s{ms:03}.png");
        let dest = out_dir.join(name);
        // Reject the whole batch before starting the GPU, including a target
        // that aliases an input or is a dangling symlink.
        match dest.symlink_metadata() {
            Ok(_) => return Err(format!("Snapshot already exists: {}", dest.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Check {}: {e}", dest.display())),
        }
        entries.push((frame, dest));
    }
    entries.sort_by_key(|(frame, _)| *frame);
    let max_frame = entries.last().map_or(0, |(f, _)| *f);
    timeline.end = timeline.sample(max_frame) + 1;
    Ok((entries, timeline))
}

fn run_snapshots(args: &[std::ffi::OsString]) -> Result<(), String> {
    let parsed = parse_snapshot_args(args)?;
    let job = resolve_for(&parsed.project, Purpose::Snapshot)?;
    let prepared = input::prepare(&job)?;
    if let Some(program) = &prepared.stage.program {
        for warning in warnings(
            &job,
            program,
            prepared.timeline.rate,
            prepared.source_frames,
        ) {
            eprintln!("Warning: {warning}");
        }
    }
    let times = if parsed.times.is_empty() {
        let mut defaults = vec![model::Time(0)];
        for cue in &job.cues {
            if defaults.last() != Some(&cue.at) {
                defaults.push(cue.at);
            }
        }
        defaults
    } else {
        parsed.times
    };
    fs::create_dir_all(&parsed.out_dir)
        .map_err(|e| format!("--out-dir ({}): {e}", parsed.out_dir.display()))?;
    let (targets, timeline) = snapshot_targets(
        &times,
        prepared.timeline.rate,
        job.video.fps,
        prepared.source_frames,
        &parsed.out_dir,
    )?;
    let gpu = super::Gpu::headless()?;
    if !gpu.supports(job.video.samples) {
        return Err(format!(
            "video.samples: GPU does not support {}x MSAA",
            job.video.samples
        ));
    }
    let request = super::Request {
        source: prepared.source,
        stage: prepared.stage,
        timeline,
        full_length: None,
        settings: job.video,
        audio: job.audio,
        output: job.output.path,
        replace: false,
        gpu,
    };
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let written = super::snapshots(&request, &targets, &stop)?;
    for path in written {
        println!("{}", path.display());
    }
    Ok(())
}

struct RemuxAudioArgs {
    project: std::path::PathBuf,
    video: std::path::PathBuf,
    output: Option<std::path::PathBuf>,
}

fn parse_remux_audio_args(args: &[std::ffi::OsString]) -> Result<RemuxAudioArgs, String> {
    let Some(project) = args.first() else {
        return Err(USAGE.into());
    };
    let mut video = None;
    let mut output = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].to_str() {
            Some("--video") => {
                let value = args.get(i + 1).ok_or("--video requires a file path")?;
                video = Some(std::path::PathBuf::from(value));
                i += 2;
            }
            Some("--output") => {
                let value = args.get(i + 1).ok_or("--output requires a file path")?;
                output = Some(std::path::PathBuf::from(value));
                i += 2;
            }
            _ => return Err(USAGE.into()),
        }
    }
    let video = video.ok_or("--remux-audio requires --video EXISTING.mp4|mov")?;
    Ok(RemuxAudioArgs {
        project: std::path::PathBuf::from(project),
        video,
        output,
    })
}

fn container_ext(path: &Path) -> Result<&'static str, String> {
    match path.extension().and_then(|x| x.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("mp4") => Ok("mp4"),
        Some(ext) if ext.eq_ignore_ascii_case("mov") => Ok("mov"),
        _ => Err(format!(
            "{}: expected .mp4 or .mov container",
            path.display()
        )),
    }
}

fn run_remux_audio(args: &[std::ffi::OsString]) -> Result<(), String> {
    let parsed = parse_remux_audio_args(args)?;
    let video_ext = container_ext(&parsed.video)?;
    if !parsed.video.is_file() {
        return Err(format!("--video not found: {}", parsed.video.display()));
    }
    let mut job = resolve_for(
        &parsed.project,
        Purpose::Remux {
            override_output: parsed.output.is_some(),
        },
    )?;
    if let Some(override_out) = parsed.output {
        let out_ext = container_ext(&override_out)?;
        if out_ext != video_ext {
            return Err(format!(
                "--output (.{out_ext}) must match --video container (.{video_ext})"
            ));
        }
        if override_out.try_exists().map_err(|e| e.to_string())? {
            return Err(format!("Output already exists: {}", override_out.display()));
        }
        let parent = override_out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if !parent.is_dir() {
            return Err(format!(
                "--output: directory does not exist ({})",
                parent.display()
            ));
        }
        job.output.path = override_out;
    } else {
        let out_ext = container_ext(&job.output.path)?;
        if out_ext != video_ext {
            return Err(format!(
                "output.path (.{out_ext}) must match --video container (.{video_ext})"
            ));
        }
    }
    if job.video.prores != (video_ext == "mov") {
        return Err(format!(
            "--video container (.{video_ext}) does not match project container"
        ));
    }
    let prepared = input::prepare_audio(&job)?;
    eprintln!(
        "Remux audio: {:?}, {} -> {} ({:?}, copy video {})",
        job.kind,
        job.source.path.display(),
        job.output.path.display(),
        job.video.audio_mode,
        parsed.video.display()
    );
    for warning in audio_warnings(&job) {
        eprintln!("Warning: {warning}");
    }
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut last = None;
    super::remux_audio(
        &super::RemuxAudioRequest {
            source: prepared.source,
            video: parsed.video,
            timeline: prepared.timeline,
            full_length: prepared.full_length,
            program: prepared.program,
            settings: job.video,
            audio: job.audio,
            output: job.output.path,
            replace: false,
        },
        &stop,
        |progress| {
            let bucket = (
                progress.stage.clone(),
                progress.frames * 20 / progress.total.max(1),
            );
            if last.as_ref() != Some(&bucket) {
                eprintln!(
                    "{} {}/{} ({:.1}s)",
                    progress.stage, progress.frames, progress.total, progress.elapsed
                );
                last = Some(bucket);
            }
        },
    )
}

pub fn command() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().and_then(|s| s.to_str()) == Some("--snapshot-project") {
        return run_snapshots(&args[1..]);
    }
    if args.first().and_then(|s| s.to_str()) == Some("--remux-audio") {
        return run_remux_audio(&args[1..]);
    }
    match args.as_slice() {
        [key] if key == "--project-schema" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&model::schema()).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        [key, file] if key == "--check-project" || key == "--export-project" => {
            let job = resolve(Path::new(file))?;
            let prepared = input::prepare(&job)?;
            eprintln!(
                "Project: {:?}, {:?} @ {} fps, {} video frames, {:?}, {} events -> {}",
                job.kind,
                job.video.size,
                job.video.fps,
                prepared.timeline.frame_count(),
                job.video.audio_mode,
                job.cues.len(),
                job.output.path.display()
            );
            if let Some(program) = &prepared.stage.program {
                for warning in warnings(
                    &job,
                    program,
                    prepared.timeline.rate,
                    prepared.source_frames,
                ) {
                    eprintln!("Warning: {warning}");
                }
            }
            if key == "--check-project" {
                return Ok(());
            }
            let gpu = super::Gpu::headless()?;
            if !gpu.supports(job.video.samples) {
                return Err(format!(
                    "video.samples: GPU does not support {}x MSAA",
                    job.video.samples
                ));
            }
            super::master::run_job(&super::Request {
                source: prepared.source,
                stage: prepared.stage,
                timeline: prepared.timeline,
                full_length: prepared.full_length,
                settings: job.video,
                audio: job.audio,
                output: job.output.path,
                replace: false,
                gpu,
            })
        }
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
pub(super) mod tests;
