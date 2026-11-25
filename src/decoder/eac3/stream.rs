//! File lifecycle and sample-exact seeking on the existing decoder worker.
use super::input::AU_SAMPLES;
use super::seek::{SeekIndex, Start};
use super::{Engine, EngineConfig, Info, Input, Mode};
use crate::decoder::metadata::{remaining_ramps, state_at_updates};
use crate::decoder::worker::{
    RunControl, enqueue_block, initial_metrics, pending_command, send_failure, send_progress,
};
use crate::decoder::{
    DecodeContainer, DecodeMetrics, DecodePhase, DecodedSceneBlock, PlaybackKey, SceneSignature,
    SharedSceneQueue, WorkerCommand, WorkerEvent, WorkerEventKind,
};
use crate::media::MediaSource;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, Sender},
};
use std::thread;

struct Worker<'a> {
    key: PlaybackKey,
    commands: &'a Receiver<WorkerCommand>,
    events: &'a Sender<WorkerEvent>,
    queue: &'a SharedSceneQueue,
}

impl Worker<'_> {
    fn enqueue(
        &self,
        path: &Path,
        block: DecodedSceneBlock,
        metrics: &mut DecodeMetrics,
    ) -> Result<RunControl, String> {
        enqueue_block(
            self.key,
            Some(path),
            block,
            metrics,
            self.commands,
            self.events,
            self.queue,
        )
    }

    fn end(&self, path: &Path, metrics: &DecodeMetrics) -> RunControl {
        self.queue.mark_end_of_stream(self.key);
        send_progress(
            self.key,
            Some(path),
            DecodePhase::EndOfStream,
            metrics,
            self.events,
        );
        RunControl::Complete
    }
}

pub(in crate::decoder) struct Stream {
    pub(in crate::decoder) path: PathBuf,
    input: Arc<Input>,
    info: Info,
    config: EngineConfig,
    first: Option<(Engine, Vec<DecodedSceneBlock>)>,
    seeks: Arc<SeekIndex>,
    signature: Option<SceneSignature>,
    presentation_end: Option<i64>,
    cancel: Arc<AtomicBool>,
}

