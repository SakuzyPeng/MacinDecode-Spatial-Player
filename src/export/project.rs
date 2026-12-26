//! File-driven, device-independent video export. The project owns the
//! timeline and resolves all paths before the first frame is rendered.
mod camera;
mod input;
mod model;
mod scene;
mod settings;
mod timeline;
mod validate;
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
) -> Result<SourceKind, String> {
    source.path = settings::input(root, &source.path, "source.path")?;
    for (name, path) in [
        ("source.cover", &mut source.cover),
        ("source.lyrics", &mut source.lyrics),
        ("source.subtitles", &mut source.subtitles),
        ("source.companion", &mut source.companion),
    ] {
        if let Some(path) = path {
            *path = settings::input(root, path, name)?;
        }
    }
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
    if let Some(end) = output.end
        && output.start.unwrap_or(model::Time(0)) >= end
    {
        return Err("output.end: must be later than output.start".into());
    }
    Ok(kind)
}

fn resolve(file: &Path) -> Result<Resolved, String> {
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
    let kind = resolve_paths(root, &mut source, &mut output)?;
    let clip = output.start.is_some() || output.end.is_some();
    let mut config = prefs.video_export;
    let mut sound = prefs.output;
    let mut camera = Camera::from_state(config.base_camera.unwrap_or(prefs.camera));
    let scene = scene.unwrap_or_default();
    settings::video(&mut config, &output.path, video.unwrap_or_default())?;
    let binaural_splices = settings::audio(
        root,
        &mut config,
        &mut sound,
        audio.unwrap_or_default(),
        clip,
    )?;
    if kind == SourceKind::Adm {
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
    } else {
        if source.companion.is_some() {
            return Err("source.companion: only ADM uses a separate original track".into());
        }
        if matches!(scene.palette, Some(Palette::Amber | Palette::Compact)) {
            return Err("scene.palette: compact and amber require ADM object names".into());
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
    settings::scene(&mut config, &mut camera, &scene);
    config.lyric_offset = source.lyrics_offset_ms.unwrap_or(0);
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

fn warnings(job: &Resolved, program: &Program, rate: u32, frames: u64) -> Vec<String> {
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

const USAGE: &str =
    "Usage: --export-project PROJECT.json | --check-project PROJECT.json | --project-schema";

pub fn command() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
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
