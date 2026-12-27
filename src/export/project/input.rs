//! Resolve the scene source separately from optional remux media and artwork.
//! No device or GPU is opened by these checks.
use super::{
    Resolved,
    model::{Cover, Palette, Posture, SourceKind, Time},
};
use crate::{
    backend::offline::{self, Timeline},
    decoder::{PlaybackSource, master::Stream},
    export::{
        ExportSource,
        composition::{MasterView, Stage},
        master,
    },
    lyrics::Assets,
    media::MediaSource,
    room_package::{BUILTIN_MANIFEST, RoomGeometry},
    scene3d::room::RoomView,
};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

pub(super) struct Prepared {
    pub source: ExportSource,
    pub stage: Stage,
    pub timeline: Timeline,
    pub full_length: Option<u64>,
    pub source_frames: u64,
}

struct Input {
    source: ExportSource,
    rate: u32,
    frames: u64,
    master: Option<MasterView>,
    array: Option<crate::apac::FixedLayout>,
}

impl Time {
    /// Convert once on the source sample clock, rounding to the nearest frame.
    pub(super) fn sample(self, rate: u32) -> u64 {
        (self.0 * u64::from(rate) + 500) / 1000
    }
}

fn check_duration(frames: u64, rate: u32, other: u64, other_rate: u32) -> Result<(), String> {
    // Match the muxer's one-source-sample tolerance without rounding across rates.
    let diff = (u128::from(frames) * u128::from(other_rate))
        .abs_diff(u128::from(other) * u128::from(rate));
    if other_rate == 0 || diff > u128::from(other_rate) {
        return Err(format!(
            "source.companion: duration mismatch, {other} samples at {other_rate} Hz vs {frames} at {rate} Hz"
        ));
    }
    Ok(())
}

fn open(job: &Resolved, visuals: bool) -> Result<Input, String> {
    let path = &job.source.path;
    let stop = AtomicBool::new(false);
    match job.kind {
        SourceKind::Media => {
            let playback = PlaybackSource::Media(MediaSource::new(path));
            let (info, frames) = offline::probe(&playback, &stop)
                .map_err(|e| format!("source.path ({}): {e}", path.display()))?;
            #[cfg(feature = "openjoc")]
            if info.openjoc_mode().is_some()
                && let PlaybackSource::Media(media) = &playback
            {
                let report = crate::decoder::eac3::inspect(media.open()?)?;
                for (field, detail) in report.fields {
                    if matches!(
                        field.as_str(),
                        "I0 compatibility playback" | "Object binding"
                    ) {
                        eprintln!("{field}: {detail}");
                    }
                }
            }
            let sig = info.scene_signature();
            let array = sig.and_then(|s| s.apac_array);
            let mode = info.openjoc_mode().unwrap_or_else(|| {
                if sig.is_some_and(|s| !s.bed_speakers.is_empty()) || array.is_some() {
                    "channels"
                } else {
                    "objects"
                }
            });
            eprintln!(
                "{}: {mode}, {} full-range + {} LFE",
                info.container().label(),
                info.object_count(),
                info.lfe_count()
            );
            Ok(Input {
                source: playback.into(),
                rate: info.sample_rate(),
                frames,
                master: None,
                array,
            })
        }
        SourceKind::Adm => {
            let stream =
                Stream::open(path).map_err(|e| format!("source.path ({}): {e}", path.display()))?;
            let rate = stream.rate();
            let frames = stream.frames();
            eprintln!("ADM BWF: {} objects + 7.1.2 bed", stream.objects());
            let channels = stream.objects() + 9;
            let capacity = crate::scene_view::MAX_VIEW_OBJECTS;
            if visuals && job.video.meters && channels > capacity {
                return Err(format!(
                    "scene.meters: the panel holds {capacity} full-range channels, this ADM has {channels} including the bed. Set scene.meters to false"
                ));
            }
            let companion = job.source.companion.as_deref().map(MediaSource::new);
            if let Some(media) = &companion
                && job.video.audio_mode.original()
            {
                let (info, n) = offline::probe(&PlaybackSource::Media(media.clone()), &stop)
                    .map_err(|e| format!("source.companion: {e}"))?;
                check_duration(frames, rate, n, info.sample_rate())?;
            }
            let compact_palette = match job
                .scene
                .palette
                .filter(|_| visuals)
                .unwrap_or(Palette::Classic)
            {
                Palette::Classic => None,
                Palette::Amber => Some(master::palette(stream, master::Palette::Amber)?),
                Palette::Compact => Some(master::palette(stream, master::Palette::Instruments)?),
            };
            Ok(Input {
                source: ExportSource::Master {
                    path: path.clone(),
                    companion,
                },
                rate,
                frames,
                master: Some(MasterView { compact_palette }),
                array: None,
            })
        }
    }
}

fn range(job: &Resolved, rate: u32, frames: u64) -> Result<Timeline, String> {
    let start = job.output.start.map_or(0, |v| v.sample(rate));
    let end = job.output.end.map_or(frames, |v| v.sample(rate));
    if rate == 0 || start >= end || end > frames || i64::try_from(end).is_err() {
        return Err(format!(
            "output.start/end: invalid range [{start}, {end}) for {frames} source samples at {rate} Hz"
        ));
    }
    for (i, cue) in job.cues.iter().enumerate() {
        if cue.at.sample(rate) >= frames {
            return Err(format!(
                "timeline[{i}].at: starts after the last source sample"
            ));
        }
    }
    eprintln!("Source: {rate} Hz, {frames} samples, output range [{start}, {end})");
    Ok(Timeline {
        start,
        end,
        rate,
        fps: job.video.fps,
    })
}