impl Stream {
    pub(in crate::decoder) fn open(
        key: PlaybackKey,
        media: &MediaSource,
        events: &Sender<WorkerEvent>,
    ) -> Result<Self, String> {
        let input = Arc::new(Input::new(media.open()?)?);
        let mut cursor = input.cursor()?;
        let (au, pts) = cursor.next(0)?.ok_or("Empty E-AC-3 track")?;
        let (engine, info, blocks) = Engine::start(&au, pts, cursor.joc_hint())
            .map_err(|e| format!("AU 0 at {pts} samples: {e}"))?;
        let cancel = Arc::new(AtomicBool::new(false));
        let seeks = Arc::new(SeekIndex::new(&cancel));
        let duration = cursor.duration();
        let presentation_end = duration
            .map(i64::try_from)
            .transpose()
            .map_err(|e| e.to_string())?;
        drop(cursor);
        if let Some(duration) = duration {
            publish_index(events, key, Ok(duration));
        } else {
            let input = Arc::clone(&input);
            let cancel = cancel.clone();
            let events = events.clone();
            let rate = info.rate;
            thread::Builder::new()
                .name("ec3-duration".into())
                .spawn(move || {
                    let index = input.index_raw(rate, || cancel.load(Ordering::Relaxed));
                    if !cancel.load(Ordering::Relaxed) {
                        publish_index(&events, key, index);
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        if !engine.can_restart_here() {
            seeks.index_objects(
                &input,
                &engine.config,
                input_end(presentation_end, info.mode),
            );
        }
        Ok(Self {
            path: media.path().to_owned(),
            input,
            info,
            config: engine.config.clone(),
            signature: blocks.first().map(SceneSignature::from_block),
            presentation_end,
            first: Some((engine, blocks)),
            seeks,
            cancel,
        })
    }

    pub(in crate::decoder) fn decode_from(
        &mut self,
        key: PlaybackKey,
        target: u64,
        commands: &Receiver<WorkerCommand>,
        events: &Sender<WorkerEvent>,
        queue: &SharedSceneQueue,
    ) -> RunControl {
        let worker = Worker {
            key,
            commands,
            events,
            queue,
        };
        match self.decode(target, &worker) {
            Ok(control) => control,
            Err(_) if queue.snapshot(key).is_none() => {
                pending_command(commands).unwrap_or(RunControl::Complete)
            }
            Err(error) => {
                send_failure(key, Some(&self.path), error, events);
                RunControl::Complete
            }
        }
    }

    fn initial_progress(
        &self,
        key: PlaybackKey,
        target: u64,
        events: &Sender<WorkerEvent>,
        duration: Option<u64>,
    ) -> DecodeMetrics {
        let mut metrics = initial_metrics(
            if self.input.file.is_raw_ec3() {
                DecodeContainer::RawEac3
            } else {
                DecodeContainer::Eac3Mp4
            },
            self.info.rate,
            duration,
            Some(0),
            duration.is_none(),
            target,
        );
        metrics.openjoc_mode = Some(self.info.label().into());
        if let Some(signature) = &self.signature {
            metrics.object_count = signature.object_element_ids().len();
            metrics.has_lfe = !signature.lfe_element_ids().is_empty();
            metrics.state_complete = true;
            metrics.scene_signature = Some(signature.clone());
        }
        // The controller has already published Seeking with the retained metrics.
        // Keep that state through preroll until the target block is queued.
        if target == 0 {
            send_progress(
                key,
                Some(&self.path),
                DecodePhase::Buffering,
                &metrics,
                events,
            );
        }
        metrics
    }

    fn decode(&mut self, target: u64, worker: &Worker<'_>) -> Result<RunControl, String> {
        let input = Arc::clone(&self.input);
        let cursor = input.cursor()?;
        let duration = cursor.duration().or_else(|| input.raw_duration());
        let mut metrics = self.initial_progress(worker.key, target, worker.events, duration);
        let at_end = duration == Some(target);
        if at_end && metrics.scene_signature.is_some() {
            metrics.decoded_frames = target;
            return Ok(worker.end(&self.path, &metrics));
        }
        let target = i64::try_from(target).map_err(|e| e.to_string())?;
        let end = input_end(self.presentation_end, self.info.mode);
        let mut interrupt = None;
        let prepared = self.seeks.start(
            &input,
            cursor,
            &self.config,
            if at_end { 0 } else { target },
            end,
            &mut || {
                interrupt = pending_command(worker.commands);
                interrupt.is_some() || worker.queue.snapshot(worker.key).is_none()
            },
        );
        if let Some(control) = interrupt {
            return Ok(control);
        }
        self.decode_packets(prepared?, metrics, target, end, worker)
    }

    fn decode_packets(
        &mut self,
        start: Start<'_>,
        mut metrics: DecodeMetrics,
        target: i64,
        input_end: Option<i64>,
        worker: &Worker<'_>,
    ) -> Result<RunControl, String> {
        let Start {
            mut cursor,
            mut unit,
            engine,
            preroll_units,
        } = start;
        metrics.decoded_access_units = preroll_units;
        let (mut session, mut initial_blocks) = if let Some(engine) = engine {
            (Some(engine), None)
        } else if let Some((engine, blocks)) = self.first.take() {
            (Some(engine), Some(blocks))
        } else {
            (Some(Engine::fresh(self.config.clone())), None)
        };
        let mut clock = unit
            .checked_mul(AU_SAMPLES)
            .ok_or("E-AC-3 clock overflow")?;
        loop {
            if let Some(cmd) = pending_command(worker.commands) {
                return Ok(cmd);
            }
            let index = unit;
            let diagnostic = |e: &str, at: i64| {
                let millis = i128::from(at) * 1000 / i128::from(self.info.rate);
                format!("AU {index} at {at} samples ({millis} ms): {e}")
            };
            let next = cursor
                .next_before(clock, input_end)
                .map_err(|e| diagnostic(&e, i64::try_from(clock).unwrap_or(i64::MAX)))?;
            let eof = next.is_none();
            let blocks = if let Some((packet, start)) = next {
                let length = packet.unit.samples;
                let blocks = if let Some(blocks) = initial_blocks.take() {
                    blocks
                } else {
                    session
                        .as_mut()
                        .expect("session is only drained at EOF")
                        .decode(&packet, start)
                        .map_err(|e| diagnostic(&e.to_string(), start))?
                };
                clock = clock
                    .checked_add(u64::from(length))
                    .ok_or("E-AC-3 clock overflow")?;
                metrics.decoded_access_units += 1;
                unit += 1;
                self.seeks
                    .record(unit, session.as_ref().expect("live decoder"), true);
                blocks
            } else {
                session
                    .take()
                    .ok_or("Empty E-AC-3 track")?
                    .finish()
                    .map_err(|e| {
                        diagnostic(&e.to_string(), i64::try_from(clock).unwrap_or(i64::MAX))
                    })?
            };
            for mut block in blocks {
                if self.signature.is_none() {
                    self.signature = Some(SceneSignature::from_block(&block));
                }
                if metrics.duration_frames == Some(metrics.target_frame) {
                    update_metrics(&mut metrics, &block);
                    metrics.decoded_frames = metrics.target_frame;
                    return Ok(worker.end(&self.path, &metrics));
                }
                if !trim_before(&mut block, cursor.visible_start()) {
                    continue;
                }
                if self
                    .presentation_end
                    .is_some_and(|end| !block.truncate_at(end))
                {
                    continue;
                }
                update_metrics(&mut metrics, &block);
                if block
                    .start_frame()
                    .saturating_add(i64::from(block.duration_frames()))
                    <= target
                {
                    continue;
                }
                let control = worker.enqueue(&self.path, block, &mut metrics)?;
                if !matches!(control, RunControl::Complete) {
                    return Ok(control);
                }
            }
            if eof || metrics.duration_frames == Some(metrics.decoded_frames) {
                return Ok(worker.end(&self.path, &metrics));
            }
        }
    }
}

fn input_end(end: Option<i64>, mode: Mode) -> Option<i64> {
    // QMF output lags its causal input. Read the real lookahead for samples
    // inside an edit, then flush only the retained interval.
    let lookahead = if mode == Mode::Objects {
        i64::try_from(openjoc_api::QMF_LATENCY_SAMPLES).expect("fixed QMF latency fits i64")
    } else {
        0
    };
    end.map(|end| end.saturating_add(lookahead))
}

fn update_metrics(metrics: &mut DecodeMetrics, block: &DecodedSceneBlock) {
    if metrics.scene_signature.is_none() {
        metrics.scene_signature = Some(SceneSignature::from_block(block));
        metrics.object_count = block.objects().len();
        metrics.has_lfe = !block.lfes().is_empty();
        metrics.state_complete = block.state_complete();
    }
    metrics.decoded_scene_frames += 1;
    metrics.decoded_frames = u64::try_from(
        block
            .start_frame()
            .saturating_add(i64::from(block.duration_frames())),
    )
    .unwrap_or(0);
    metrics.metadata_updates += block.metadata_updates().len() as u64;
}

fn publish_index(events: &Sender<WorkerEvent>, key: PlaybackKey, result: Result<u64, String>) {
    let (duration_frames, error) = match result {
        Ok(frames) => (Some(frames), None),
        Err(e) => (None, Some(e)),
    };
    let _ = events.send(WorkerEvent {
        kind: WorkerEventKind::IndexFinished {
            request_id: key.request_id(),
            duration_frames,
            seekable_from_frame: duration_frames.map(|_| 0),
            error,
        },
    });
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Preserve the state at the first media-backed sample, including ramps
/// already in flight across MP4 priming or a leading empty edit.
fn trim_before(block: &mut DecodedSceneBlock, start: i64) -> bool {
    if block.start_frame >= start {
        return true;
    }
    let skip = u32::try_from(start.saturating_sub(block.start_frame)).unwrap_or(u32::MAX);
    if skip >= block.duration_frames {
        return false;
    }
    let mut events = Vec::new();
    for id in block
        .objects
        .iter()
        .map(|o| o.element_id)
        .chain(block.lfes.iter().map(|l| l.element_id))
    {
        events.extend(remaining_ramps(block, id, skip).into_iter().flatten());
    }
    let cut = |id, initial: &mut Option<_>, plane: &mut Vec<f32>| {
        *initial = state_at_updates(&block.metadata_updates, id, *initial, skip);
        plane.drain(..skip as usize);
    };
    for object in &mut block.objects {
        cut(
            object.element_id,
            &mut object.initial_state,
            &mut object.samples,
        );
    }
    for lfe in &mut block.lfes {
        cut(lfe.element_id, &mut lfe.initial_state, &mut lfe.samples);
    }
    for mut event in block
        .metadata_updates
        .drain(..)
        .filter(|e| e.offset_frames >= skip)
    {
        event.offset_frames -= skip;
        events.push(event);
    }
    block.metadata_updates = events;
    block.start_frame = start;
    block.duration_frames -= skip;
    true
}
