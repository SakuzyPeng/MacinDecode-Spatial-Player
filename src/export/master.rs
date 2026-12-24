//! Headless, opt-in master export. Read a snapshot of the player's settings
//! without opening its library, acquiring its lock or saving any preferences.
use super::{
    Config, Gpu, PlaybackSource, Request, SpatialBackendKind, Stage, Timeline, config, run,
};
use crate::{
    backend::BinauralRenderer,
    decoder::master::Stream,
    lyrics::{Assets, Mode},
    media::MediaSource,
    preferences,
    room_package::{BUILTIN_MANIFEST, RoomGeometry},
    scene3d::{camera::Camera, room::RoomView},
};
use eframe::egui::Color32;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

// ADM names are free text. Match whole tokens so "bass" does not match
// "bassoon", and leave unknown sources in the usual stage accent.
fn instrument_colour(name: &str) -> Color32 {
    let name = name.to_ascii_lowercase();
    let has = |words: &[&str]| {
        name.split(|c: char| !c.is_alphanumeric())
            .any(|token| words.contains(&token))
    };
    let [r, g, b] = if has(&["vocal", "vocals", "voice"]) {
        [244, 99, 147]
    } else if has(&[
        "drum",
        "drums",
        "kick",
        "snare",
        "snr",
        "toms",
        "hh",
        "crash",
        "percussion",
    ]) {
        [245, 154, 51]
    } else if has(&["bass"]) {
        [171, 124, 242]
    } else if has(&["guitar", "piano", "keys"]) {
        [44, 188, 197]
    } else if has(&["strings", "orch"]) {
        [97, 191, 112]
    } else if has(&["hall", "reverb", "return"]) {
        [131, 186, 245]
    } else if has(&["residual"]) {
        [169, 181, 192]
    } else {
        return crate::theme::ACCENT;
    };
    Color32::from_rgb(r, g, b)
}

fn palette(stream: Stream) -> Result<BTreeMap<u64, Color32>, String> {
    let mut colours: BTreeMap<_, _> = stream
        .object_names()
        .map(|(id, name)| (id, instrument_colour(name)))
        .collect();
    let bed = stream.sounding_bed()?;
    eprintln!(
        "Compact view: {} objects, {} sounding full-range bed channels",
        colours.len(),
        bed.len()
    );
    colours.extend(bed.into_iter().map(|id| (id, crate::theme::ACCENT)));
    Ok(colours)
}

fn preset(mut c: Config, compact: bool) -> Config {
    if compact {
        c.trails = false;
        c.orbit_pitch = 8.;
    }
    c.hdr = true;
    c.prores = false;
    c.room = true;
    c.motion = config::Motion::Orbit;
    c.audio_mode = config::AudioMode::Dual;
    c.meters = false;
    c.db = false;
    c.labels = true;
    c.cover_badge = false;
    c.lyrics.mode = Mode::Subtitles;
    c.lyrics.cover = true;
    c.lyrics.wall_cover = true;
    c.lyrics.hide_objects = false;
    c.lyrics.fade = false;
    c
}

pub fn command() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(2).map(PathBuf::from).collect();
    let [settings_path, master, companion, output, options @ ..] = args.as_slice() else {
        return Err("Usage: --export-master SETTINGS.json MASTER.wav COMPANION.m4a OUTPUT.mp4 [--compact] [--lyrics FILE.lrc] [--prefix-frames COUNT]".into());
    };
    if output.try_exists().map_err(|e| e.to_string())? {
        return Err(format!("Output already exists: {}", output.display()));
    }
    let (compact, options) = match options {
        [flag, rest @ ..] if flag == "--compact" => (true, rest),
        _ => (false, options),
    };
    let (lyrics, prefix) = options_from(options)?;
    let request = request(
        settings_path,
        master,
        companion,
        output,
        lyrics,
        prefix,
        compact,
    )?;
    let mut last = None;
    run(&request, &Arc::new(AtomicBool::new(false)), |progress| {
        let bucket = (
            progress.stage.clone(),
            progress.frames * 20 / progress.total,
        );
        if last.as_ref() != Some(&bucket) {
            eprintln!(
                "{} {}/{} ({:.1}s)",
                progress.stage, progress.frames, progress.total, progress.elapsed
            );
            last = Some(bucket);
        }
    })
}

