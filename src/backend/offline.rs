//! Device-independent rendering for playback loudness analysis and video export.
use super::{
    OutputDeviceSelection, OutputSettings,
    macinrender::{self, configure_generation, submit_gap, submit_offline},
};
#[cfg(video_export)]
use super::{SpatialBackendKind, preview::ScenePreview};
use crate::decoder::{
    DecodePhase, DecodedSceneBlock, DecoderController, PlaybackSource, SceneSignature,
};
#[cfg(video_export)]
use crate::scene_view::{SceneViewFrame, SceneViewMirror};
use macindecode_macinrender::{RendererSettings, offline::OfflineSession};
#[cfg(video_export)]
use std::sync::Arc;
use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::Duration,
};

#[derive(Clone, Copy)]
pub struct Timeline {
    pub start: u64,
    pub end: u64,
    pub rate: u32,
    #[cfg(video_export)]
    pub fps: u32,
}
impl Timeline {
    #[cfg(video_export)]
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
    #[cfg(video_export)]
    pub fn motion_duration(self) -> f64 {
        self.frame_count().saturating_sub(1) as f64 / f64::from(self.fps)
    }
    #[cfg(video_export)]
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
#[cfg(video_export)]
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub lfe_channel_labels: [Option<&'static str>; 2],
    pub scene: SceneViewFrame,
    pub meters: crate::app::ObjectMeters,
    /// Master-only overflow, drawn in the same camera and depth pass.
    pub additional: Vec<(SceneViewFrame, crate::app::ObjectMeters)>,
}

#[cfg(video_export)]
pub enum Event<'a> {
    Picture(u64, &'a Picture),
    Stereo(&'a [f32]),
    Position(u64),
}

pub fn check_cancel(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err("Offline rendering cancelled".into())
    } else {
        Ok(())
    }
}

struct AudioStream<'a> {
    settings: &'a OutputSettings,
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
impl<'a> AudioStream<'a> {
    fn new(
        settings: &'a OutputSettings,
        renderer: RendererSettings,
        t: Timeline,
    ) -> Result<Self, String> {
        let mut session = OfflineSession::new(&macinrender::session_renderer(&renderer), t.rate)?;
        let rate = session.output_rate();
        let channels = session.channels();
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
            settings,
            session,
            renderer,
            spatial_lfe,
            position: 0,
            start: t.at_rate(t.start, rate),
            end: t.at_rate(t.end, rate),
            input: 0,
            signature: None,
            buffer: vec![0.0; 4096 * channels],
        })
    }

    fn pull(
        &mut self,
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(usize, bool), String> {
        let p = self.session.pull(&mut self.buffer)?;
        let next = self.position + p.frames as u64;
        let a = self.start.max(self.position);
        let b = self.end.min(next);
        if b > a {
            let channels = self.session.channels();
            sink(
                &self.buffer[channels
                    * usize::try_from(a - self.position).expect("within pull buffer")
                    ..channels * usize::try_from(b - self.position).expect("within pull buffer")],
            )?;
        }
        self.position = next;
        Ok((p.frames, p.ended))
    }
    fn wait(
        &mut self,
        stop: &AtomicBool,
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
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
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.signature.as_ref() != Some(sig) {
            while !self.session.producer().flush_input()? {
                self.wait(stop, sink)?;
            }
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
            self.settings,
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
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(), String> {
        while !self.session.producer().flush_input()? {
            self.wait(stop, sink)?;
        }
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

#[cfg(video_export)]
#[derive(Clone, Copy)]
pub enum Input<'a> {
    Playback(&'a PlaybackSource),
    #[cfg(feature = "master-export")]
    Master(&'a std::path::Path),
}

#[cfg(video_export)]
impl<'a> From<&'a PlaybackSource> for Input<'a> {
    fn from(source: &'a PlaybackSource) -> Self {
        Self::Playback(source)
    }
}

#[cfg(video_export)]
enum Blocks {
    Playback(Box<DecoderController>),
    #[cfg(feature = "master-export")]
    Master(Box<crate::decoder::master::Stream>),
}

#[cfg(video_export)]
impl Blocks {
    #[cfg_attr(
        not(feature = "master-export"),
        allow(
            clippy::unnecessary_wraps,
            reason = "only ADM files are opened synchronously"
        )
    )]
    fn open(source: Input<'_>) -> Result<(Self, crate::decoder::SceneQueueReader), String> {
        match source {
            Input::Playback(source) => {
                let mut decoder = Box::new(DecoderController::new());
                decoder.ensure_open_source(source);
                let reader = decoder.scene_reader();
                Ok((Self::Playback(decoder), reader))
            }
            #[cfg(feature = "master-export")]
            Input::Master(path) => {
                // Preview gets blocks directly via use_block. It still needs
                // a playback key and an empty queue at block boundaries.
                let reader =
                    crate::decoder::scene_queue_pair(crate::decoder::PlaybackKey::new(1, 0)).1;
                Ok((
                    Self::Master(Box::new(crate::decoder::master::Stream::open(path)?)),
                    reader,
                ))
            }
        }
    }

    fn next(
        &mut self,
        reader: &crate::decoder::SceneQueueReader,
        position: u64,
    ) -> Result<Option<DecodedSceneBlock>, String> {
        let decoder = match self {
            Self::Playback(decoder) => decoder,
            #[cfg(feature = "master-export")]
            Self::Master(stream) => {
                return match stream.next_block()? {
                    Some(block) => Ok(Some(block)),
                    None => Err(format!("ADM ended at sample {position}")),
                };
            }
        };
        decoder.poll();
        if let Some(block) = reader.try_pop() {
            return Ok(Some(block));
        }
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
            return Err(format!("Source ended at sample {position}"));
        }
        Ok(None)
    }
}

#[cfg(video_export)]
struct Layer {
    preview: ScenePreview,
    mirror: Arc<SceneViewMirror>,
}

#[cfg(video_export)]
fn prepare_layers(
    layers: &mut Vec<Layer>,
    picture: &mut Picture,
    reader: &crate::decoder::SceneQueueReader,
    position: u64,
    groups: impl IntoIterator<Item = (DecodedSceneBlock, SceneSignature)>,
) -> Result<(), String> {
    let mut count = 0;
    for (i, (block, sig)) in groups.into_iter().enumerate() {
        count += 1;
        if layers
            .get(i)
            .is_none_or(|layer| !layer.preview.matches_signature(&sig))
        {
            // A changed signature invalidates the meter and trajectory history.
            layers.truncate(i);
            picture.additional.truncate(i.saturating_sub(1));
            if i == 0 {
                picture.meters = crate::app::ObjectMeters::default();
                picture.lfe_channel_labels = sig.lfe_channel_labels;
            } else {
                picture.additional.push(Default::default());
            }
            let mirror = Arc::new(SceneViewMirror::new());
            let preview = ScenePreview::new(
                reader.clone(),
                mirror.clone(),
                sig.clone(),
                block.sample_rate(),
                position,
            );
            layers.push(Layer { preview, mirror });
        }
        layers[i].preview.use_block(block, sig)?;
    }
    layers.truncate(count);
    picture.additional.truncate(count.saturating_sub(1));
    Ok(())
}

#[cfg(video_export)]
#[allow(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "one traversal keeps both consumers in lockstep; only display time is converted to seconds"
)]
pub fn walk<'a>(
    source: impl Into<Input<'a>>,
    t: Timeline,
    settings: Option<&OutputSettings>,
    pictures: bool,
    stop: &AtomicBool,
    mut sink: impl FnMut(Event) -> Result<(), String>,
) -> Result<(), String> {
    if t.rate == 0 || t.fps == 0 || t.end <= t.start {
        return Err("Choose a nonempty time range".into());
    }
    let (mut blocks, reader) = Blocks::open(source.into())?;
    let key = reader.playback_key();
    let mut layers = Vec::new();
    let mut picture = Picture::default();
    let origin = std::time::Instant::now();
    // Video export always requests a stereo headphone render.
    let settings = settings.cloned().map(|mut settings| {
        settings.mode = SpatialBackendKind::SafBinaural;
        settings
    });
    let mut audio = None;
    let mut position = 0;
    let mut index = 0;
    while position < t.end {
        check_cancel(stop)?;
        let Some(mut block) = blocks.next(&reader, position)? else {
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
        if let Some(settings) = &settings {
            if audio.is_none() {
                audio = Some(AudioStream::new(
                    settings,
                    settings.renderer_for(Some(&sig)),
                    t,
                )?);
            }
            audio
                .as_mut()
                .unwrap()
                .submit(&block, &sig, end, stop, &mut |pcm| sink(Event::Stereo(pcm)))?;
        }
        if pictures {
            match &blocks {
                Blocks::Playback(_) => {
                    prepare_layers(&mut layers, &mut picture, &reader, position, [(block, sig)])?;
                }
                #[cfg(feature = "master-export")]
                Blocks::Master(_) => {
                    let groups = crate::decoder::master::views(block).into_iter().map(|b| {
                        let signature = SceneSignature::from_block(&b);
                        (b, signature)
                    });
                    prepare_layers(&mut layers, &mut picture, &reader, position, groups)?;
                }
            }
            while position < limit {
                check_cancel(stop)?;
                let target = t.sample(index);
                // During preroll measure on a 10 ms grid so the 400 ms meters
                // and the motion history also cover the lead-in to a clip.
                let next = limit
                    .min(target)
                    .min(position + u64::from(t.rate.div_ceil(100)));
                let frames = i64::try_from(next - position).expect("step bounded by 10 ms");
                position = next;
                let now = origin + Duration::from_secs_f64(position as f64 / f64::from(t.rate));
                for (i, layer) in layers.iter_mut().enumerate() {
                    layer.preview.advance_frames(frames);
                    if let Some(e) = layer.preview.error() {
                        return Err(e.into());
                    }
                    let (scene, meters) = if i == 0 {
                        (&mut picture.scene, &mut picture.meters)
                    } else {
                        let pair = &mut picture.additional[i - 1];
                        (&mut pair.0, &mut pair.1)
                    };
                    *scene = layer.mirror.read(key).unwrap_or_default();
                    meters.advance(scene, key, t.rate, now);
                }
                if target == position && position < limit {
                    sink(Event::Picture(index, &picture))?;
                    index += 1;
                }
            }
        } else {
            position = limit;
        }
        sink(Event::Position(position))?;
    }
    if let Some(audio) = audio {
        audio.finish(stop, &mut |pcm| sink(Event::Stereo(pcm)))?;
    }
    Ok(())
}

pub(crate) struct MeasureTarget<'a> {
    pub settings: &'a OutputSettings,
    pub device: &'a OutputDeviceSelection,
    pub stop: &'a AtomicBool,
}

