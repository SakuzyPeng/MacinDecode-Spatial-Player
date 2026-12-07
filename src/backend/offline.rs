//! Sample-clocked export of the same decoded Scene blocks used for playback.
use super::{
    OutputSettings, SpatialBackendKind,
    macinrender::{configure_generation, submit_gap, submit_offline},
    preview::ScenePreview,
};
use crate::decoder::{
    DecodePhase, DecodedSceneBlock, DecoderController, PlaybackSource, SceneSignature,
};
use crate::scene_view::{SceneViewFrame, SceneViewMirror};
use macindecode_macinrender::{RendererSettings, offline::OfflineSession};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Copy)]
pub struct Timeline {
    pub start: u64,
    pub end: u64,
    pub rate: u32,
    pub fps: u32,
}
impl Timeline {
    pub fn frame_count(self) -> u64 {
        u64::try_from(
            (u128::from(self.end - self.start) * u128::from(self.fps))
                .div_ceil(u128::from(self.rate)),
        )
        .expect("video frames span fewer ticks than audio samples")
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "camera animation time in seconds"
    )]
    pub fn motion_duration(self) -> f64 {
        self.frame_count().saturating_sub(1) as f64 / f64::from(self.fps)
    }
    pub fn sample(self, frame: u64) -> u64 {
        self.start
            + u64::try_from(u128::from(frame) * u128::from(self.rate) / u128::from(self.fps))
                .expect("video frame lies on the source timeline")
    }
    pub fn at_rate(self, pos: u64, rate: u32) -> u64 {
        u64::try_from((u128::from(pos) * u128::from(rate)).div_ceil(u128::from(self.rate)))
            .expect("resampled media duration fits the presentation clock")
    }
}
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub lfe_channel_labels: [Option<&'static str>; 2],
    pub scene: SceneViewFrame,
    pub meters: crate::app::ObjectMeters,
}

pub enum Event<'a> {
    Picture(u64, &'a Picture),
    Stereo(&'a [f32]),
    Position(u64),
}

pub fn check_cancel(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err("Export cancelled".into())
    } else {
        Ok(())
    }
}

struct AudioStream {
    session: OfflineSession,
    renderer: RendererSettings,
    spatial_lfe: bool,
    position: u64,
    start: u64,
    end: u64,
    input: i64,
    signature: Option<SceneSignature>,
    buffer: Vec<f32>,
}
impl AudioStream {
    fn new(settings: &OutputSettings, t: Timeline, sig: &SceneSignature) -> Result<Self, String> {
        let mut settings = settings.clone();
        settings.mode = SpatialBackendKind::SafBinaural;
        let renderer = settings.renderer_for(&sig.bed_speakers);
        let rate = renderer.output_rate(t.rate);
        let mut session = OfflineSession::new(&renderer, t.rate)?;
        let hp = settings.hptf_request();
        if !hp.settings.is_off() {
            let ear = |path: &str| super::tuned_profile(path, hp.adjustment);
            let left = ear(&hp.settings.profile)?;
            let right = hp.settings.right.as_deref().map(ear).transpose()?;
            session.set_headphones(
                &left,
                right.as_ref().unwrap_or(&left),
                hp.settings.auto_trim,
                rate,
            )?;
        }
        let spatial_lfe = session
            .producer()
            .initial_room_manifest()
            .and_then(|s| crate::room_package::RoomGeometry::parse(s).ok())
            .is_some_and(|s| s.spatial_lfe);
        Ok(Self {
            session,
            renderer,
            spatial_lfe,
            position: 0,
            start: t.at_rate(t.start, rate),
            end: t.at_rate(t.end, rate),
            input: 0,
            signature: None,
            buffer: vec![0.0; 8192],
        })
    }

