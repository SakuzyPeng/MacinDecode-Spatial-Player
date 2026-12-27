//! The source track bypasses the entire binaural processing chain.
//! Reuse the decoder's open media handle, even if the file has since moved.
use super::{
    ExportSource, Request, Timeline,
    config::{AudioMode, AudioTrack},
};
use crate::media::MediaCodec;
use macindecode_video_export::remux::{self, Format, Layout, Source};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) fn validate(
    source: &ExportSource,
    timeline: Timeline,
    full_length: Option<u64>,
) -> Result<(), String> {
    if timeline.start != 0 || full_length != Some(timeline.end) {
        return Err("Original audio requires the complete track. Choose Full.".into());
    }
    if source.original().is_none() {
        return Err("The source has no original audio track.".into());
    }
    Ok(())
}

pub(super) fn mux(
    job: &Request,
    video: &Path,
    output: &Path,
    stop: &Arc<AtomicBool>,
) -> Result<(), String> {
    let Some(media) = job.source.original() else {
        return Err("Missing original media".into());
    };
    let layout = layout(job.timeline, &job.settings);
    with_source(media, layout, stop, |source, stop| {
        remux::mux(video, output, source, layout, stop)
    })
}

#[allow(
    dead_code,
    reason = "used by lossless video-copy audio remux workflows and tests"
)]
pub(super) fn replace_audio(
    media: Option<&crate::media::MediaSource>,
    timeline: Timeline,
    settings: &super::Config,
    video: &Path,
    binaural: Option<&Path>,
    output: &Path,
    stop: &Arc<AtomicBool>,
) -> Result<(), String> {
    if !settings.audio_mode.original() {
        return remux::replace_audio(video, binaural, output, None, stop);
    }
    let Some(media) = media else {
        return Err("Missing original media".into());
    };
    let layout = layout(timeline, settings);
    with_source(media, layout, stop, |source, stop| {
        remux::replace_audio(video, binaural, output, Some((source, layout)), stop)
    })
}

fn layout(timeline: Timeline, settings: &super::Config) -> Layout {
    Layout {
        rate: timeline.rate,
        frames: timeline.end,
        dual: settings.audio_mode == AudioMode::Dual,
        original_first: settings.first_audio == AudioTrack::Original,
        original_default: settings.default_audio == AudioTrack::Original,
        alternate_group: settings.alternate_group,
    }
}

fn with_source<T>(
    media: &crate::media::MediaSource,
    layout: Layout,
    stop: &Arc<AtomicBool>,
    run: impl for<'a> FnOnce(Source<'a>, &'a AtomicBool) -> Result<T, String>,
) -> Result<T, String> {
    let file = media.open()?;
    let format = match file.codec()? {
        MediaCodec::Ac4 if file.is_raw() => Format::RawAc4,
        MediaCodec::Ac4 => {
            let metadata = file.mp4_metadata()?;
            let selected = macindecode_ac4_mp4::Ac4Mp4Metadata::parse(&metadata.bytes)
                .map_err(|e| e.to_string())?;
            Format::Ac4Mp4 {
                track_index: selected.track().index,
            }
        }
        MediaCodec::Eac3 if file.is_mp4() => Format::Ec3Mp4,
        MediaCodec::Eac3 => Format::RawEc3,
        MediaCodec::Apac if file.is_mp4() => Format::ApacMp4,
        MediaCodec::Apac => {
            let token = stop.clone();
            let input =
                crate::apac::Source::new(&file, Arc::new(move || token.load(Ordering::Relaxed)));
            let mut reader = apac_container::CafReader::new(input).map_err(|e| e.to_string())?;
            let track = reader.track();
            if u64::try_from(track.table.valid_frames) != Ok(layout.frames) {
                return Err("CAF duration changed before muxing".into());
            }
            let cookie = track.cookie.clone();
            let priming = u32::try_from(track.table.priming_frames).map_err(|e| e.to_string())?;
            let mut next = || {
                reader
                    .next_packet()
                    .map(|p| p.map(|v| v.bytes))
                    .map_err(|e| e.to_string())
            };
            return run(
                Source::Caf {
                    cookie: &cookie,
                    priming,
                    next: &mut next,
                },
                stop,
            );
        }
    };
    run(
        Source::File {
            format,
            size: file.file_len(),
            reader: &mut file.reader(),
        },
        stop,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::PlaybackSource;

    #[test]
    fn original_audio_requires_an_explicit_untrimmed_media_track() {
        let source = ExportSource::from(PlaybackSource::Media(crate::media::MediaSource::new(
            Path::new("test.ec3"),
        )));
        let t = Timeline {
            rate: 48000,
            start: 0,
            end: 96000,
            fps: 30,
        };
        let full = Some(t.end);
        assert!(validate(&source, t, full).is_ok());
        assert!(validate(&source, t, None).is_err());
        assert!(validate(&source, Timeline { start: 1, ..t }, full).is_err());
        assert!(
            validate(
                &source,
                Timeline {
                    end: t.end - 1,
                    ..t
                },
                full
            )
            .is_err()
        );
        assert!(validate(&PlaybackSource::Demo.into(), t, full).is_err());
    }
}
