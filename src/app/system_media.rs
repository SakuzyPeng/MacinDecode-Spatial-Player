//! One system session for the main player. Remote callbacks only enqueue
//! commands and wake the root viewport, including while it is minimized.
use super::{DecodePhase, Duration, Instant, OutputPhase, PlayerApp, egui, shell, tr};
use crate::decoder::PlaybackKey;
use crate::lyrics::TrackArtwork;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use macindecode_media_controls::{Command, Playback, Session, Track};
use std::sync::mpsc;

pub(super) struct SystemMedia {
    session: Session,
    commands: mpsc::Receiver<Command>,
    last: Option<Published>,
    retry_after: Option<Instant>,
}

struct Published {
    key: PlaybackKey,
    track: Metadata,
    state: Playback,
    at: Instant,
}

#[derive(Default, PartialEq, Eq)]
struct Metadata {
    title: String,
    artist: String,
    album: String,
    cover: Option<String>,
}

impl PlayerApp {
    pub(crate) fn attach_media_controls(&mut self, window: &eframe::CreationContext<'_>) {
        let ctx = window.egui_ctx.clone();
        let (tx, commands) = mpsc::sync_channel(32);
        match Session::attach(window, move |command| {
            if tx.try_send(command).is_ok() {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }) {
            Ok(session) => {
                self.system_media = Some(SystemMedia {
                    session,
                    commands,
                    last: None,
                    retry_after: None,
                });
            }
            Err(e) => eprintln!("System media controls unavailable: {e}"),
        }
    }

    pub(super) fn tick_with_media(&mut self, ctx: &egui::Context, showing: bool) {
        let Some(mut media) = self.system_media.take() else {
            self.tick(ctx, showing);
            return;
        };
        for action in media.commands.try_iter().take(32) {
            if media.last.is_some() {
                self.run_transport(action);
                // Pause and seek acknowledgements arrive after the native event.
                ctx.request_repaint_after(Duration::from_millis(40));
            }
        }
        self.tick(ctx, showing);
        let now = Instant::now();
        if media.retry_after.is_none_or(|time| time <= now) {
            if let Err(error) = media.sync(self, now) {
                eprintln!("Could not update system media controls: {error}");
                media.retry_after = Some(now + Duration::from_secs(5));
            } else {
                media.retry_after = None;
            }
        }
        self.system_media = Some(media);
    }

    fn system_metadata(&self) -> Metadata {
        if self.demo {
            return Metadata {
                title: tr::shell_demo_title(),
                artist: tr::shell_demo_artist(),
                ..Default::default()
            };
        }
        let Some((path, info)) = self.playing_info() else {
            return Metadata::default();
        };
        let catalog = &self.library.catalog;
        let song = self.playing_song().map(|i| &catalog.songs[i]);
        let album = song
            .map(|s| &catalog.albums[s.album])
            .filter(|a| a.title_from == crate::library::Origin::UserEdit)
            .and_then(|a| a.title.named())
            .map(str::to_owned)
            .or_else(|| info.album(&path).map(|(name, _)| name.into_owned()));
        Metadata {
            title: shell::track_title(song, &info, &path).into_owned(),
            artist: shell::track_artist(song, &info)
                .unwrap_or_default()
                .to_owned(),
            album: album.unwrap_or_default(),
            cover: self.current_assets().and_then(|a| a.art_key.clone()),
        }
    }

    pub(super) fn system_playback(&self, active: bool) -> Option<Playback> {
        let output = self.output.snapshot();
        // A restored paused item and the silent scene preview must not take
        // media keys away from another app. Keep our own paused item resumable.
        if (!self.demo && self.cursor.is_none())
            || output.is_preview()
            || (!active && !output.is_playing())
            || self.decoder.snapshot().phase() == DecodePhase::Failed
            || matches!(
                output.phase(),
                OutputPhase::Failed | OutputPhase::Unavailable
            )
            || (output.phase() == OutputPhase::Ended
                && !self.playback_restore_pending
                && !self.playback_intent)
        {
            return None;
        }
        let state = self.transport_state();
        let time = |frames| source_time(frames, state.sample_rate);
        let metrics = self.decoder.snapshot().metrics();
        let position = metrics.map_or(Duration::ZERO, |m| time(self.source_frame(m)));
        Some(Playback {
            playing: state.playing && self.playback_intent,
            previous: state.can_previous,
            next: state.can_next,
            position,
            duration: state.duration_frames.map_or(Duration::ZERO, time),
            seek_from: metrics
                .filter(|_| state.seekable)
                .and_then(super::DecodeMetrics::seekable_from_frame)
                .map(time),
        })
    }
}

fn source_time(frames: u64, sample_rate: u32) -> Duration {
    let rate = u64::from(sample_rate.max(1));
    Duration::from_secs(frames / rate)
        + Duration::from_nanos((frames % rate) * 1_000_000_000 / rate)
}

// Reuse the already decoded copy nearest the system thumbnail size. Never
// include the trailing mip levels or ask the OS to open the source file.
fn cover_png(art: &TrackArtwork) -> Option<Vec<u8>> {
    let ([width, height], rgba) = art.levels().find(|(size, _)| size[0].max(size[1]) <= 512)?;
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .ok()?;
    Some(png)
}

impl SystemMedia {
    fn sync(&mut self, app: &PlayerApp, now: Instant) -> Result<(), String> {
        let Some(state) = app.system_playback(self.last.is_some()) else {
            if self.last.take().is_some() {
                self.session.clear();
            }
            return Ok(());
        };
        let key = app.decoder.playback_key();
        let cover = app.current_assets().and_then(|a| a.art_key.as_deref());
        if let Some(last) = &self.last
            && last.key == key
            && last.track.cover.as_deref() == cover
            && (Playback {
                position: state.position,
                ..last.state
            }) == state
            && (state.playing || last.state.position == state.position)
            && now.duration_since(last.at) < Duration::from_secs(1)
        {
            return Ok(());
        }
        let track = app.system_metadata();
        if self.last.as_ref().is_none_or(|old| old.track != track) {
            let png = app
                .current_assets()
                .and_then(|a| a.art.as_deref())
                .and_then(cover_png);
            self.session.set_track(&Track {
                title: &track.title,
                artist: &track.artist,
                album: &track.album,
                png: png.as_deref(),
            })?;
        } else if !state.playing
            && let Some(old) = &mut self.last
            && old.state == state
            && old.key == key
        {
            old.at = now;
            return Ok(());
        }
        self.session.update(state)?;
        self.last = Some(Published {
            key,
            track,
            state,
            at: now,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_one_bounded_artwork_level_and_source_time() {
        let art = TrackArtwork::new([1024, 128], vec![200; 1024 * 128 * 4]);
        let image = image::load_from_memory(&cover_png(&art).unwrap()).unwrap();
        assert_eq!((image.width(), image.height()), (512, 64));
        assert_eq!(source_time(66_150, 44_100), Duration::from_millis(1500));
    }
}