    fn pull(
        &mut self,
        sink: &mut impl FnMut(Event) -> Result<(), String>,
    ) -> Result<(usize, bool), String> {
        let p = self.session.pull(&mut self.buffer)?;
        let next = self.position + p.frames as u64;
        let a = self.start.max(self.position);
        let b = self.end.min(next);
        if b > a {
            sink(Event::Stereo(
                &self.buffer[2 * usize::try_from(a - self.position).expect("within pull buffer")
                    ..2 * usize::try_from(b - self.position).expect("within pull buffer")],
            ))?;
        }
        self.position = next;
        Ok((p.frames, p.ended))
    }
    fn wait(
        &mut self,
        stop: &AtomicBool,
        sink: &mut impl FnMut(Event) -> Result<(), String>,
    ) -> Result<(), String> {
        check_cancel(stop)?;
        if self.pull(sink)?.0 == 0 {
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
    fn submit(
        &mut self,
        block: &DecodedSceneBlock,
        sig: &SceneSignature,
        end: i64,
        stop: &AtomicBool,
        sink: &mut impl FnMut(Event) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.signature.as_ref() != Some(sig) {
            configure_generation(self.session.producer(), 1, sig, &self.renderer)?;
            self.signature = Some(sig.clone());
        }
        let gap_end = end.min(block.start_frame());
        while self.input < gap_end {
            check_cancel(stop)?;
            let n = u32::try_from((gap_end - self.input).min(1024)).expect("short positive gap");
            if submit_gap(
                self.session.producer(),
                1,
                sig,
                self.input,
                n,
                &self.renderer,
            )? {
                self.input += i64::from(n);
            } else {
                self.wait(stop, sink)?;
            }
        }
        if self.input == end {
            return Ok(());
        }
        let offset = u32::try_from(self.input - block.start_frame())
            .map_err(|_| "Invalid offline block offset")?;
        while !submit_offline(
            self.session.producer(),
            block,
            offset,
            &self.renderer,
            self.spatial_lfe,
        )? {
            self.wait(stop, sink)?;
        }
        self.input = block.start_frame() + i64::from(block.duration_frames());
        self.pull(sink)?;
        Ok(())
    }
    fn finish(
        mut self,
        stop: &AtomicBool,
        sink: &mut impl FnMut(Event) -> Result<(), String>,
    ) -> Result<(), String> {
        self.session.producer().end(1, self.input)?;
        loop {
            check_cancel(stop)?;
            let (n, done) = self.pull(sink)?;
            if done {
                break;
            }
            if n == 0 {
                thread::sleep(Duration::from_millis(1));
            }
        }
        if self.position < self.end {
            return Err(format!(
                "Renderer ended {} audio samples early",
                self.end - self.position
            ));
        }
        Ok(())
    }
}

#[allow(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "one traversal keeps both consumers in lockstep; only display time is converted to seconds"
)]
pub fn walk(
    source: &PlaybackSource,
    t: Timeline,
    settings: Option<&OutputSettings>,
    pictures: bool,
    stop: &AtomicBool,
    mut sink: impl FnMut(Event) -> Result<(), String>,
) -> Result<(), String> {
    if t.rate == 0 || t.fps == 0 || t.end <= t.start {
        return Err("Choose a nonempty time range".into());
    }
    let mut decoder = DecoderController::new();
    decoder.ensure_open_source(source);
    let reader = decoder.scene_reader();
    let key = reader.playback_key();
    let mut mirror = Arc::new(SceneViewMirror::new());
    let mut meters = crate::app::ObjectMeters::default();
    let origin = std::time::Instant::now();
    let mut view: Option<ScenePreview> = None;
    let mut audio = None;
    let mut position = 0;
    let mut index = 0;
    while position < t.end {
        check_cancel(stop)?;
        decoder.poll();
        let Some(mut block) = reader.try_pop() else {
            if matches!(
                decoder.snapshot().phase(),
                DecodePhase::Failed | DecodePhase::Unavailable
            ) {
                return Err(decoder
                    .snapshot()
                    .detail()
                    .unwrap_or("Cannot decode source")
                    .into());
            }
            if reader.is_end_of_stream() {
                return Err(format!(
                    "Source ended at sample {position}, expected {}",
                    t.end
                ));
            }
            thread::sleep(Duration::from_millis(1));
            continue;
        };
        if block.sample_rate() != t.rate {
            return Err("Source sample rate changed".into());
        }
        let end = i64::try_from(t.end).map_err(|_| "End sample overflow")?;
        // A clip can end inside an edit-list gap before the next block begins.
        // Keep that future block as the upper bound, without submitting its audio.
        block.truncate_at(end);
        let limit = (block.start_frame() + i64::from(block.duration_frames()))
            .clamp(0, end)
            .cast_unsigned();
        if limit <= position {
            continue;
        }
        let sig = SceneSignature::from_block(&block);
        if let Some(settings) = settings {
            if audio.is_none() {
                audio = Some(AudioStream::new(settings, t, &sig)?);
            }
            audio
                .as_mut()
                .unwrap()
                .submit(&block, &sig, end, stop, &mut sink)?;
        }
        if pictures {
            if view.as_ref().is_some_and(|v| !v.matches_signature(&sig)) {
                // New element IDs may reuse old meter/trajectory slots.
                view = None;
                mirror = Arc::new(SceneViewMirror::new());
                meters = crate::app::ObjectMeters::default();
            }
            let view = view.get_or_insert_with(|| {
                ScenePreview::new(
                    reader.clone(),
                    mirror.clone(),
                    sig.clone(),
                    t.rate,
                    position,
                )
            });
            let lfe_channel_labels = sig.lfe_channel_labels;
            view.use_block(block, sig)?;
            while position < limit {
                check_cancel(stop)?;
                let target = t.sample(index);
                // During preroll measure on a 10 ms grid so the 400 ms meters
                // and the motion history also cover the lead-in to a clip.
                let next = limit
                    .min(target)
                    .min(position + u64::from(t.rate.div_ceil(100)));
                view.advance_frames(i64::try_from(next - position).expect("step bounded by 10 ms"));
                if let Some(e) = view.error() {
                    return Err(e.into());
                }
                position = next;
                let scene = mirror.read(key).unwrap_or_default();
                meters.advance(
                    &scene,
                    key,
                    t.rate,
                    origin + Duration::from_secs_f64(position as f64 / f64::from(t.rate)),
                );
                if target == position && position < limit {
                    sink(Event::Picture(
                        index,
                        &Picture {
                            lfe_channel_labels,
                            scene,
                            meters: meters.clone(),
                        },
                    ))?;
                    index += 1;
                }
            }
        } else {
            position = limit;
        }
        sink(Event::Position(position))?;
    }
    if let Some(audio) = audio {
        audio.finish(stop, &mut sink)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "openjoc")]
    #[test]
    fn channel_names_reach_export_frames_in_scene_order() {
        let media = crate::media::MediaSource::new(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/audio/atmos-assist-source.m4a"),
        );
        let timeline = Timeline {
            start: 0,
            end: 3200,
            rate: 48_000,
            fps: 30,
        };
        let mut count = 0;
        walk(
            &PlaybackSource::Media(media),
            timeline,
            None,
            true,
            &AtomicBool::new(false),
            |event| {
                if let Event::Picture(_, picture) = event {
                    assert_eq!(picture.lfe_channel_labels, [Some("LFE"), None]);
                    assert!(
                        picture
                            .scene
                            .objects()
                            .iter()
                            .filter_map(|o| o.channel_label)
                            .eq(["L", "R", "C", "Ls", "Rs"])
                    );
                    count += 1;
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(count, timeline.frame_count());
    }

    #[test]
    fn clipped_demo_has_exact_picture_and_audio_lengths() {
        let t = Timeline {
            start: 1225,
            end: 18_777,
            rate: 48_000,
            fps: 120,
        };
        let mut frames = 0;
        let mut samples = 0;
        let mut measured = false;
        let settings = OutputSettings {
            sofa: super::super::TEST_SOFA.into(),
            binaural_renderer: super::super::BinauralRenderer::SafHrtf,
            ..Default::default()
        };
        walk(
            &PlaybackSource::Demo,
            t,
            Some(&settings),
            true,
            &AtomicBool::new(false),
            |event| {
                match event {
                    Event::Picture(index, frame) => {
                        assert_eq!(index, frames);
                        assert!(!frame.scene.objects().is_empty());
                        frames += 1;
                    }
                    Event::Stereo(pcm) => {
                        samples += pcm.len() / 2;
                        measured |= pcm.iter().any(|s| s.abs() > 1e-6);
                    }
                    Event::Position(_) => {}
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(samples as u64, t.end - t.start);
        assert_eq!(frames, t.frame_count());
        assert!(measured);
        let fractional = Timeline { rate: 44_100, ..t };
        assert_eq!(fractional.sample(120) - t.start, 44_100);
    }
}
