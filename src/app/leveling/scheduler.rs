//! The UI owns subscriptions, never decoder or renderer state. File identity
//! and cache probes run outside the render budget so Fast can start even when
//! every slot is busy. Only matching *complete* cache keys share a result.
use super::{
    LoudnessCache, Measurement, PlaybackSource, Profile, Progress, Report, Scan, State, offline,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Outcome = Result<Report, String>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Priority {
    Current,
    Next,
    Manual,
    Background,
}

struct Client {
    progress: Arc<Progress>,
    send: mpsc::Sender<Outcome>,
    priority: Priority,
}
impl Client {
    fn subscribed(&self) -> bool {
        !self.progress.stop.load(Relaxed)
    }
}

struct Target {
    key: String,
    profile: Profile,
    stop: AtomicBool,
}

impl Target {
    fn save(
        &self,
        source: &PlaybackSource,
        levels: offline::Levels,
        cache: &LoudnessCache,
    ) -> Outcome {
        let (loudness, peak) = levels?;
        offline::check_cancel(&self.stop)?;
        if self.profile.key(source)? != self.key {
            return Err("Audio configuration files changed during analysis".into());
        }
        let measurement = Measurement {
            lufs: (loudness != f64::NEG_INFINITY).then_some(loudness),
            peak,
        };
        if !measurement.valid() {
            return Err("Invalid loudness measurement".into());
        }
        let value = serde_json::to_string(&measurement).map_err(|e| e.to_string())?;
        offline::check_cancel(&self.stop)?;
        let warning = cache.store(&self.key, value).err();
        Ok(Report {
            measurement,
            cached: false,
            warning,
        })
    }
}

struct Output {
    target: Arc<Target>,
    clients: Vec<Client>,
}

impl Output {
    fn probe(
        source: &PlaybackSource,
        profile: Profile,
        client: Client,
        cache: &LoudnessCache,
    ) -> Option<Self> {
        if !client.subscribed() {
            return None;
        }
        let key = match profile.key(source) {
            Ok(key) => key,
            Err(e) => {
                let _ = client.send.send(Err(e));
                return None;
            }
        };
        if let Ok(Some(measurement)) = Measurement::lookup(cache, &key) {
            let _ = client.send.send(Ok(Report {
                measurement,
                cached: true,
                warning: None,
            }));
            return None;
        }
        Some(Self {
            target: Arc::new(Target {
                key,
                profile,
                stop: AtomicBool::new(false),
            }),
            clients: vec![client],
        })
    }

    fn notify(&self, result: &Outcome) {
        for client in &self.clients {
            let _ = client.send.send(result.clone());
        }
    }
}

struct Job {
    source: PlaybackSource,
    outputs: Vec<Output>,
    frames: Arc<AtomicU64>,
    paused: Arc<AtomicBool>,
    worker: Option<JoinHandle<Vec<Outcome>>>,
}

impl Job {
    fn priority(&self, playing: bool) -> Option<Priority> {
        self.outputs
            .iter()
            .flat_map(|out| &out.clients)
            .map(|c| c.priority)
            .filter(|p| {
                playing
                    || self.worker.is_some()
                    || matches!(p, Priority::Current | Priority::Manual)
            })
            .min()
    }

    fn has_room(&self) -> bool {
        self.outputs
            .iter()
            .any(|out| !out.clients.is_empty() && out.target.profile.settings.room_selected())
    }

    fn start(&mut self, cache: LoudnessCache) -> Result<(), String> {
        let targets: Vec<_> = self.outputs.iter().map(|o| o.target.clone()).collect();
        let source = self.source.clone();
        let frames = self.frames.clone();
        let paused = self.paused.clone();
        self.worker = Some(
            thread::Builder::new()
                .name("track-loudness".into())
                .spawn(move || {
                    let routes: Vec<_> = targets
                        .iter()
                        .map(|t| offline::MeasureTarget {
                            settings: &t.profile.settings,
                            device: &t.profile.device,
                            stop: &t.stop,
                        })
                        .collect();
                    match offline::measure_many(
                        crate::decoder::DecoderController::for_loudness(),
                        &source,
                        &routes,
                        &frames,
                        &paused,
                    ) {
                        Ok(results) => targets
                            .iter()
                            .zip(results)
                            .map(|(t, result)| t.save(&source, result, &cache))
                            .collect(),
                        Err(e) => vec![Err(e); targets.len()],
                    }
                })
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    fn collect(&mut self) -> bool {
        let frames = self.frames.load(Relaxed);
        for out in &mut self.outputs {
            out.clients.retain(Client::subscribed);
            if out.clients.is_empty() {
                out.target.stop.store(true, Relaxed);
            }
            for c in &out.clients {
                c.progress.frames.store(frames, Relaxed);
            }
        }
        let Some(worker) = self.worker.as_ref() else {
            self.outputs.retain(|out| !out.clients.is_empty());
            return self.outputs.is_empty();
        };
        if !worker.is_finished() {
            return false;
        }
        let results = self
            .worker
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| vec![Err("Analysis stopped".into()); self.outputs.len()]);
        for (out, result) in self.outputs.iter().zip(results) {
            out.notify(&result);
        }
        true
    }
}

#[derive(Clone, Copy)]
struct Budget {
    songs: usize,
    rooms: usize,
    recovering: bool,
    playing: bool,
}

impl Budget {
    fn new(cpus: usize, playing: bool, recovering: bool) -> Self {
        Self {
            songs: (cpus / 2).clamp(1, if playing { 2 } else { 4 }),
            rooms: if playing { 1 } else { 2 },
            recovering,
            playing,
        }
    }

    fn claim(&mut self, priority: Priority, room: bool) -> bool {
        if (self.recovering && priority != Priority::Current)
            || self.songs == 0
            || (room && self.rooms == 0)
        {
            return false;
        }
        self.songs -= 1;
        self.rooms -= usize::from(room);
        true
    }
}

#[derive(Default)]
pub(super) struct Scheduler {
    probes: Vec<JoinHandle<(PlaybackSource, Vec<Output>)>>,
    jobs: Vec<Job>,
    last_underruns: Option<(u64, u64)>,
    recover_at: Option<Instant>,
    cpus: Option<usize>,
}

impl Scheduler {
    pub(super) fn submit(
        &mut self,
        source: PlaybackSource,
        profiles: &[Profile],
        priority: Priority,
        cache: LoudnessCache,
    ) -> Vec<State> {
        let (clients, states): (Vec<_>, Vec<_>) = profiles
            .iter()
            .cloned()
            .map(|profile| {
                let (send, result) = mpsc::channel();
                let progress = Arc::new(Progress::default());
                let client = Client {
                    send,
                    progress: progress.clone(),
                    priority,
                };
                (
                    (profile, client),
                    State::Scanning(Scan { progress, result }),
                )
            })
            .unzip();
        match thread::Builder::new()
            .name("leveling-cache".into())
            .spawn(move || {
                let outputs = clients
                    .into_iter()
                    .filter_map(|(p, c)| Output::probe(&source, p, c, &cache))
                    .collect();
                (source, outputs)
            }) {
            Ok(worker) => self.probes.push(worker),
            Err(e) => {
                return profiles
                    .iter()
                    .map(|_| State::Failed(e.to_string()))
                    .collect();
            }
        }
        states
    }

    fn enqueue(&mut self, source: PlaybackSource, mut outputs: Vec<Output>) {
        // Publish the miss only when we can attach the subscriber. At this point
        // a new foreground client can safely replace the prefetch subscription.
        for client in outputs.iter().flat_map(|o| &o.clients) {
            client.progress.cache_miss.store(true, Relaxed);
        }
        for job in &mut self.jobs {
            if job.source.path() != source.path() {
                continue;
            }
            outputs.retain_mut(|output| {
                if let Some(shared) = job
                    .outputs
                    .iter_mut()
                    .find(|o| o.target.key == output.target.key && !o.target.stop.load(Relaxed))
                {
                    shared.clients.append(&mut output.clients);
                    false
                } else {
                    true
                }
            });
        }
        if outputs.is_empty() {
            return;
        }
        // Only combine before the first decoded sample. Two different Room
        // snapshots must consume two Room slots, even for the same track.
        let room = outputs
            .iter()
            .any(|o| o.target.profile.settings.room_selected());
        if let Some(job) = self.jobs.iter_mut().find(|j| {
            j.worker.is_none()
                && j.source.path() == source.path()
                && same_stamp(&j.source, &source)
                && !(room && j.has_room())
        }) {
            job.outputs.extend(outputs);
            return;
        }
        self.jobs.push(Job {
            source,
            outputs,
            frames: Arc::default(),
            paused: Arc::default(),
            worker: None,
        });
    }

    pub(super) fn measuring(&self, path: &Path, profile: &Profile) -> bool {
        self.jobs.iter().any(|j| {
            j.source.path() == Some(path)
                && j.outputs
                    .iter()
                    .any(|o| !o.clients.is_empty() && &o.target.profile == profile)
        })
    }

    pub(super) fn tick(
        &mut self,
        playing: bool,
        request: u64,
        underruns: u64,
        cache: &LoudnessCache,
    ) -> bool {
        let mut i = 0;
        while i < self.probes.len() {
            if self.probes[i].is_finished() {
                if let Ok((source, outputs)) = self.probes.swap_remove(i).join() {
                    self.enqueue(source, outputs);
                }
            } else {
                i += 1;
            }
        }
        self.jobs.retain_mut(|j| !j.collect());
        let now = Instant::now();
        if playing
            && self
                .last_underruns
                .is_some_and(|(id, n)| id == request && underruns > n)
        {
            self.recover_at = Some(now + Duration::from_secs(10));
        }
        self.last_underruns = Some((request, underruns));
        if !playing || self.recover_at.is_some_and(|deadline| now >= deadline) {
            self.recover_at = None;
        }
        let cpus = *self
            .cpus
            .get_or_insert_with(|| thread::available_parallelism().map_or(1, usize::from));
        self.schedule(cache, Budget::new(cpus, playing, self.recover_at.is_some()));
        !self.jobs.is_empty() || !self.probes.is_empty()
    }

    fn schedule(&mut self, cache: &LoudnessCache, mut budget: Budget) {
        self.jobs.sort_by_key(|j| j.priority(budget.playing));
        // Pause at a block boundary. A foreground promotion keeps its decoder,
        // meter history and actual progress, even when the budget shrinks.
        for job in &mut self.jobs {
            let allowed = job
                .priority(budget.playing)
                .is_some_and(|p| budget.claim(p, job.has_room()));
            job.paused.store(!allowed, Relaxed);
            for c in job.outputs.iter().flat_map(|o| &o.clients) {
                c.progress.running.store(allowed, Relaxed);
            }
        }
        self.jobs.retain_mut(|job| {
            if job.worker.is_none()
                && !job.paused.load(Relaxed)
                && let Err(e) = job.start(cache.clone())
            {
                for out in &job.outputs {
                    out.notify(&Err(e.clone()));
                }
                return false;
            }
            true
        });
    }

    pub(in crate::app) fn shutdown(&mut self) {
        for job in &self.jobs {
            for out in &job.outputs {
                out.target.stop.store(true, Relaxed);
            }
            job.paused.store(false, Relaxed);
        }
        for handle in self.probes.drain(..) {
            let _ = handle.join();
        }
        for job in self.jobs.drain(..) {
            if let Some(handle) = job.worker {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn same_stamp(a: &PlaybackSource, b: &PlaybackSource) -> bool {
    match (a, b) {
        (PlaybackSource::Media(a), PlaybackSource::Media(b)) => {
            a.cached_stamp() == b.cached_stamp()
        }
        (PlaybackSource::Demo, PlaybackSource::Demo) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{OutputDeviceSelection, OutputSettings};

    #[test]
    fn thread_and_room_limits_shrink_while_playing_and_after_an_underrun() {
        for (cpus, live, total, rooms) in [
            (1, false, 1, 1),
            (6, false, 3, 2),
            (16, false, 4, 2),
            (16, true, 2, 1),
        ] {
            let mut budget = Budget::new(cpus, live, false);
            for _ in 0..rooms {
                assert!(budget.claim(Priority::Manual, true));
            }
            assert!(!budget.claim(Priority::Manual, true));
            for _ in rooms..total {
                assert!(budget.claim(Priority::Background, false));
            }
            assert!(!budget.claim(Priority::Next, false));
        }
        let mut budget = Budget::new(8, true, true);
        assert!(!budget.claim(Priority::Next, false));
        assert!(budget.claim(Priority::Current, true));
        assert!(!budget.claim(Priority::Manual, false));
    }

    #[test]
    fn joining_an_existing_scan_keeps_progress_and_cancels_only_the_last_interest() {
        let mut queue = Scheduler::default();
        let add = |q: &mut Scheduler, key: &str, priority| {
            let progress = Arc::new(Progress::default());
            let (send, result) = mpsc::channel();
            q.enqueue(
                PlaybackSource::Demo,
                vec![Output {
                    target: Arc::new(Target {
                        key: key.into(),
                        profile: Profile::new(
                            &OutputSettings::default(),
                            &OutputDeviceSelection::SystemDefault,
                        ),
                        stop: AtomicBool::new(false),
                    }),
                    clients: vec![Client {
                        progress: progress.clone(),
                        send,
                        priority,
                    }],
                }],
            );
            Scan { progress, result }
        };
        let automatic = add(&mut queue, "one", Priority::Next);
        let target = queue.jobs[0].outputs[0].target.clone();
        queue.jobs[0].frames.store(1000, Relaxed);
        let manual = add(&mut queue, "one", Priority::Manual);
        let current = add(&mut queue, "one", Priority::Current);
        let other = add(&mut queue, "two", Priority::Manual);
        assert_eq!(queue.jobs.len(), 1);
        assert_eq!(queue.jobs[0].outputs.len(), 2);
        drop((manual, automatic, other));
        assert!(!queue.jobs[0].collect());
        assert!(queue.jobs[0].priority(true) == Some(Priority::Current));
        assert_eq!(current.progress.frames.load(Relaxed), 1000);
        assert!(!target.stop.load(Relaxed));
        drop(current);
        assert!(queue.jobs[0].collect());
        assert!(target.stop.load(Relaxed));
    }
}
