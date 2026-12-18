//! Batches hold an ordered snapshot of paths. Open handles, worker threads
//! and per-track subscriptions are bounded independently of playlist length.
use super::{Priority, Profile, State};
use crate::{
    app::{ActiveEngine, PlayerApp},
    decoder::PlaybackSource,
    media::MediaSource,
    playlist::PlaylistId,
    playlist_ui::ScanStatus,
};
use eframe::egui;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{atomic::Ordering, mpsc},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Batches(VecDeque<Batch>);

struct Batch {
    id: PlaylistId,
    engines: Vec<ActiveEngine>,
    profiles: Vec<Profile>,
    loading: Option<mpsc::Receiver<Result<Vec<PathBuf>, String>>>,
    remaining: std::vec::IntoIter<PathBuf>,
    tracks: Vec<Track>,
}

struct Track {
    path: PathBuf,
    pending: Vec<(ActiveEngine, State)>,
}

impl Batch {
    fn poll(&mut self, status: &mut ScanStatus) {
        if let Some(rx) = &self.loading {
            let paths = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err("Library unavailable".into()),
            };
            self.loading = None;
            match paths {
                Ok(paths) => {
                    status.total = paths.len() * self.profiles.len();
                    self.remaining = paths.into_iter();
                }
                Err(e) => status.fail(e),
            }
        }
        status.running = 0;
        self.tracks.retain_mut(|track| {
            let mut running = false;
            track.pending.retain_mut(|(engine, state)| {
                state.poll();
                let failure = match state {
                    State::Scanning(scan) => {
                        running |= scan.progress.running.load(Ordering::Relaxed);
                        return true;
                    }
                    State::Ready(r) => {
                        status.cached += usize::from(r.cached);
                        r.warning.as_deref()
                    }
                    State::Failed(message) => Some(message.as_str()),
                };
                if let Some(error) = failure {
                    let path = track.path.clone();
                    let engine = *engine;
                    let error = error.to_owned();
                    status
                        .fail(move || format!("{} · {} · {error}", path.display(), engine.label()));
                }
                status.completed += 1;
                false
            });
            status.running += usize::from(running);
            !track.pending.is_empty()
        });
        status.pending = !self.tracks.is_empty() || self.remaining.len() != 0;
    }
}

impl PlayerApp {
    pub(in crate::app) fn measure_playlist(&mut self, id: PlaylistId, engines: &[ActiveEngine]) {
        if self.leveling.batches.0.iter().any(|b| b.id == id) {
            return;
        }
        let Some(list) = self
            .library
            .summaries
            .iter()
            .find(|p| p.id == id && p.count > 0)
        else {
            return;
        };
        let mut selected = Vec::new();
        let mut profiles = Vec::new();
        for &engine in engines {
            if !engine.supported() || selected.contains(&engine) {
                continue;
            }
            let mut settings = self.output.settings().clone();
            engine.apply_to(&mut settings);
            profiles.push(Profile::new(&settings, self.output.system_default()));
            selected.push(engine);
        }
        if profiles.is_empty() {
            return;
        }
        self.playlist_ui.measurements.status.insert(
            id,
            ScanStatus {
                pending: true,
                total: list.count * profiles.len(),
                ..Default::default()
            },
        );
        self.leveling.batches.0.push_back(Batch {
            id,
            engines: selected,
            profiles,
            loading: Some(self.library.measurement_paths(id)),
            remaining: Vec::new().into_iter(),
            tracks: Vec::new(),
        });
    }

    pub(in crate::app) fn cancel_measurement(&mut self, id: PlaylistId) {
        self.leveling.batches.0.retain(|batch| batch.id != id);
        if let Some(status) = self.playlist_ui.measurements.status.get_mut(&id) {
            status.pending = false;
            status.cancelled = true;
            status.running = 0;
        }
    }

    pub(super) fn tick_batches(&mut self, ctx: &egui::Context) {
        let ui = &mut self.playlist_ui.measurements;
        ui.active = ActiveEngine::of(self.output.settings());
        let queue = &mut self.leveling.batches.0;
        if queue.is_empty() {
            return;
        }
        let mut in_flight = 0;
        queue.retain_mut(|batch| {
            let Some(status) = ui.status.get_mut(&batch.id) else {
                return false;
            };
            batch.poll(status);
            in_flight += batch.tracks.len();
            status.pending
        });
        // Round-robin at most four candidate tracks across all manual lists.
        // The scheduler enforces the smaller live and Room budgets.
        for _ in in_flight..4 {
            let Some(index) = queue.iter().position(|b| b.remaining.len() != 0) else {
                break;
            };
            queue.rotate_left(index);
            let batch = queue.front_mut().unwrap();
            let path = batch.remaining.next().unwrap();
            let states = self.leveling.scheduler.submit(
                PlaybackSource::Media(MediaSource::new(&path)),
                &batch.profiles,
                Priority::Manual,
                self.library.loudness_cache(),
            );
            batch.tracks.push(Track {
                path,
                pending: batch.engines.iter().copied().zip(states).collect(),
            });
            queue.rotate_left(1);
        }
        if !queue.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
}