fn options_from(options: &[PathBuf]) -> Result<(&Path, Option<u64>), String> {
    let mut lyrics = Path::new("");
    let mut prefix = None;
    for pair in options.chunks(2) {
        let [key, value] = pair else {
            return Err("Missing option value".into());
        };
        match key.to_str() {
            Some("--lyrics") => lyrics = value,
            Some("--prefix-frames") => {
                prefix = Some(
                    value
                        .to_str()
                        .and_then(|s| s.parse::<u64>().ok())
                        .ok_or("Invalid prefix frame count")?,
                );
            }
            _ => return Err(format!("Unknown option: {}", key.display())),
        }
    }
    Ok((lyrics, prefix))
}

fn request(
    settings_path: &Path,
    master: &Path,
    companion: &Path,
    output: &Path,
    lyrics: &Path,
    prefix: Option<u64>,
    compact: bool,
) -> Result<Request, String> {
    let prefs = preferences::read_document(settings_path)?;
    let settings = preset(prefs.video_export, compact);
    let mut audio = prefs.output;
    audio.mode = SpatialBackendKind::SafBinaural;
    audio.binaural_renderer = BinauralRenderer::Room;
    let geometry = if audio.room.is_empty() {
        RoomGeometry::parse(BUILTIN_MANIFEST)?
    } else {
        RoomGeometry::read(Path::new(&audio.room))?
    };
    let room = RoomView::new(&geometry, audio.room_fixed_scale()).with_placement(
        None,
        crate::head_tracking::Quaternion::default(),
        audio.room_screen.mapping(),
    );
    let media = MediaSource::new(companion);
    let mut assets = Assets::load(&media, lyrics, Path::new(""));
    if assets.manual_failed {
        return Err(format!("Cannot load commentary: {}", lyrics.display()));
    }
    if lyrics.as_os_str().is_empty() {
        assets.lyrics = None;
    }
    if assets.art.is_none() {
        return Err("Companion has no readable artwork".into());
    }
    let stream = Stream::open(master)?;
    let frames = prefix.unwrap_or(stream.frames());
    if frames == 0 || frames > stream.frames() {
        return Err("Prefix outside master".into());
    }
    let timeline = Timeline {
        start: 0,
        end: frames,
        rate: stream.rate(),
        fps: settings.fps,
    };
    eprintln!(
        "ADM: {} objects + 7.1.2 bed, {} Hz, {} samples. {:?} @ {} fps, DV 8.4 {} nits, orbit {} s, commentary: {}",
        stream.objects(),
        stream.rate(),
        frames,
        settings.size,
        settings.fps,
        settings.peak,
        settings.orbit_period,
        assets.lyrics.is_some()
    );
    let compact_palette = compact.then(|| palette(stream)).transpose()?;
    let base = Camera::from_state(settings.base_camera.unwrap_or(prefs.camera));
    let base = if compact {
        base.with_angles(base.azimuth_degrees(), 26.)
    } else {
        base
    };
    let period = f64::from(settings.orbit_period);
    let views =
        (0..360).map(|degree| settings.camera(base, period * f64::from(degree) / 360., period));
    let [width, height] = settings.size;
    #[allow(clippy::cast_precision_loss)]
    let aspect = width as f32 / height as f32;
    let camera = base.fit_path(views, aspect, room.bounds());
    eprintln!(
        "Orbit camera height: {:.3} -> {:.3}",
        base.ortho_height(),
        camera.ortho_height()
    );
    let stage = Stage {
        track_numbers: true,
        compact_palette,
        title: assets.title.clone(),
        assets: Some(Arc::new(assets)),
        camera,
        seated: true,
        fade_silent: false,
        room: Some(room),
        ..Stage::default()
    };
    // Prefix runs require an already cut companion of exactly this length.
    // The same GPAC duration checks as a full export apply to both tracks.
    Ok(Request {
        master: Some(master.to_owned()),
        source: PlaybackSource::Media(media),
        timeline,
        full_length: Some(frames),
        stage,
        settings,
        audio,
        output: output.to_owned(),
        replace: false,
        gpu: Gpu::headless()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_palette_uses_names_without_confusing_bass_and_bassoon() {
        assert_eq!(
            instrument_colour("six_stem_bass L"),
            instrument_colour("BASS R")
        );
        assert_ne!(instrument_colour("bass"), instrument_colour("bassoon"));
        assert_eq!(
            instrument_colour("drums_kick L"),
            instrument_colour("snr_intro_dyn:1")
        );
        assert_ne!(
            instrument_colour("vocals_vocals:direct"),
            instrument_colour("hall return 1")
        );
    }
}
