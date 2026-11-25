//! File lifecycle on the existing decoder worker. Replaying from the first AU
//! reconstructs the TDAC, QMF and OAMD history at an arbitrary seek target.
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
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, Sender},
};
use std::thread;

pub(in crate::decoder) struct Stream {
    pub(in crate::decoder) path: PathBuf,
    input: Input,
    info: Info,
    config: EngineConfig,
    first: Option<(Engine, Vec<DecodedSceneBlock>)>,
    cancel: Arc<AtomicBool>,
}

impl Stream {
    pub(in crate::decoder) fn open(
        key: PlaybackKey,
        media: &MediaSource,
        events: &Sender<WorkerEvent>,
    ) -> Result<Self, String> {
        let input = Input::new(media.open()?)?;
        let mut cursor = input.cursor()?;
        let (au, pts) = cursor.next(0)?.ok_or("Empty E-AC-3 track")?;
        let (engine, info, blocks) = Engine::start(&au, pts, cursor.joc_hint())
            .map_err(|e| format!("AU 0 at {pts} samples: {e}"))?;
        let cancel = Arc::new(AtomicBool::new(false));
        let duration = cursor.duration();
        drop(cursor);
        if let Some(duration) = duration {
            publish_index(events, key, Ok(duration));
        } else {
            let file = input.file.clone();
            let cancel = cancel.clone();
            let events = events.clone();
            let rate = info.rate;
            thread::Builder::new()
                .name("ec3-duration".into())
                .spawn(move || {
                    let index = (|| {
                        let input = Input::new(file)?;
                        let mut cursor = input.cursor()?;
                        let mut frames = 0u64;
                        while !cancel.load(Ordering::Relaxed) {
                            let Some((packet, _)) = cursor.next(frames)? else {
                                return Ok(frames);
                            };
                            if packet.unit.sample_rate != rate {
                                return Err("E-AC-3 sample rate changes during track".into());
                            }
                            frames = frames
                                .checked_add(u64::from(packet.unit.samples))
                                .ok_or("E-AC-3 duration overflow")?;
                        }
                        Err("Cancelled".into())
                    })();
                    if !cancel.load(Ordering::Relaxed) {
                        publish_index(&events, key, index);
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        Ok(Self {
            path: media.path().to_owned(),
            input,
            info,
            config: engine.config.clone(),
            first: Some((engine, blocks)),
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
        match self.decode(key, target, commands, events, queue) {
            Ok(control) => control,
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

    fn decode(
        &mut self,
        key: PlaybackKey,
        target: u64,
        commands: &Receiver<WorkerCommand>,
        events: &Sender<WorkerEvent>,
        queue: &SharedSceneQueue,
    ) -> Result<RunControl, String> {
        let mut cursor = self.input.cursor()?;
        let duration = cursor.duration();
        let presentation_end = duration
            .map(i64::try_from)
            .transpose()
            .map_err(|e| e.to_string())?;
        // QMF output lags its causal input. Preserve the real lookahead for
        // samples inside an edit, then flush only the retained interval.
        let lookahead = if self.info.mode == Mode::Objects {
            i64::try_from(openjoc_api::QMF_LATENCY_SAMPLES).expect("fixed QMF latency fits i64")
        } else {
            0
        };
        let input_end = presentation_end.map(|end| end.saturating_add(lookahead));
        let mut metrics = self.initial_progress(key, target, events, duration);
        let (mut session, mut initial_blocks) = match self.first.take() {
            Some((engine, blocks)) => (Some(engine), Some(blocks)),
            None => (Some(Engine::fresh(self.config.clone())), None),
        };
        let mut clock = 0u64;
        let target = i64::try_from(target).map_err(|e| e.to_string())?;
        loop {
            if let Some(cmd) = pending_command(commands) {
                return Ok(cmd);
            }
            let index = metrics.decoded_access_units;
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
                        .decode(&packet, index, start)
                        .map_err(|e| diagnostic(&e.to_string(), start))?
                };
                clock = clock
                    .checked_add(u64::from(length))
                    .ok_or("E-AC-3 clock overflow")?;
                metrics.decoded_access_units += 1;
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
                if !trim_before(&mut block, cursor.visible_start()) {
                    continue;
                }
                if presentation_end.is_some_and(|end| !block.truncate_at(end)) {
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
                let control = enqueue_block(
                    key,
                    Some(&self.path),
                    block,
                    &mut metrics,
                    commands,
                    events,
                    queue,
                )?;
                if !matches!(control, RunControl::Complete) {
                    return Ok(control);
                }
            }
            if eof || duration == Some(metrics.decoded_frames) {
                queue.mark_end_of_stream(key);
                send_progress(
                    key,
                    Some(&self.path),
                    DecodePhase::EndOfStream,
                    &metrics,
                    events,
                );
                return Ok(RunControl::Complete);
            }
        }
    }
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
