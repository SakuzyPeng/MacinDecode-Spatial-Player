//! Map just the explicitly supplied properties onto an export configuration.
//! Legacy preferences are validated by their own reader; bad project values
//! must produce an error rather than being clamped like a saved slider.
use super::model::{
    Audio, AudioMode, BinauralSplice, Codec, Cover, Effect, Layout, Projection, Quality, Readout,
    Renderer, Rolloff, Room, RoomInput, RoomQuality, Scene, Track, Translation, Video,
};
use crate::{
    app::MeterReadout,
    backend::{
        self, BinauralRenderer, ObjectInput, OutputSettings, RoomScale, SpatialBackendKind,
        SpeakerLayout,
    },
    export::config::{self, Config},
    lyrics,
    scene3d::camera::{Camera, ProjectionMode},
};
use std::path::{Path, PathBuf};

pub(super) fn path(root: &Path, value: &Path, key: &str) -> Result<PathBuf, String> {
    if value.as_os_str().is_empty() || value.to_string_lossy().contains('\0') {
        return Err(format!("{key}: expected a nonempty file path"));
    }
    Ok(root.join(value))
}
pub(super) fn input(root: &Path, value: &Path, key: &str) -> Result<PathBuf, String> {
    let file = path(root, value, key)?;
    let meta = file
        .metadata()
        .map_err(|e| format!("{key} ({}): {e}", file.display()))?;
    if !meta.is_file() {
        return Err(format!("{key}: {} is not a file", file.display()));
    }
    Ok(file)
}

pub(super) fn video(c: &mut Config, out: &Path, v: Video) -> Result<(), String> {
    c.prores = match out.extension().and_then(|x| x.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("mov") => true,
        Some(ext) if ext.eq_ignore_ascii_case("mp4") => false,
        _ => return Err("output.path: expected .mp4 (HEVC) or .mov (ProRes)".into()),
    };
    c.size = v.size.unwrap_or(c.size);
    c.fps = v.fps.unwrap_or(c.fps);
    c.peak = v.peak.unwrap_or(c.peak);
    c.samples = v.samples.unwrap_or(c.samples);
    c.hdr = v.hdr.unwrap_or(c.hdr);
    c.software = v.software.unwrap_or(c.software);
    if !config::SIZES.contains(&c.size) {
        return Err(format!("video.size: unsupported resolution {:?}", c.size));
    }
    if ![30, 60, 120].contains(&c.fps) {
        return Err("video.fps: expected 30, 60 or 120".into());
    }
    if ![4, 8].contains(&c.samples) {
        return Err("video.samples: expected 4 or 8".into());
    }
    if ![400, 600, 1000].contains(&c.peak) {
        return Err("video.peak: expected 400, 600 or 1000 nits".into());
    }
    if let Some(q) = v.quality {
        c.quality = match q {
            Quality::Standard => config::Quality::Standard,
            Quality::High => config::Quality::High,
            Quality::Archival => config::Quality::Archival,
        };
    }
    if let Some(l) = v.levels {
        let levels = &mut c.levels;
        for (key, slot, n, range) in [
            ("lyrics", &mut levels.lyrics, l.lyrics, config::PAPER_NITS),
            (
                "artwork",
                &mut levels.artwork,
                l.artwork,
                config::PAPER_NITS,
            ),
            ("stage", &mut levels.stage, l.stage, config::PAPER_NITS),
            ("panel", &mut levels.panel, l.panel, config::PAPER_NITS),
            (
                "sung",
                &mut levels.sung,
                l.sung,
                config::HIGHLIGHT_FLOOR_NITS..=1000,
            ),
            (
                "objects",
                &mut levels.objects,
                l.objects,
                config::HIGHLIGHT_FLOOR_NITS..=1000,
            ),
            (
                "trails",
                &mut levels.trails,
                l.trails,
                config::HIGHLIGHT_FLOOR_NITS..=1000,
            ),
            (
                "tips",
                &mut levels.tips,
                l.tips,
                config::HIGHLIGHT_FLOOR_NITS..=1000,
            ),
        ] {
            if let Some(n) = n {
                if !range.contains(&n) {
                    return Err(format!("video.levels.{key}: expected {range:?} nits"));
                }
                *slot = n;
            }
        }
        levels.linked = l.linked.unwrap_or(levels.linked);
        if let Some(rolloff) = l.rolloff {
            levels.rolloff = match rolloff {
                Rolloff::Hue => config::Rolloff::Hue,
                Rolloff::Luminance => config::Rolloff::Luminance,
            };
        }
    }
    Ok(())
}