fn room(
    job: &Resolved,
    array: Option<crate::apac::FixedLayout>,
) -> Result<Option<RoomView>, String> {
    let audio = &job.audio;
    if !audio.room_selected()
        && !job.video.room
        && !job
            .cues
            .iter()
            .any(|c| c.scene.is_some_and(|s| s.room == Some(true)))
    {
        return Ok(None);
    }
    let geometry = if audio.room.is_empty() {
        RoomGeometry::parse(BUILTIN_MANIFEST)?
    } else {
        RoomGeometry::read(Path::new(&audio.room))?
    };
    let mut room = RoomView::new(&geometry, audio.room_fixed_scale());
    if let Some(array) = array {
        room = room.with_apac_speakers(&geometry, array);
    } else if audio.virtual_speakers().is_some() {
        room = room.played_by_speakers();
    }
    Ok(Some(room.with_placement(
        None,
        crate::head_tracking::Quaternion::default(),
        audio.room_screen.mapping(),
    )))
}

fn prepare_splices(
    job: &Resolved,
    timeline: Timeline,
    source_frames: u64,
) -> Result<(Vec<crate::export::splice::BinauralSpliceSpec>, u64), String> {
    let binaural_rate = if job.video.audio_mode.binaural()
        && job.audio.room_selected()
        && !job.audio.room.is_empty()
    {
        RoomGeometry::read(Path::new(&job.audio.room))?.sample_rate
    } else {
        48_000
    };
    let total_frames = timeline.at_rate(source_frames, binaural_rate);
    let specs: Vec<_> = job
        .binaural_splices
        .iter()
        .map(|s| {
            let src_start = s.at.map_or(0, |t| t.sample(timeline.rate));
            crate::export::splice::BinauralSpliceSpec {
                path: s.path.clone(),
                start_frame: timeline.at_rate(src_start, binaural_rate),
                gain_db: s.gain_db.unwrap_or(0.0),
                fade_ms: s.fade_ms.unwrap_or(5.0),
            }
        })
        .collect();
    crate::export::splice::BinauralSplicer::open(
        &specs,
        binaural_rate,
        timeline.at_rate(timeline.start, binaural_rate),
        total_frames,
    )?;
    Ok((specs, total_frames))
}

pub(super) struct PreparedAudio {
    pub source: ExportSource,
    pub timeline: Timeline,
    pub full_length: Option<u64>,
    pub program: super::AudioProgram,
}

/// Reuse the audio source, range, head motion and splice checks without
/// reading artwork, compiling shots or scanning the master for colours.
pub(super) fn prepare_audio(job: &Resolved) -> Result<PreparedAudio, String> {
    let input = open(job, false)?;
    let timeline = range(job, input.rate, input.frames)?;
    let (binaural_splices, binaural_total_frames) = prepare_splices(job, timeline, input.frames)?;
    Ok(PreparedAudio {
        source: input.source,
        timeline,
        full_length: (job.output.start.is_none() && job.output.end.is_none())
            .then_some(input.frames),
        program: super::AudioProgram {
            controls: super::timeline::Controls::compile(&job.video, input.rate, &job.cues),
            binaural_splices,
            binaural_total_frames,
        },
    })
}

pub(super) fn prepare(job: &Resolved) -> Result<Prepared, String> {
    let input = open(job, true)?;
    let timeline = range(job, input.rate, input.frames)?;
    let mut assets = Assets::for_project(
        input.source.original(),
        job.source.cover.as_deref(),
        job.source.lyrics.as_deref(),
    )?;
    let subtitles = job
        .source
        .subtitles
        .as_deref()
        .map(Assets::for_subtitles)
        .transpose()?
        .map(Arc::new);
    if job.kind == SourceKind::Adm && job.source.lyrics.is_none() {
        assets.lyrics = None;
    }
    if assets.art.is_none()
        && (job.scene.cover.is_some_and(|cover| cover != Cover::Off)
            || job.cues.iter().any(|c| {
                c.scene
                    .and_then(|s| s.cover)
                    .is_some_and(|cover| cover != Cover::Off)
            }))
    {
        return Err(
            "source.cover: the project requests a cover but no artwork is available".into(),
        );
    }
    if let Some(title) = &job.source.title {
        assets.title.clone_from(title);
    }
    if let Some(artist) = &job.source.artist {
        assets.artist.clone_from(artist);
    }
    if assets.title.is_empty() {
        assets.title = job
            .source
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    let full_length =
        (job.output.start.is_none() && job.output.end.is_none()).then_some(input.frames);
    let (binaural_splices, binaural_total_frames) = prepare_splices(job, timeline, input.frames)?;
    let room = room(job, input.array)?;
    let scene = super::scene::ScenePath::compile(job, input.rate, &assets)?;
    let camera =
        super::camera::CameraPath::compile(job, input.rate, input.frames, room.as_ref(), &scene)?;
    let program = super::Program {
        scene,
        camera,
        controls: super::timeline::Controls::compile(&job.video, input.rate, &job.cues),
        binaural_splices,
        binaural_total_frames,
    };
    let stage = Stage {
        program: Some(Arc::new(program)),
        master: input.master,
        title: assets.title.clone(),
        assets: Some(Arc::new(assets)),
        subtitles,
        camera: job.camera,
        seated: job.scene.posture == Some(Posture::Seated),
        room,
        ..Stage::default()
    };
    Ok(Prepared {
        source: input.source,
        stage,
        timeline,
        full_length,
        source_frames: input.frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn companion_tolerance_is_one_source_sample_even_at_different_rates() {
        assert!(check_duration(12_671_999, 48_000, 12_672_000, 48_000).is_ok());
        assert!(check_duration(96_000, 96_000, 48_000, 48_000).is_ok());
        assert!(check_duration(96_000, 96_000, 48_001, 48_000).is_err());
    }
}
