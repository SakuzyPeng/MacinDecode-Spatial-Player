//! Restore a sequential decoder checkpoint, or rebuild it locally when the
//! packets themselves fully specify the state. Trial PCM never enters the FIFO.
use super::input::{AU_SAMPLES, Cursor};
use super::{Engine, EngineConfig, Input, Mode};
use crate::decoder::lock_recover;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::thread;

const MIN_INTERVAL: u64 = 64;
const MAX_CHECKPOINTS: usize = 32;
const RECENT_CHECKPOINTS: usize = 4;

struct Cache {
    stride: u64,
    points: BTreeMap<u64, Arc<Engine>>,
    // Keep short backward drags cheap even after thinning a long track's index.
    recent: VecDeque<(u64, Arc<Engine>)>,
}

impl Cache {
    fn before(&self, target: u64) -> Option<(u64, Arc<Engine>)> {
        let global = self
            .points
            .range(..=target)
            .next_back()
            .map(|(&unit, engine)| (unit, engine));
        self.recent
            .iter()
            .filter(|(u, _)| *u <= target)
            .map(|(unit, engine)| (*unit, engine))
            .chain(global)
            .max_by_key(|(unit, _)| *unit)
            .map(|(unit, engine)| (unit, Arc::clone(engine)))
    }
}

pub(super) struct SeekIndex {
    cache: Mutex<Cache>,
    background: Once,
    stop: Arc<AtomicBool>,
}

pub(super) struct Start<'a> {
    pub cursor: Cursor<'a>,
    pub unit: u64,
    pub engine: Option<Engine>,
    pub preroll_units: u64,
}

impl SeekIndex {
    pub(super) fn new(stop: &Arc<AtomicBool>) -> Self {
        Self {
            cache: Mutex::new(Cache {
                stride: MIN_INTERVAL,
                points: BTreeMap::new(),
                recent: VecDeque::new(),
            }),
            background: Once::new(),
            stop: Arc::clone(stop),
        }
    }

    // The cursor at unit N reads the next AU after this exact engine state,
    // including any rows/metadata still awaiting their QMF lookahead.
    pub(super) fn record(&self, unit: u64, engine: &Engine, foreground: bool) {
        if engine.objects.is_none() || !unit.is_multiple_of(MIN_INTERVAL) {
            return;
        }
        let mut cache = lock_recover(&self.cache);
        while unit.is_multiple_of(cache.stride)
            && !cache.points.contains_key(&unit)
            && cache.points.len() >= MAX_CHECKPOINTS
        {
            cache.stride *= 2;
            let stride = cache.stride;
            cache.points.retain(|i, _| i.is_multiple_of(stride));
        }
        let global = unit.is_multiple_of(cache.stride);
        if !global && !foreground {
            return;
        }
        let snapshot = cache
            .points
            .get(&unit)
            .cloned()
            .unwrap_or_else(|| Arc::new(engine.clone()));
        if global {
            cache
                .points
                .entry(unit)
                .or_insert_with(|| Arc::clone(&snapshot));
        }
        if foreground {
            cache.recent.retain(|(old, _)| *old != unit);
            if cache.recent.len() == RECENT_CHECKPOINTS {
                cache.recent.pop_front();
            }
            cache.recent.push_back((unit, snapshot));
        }
    }