pub(crate) type Levels = Result<(f64, f64), String>;

#[cfg(test)]
pub(crate) fn measure_with(
    decoder: DecoderController,
    source: &PlaybackSource,
    settings: &OutputSettings,
    device: &OutputDeviceSelection,
    stop: &AtomicBool,
    progress: &AtomicU64,
) -> Levels {
    measure_many(
        decoder,
        source,
        &[MeasureTarget {
            settings,
            device,
            stop,
        }],
        progress,
        &AtomicBool::new(false),
    )?
    .pop()
    .expect("one measurement")
}

/// Decode once from sample zero to actual EOS. Only a decoder failure affects
/// every target. Each render keeps its own clock, filter state and meter.
pub(crate) fn measure_many(
    mut decoder: DecoderController,
    source: &PlaybackSource,
    targets: &[MeasureTarget<'_>],
    progress: &AtomicU64,
    paused: &AtomicBool,
) -> Result<Vec<Levels>, String> {
    decoder.ensure_open_source(source);
    let reader = decoder.scene_reader();
    let mut next = || loop {
        if targets.iter().all(|t| t.stop.load(Ordering::Relaxed)) {
            return Err("Offline rendering cancelled".to_string());
        }
        if paused.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        decoder.poll();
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
        if let Some(block) = reader.try_pop() {
            return Ok(Some(block));
        }
        if reader.is_end_of_stream() {
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(1));
    };
    let mut block = next()?.ok_or("No audio to measure")?;
    let mut sig = SceneSignature::from_block(&block);
    let clock = Timeline {
        start: 0,
        end: 0,
        rate: block.sample_rate(),
        #[cfg(video_export)]
        fps: 1,
    };
    let mut outputs: Vec<_> = targets
        .iter()
        .map(|t| {
            check_cancel(t.stop)?;
            let renderer = t.device.renderer_for(t.settings, Some(&sig));
            let mut audio = AudioStream::new(t.settings, renderer, clock)?;
            audio.end = u64::MAX;
            let meter = audio.session.programme_meter()?;
            Ok((audio, meter))
        })
        .collect();
    loop {
        if clock.rate != block.sample_rate() {
            return Err("Source sample rate changed during loudness analysis".into());
        }
        let end = block
            .start_frame()
            .saturating_add(i64::from(block.duration_frames()));
        for (target, output) in targets.iter().zip(&mut outputs) {
            let Ok((audio, meter)) = output else { continue };
            if let Err(e) = check_cancel(target.stop) {
                *output = Err(e);
            } else if audio.signature.as_ref() != Some(&sig)
                && audio.renderer != target.device.renderer_for(target.settings, Some(&sig))
            {
                *output = Err("Output layout changed during loudness analysis".into());
            } else if end > audio.input
                && let Err(e) = audio.submit(&block, &sig, i64::MAX, target.stop, &mut |pcm| {
                    meter.add_frames(pcm).map_err(|e| e.to_string())
                })
            {
                *output = Err(e);
            }
        }
        if outputs.iter().all(Result::is_err) {
            break;
        }
        progress.fetch_max(end.max(0).cast_unsigned(), Ordering::Relaxed);
        let Some(more) = next()? else { break };
        block = more;
        sig = SceneSignature::from_block(&block);
    }
    Ok(outputs
        .into_iter()
        .zip(targets)
        .map(|(output, t)| {
            let (mut audio, mut meter) = output?;
            audio.end = clock.at_rate(audio.input.cast_unsigned(), audio.session.output_rate());
            audio.finish(t.stop, &mut |pcm| {
                meter.add_frames(pcm).map_err(|e| e.to_string())
            })?;
            Ok((
                meter.integrated().map_err(|e| e.to_string())?,
                meter.max_true_peak().map_err(|e| e.to_string())?,
            ))
        })
        .collect())
}

#[cfg(all(video_export, test))]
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

    #[cfg(feature = "openjoc")]
    #[test]
    fn room_clips_use_the_package_clock_and_preserve_the_final_partial_block() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tone.ec3");
        std::fs::write(
            &file,
            include_bytes!("../../tests/fixtures/openjoc/44100-2ch.ec3"),
        )
        .unwrap();
        let source = PlaybackSource::Media(crate::media::MediaSource::new(&file));
        for (room, rate) in [("synthetic", 48_000), ("synthetic-96k", 96_000)] {
            let settings = OutputSettings {
                mode: SpatialBackendKind::SafBinaural,
                binaural_renderer: super::super::BinauralRenderer::Room,
                room: std::path::Path::new(env!("MACINRENDER_CORE_SOURCE"))
                    .join("tests/fixtures/room")
                    .join(room)
                    .join("room.json")
                    .to_string_lossy()
                    .into_owned(),
                ..Default::default()
            };
            let t = Timeline {
                start: 321,
                end: 8 * 1536 - 5,
                rate: 44_100,
                fps: 30,
            };
            let mut samples = 0;
            let mut peak = 0_f32;
            walk(
                &source,
                t,
                Some(&settings),
                false,
                &AtomicBool::default(),
                |event| {
                    if let Event::Stereo(pcm) = event {
                        samples += pcm.len() as u64 / 2;
                        for s in pcm {
                            assert!(s.is_finite());
                            peak = peak.max(s.abs());
                        }
                    }
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(samples, t.at_rate(t.end, rate) - t.at_rate(t.start, rate));
            assert!(peak > 1e-5);
        }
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