fn track(t: Track) -> config::AudioTrack {
    match t {
        Track::Original => config::AudioTrack::Original,
        Track::Binaural => config::AudioTrack::Binaural,
    }
}
fn resource(root: &Path, file: &Path, key: &str) -> Result<String, String> {
    input(root, file, key)?
        .into_os_string()
        .into_string()
        .map_err(|_| format!("{key}: expected a UTF-8 path"))
}
fn room(root: &Path, s: &mut OutputSettings, r: Room) -> Result<(), String> {
    if let Some(file) = r.manifest {
        s.room = resource(root, &file, "audio.room.manifest")?;
    }
    if let Some(file) = r.hrir {
        s.room_hrir = resource(root, &file, "audio.room.hrir")?;
    }
    if let Some(q) = r.quality {
        s.room_quality = match q {
            RoomQuality::Light => backend::RoomQuality::Light,
            RoomQuality::Realtime => backend::RoomQuality::Realtime,
        };
    }
    for (name, field, db, mute) in [
        (
            "early_db",
            &mut s.room_levels.early,
            r.early_db,
            r.mute_early,
        ),
        ("late_db", &mut s.room_levels.late, r.late_db, r.mute_late),
    ] {
        if let Some(db) = db {
            if !backend::RoomFieldLevel::RANGE.contains(&db) {
                return Err(format!("audio.room.{name}: expected -30..6 dB"));
            }
            field.db = db;
        }
        field.muted = mute.unwrap_or(field.muted);
    }
    if let Some(value) = r.metres_per_unit {
        if !backend::ROOM_METRES_PER_UNIT_RANGE.contains(&value) {
            return Err("audio.room.metres_per_unit: expected 0.01..100".into());
        }
        s.room_scale = RoomScale::Fixed;
        s.room_metres_per_unit = value;
    }
    if let Some(input) = r.input {
        s.room_objects = ObjectInput::Speakers;
        s.room_speakers = match input {
            RoomInput::Direct => {
                s.room_objects = ObjectInput::Direct;
                s.room_speakers
            }
            RoomInput::SevenOneFour => SpeakerLayout::SevenOneFour,
            RoomInput::NineOneSix => SpeakerLayout::NineOneSix,
            RoomInput::TwentyTwoTwo => SpeakerLayout::TwentyTwoTwo,
        };
    }
    if r.metres_per_unit.is_some() && s.room_objects == ObjectInput::Speakers {
        return Err("audio.room.metres_per_unit: virtual speakers require automatic scale".into());
    }
    Ok(())
}

pub(super) fn audio(
    root: &Path,
    c: &mut Config,
    s: &mut OutputSettings,
    a: Audio,
    clip: bool,
) -> Result<Vec<BinauralSplice>, String> {
    s.mode = SpatialBackendKind::SafBinaural;
    if let Some(m) = a.mode {
        c.audio_mode = match m {
            AudioMode::VideoOnly => config::AudioMode::VideoOnly,
            AudioMode::Binaural => config::AudioMode::Binaural,
            AudioMode::Original => config::AudioMode::Original,
            AudioMode::Dual => config::AudioMode::Dual,
        };
    } else if clip && c.audio_mode.original() {
        // A clip may use the complete project's preferences, never its original packets.
        c.audio_mode = config::AudioMode::Binaural;
    }
    if clip && c.audio_mode.original() {
        return Err("audio.mode: a clip supports only video_only or binaural".into());
    }
    c.first_audio = a.first.map_or(c.first_audio, track);
    c.default_audio = a.default.map_or(c.default_audio, track);
    c.alternate_group = a.alternate_group.unwrap_or(c.alternate_group);
    c.normalize = a.normalize.unwrap_or(c.normalize);
    c.headphones = a.headphones.unwrap_or(c.headphones);
    if let Some(codec) = a.codec {
        let dest = if c.prores {
            &mut c.mov_audio
        } else {
            &mut c.mp4_audio
        };
        *dest = match codec {
            Codec::Aac => config::Sound::Aac,
            Codec::Alac => config::Sound::Alac,
            Codec::Flac if !c.prores => config::Sound::Flac,
            Codec::Flac => return Err("audio.codec: FLAC is unavailable for MOV".into()),
        };
    }
    if let Some(r) = a.renderer {
        s.binaural_renderer = match r {
            Renderer::Room => BinauralRenderer::Room,
            Renderer::SafHrtf => BinauralRenderer::SafHrtf,
        };
    }
    if let Some(sofa) = a.sofa {
        s.sofa = resource(root, &sofa, "audio.sofa")?;
    }
    if let Some(r) = a.room {
        if a.renderer == Some(Renderer::SafHrtf) {
            return Err("audio.room: incompatible with saf_hrtf".into());
        }
        s.binaural_renderer = BinauralRenderer::Room;
        room(root, s, r)?;
    }
    if c.audio_mode.binaural() {
        if s.room_selected() {
            for (name, value) in [
                ("audio.room.manifest", &s.room),
                ("audio.room.hrir", &s.room_hrir),
            ] {
                if !value.is_empty() {
                    input(Path::new(""), Path::new(value), name)?;
                }
            }
        } else if !s.sofa.is_empty() {
            input(Path::new(""), Path::new(&s.sofa), "audio.sofa")?;
        }
        if c.headphones {
            if !s.headphones.ready() {
                return Err("audio.headphones: an inherited headphone profile is required".into());
            }
            for file in s.headphones.ears() {
                input(Path::new(""), Path::new(file), "audio.headphones")?;
            }
        }
    }
    let mut splices = Vec::new();
    if let Some(raw_splices) = a.binaural_splices {
        if !raw_splices.is_empty() && !c.audio_mode.binaural() {
            return Err(
                "audio.binaural_splices: requires audio.mode \"binaural\" or \"dual\"".into(),
            );
        }
        for (i, mut splice) in raw_splices.into_iter().enumerate() {
            let key = format!("audio.binaural_splices[{i}]");
            splice.path = input(root, &splice.path, &format!("{key}.path"))?;
            if splice
                .gain_db
                .is_some_and(|db| !(-36.0..=24.0).contains(&db))
            {
                return Err(format!("{key}.gain_db: expected -36..24 dB"));
            }
            if splice
                .fade_ms
                .is_some_and(|ms| !(0.0..=5_000.0).contains(&ms))
            {
                return Err(format!("{key}.fade_ms: expected 0..5000 ms"));
            }
            splices.push(splice);
        }
    }
    Ok(splices)
}

