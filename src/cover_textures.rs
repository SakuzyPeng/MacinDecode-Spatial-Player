//! Cover thumbnails as egui textures, for the rows on screen only.
//!
//! The thumbnail files are written by the library's prober; this reads them
//! on the `cover-textures` thread so the interface never touches the disk,
//! uploads what comes back, and keeps at most [`CAPACITY`] textures, dropping
//! the one drawn longest ago. A list of fifty thousand rows that scrolls past
//! every cover therefore never holds more than a screenful or two.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use eframe::egui;

use crate::library::cover_path;

/// Textures kept. A screen shows a few dozen covers at most.
pub const CAPACITY: usize = 256;

type Key = (String, u32);

struct Slot {
    /// `None` when the file could not be read: drawn as the placeholder and
    /// not asked for again until it is rebuilt or evicted.
    texture: Option<egui::TextureHandle>,
    used: u64,
}

pub struct CoverTextures {
    slots: HashMap<Key, Slot>,
    /// True when the thumbnail was written after this request was queued.
    pending: HashMap<Key, bool>,
    requests: Option<Sender<Key>>,
    results: Receiver<(Key, Option<egui::ColorImage>)>,
    worker: Option<JoinHandle<()>>,
    pass: u64,
}

impl CoverTextures {
    pub fn new(directory: PathBuf, context: egui::Context) -> Self {
        let (requests, receive) = mpsc::channel::<Key>();
        let (send, results) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("cover-textures".into())
            .spawn(move || {
                for key in receive {
                    let image = load(&cover_path(&directory, &key.0, key.1));
                    if send.send((key, image)).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            })
            .ok();
        Self {
            slots: HashMap::new(),
            pending: HashMap::new(),
            requests: worker.is_some().then_some(requests),
            results,
            worker,
            pass: u64::MAX,
        }
    }

    /// Retry only failed reads of the rebuilt keys. A miss can still be
    /// waiting on the results channel when the library reports the write.
    pub fn written(&mut self, keys: &[String]) {
        self.slots
            .retain(|(key, _), slot| slot.texture.is_some() || !keys.contains(key));
        for ((key, _), retry) in &mut self.pending {
            if keys.contains(key) {
                *retry = true;
            }
        }
    }

    /// The texture for a cover at one of `library::COVER_SIZES`, or `None`
    /// while it loads or when it cannot be read.
    pub fn get(
        &mut self,
        context: &egui::Context,
        key: &str,
        size: u32,
    ) -> Option<egui::TextureHandle> {
        let pass = context.cumulative_pass_nr();
        if pass != self.pass {
            self.pass = pass;
            self.receive(context);
        }
        let wanted = (key.to_owned(), size);
        if let Some(slot) = self.slots.get_mut(&wanted) {
            slot.used = pass;
            return slot.texture.clone();
        }
        if !self.pending.contains_key(&wanted)
            && let Some(requests) = &self.requests
            && requests.send(wanted.clone()).is_ok()
        {
            self.pending.insert(wanted, false);
        }
        None
    }

    /// Request the preferred size, keeping the best available copy of this
    /// same cover on screen while the worker reads it.
    pub fn get_or_cached(
        &mut self,
        context: &egui::Context,
        key: &str,
        size: u32,
    ) -> Option<egui::TextureHandle> {
        self.get(context, key, size).or_else(|| {
            let mut candidate = (key.to_owned(), size);
            for edge in crate::library::COVER_SIZES.into_iter().rev() {
                candidate.1 = edge;
                if let Some(slot) = self.slots.get_mut(&candidate)
                    && let Some(texture) = &slot.texture
                {
                    slot.used = self.pass;
                    return Some(texture.clone());
                }
            }
            None
        })
    }

    fn receive(&mut self, context: &egui::Context) {
        while let Ok((key, image)) = self.results.try_recv() {
            let retry_miss = self.pending.remove(&key).unwrap_or(false);
            if retry_miss && image.is_none() {
                continue;
            }
            let texture = image.map(|image| {
                context.load_texture(
                    format!("cover-{}-{}", key.0, key.1),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            });
            self.slots.insert(
                key,
                Slot {
                    texture,
                    used: self.pass,
                },
            );
        }
        while self.slots.len() > CAPACITY {
            let Some(oldest) = self
                .slots
                .iter()
                .min_by_key(|(_, slot)| slot.used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.slots.remove(&oldest);
        }
    }
}

impl Drop for CoverTextures {
    fn drop(&mut self) {
        self.requests = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Thumbnails are small JPEGs the prober wrote; anything else is refused.
fn load(path: &std::path::Path) -> Option<egui::ColorImage> {
    let bytes = crate::media::sidecar::read(path, 4 * 1024 * 1024)?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .ok()?
        .to_rgb8();
    let size = [
        usize::try_from(image.width()).ok()?,
        usize::try_from(image.height()).ok()?,
    ];
    Some(egui::ColorImage::from_rgb(size, image.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(path: &std::path::Path) {
        image::DynamicImage::new_rgb8(4, 4)
            .save_with_format(path, image::ImageFormat::Jpeg)
            .unwrap();
    }

    /// Runs passes until `get` returns something or the time runs out.
    fn wait(covers: &mut CoverTextures, context: &egui::Context, key: &str) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            // A test has no renderer to hand the uploads to.
            context
                .run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
            if covers.get(context, key, 64).is_some() {
                return true;
            }
            if covers.slots.contains_key(&(key.to_owned(), 64)) {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn a_cover_loads_off_thread_and_a_missing_one_stays_a_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        jpeg(&cover_path(dir.path(), "a", 64));
        let context = egui::Context::default();
        let mut covers = CoverTextures::new(dir.path().to_owned(), context.clone());
        assert!(
            covers.get(&context, "a", 64).is_none(),
            "the first ask only queues"
        );
        assert!(wait(&mut covers, &context, "a"));
        assert!(!wait(&mut covers, &context, "missing"));
        assert_eq!(covers.slots.len(), 2);
    }

    #[test]
    fn a_rebuild_retries_cached_and_in_flight_misses_for_only_that_image() {
        let dir = tempfile::tempdir().unwrap();
        let context = egui::Context::default();
        let mut covers = CoverTextures::new(dir.path().to_owned(), context.clone());
        assert!(!wait(&mut covers, &context, "album"));
        assert!(!wait(&mut covers, &context, "other"));

        // Hold the failed header request until after the write notification.
        let header = ("album".to_owned(), 256);
        let (send, results) = mpsc::channel();
        let worker_results = std::mem::replace(&mut covers.results, results);
        covers.pending.insert(header.clone(), false);
        send.send((header.clone(), None)).unwrap();
        jpeg(&cover_path(dir.path(), "album", 64));
        covers.written(&["album".to_owned()]);
        covers.receive(&context);
        covers.results = worker_results;
        assert!(!covers.slots.contains_key(&header));
        assert!(!covers.pending.contains_key(&header));
        assert!(covers.slots.contains_key(&("other".to_owned(), 64)));
        assert!(wait(&mut covers, &context, "album"));
    }

    #[test]
    fn the_least_recently_drawn_cover_is_dropped_past_capacity() {
        let dir = tempfile::tempdir().unwrap();
        let context = egui::Context::default();
        let mut covers = CoverTextures::new(dir.path().to_owned(), context.clone());
        for i in 0..=CAPACITY {
            covers.slots.insert(
                (i.to_string(), 64),
                Slot {
                    texture: None,
                    used: u64::try_from(i).unwrap(),
                },
            );
        }
        covers.receive(&context);
        assert_eq!(covers.slots.len(), CAPACITY);
        assert!(!covers.slots.contains_key(&("0".to_owned(), 64)));
    }
}