    pub(super) fn start<'a>(
        self: &Arc<Self>,
        input: &'a Arc<Input>,
        cursor: Cursor<'a>,
        config: &EngineConfig,
        target: i64,
        input_end: Option<i64>,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<Start<'a>, String> {
        if target == 0 {
            return Ok(Start {
                cursor,
                unit: 0,
                engine: None,
                preroll_units: 0,
            });
        }
        let target_unit = cursor.target_unit(target, cancelled)?;
        let (saved, stride) = {
            let cache = lock_recover(&self.cache);
            (cache.before(target_unit), cache.stride)
        };
        let saved_unit = saved.as_ref().map_or(0, |(unit, _)| *unit);
        // One six-block AU replaces every base substream's TDAC overlap.
        // For objects, require three consecutive full matrix/metadata updates:
        // the first establishes the carried coefficients, the next replaces
        // the 640-sample analysis and synthesis histories, and the third
        // leaves the aligned pending frame and its OAMD state ready to resume.
        let warmup = if config.mode == Mode::Objects { 3 } else { 1 };
        let mut preroll_units = 0;
        if target_unit - saved_unit > warmup {
            let first = target_unit - warmup;
            let mut trial = input.cursor_at(first, cancelled)?;
            let mut engine = Engine::fresh(config.clone());
            let mut unit = first;
            while unit < target_unit {
                if cancelled() {
                    return Err("Cancelled".into());
                }
                let Ok(Some((packet, pts))) = trial.next_before(unit * AU_SAMPLES, input_end)
                else {
                    break;
                };
                if engine.decode(&packet, pts).is_err() {
                    break;
                }
                preroll_units += 1;
                if !engine.can_restart_here() {
                    break;
                }
                unit += 1;
            }
            if unit == target_unit {
                return Ok(Start {
                    cursor: trial,
                    unit,
                    engine: Some(engine),
                    preroll_units,
                });
            }
            // A sparse matrix, a crossing ramp, or an unsuccessful trial
            // requires the exact historical state. Build it progressively for
            // future seeks, and use the last available checkpoint right now.
            if config.mode == Mode::Objects && target_unit - saved_unit >= stride {
                self.index_objects(input, config, input_end);
            }
        }
        if let Some((unit, engine)) = saved {
            Ok(Start {
                cursor: input.cursor_at(unit, cancelled)?,
                unit,
                engine: Some((*engine).clone()),
                preroll_units,
            })
        } else {
            Ok(Start {
                cursor,
                unit: 0,
                engine: None,
                preroll_units,
            })
        }
    }

    pub(super) fn index_objects(
        self: &Arc<Self>,
        input: &Arc<Input>,
        config: &EngineConfig,
        input_end: Option<i64>,
    ) {
        self.background.call_once(|| {
            let (index, input) = (Arc::clone(self), Arc::clone(input));
            let config = config.clone();
            // Optional acceleration. Only foreground decoding reports a media
            // error. A failed scan still leaves its valid prefix seekable.
            let _ = thread::Builder::new()
                .name("ec3-seek-index".into())
                .stack_size(crate::decoder::worker::DECODE_STACK_BYTES)
                .spawn(move || {
                    let Ok(mut cursor) = input.cursor() else {
                        return;
                    };
                    let mut engine = Engine::fresh(config);
                    for unit in 0.. {
                        if index.stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let Ok(Some((packet, pts))) =
                            cursor.next_before(unit * AU_SAMPLES, input_end)
                        else {
                            break;
                        };
                        if engine.decode(&packet, pts).is_err() {
                            break;
                        }
                        index.record(unit + 1, &engine, false);
                    }
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::MediaSource;
    use std::path::Path;

    #[test]
    fn local_preroll_keeps_the_opening_object_binding() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/openjoc/seek-binding-change.ec3");
        let input = Arc::new(Input::new(MediaSource::new(&path).open().unwrap()).unwrap());
        let mut cursor = input.cursor().unwrap();
        let (first, pts) = cursor.next(0).unwrap().unwrap();
        let (engine, info, _) = Engine::start(&first, pts, cursor.joc_hint()).unwrap();
        assert_eq!(info.mode, Mode::Objects);
        assert!(info.relaxed.is_none());
        input.index_raw(info.rate, || false).unwrap();

        let boundary = 6;
        let mut suffix = input.cursor_at(boundary, &mut || false).unwrap();
        let (first, pts) = suffix.next(boundary * AU_SAMPLES).unwrap().unwrap();
        let (_, info, _) = Engine::start(&first, pts, suffix.joc_hint()).unwrap();
        assert_eq!(info.mode, Mode::Objects);
        assert!(info.relaxed.is_some());

        let index = Arc::new(SeekIndex::new(&Arc::new(AtomicBool::new(false))));
        for (target, expected_start) in [(5, 5), (boundary + 4, 0)] {
            let start = index
                .start(
                    &input,
                    input.cursor().unwrap(),
                    &engine.config,
                    (target * AU_SAMPLES).cast_signed(),
                    None,
                    &mut || false,
                )
                .unwrap();
            assert_eq!(start.unit, expected_start, "seek to AU {target}");
        }
    }

    #[test]
    fn background_checkpoints_cover_sparse_history_before_the_listener_gets_there() {
        use std::time::{Duration, Instant};

        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/seek-history.ec3");
        let input = Arc::new(Input::new(MediaSource::new(&path).open().unwrap()).unwrap());
        let mut cursor = input.cursor().unwrap();
        let (first, pts) = cursor.next(0).unwrap().unwrap();
        let (engine, info, _) = Engine::start(&first, pts, cursor.joc_hint()).unwrap();
        input.index_raw(info.rate, || false).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let index = Arc::new(SeekIndex::new(&stop));
        index.index_objects(&input, &engine.config, None);
        let deadline = Instant::now() + Duration::from_secs(90);
        while lock_recover(&index.cache).before(72).is_none() {
            assert!(Instant::now() < deadline, "background index timed out");
            thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::Relaxed);
        let start = index
            .start(
                &input,
                input.cursor().unwrap(),
                &engine.config,
                72 * AU_SAMPLES.cast_signed() + 13,
                None,
                &mut || false,
            )
            .unwrap();
        assert_eq!(start.unit, MIN_INTERVAL);
        assert!(start.engine.is_some());
    }

    #[test]
    fn thinning_the_global_index_preserves_recent_foreground_checkpoints() {
        let stop = Arc::new(AtomicBool::new(false));
        let index = SeekIndex::new(&stop);
        let engine = Engine::fresh(EngineConfig {
            mode: Mode::Objects,
            layout: (vec![], None),
            rate: 48_000,
            binding: None,
        });
        for i in 1..=65 {
            index.record(i * MIN_INTERVAL, &engine, true);
        }
        // Background scanning can run far ahead of the listener on a long file.
        for i in 66..=1000 {
            index.record(i * MIN_INTERVAL, &engine, false);
        }
        let cache = lock_recover(&index.cache);
        assert!(cache.stride > MIN_INTERVAL);
        assert!(cache.points.len() <= MAX_CHECKPOINTS);
        assert_eq!(cache.recent.len(), RECENT_CHECKPOINTS);
        assert_eq!(
            cache.before(65 * MIN_INTERVAL + 1).unwrap().0,
            65 * MIN_INTERVAL
        );
    }
}