pub(super) fn effect(e: Effect) -> lyrics::Effect {
    match e {
        Effect::Cut => lyrics::Effect::Cut,
        Effect::Type => lyrics::Effect::Type,
        Effect::Slide => lyrics::Effect::Slide,
        Effect::Glitch => lyrics::Effect::Glitch,
        Effect::Dissolve => lyrics::Effect::Dissolve,
        Effect::Wipe => lyrics::Effect::Wipe,
    }
}

pub(super) fn layout(v: Layout) -> lyrics::Mode {
    match v {
        Layout::Off => lyrics::Mode::Off,
        Layout::Subtitles => lyrics::Mode::Subtitles,
        Layout::Screen => lyrics::Mode::Screen,
        Layout::Wall => lyrics::Mode::Wall,
        Layout::Page => lyrics::Mode::Page,
    }
}
pub(super) fn placement(style: &mut lyrics::Style, value: Cover) {
    style.cover = !matches!(value, Cover::Off | Cover::Badge);
    style.page_cover = Some(style.cover);
    style.wall_cover = matches!(value, Cover::Wall | Cover::Layout);
    style.screen_cover = matches!(value, Cover::Screen | Cover::Layout);
    match value {
        Cover::Wall => style.mode = lyrics::Mode::Subtitles,
        Cover::Screen => style.mode = lyrics::Mode::Screen,
        _ => {}
    }
}

pub(super) fn scene(c: &mut Config, base: &mut Camera, v: &Scene) {
    c.room = v.room.unwrap_or(c.room);
    c.labels = v.labels.unwrap_or(c.labels);
    c.trails = v.trails.unwrap_or(c.trails);
    c.db = v.db.unwrap_or(c.db);
    c.meters = v.meters.unwrap_or(c.meters);
    c.hud = v.hud.unwrap_or(c.hud);
    c.plan = v.plan.unwrap_or(c.plan);
    c.lyrics.fade = v.fade_for_lyrics.unwrap_or(c.lyrics.fade);
    c.lyrics.hide_objects = v.hide_objects.unwrap_or(c.lyrics.hide_objects);
    c.lyrics.karaoke = v.karaoke.unwrap_or(c.lyrics.karaoke);
    c.lyrics.pixel = v.pixel.unwrap_or(c.lyrics.pixel);
    c.lyrics.dark_screen = v.dark_screen.unwrap_or(c.lyrics.dark_screen);
    if let Some(m) = v.readout {
        c.readout = match m {
            Readout::Fast => MeterReadout::Fast,
            Readout::Momentary => MeterReadout::Momentary,
        };
    }
    if let Some(value) = v.cover {
        c.cover_badge = value == Cover::Badge;
        placement(&mut c.lyrics, value);
    }
    if let Some(m) = v.lyrics {
        c.lyrics.mode = layout(m);
    }
    if let Some(t) = v.translation {
        c.lyrics.translation = match t {
            Translation::All => lyrics::Translation::All,
            Translation::Current => lyrics::Translation::Current,
            Translation::None => lyrics::Translation::None,
            Translation::Only => lyrics::Translation::Only,
        };
    }
    if let Some(e) = v.effect {
        c.lyrics.effect = effect(e);
    }
    if let Some(projection) = v.projection {
        let mode = match projection {
            Projection::Orthographic => ProjectionMode::Orthographic,
            Projection::Perspective => ProjectionMode::Perspective,
        };
        if base.projection_mode() != mode {
            base.toggle_projection();
        }
    }
}
