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

/// Inspect the actual decoder selection before a noninteractive export.
/// A raw stream can report its end via the index, or only at EOF. Drain its
/// bounded scene queue while waiting, without retaining the audio.
#[cfg(video_export)]
pub(crate) fn probe(
    source: &PlaybackSource,
    stop: &AtomicBool,
) -> Result<(crate::decoder::DecodeMetrics, u64), String> {
    let mut decoder = DecoderController::new();
    decoder.ensure_open_source(source);
    let reader = decoder.scene_reader();
    let mut last = 0;
    loop {
        check_cancel(stop)?;
        decoder.poll();
        let snapshot = decoder.snapshot();
        if matches!(
            snapshot.phase(),
            DecodePhase::Failed | DecodePhase::Unavailable
        ) {
            return Err(snapshot.detail().unwrap_or("Cannot open source").into());
        }
        if let Some(metrics) = snapshot.metrics()
            && metrics.sample_rate() != 0
            && metrics.scene_signature().is_some()
            && let Some(duration) = metrics.duration_frames()
        {
            return Ok((metrics.clone(), duration));
        }
        if let Some(block) = reader.try_pop() {
            last = last.max(
                (block.start_frame() + i64::from(block.duration_frames()))
                    .max(0)
                    .cast_unsigned(),
            );
        } else if reader.is_end_of_stream() {
            decoder.poll();
            let snapshot = decoder.snapshot();
            let metrics = snapshot.metrics().ok_or_else(|| {
                snapshot
                    .detail()
                    .unwrap_or("Cannot read media duration")
                    .to_owned()
            })?;
            return Ok((metrics.clone(), metrics.duration_frames().unwrap_or(last)));
        } else {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

/// What a [`walk`] renders to stereo.
#[cfg(video_export)]
#[derive(Clone, Copy)]
pub struct Binaural<'a> {
    pub settings: &'a OutputSettings,
    /// Where the listener faces at a sample of the source: yaw, pitch and roll.
    /// Without it they face the front throughout.
    pub facing: Option<&'a dyn Fn(u64) -> [f32; 3]>,
}
#[cfg(video_export)]
impl<'a> From<&'a OutputSettings> for Binaural<'a> {
    fn from(settings: &'a OutputSettings) -> Self {
        Self {
            settings,
            facing: None,
        }
    }
}

/// What the pictures of a [`walk`] show.
#[cfg(video_export)]
#[derive(Clone, Copy)]
pub enum Pictures<'a> {
    Off,
    /// The elements of the programme.
    Scene,
    /// The room's virtual speakers under these settings. A programme in
    /// channels has none and is shown as it is.
    Speakers(&'a OutputSettings),
}

struct AudioStream<'a> {
    settings: &'a OutputSettings,
    clock: Timeline,
    session: OfflineSession,
    renderer: RendererSettings,
    spatial_lfe: bool,
    position: u64,
    start: u64,
    end: u64,
    input: i64,
    signature: Option<SceneSignature>,
    buffer: Vec<f32>,
    #[cfg(video_export)]
    facing: Option<&'a dyn Fn(u64) -> [f32; 3]>,
    #[cfg(video_export)]
    pose: [f32; 3],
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
            clock: t,
            session,
            renderer,
            spatial_lfe,
            position: 0,
            start: t.at_rate(t.start, rate),
            end: t.at_rate(t.end, rate),
            input: 0,
            signature: None,
            buffer: vec![0.0; 4096 * channels],
            #[cfg(video_export)]
            facing: None,
            #[cfg(video_export)]
            pose: [0.; 3],
        })
    }

    /// Sample the middle of the input actually being submitted. An edit-list
    /// gap has its own blocks, and overlapping input has already been trimmed.
    #[cfg(video_export)]
    fn face_block(
        &mut self,
        frames: u32,
        stop: &AtomicBool,
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(facing) = self.facing else {
            return Ok(());
        };
        let pose = facing(self.input.cast_unsigned() + u64::from(frames / 2));
        if pose.map(f32::to_bits) == self.pose.map(f32::to_bits) {
            return Ok(());
        }
        while !self.session.face(pose)? {
            self.wait(stop, sink)?;
        }
        self.pose = pose;
        Ok(())
    }

    fn pull(
        &mut self,
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(usize, bool), String> {
        self.pull_until(u64::MAX, sink)
    }

    fn pull_until(
        &mut self,
        boundary: u64,
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(usize, bool), String> {
        let channels = self.session.channels();
        let remaining = usize::try_from(boundary - self.position).unwrap_or(usize::MAX);
        let frames = remaining.min(self.buffer.len() / channels);
        let p = self.session.pull(&mut self.buffer[..frames * channels])?;
        let next = self.position + p.frames as u64;
        let a = self.start.max(self.position);
        let b = self.end.min(next);
        if b > a {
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

    /// A room binds field levels to element IDs at creation. A change of bed
    /// can reassign those IDs. Stop at the absolute converted boundary so the
    /// old room's tail never enters the next section or the headphone filter.
    fn rebind_room(
        &mut self,
        sig: &SceneSignature,
        stop: &AtomicBool,
        sink: &mut impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(), String> {
        let boundary = self
            .clock
            .at_rate(self.input.cast_unsigned(), self.session.output_rate());
        self.session.producer().end(1, self.input)?;
        while self.position < boundary {
            check_cancel(stop)?;
            let (n, done) = self.pull_until(boundary, sink)?;
            if done && self.position < boundary {
                return Err("Room ended before the layout change".into());
            }
            if n == 0 {
                thread::sleep(Duration::from_millis(1));
            }
        }
        check_cancel(stop)?;
        self.renderer = self.settings.renderer_for(Some(sig));
        self.session.rebind_room(&self.renderer, boundary)?;
        #[cfg(video_export)]
        {
            // A fresh room faces front until the first heading is submitted.
            self.pose = [0.; 3];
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
            if self.renderer.room.is_some()
                && let Some(previous) = &self.signature
                && !self.settings.same_room_channels(previous, sig)
            {
                self.rebind_room(sig, stop, sink)?;
            }
            configure_generation(self.session.producer(), 1, sig, &self.renderer)?;
            self.signature = Some(sig.clone());
        }
        let gap_end = end.min(block.start_frame());
        while self.input < gap_end {
            check_cancel(stop)?;
            let n = u32::try_from((gap_end - self.input).min(1024)).expect("short positive gap");
            #[cfg(video_export)]
            self.face_block(n, stop, sink)?;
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
        #[cfg(video_export)]
        self.face_block(block.duration_frames() - offset, stop, sink)?;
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
    audio: Option<Binaural<'_>>,
    pictures: Pictures<'_>,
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
    let facing = audio.and_then(|audio| audio.facing);
    let settings = audio.map(|audio| {
        let mut settings = audio.settings.clone();
        settings.mode = SpatialBackendKind::SafBinaural;
        settings
    });
    let mut audio = None;
    let mut speakers = match pictures {
        Pictures::Speakers(settings) => Some(macinrender::StageMix::new(settings)),
        Pictures::Off | Pictures::Scene => None,
    };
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
                let mut stream = AudioStream::new(settings, settings.renderer_for(Some(&sig)), t)?;
                stream.facing = facing;
                audio = Some(stream);
            }
            let audio = audio.as_mut().unwrap();
            let mut stereo = |pcm: &[f32]| sink(Event::Stereo(pcm));
            audio.submit(&block, &sig, end, stop, &mut stereo)?;
        }
        if matches!(pictures, Pictures::Off) {
            position = limit;
        } else {
            picture.lfe_channel_labels = sig.lfe_channel_labels;
            let (block, sig) = if let Some(speakers) = &mut speakers {
                let block = speakers.channels(block, &sig)?;
                let sig = SceneSignature::from_block(&block);
                (block, sig)
            } else {
                (block, sig)
            };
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
            } else if audio.renderer.room.is_none()
                && audio.signature.as_ref() != Some(&sig)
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

    fn on_speakers() -> OutputSettings {
        OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            binaural_renderer: crate::backend::BinauralRenderer::Room,
            room_objects: crate::backend::ObjectInput::Speakers,
            ..Default::default()
        }
    }

    fn render_blocks(settings: &OutputSettings, blocks: &[DecodedSceneBlock]) -> Vec<f32> {
        let last = blocks.last().unwrap();
        let t = Timeline {
            start: 0,
            end: u64::try_from(last.start_frame()).unwrap() + u64::from(last.duration_frames()),
            rate: last.sample_rate(),
            fps: 30,
        };
        let first = SceneSignature::from_block(&blocks[0]);
        let mut stream =
            AudioStream::new(settings, settings.renderer_for(Some(&first)), t).unwrap();
        let frames = stream.end;
        let mut pcm = Vec::new();
        let mut sink = |samples: &[f32]| {
            pcm.extend_from_slice(samples);
            Ok(())
        };
        let stop = AtomicBool::new(false);
        for block in blocks {
            let sig = SceneSignature::from_block(block);
            stream
                .submit(block, &sig, i64::MAX, &stop, &mut sink)
                .unwrap();
        }
        stream.finish(&stop, &mut sink).unwrap();
        assert_eq!(pcm.len() as u64, frames * 2);
        pcm
    }

    #[test]
    fn a_shared_subwoofer_receives_a_single_lfe_once_in_every_virtual_layout() {
        use crate::decoder::{SceneLfePcm, SpatialObjectState};
        let mut impulse = vec![0.; 1024];
        impulse[3] = 0.1;
        let state = SpatialObjectState::new(true, None, Some(1.), true);
        let lfe = SceneLfePcm::new(9, Some(state), impulse);
        let blocks = [DecodedSceneBlock::new(
            48_000,
            0,
            1024,
            1,
            0,
            None,
            true,
            vec![],
            Some(lfe),
            vec![],
        )];
        let render = |room_speakers| {
            let settings = OutputSettings {
                room: crate::backend::TEST_ROOM.into(),
                room_speakers,
                ..on_speakers()
            };
            render_blocks(&settings, &blocks)
        };
        let [reference, wide, dual] = crate::backend::SpeakerLayout::ROOM.map(render);
        assert!(reference.iter().any(|x| x.abs() > 1e-3));
        for pcm in [wide, dual] {
            assert!(reference.iter().zip(pcm).all(|(a, b)| (a - b).abs() < 1e-6));
        }
    }

    #[test]
    fn room_levels_follow_speakers_after_a_stereo_section_on_both_clocks() {
        use crate::backend::RoomChannelOverride;
        use crate::decoder::{SceneObjectPcm, SpatialObjectState, SpatialPosition};
        let stereo = crate::apac::Layout::from_core(
            &apac_core::model::ChannelLayout::discrete(2).unwrap(),
            2,
        )
        .unwrap();
        let original = OutputSettings {
            room: crate::backend::TEST_ROOM.into(),
            ..on_speakers()
        };
        let mut dry = original.clone();
        let mut centre = RoomChannelOverride::default();
        centre.early.muted = true;
        centre.late.muted = true;
        dry.room_levels.set_channel("M+000", centre);

        for rate in [48_000, 44_100] {
            let object = |start| {
                let state = SpatialObjectState::new(
                    true,
                    Some(SpatialPosition::new(0., 1., 0.)),
                    Some(1.),
                    true,
                );
                let mut pcm = vec![0.; 4096];
                pcm[16] = 0.3;
                DecodedSceneBlock::new(
                    rate,
                    start,
                    4096,
                    1,
                    0,
                    None,
                    true,
                    vec![SceneObjectPcm::new(70, Some(state), pcm)],
                    None,
                    vec![],
                )
            };
            // A fractional boundary on the 44.1 kHz clock. After switching,
            // the centre must sound exactly like the isolated dry section.
            let bed = stereo.scene_block(rate, 0, &vec![0.; 2 * 1025]).unwrap();
            let joined = render_blocks(&dry, &[bed, object(1025)]);
            let reference = render_blocks(&dry, &[object(0)]);
            let wet = render_blocks(&original, &[object(0)]);
            assert!(
                wet.iter()
                    .zip(&reference)
                    .any(|(a, b)| (a - b).abs() > 1e-4)
            );
            let boundary = (1025 * 48_000usize).div_ceil(rate as usize) * 2;
            assert!(joined[..boundary].iter().all(|s| s.abs() < 1e-7));
            let tail = &joined[boundary..];
            assert!(tail.iter().any(|s| s.abs() > 1e-3));
            assert!(
                tail.iter()
                    .zip(&reference)
                    .all(|(a, b)| (a - b).abs() < 1e-6),
                "{rate}"
            );
        }
    }

    #[test]
    fn pictures_can_show_the_virtual_speakers_that_play_the_objects() {
        // Three objects of the demo, all in front of the listener.
        let timeline = Timeline {
            start: 19_200,
            end: 28_800,
            rate: 48_000,
            fps: 30,
        };
        let settings = on_speakers();
        let taken = |pictures| {
            let mut taken = Vec::new();
            let stop = AtomicBool::new(false);
            walk(
                &PlaybackSource::Demo,
                timeline,
                None,
                pictures,
                &stop,
                |event| {
                    if let Event::Picture(_, picture) = event {
                        taken.push(picture.clone());
                    }
                    Ok(())
                },
            )
            .unwrap();
            taken
        };
        let objects = taken(Pictures::Scene);
        let speakers = taken(Pictures::Speakers(&settings));
        assert_eq!((objects.len(), speakers.len()), (6, 6));
        let power = |picture: &Picture| -> f64 {
            let slots = 0..picture.scene.objects().len();
            slots
                .map(|slot| picture.scene.window_energy(slot, 4_800).sum_squares)
                .sum()
        };
        for (objects, speakers) in objects.iter().zip(&speakers) {
            let names = |picture: &Picture| -> Vec<_> {
                let elements = picture.scene.objects().iter();
                elements.map(|element| element.channel_label).collect()
            };
            assert!(names(objects).iter().all(Option::is_none));
            let layout = [
                "L", "R", "C", "Ls", "Rs", "Rls", "Rrs", "Vhl", "Vhr", "Ltr", "Rtr",
            ];
            assert_eq!(names(speakers), layout.map(Some));
            // The mix keeps the power of an object. Where two of them meet in one
            // speaker, that is not exactly the sum of theirs.
            let share = power(speakers) / power(objects);
            assert!((0.8..1.25).contains(&share), "{share}");
            // What nobody is panned to is silent, not almost silent.
            assert!((5..11).all(|slot| speakers.scene.sample_peak(slot) == 0.0));
            // The subwoofer is the programme's.
            let lfe = |picture: &Picture| {
                let slot = crate::scene_view::LFE_METER_SLOT;
                let lfes = picture.scene.lfes().map(|lfe| lfe.element_id);
                (
                    lfes.collect::<Vec<_>>(),
                    picture.scene.sample_peak(slot).to_bits(),
                )
            };
            assert_eq!(lfe(objects), lfe(speakers));
        }
    }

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
        let source = PlaybackSource::Media(media);
        // A programme in channels has its own speakers in either view.
        let settings = on_speakers();
        for pictures in [Pictures::Scene, Pictures::Speakers(&settings)] {
            let mut count = 0;
            walk(
                &source,
                timeline,
                None,
                pictures,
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
    }

    #[cfg(feature = "openjoc")]
    #[test]
    fn a_leading_empty_edit_does_not_shift_the_first_audible_heading() {
        // The fixture has a 48 kHz movie clock and a 1000-sample media edit.
        // Extend only its leading empty edit to one second.
        let mut data = include_bytes!("../../tests/fixtures/openjoc/edited-joc.m4a").to_vec();
        for (tag, offset, duration) in [
            (b"elst", 12, 48_000_u32),
            (b"tkhd", 24, 49_000),
            (b"mvhd", 20, 49_000),
        ] {
            let at = data.windows(4).position(|b| b == tag).unwrap() + offset;
            data[at..at + 4].copy_from_slice(&duration.to_be_bytes());
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("gap.m4a");
        std::fs::write(&file, data).unwrap();
        let source = PlaybackSource::Media(crate::media::MediaSource::new(&file));
        let settings = OutputSettings {
            sofa: super::super::TEST_SOFA.into(),
            binaural_renderer: super::super::BinauralRenderer::SafHrtf,
            ..Default::default()
        };
        for (end, last) in [(48_000, 47_552), (49_000, 48_500)] {
            let at = std::cell::Cell::new(0);
            let facing = |sample| {
                at.set(sample);
                [0.; 3]
            };
            walk(
                &source,
                Timeline {
                    start: 0,
                    end,
                    rate: 48_000,
                    fps: 60,
                },
                Some(Binaural {
                    settings: &settings,
                    facing: Some(&facing),
                }),
                Pictures::Off,
                &AtomicBool::default(),
                |_| Ok(()),
            )
            .unwrap();
            assert_eq!(at.get(), last);
        }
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
            let render = |facing: Option<&dyn Fn(u64) -> [f32; 3]>| {
                let mut samples = Vec::new();
                walk(
                    &source,
                    t,
                    Some(Binaural {
                        settings: &settings,
                        facing,
                    }),
                    Pictures::Off,
                    &AtomicBool::default(),
                    |event| {
                        if let Event::Stereo(pcm) = event {
                            samples.extend_from_slice(pcm);
                        }
                        Ok(())
                    },
                )
                .unwrap();
                assert_eq!(
                    samples.len() as u64 / 2,
                    t.at_rate(t.end, rate) - t.at_rate(t.start, rate)
                );
                assert!(samples.iter().all(|s| s.is_finite()));
                assert!(samples.iter().any(|s| s.abs() > 1e-5));
                samples
            };
            let front = render(None);
            // The filter still holds the previous block when the turn arrives.
            // It must keep the old heading until the new block's first sample.
            let change = 4 * 1536;
            let turned = render(Some(&|at| {
                if at < change { [0.; 3] } else { [90., 0., 0.] }
            }));
            let first = front
                .iter()
                .zip(&turned)
                .position(|(a, b)| (a - b).abs() > 1e-6)
                .expect("the listener turned") as u64
                / 2;
            let boundary = t.at_rate(change, rate) - t.at_rate(t.start, rate);
            assert!(
                first >= boundary,
                "{rate} Hz: changed at {first} before {boundary}"
            );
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
            Some((&settings).into()),
            Pictures::Scene,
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

    /// A stretch of the demo for a listener who faces this way.
    fn heard(facing: Option<&dyn Fn(u64) -> [f32; 3]>) -> Vec<f32> {
        let settings = OutputSettings {
            sofa: super::super::TEST_SOFA.into(),
            binaural_renderer: super::super::BinauralRenderer::SafHrtf,
            ..Default::default()
        };
        let mut samples = Vec::new();
        walk(
            &PlaybackSource::Demo,
            Timeline {
                start: 4_800,
                end: 28_800,
                rate: 48_000,
                fps: 30,
            },
            Some(Binaural {
                settings: &settings,
                facing,
            }),
            Pictures::Off,
            &AtomicBool::new(false),
            |event| {
                if let Event::Stereo(pcm) = event {
                    samples.extend_from_slice(pcm);
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(samples.len(), 2 * 24_000);
        samples
    }

    #[test]
    fn the_listener_turns_in_the_block_the_picture_turns_in_every_time() {
        // For a while after a heading the renderer works in shorter pieces,
        // which only rounds differently, some 150 dB down.
        const ALIKE: f32 = 1e-6;
        let apart = |a: &[f32], b: &[f32]| a.iter().zip(b).position(|(a, b)| (a - b).abs() > ALIKE);
        let front = heard(None);
        assert_eq!(apart(&heard(Some(&|_| [0.; 3])), &front), None);
        let left = heard(Some(&|_| [90., 0., 0.]));
        assert!(apart(&left, &front).is_some());

        // Everything before the turn is through before the heading changes, so
        // it does not depend on how far ahead of the renderer the walk is.
        let turning = |sample: u64| [if sample < 16_800 { 90. } else { 0. }, 0., 0.];
        let turned = heard(Some(&turning));
        assert_eq!(apart(&heard(Some(&turning)), &turned), None);
        let frame = apart(&turned, &left).expect("the turn is heard") / 2;
        assert!((12_000 - 2_048..12_000 + 2_048).contains(&frame), "{frame}");
    }
}
