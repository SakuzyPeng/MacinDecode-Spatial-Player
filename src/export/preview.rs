//! On-demand, sample-accurate preview with a single displayed snapshot. The UI
//! can scrub at any speed; stale seek requests never accumulate in a work queue.
use super::super::{
    backend::{
        OutputSettings,
        offline::{self, Event, Picture, Pictures, Timeline},
    },
    decoder::PlaybackSource,
};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
struct Shared {
    seek: Mutex<(u64, u64)>,
    changed: Condvar,
    stop: AtomicBool,
    picture: Mutex<Option<(u64, Arc<Picture>)>>,
    error: Mutex<Option<String>>,
}
pub struct Preview {
    shared: Arc<Shared>,
    pub timeline: Timeline,
}
impl Preview {
    /// With `speakers`, show the virtual ones that play the objects under these
    /// settings.
    pub fn new(
        source: PlaybackSource,
        timeline: Timeline,
        speakers: Option<OutputSettings>,
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            seek: Mutex::new((0, 0)),
            changed: Condvar::new(),
            stop: AtomicBool::default(),
            picture: Mutex::default(),
            error: Mutex::default(),
        });
        let s = shared.clone();
        thread::Builder::new()
            .name("export-preview".into())
            .stack_size(8 << 20)
            .spawn(move || {
                while !s.stop.load(Ordering::Relaxed) {
                    let generation = s.seek.lock().unwrap().1;
                    let pictures = speakers
                        .as_ref()
                        .map_or(Pictures::Scene, Pictures::Speakers);
                    let result =
                        offline::walk(&source, timeline, None, pictures, &s.stop, |event| {
                            let mut seek = s.seek.lock().unwrap();
                            if let Event::Picture(i, p) = event {
                                while seek.1 == generation
                                    && i > seek.0
                                    && !s.stop.load(Ordering::Relaxed)
                                {
                                    seek = s.changed.wait(seek).unwrap();
                                }
                                if seek.1 == generation && i == seek.0 {
                                    *s.picture.lock().unwrap() = Some((i, Arc::new(p.clone())));
                                }
                            }
                            if seek.1 != generation || s.stop.load(Ordering::Relaxed) {
                                Err("Seek superseded".into())
                            } else {
                                Ok(())
                            }
                        });
                    let mut seek = s.seek.lock().unwrap();
                    if seek.1 != generation {
                        continue;
                    }
                    if let Err(e) = result {
                        if !s.stop.load(Ordering::Relaxed) {
                            *s.error.lock().unwrap() = Some(e);
                        }
                        break;
                    }
                    while seek.1 == generation && !s.stop.load(Ordering::Relaxed) {
                        seek = s.changed.wait(seek).unwrap();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { shared, timeline })
    }
    pub fn seek(&self, frame: u64) {
        let mut old = self.shared.seek.lock().unwrap();
        if old.0 == frame {
            return;
        }
        if old.0 > frame {
            old.1 = old.1.wrapping_add(1);
        }
        old.0 = frame;
        self.shared.changed.notify_all();
    }
    pub fn picture(&self) -> Option<(u64, Arc<Picture>)> {
        self.shared.picture.lock().unwrap().clone()
    }
    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().unwrap().clone()
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        let _guard = self.shared.seek.lock().unwrap();
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.changed.notify_all();
    }
}
