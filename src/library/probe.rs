//! Tags, format and cover for every media row, read on the `library-scan`
//! thread and stored in `media_probe` by the library thread.
//!
//! The probe reads container headers and cover candidates, never audio. A
//! file is read again when its stamp, sidecar images, the probe version
//! or its cover thumbnails on disk say the stored result is stale,
//! so deleting `covers/` rebuilds the thumbnails on the next start.
//!
//! Content IDs come second: once a batch's tags are delivered, the same
//! thread reads each file still without a verified ID in full
//! (`media::content_id`), one block at a time, and stops between blocks
//! for ten seconds after any playback underrun. Tags for newly queued files
//! always go before IDs still waiting.

use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::cover;
use crate::media::format::Format;
use crate::media::tags::{self, Tags};
use crate::media::{FileStamp, MediaSource, sidecar};
use crate::playlist::{MediaId, RootId};

/// Bump when the probe learns something new; every row is then read again.
pub const PROBE_VERSION: u32 = 3;

/// Results go back in batches, so a large first probe does not turn into one
/// database transaction and one interface update per file.
const BATCH: usize = 32;
const BATCH_INTERVAL: Duration = Duration::from_millis(250);

/// What the probe found. Only what the file says is stored; the fallbacks a
/// row shows for missing fields are worked out from the path when drawn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub tags: Tags,
    /// `None` when the file could not be read as a supported stream.
    pub format: Option<Format>,
    /// The thumbnail key under `covers/`.
    pub cover: Option<String>,
}

/// Where a shown value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Tag,
    FileName,
    Folder,
    /// Decided by most of an album's songs.
    Majority,
    /// The user's correction (`library::overrides`).
    UserEdit,
}

impl MediaInfo {
    /// The tagged title, or the file name without its extension.
    pub fn title<'a>(&'a self, path: &'a Path) -> (Cow<'a, str>, Origin) {
        match &self.tags.title {
            Some(title) => (Cow::Borrowed(title), Origin::Tag),
            None => (
                path.file_stem().unwrap_or_default().to_string_lossy(),
                Origin::FileName,
            ),
        }
    }

    /// The tagged album, or the name of the folder the file is in.
    pub fn album<'a>(&'a self, path: &'a Path) -> Option<(Cow<'a, str>, Origin)> {
        match &self.tags.album {
            Some(album) => Some((Cow::Borrowed(album), Origin::Tag)),
            None => path
                .parent()
                .and_then(Path::file_name)
                .map(|name| (name.to_string_lossy(), Origin::Folder)),
        }
    }
}

/// What the database already holds for a row.
#[derive(Debug, Clone)]
pub struct Known {
    pub version: u32,
    pub stamp: String,
    pub cover: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub media: MediaId,
    pub root: Option<RootId>,
    pub path: PathBuf,
    pub known: Option<Known>,
    /// The row's verified content ID; `None` queues the file for one.
    pub content_id: Option<String>,
}

/// A content ID read from a file that did not change while it was read.
#[derive(Debug)]
pub struct Identified {
    pub media: MediaId,
    pub path: PathBuf,
    /// The file's stamp, the same JSON as `ProbeStamp::media`: the library
    /// keeps the ID only while the stored probe describes this file state.
    pub stamp: FileStamp,
    pub content_id: String,
}

/// A library folder to walk. `known` holds every path already in the
/// library, which the walk reports instead of reading again: those rows get
/// their tags and IDs through ordinary jobs.
#[derive(Debug)]
pub struct RootScan {
    pub root: RootId,
    pub path: PathBuf,
    pub known: std::collections::HashSet<PathBuf>,
}

/// A file found under a library folder that is not in the library yet. Its
/// tags wait here until the library thread has decided, from the content
/// ID, whether it is a moved file to relink or a new one.
#[derive(Debug)]
pub struct Discovered {
    pub root: RootId,
    pub path: PathBuf,
    pub probe_stamp: String,
    pub info: MediaInfo,
    pub wrote_cover: bool,
    /// The file state the ID was read from.
    pub stamp: FileStamp,
    /// `None` when the audio could not be read whole; such a file is added
    /// but never relinked.
    pub content_id: Option<String>,
}

/// A failed stat, or the return of a previously unavailable file.
/// Keep the path so a result cannot mark a relocated file missing.
#[derive(Debug)]
pub struct Availability {
    pub media: MediaId,
    pub path: PathBuf,
    pub error: Option<std::io::ErrorKind>,
}

fn check_file(
    media: MediaId,
    path: &Path,
    unavailable: &mut HashSet<MediaId>,
    changes: &mut Vec<Availability>,
) -> Option<FileStamp> {
    let stamp = FileStamp::of(path);
    if stamp.is_err() {
        unavailable.insert(media);
    } else if !unavailable.remove(&media) {
        return stamp.ok();
    }
    changes.push(Availability {
        media,
        path: path.to_owned(),
        error: stamp.as_ref().err().map(std::io::Error::kind),
    });
    stamp.ok()
}

/// What the scan thread hands the library thread.
#[derive(Debug)]
pub enum Scanned {
    /// A failed stat retains the probe and content ID. Prefer other copies
    /// until this path returns, even if the returning file needs no new probe.
    Availability(Vec<Availability>),
    Probed(Vec<Probed>),
    Identified(Vec<Identified>),
    /// A folder walk finished; these known paths are under it.
    Walked {
        root: RootId,
        known: Vec<PathBuf>,
    },
    Discovered(Vec<Discovered>),
}

enum Work {
    Jobs(Vec<Job>),
    Check(MediaId, PathBuf),
    Root(RootScan),
    Retry(Vec<(RootId, PathBuf)>),
}

/// How long reading audio waits after playback underruns.
pub const PLAYBACK_QUIET: Duration = Duration::from_secs(10);

/// Shared with the interface thread, which reports underruns. Reading whole
/// tracks stops at its next block while this says playback needs the disk.
#[derive(Debug)]
pub struct Pressure {
    origin: Instant,
    quiet_until_ms: AtomicU64,
}

impl Default for Pressure {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            quiet_until_ms: AtomicU64::new(0),
        }
    }
}

impl Pressure {
    /// Playback underran: keep off the disk for [`PLAYBACK_QUIET`] from now.
    pub fn underrun(&self) {
        let until = self.origin.elapsed() + PLAYBACK_QUIET;
        self.quiet_until_ms.store(
            u64::try_from(until.as_millis()).unwrap_or(u64::MAX),
            Ordering::Release,
        );
    }

    /// How long reading still has to wait.
    pub fn wait(&self) -> Option<Duration> {
        let until = Duration::from_millis(self.quiet_until_ms.load(Ordering::Acquire));
        until
            .checked_sub(self.origin.elapsed())
            .filter(|left| !left.is_zero())
    }
}

#[derive(Debug)]
pub struct Probed {
    pub media: MediaId,
    /// The path that was read; the library thread drops the result if the row
    /// has been relocated since.
    pub path: PathBuf,
    pub stamp: String,
    pub info: MediaInfo,
    /// A previous texture read can have missed this image during a rebuild.
    pub wrote_cover: bool,
}

/// Whether two stored probe stamps describe the same state of the file
/// itself (sidecar images aside). A change at the same path invalidates a
/// verified content ID.
pub fn same_file(old: &str, new: &str) -> bool {
    match (
        serde_json::from_str::<ProbeStamp>(old),
        serde_json::from_str::<ProbeStamp>(new),
    ) {
        (Ok(old), Ok(new)) => old.media == new.media,
        _ => false,
    }
}

/// A stored probe stamp for a file without sidecar lookups, for tests.
#[cfg(test)]
pub fn stamp_json(media: FileStamp) -> String {
    serde_json::to_string(&ProbeStamp {
        media,
        sidecars: None,
    })
    .unwrap()
}

pub(super) fn media_stamp(probe: &str) -> Option<FileStamp> {
    serde_json::from_str::<ProbeStamp>(probe)
        .ok()
        .map(|s| s.media)
}

/// Whether a stored probe stamp describes the file state an ID was read from.
pub fn stamp_matches(probe: &str, file: &FileStamp) -> bool {
    media_stamp(probe).as_ref() == Some(file)
}

/// Root IDs are never reused. Removing one from the live set also stops a
/// walk or a long read that is already running on the scan thread.
#[derive(Default)]
struct Cancellation {
    shutdown: AtomicBool,
    roots: Mutex<HashSet<RootId>>,
}

impl Cancellation {
    fn stopped(&self, root: Option<RootId>) -> bool {
        self.shutdown.load(Ordering::Acquire)
            || root.is_some_and(|id| {
                !self
                    .roots
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .contains(&id)
            })
    }
}

pub struct Prober {
    jobs: Option<Sender<Work>>,
    cancel: Arc<Cancellation>,
    worker: Option<JoinHandle<()>>,
}

impl Prober {
    /// Starts the `library-scan` thread. `deliver` hands each batch to the
    /// library thread.
    pub fn start(
        covers: PathBuf,
        pressure: Arc<Pressure>,
        deliver: impl Fn(Scanned) + Send + 'static,
    ) -> Self {
        let (jobs, receiver) = mpsc::channel();
        let cancel = Arc::new(Cancellation::default());
        let stop = Arc::clone(&cancel);
        let worker = thread::Builder::new()
            .name("library-scan".into())
            .spawn(move || run(&receiver, &covers, &stop, &pressure, &deliver))
            .ok();
        Self {
            jobs: worker.is_some().then_some(jobs),
            cancel,
            worker,
        }
    }

    pub fn queue(&self, jobs: Vec<Job>) {
        if !jobs.is_empty()
            && let Some(sender) = &self.jobs
        {
            let _ = sender.send(Work::Jobs(jobs));
        }
    }

    /// Playback can fail or recover between scans. Check just this path
    /// without rereading tags or queuing a whole-track read.
    pub fn check(&self, media: MediaId, path: PathBuf) {
        if let Some(sender) = &self.jobs {
            let _ = sender.send(Work::Check(media, path));
        }
    }

    pub fn retry(&self, paths: Vec<(RootId, PathBuf)>) {
        if !paths.is_empty()
            && let Some(sender) = &self.jobs
        {
            let _ = sender.send(Work::Retry(paths));
        }
    }

    pub fn set_roots(&self, ids: impl Iterator<Item = RootId>) {
        *self
            .cancel
            .roots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = ids.collect();
    }

    /// Walks a library folder, then reads the files not in the library yet.
    pub fn scan(&self, root: RootScan) {
        if let Some(sender) = &self.jobs {
            let _ = sender.send(Work::Root(root));
        }
    }
}

impl Drop for Prober {
    fn drop(&mut self) {
        self.cancel.shutdown.store(true, Ordering::Release);
        self.jobs = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run(
    receiver: &Receiver<Work>,
    covers: &Path,
    cancel: &Cancellation,
    pressure: &Pressure,
    deliver: &dyn Fn(Scanned),
) {
    let mut unavailable = HashSet::new();
    let mut identify: VecDeque<Job> = VecDeque::new();
    let mut discover: VecDeque<(RootId, PathBuf)> = VecDeque::new();
    let gate = |root| {
        while let Some(wait) = pressure.wait() {
            if cancel.stopped(root) {
                return false;
            }
            thread::sleep(wait.min(Duration::from_millis(250)));
        }
        !cancel.stopped(root)
    };
    loop {
        if cancel.stopped(None) {
            return;
        }
        // Tags first: new work preempts IDs and discoveries still waiting.
        let next = if identify.is_empty() && discover.is_empty() {
            receiver.recv().ok()
        } else {
            match receiver.try_recv() {
                Ok(work) => Some(work),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        };
        match next {
            Some(Work::Check(media, path)) => {
                let mut changes = Vec::new();
                check_file(media, &path, &mut unavailable, &mut changes);
                if !changes.is_empty() {
                    deliver(Scanned::Availability(changes));
                }
                continue;
            }
            Some(Work::Jobs(mut jobs)) => {
                if !probe_all(&mut jobs, covers, cancel, deliver, &mut unavailable) {
                    return;
                }
                identify.extend(jobs.into_iter().filter(|job| job.content_id.is_none()));
                continue;
            }
            Some(Work::Retry(paths)) => {
                discover.extend(paths);
                continue;
            }
            Some(Work::Root(scan)) => {
                let Some(found) =
                    super::walk::candidates(&scan.path, || cancel.stopped(Some(scan.root)))
                else {
                    continue;
                };
                let (known, new): (Vec<_>, Vec<_>) = found
                    .into_iter()
                    .partition(|path| scan.known.contains(path));
                deliver(Scanned::Walked {
                    root: scan.root,
                    known,
                });
                // A folder added again while its walk was queued reads each
                // new file once.
                discover.retain(|(root, _)| *root != scan.root);
                discover.extend(new.into_iter().map(|path| (scan.root, path)));
                continue;
            }
            None => {}
        }
        if identify.is_empty() {
            let batch = read_batch(&mut discover, |(root, path)| {
                if cancel.stopped(Some(root)) {
                    return None;
                }
                discover_one(root, path, covers, &mut || gate(Some(root)))
                    .ok()
                    .flatten()
            });
            if !batch.is_empty() {
                deliver(Scanned::Discovered(batch));
            }
        } else {
            let batch = read_batch(&mut identify, |job| {
                if cancel.stopped(job.root) {
                    return None;
                }
                identify_one(&job, &mut || gate(job.root)).ok().flatten()
            });
            if !batch.is_empty() {
                deliver(Scanned::Identified(batch));
            }
        }
    }
}

/// Bound the work between visits to the command queue, even if a run of
/// missing files produces no results.
fn read_batch<T, U>(pending: &mut VecDeque<T>, mut read: impl FnMut(T) -> Option<U>) -> Vec<U> {
    let start = Instant::now();
    let mut batch = Vec::new();
    for _ in 0..BATCH {
        let Some(job) = pending.pop_front() else {
            break;
        };
        if let Some(found) = read(job) {
            batch.push(found);
        }
        if start.elapsed() >= BATCH_INTERVAL {
            break;
        }
    }
    batch
}

/// Tags first, then the content ID that decides what the file is to the
/// library. `Ok(None)` when the file went away in between.
fn discover_one(
    root: RootId,
    path: PathBuf,
    covers: &Path,
    gate: &mut dyn FnMut() -> bool,
) -> Result<Option<Discovered>, crate::media::content_id::IdError> {
    use crate::media::content_id::IdError;
    let job = Job {
        media: MediaId(0),
        root: Some(root),
        path,
        known: None,
        content_id: None,
    };
    let Some(probed) = Sidecars::default().probe(&job, covers) else {
        return Ok(None);
    };
    let (stamp, content_id) = match identify_one(&job, gate) {
        Ok(Some(found)) => (found.stamp, Some(found.content_id)),
        Ok(None) => return Ok(None),
        Err(IdError::Cancelled) => return Err(IdError::Cancelled),
        Err(_) => match FileStamp::of(&job.path) {
            Ok(stamp) => (stamp, None),
            Err(_) => return Ok(None),
        },
    };
    Ok(Some(Discovered {
        root,
        path: job.path,
        probe_stamp: probed.stamp,
        info: probed.info,
        wrote_cover: probed.wrote_cover,
        stamp,
        content_id,
    }))
}

/// Tags, format and cover for one queued batch. `false` when cancelled.
fn probe_all(
    jobs: &mut [Job],
    covers: &Path,
    cancel: &Cancellation,
    deliver: &dyn Fn(Scanned),
    unavailable: &mut HashSet<MediaId>,
) -> bool {
    let mut availability = Vec::new();
    let mut batch = Vec::new();
    let mut since = Instant::now();
    // Share the directory lookup across adjacent tracks of an album.
    // A later Add or Locate request always gets a fresh lookup.
    let mut sidecars = Sidecars::default();
    for job in jobs {
        if cancel.stopped(None) {
            return false;
        }
        if cancel.stopped(job.root) {
            continue;
        }
        if let Some(stamp) = check_file(job.media, &job.path, unavailable, &mut availability)
            && let Some(result) = sidecars.probe_at(job, covers, stamp)
        {
            // save_probes invalidates the old ID for this change. Schedule
            // its replacement in the same pass, even on the first startup.
            if job
                .known
                .as_ref()
                .is_none_or(|old| !same_file(&old.stamp, &result.stamp))
            {
                job.content_id = None;
            }
            batch.push(result);
        }
        if batch.len() + availability.len() >= BATCH || since.elapsed() >= BATCH_INTERVAL {
            if !availability.is_empty() {
                deliver(Scanned::Availability(std::mem::take(&mut availability)));
            }
            if !batch.is_empty() {
                deliver(Scanned::Probed(std::mem::take(&mut batch)));
            }
            since = Instant::now();
        }
    }
    if !availability.is_empty() {
        deliver(Scanned::Availability(availability));
    }
    if !batch.is_empty() {
        deliver(Scanned::Probed(batch));
    }
    true
}

/// Reads a whole track. `Ok(None)` when the file is not there: a missing
/// file keeps whatever ID it had. The stamp is checked around the read, on
/// top of the per-read check inside `OpenedMedia`.
fn identify_one(
    job: &Job,
    gate: &mut dyn FnMut() -> bool,
) -> Result<Option<Identified>, crate::media::content_id::IdError> {
    use crate::media::content_id::{self, IdError};
    let Ok(before) = FileStamp::of(&job.path) else {
        return Ok(None);
    };
    let opened = MediaSource::new(&job.path)
        .open()
        .map_err(IdError::Unreadable)?;
    let content_id = content_id::compute(&opened, gate)?;
    if FileStamp::of(&job.path).ok().as_ref() != Some(&before) {
        return Err(IdError::Changed);
    }
    Ok(Some(Identified {
        media: job.media,
        path: job.path.clone(),
        stamp: before,
        content_id,
    }))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProbeStamp {
    media: FileStamp,
    /// None for embedded art. An empty list means a new sidecar matters.
    /// Keep earlier, undecodable candidates too in case one is repaired.
    sidecars: Option<Vec<(String, FileStamp)>>,
}

#[derive(Default)]
struct Sidecars {
    directory: Option<PathBuf>,
    files: Vec<(String, FileStamp)>,
}

impl Sidecars {
    fn candidates(&mut self, path: &Path) -> &[(String, FileStamp)] {
        let directory = path.parent().unwrap_or(Path::new(""));
        if self.directory.as_deref() != Some(directory) {
            self.directory = Some(directory.to_owned());
            self.files = sidecar::COVER_NAMES
                .iter()
                .filter_map(|&name| {
                    let stamp = FileStamp::of(&directory.join(name)).ok()?;
                    Some((name.to_owned(), stamp))
                })
                .collect();
        }
        &self.files
    }

    /// Missing media keep their last known result. Embedded art is independent
    /// of changes beside the track, so it needs no directory lookup.
    fn probe(&mut self, job: &Job, covers: &Path) -> Option<Probed> {
        self.probe_at(job, covers, FileStamp::of(&job.path).ok()?)
    }

    fn probe_at(&mut self, job: &Job, covers: &Path, media: FileStamp) -> Option<Probed> {
        if let Some(known) = &job.known
            && known.version == PROBE_VERSION
            && let Ok(stamp) = serde_json::from_str::<ProbeStamp>(&known.stamp)
            && stamp.media == media
            && stamp
                .sidecars
                .as_deref()
                .is_none_or(|files| files == self.candidates(&job.path))
            && known
                .cover
                .as_deref()
                .is_none_or(|key| cover::exists(covers, key))
        {
            return None;
        }
        let mut wrote_cover = false;
        let mut info = read_media(&job.path, covers, &mut wrote_cover);
        let sidecars = if info.cover.is_some() {
            None
        } else {
            let candidates = self.candidates(&job.path);
            info.cover = candidates.iter().find_map(|(name, _)| {
                let bytes =
                    sidecar::read(&job.path.with_file_name(name), sidecar::MAX_COVER_BYTES)?;
                thumbnail(covers, &bytes, &mut wrote_cover)
            });
            Some(candidates.to_vec())
        };
        Some(Probed {
            media: job.media,
            path: job.path.clone(),
            stamp: serde_json::to_string(&ProbeStamp { media, sidecars }).ok()?,
            info,
            wrote_cover,
        })
    }
}

fn read_media(path: &Path, covers: &Path, wrote_cover: &mut bool) -> MediaInfo {
    let mut info = MediaInfo::default();
    let Ok(opened) = MediaSource::new(path).open() else {
        return info;
    };
    if let Ok((format, found)) = crate::media::format::probe(&opened) {
        info.format = Some(format);
        info.tags = found;
    }
    if opened.is_mp4()
        && let Ok(metadata) = opened.mp4_metadata()
    {
        let items = tags::items(&metadata.bytes);
        info.tags = Tags::from_items(&items);
        info.cover = items
            .iter()
            .filter(|item| &item.atom == b"covr" && item.data.len() <= sidecar::MAX_COVER_BYTES)
            .find_map(|item| thumbnail(covers, item.data, wrote_cover));
    }
    info
}

/// Writes the thumbnails unless they are already there. `None` when the
/// bytes are not an image this build can decode.
fn thumbnail(covers: &Path, bytes: &[u8], wrote_cover: &mut bool) -> Option<String> {
    // Probes of one album share a cover; one writer at a time per process.
    static WRITING: Mutex<()> = Mutex::new(());
    let key = cover::key(bytes);
    let _guard = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !cover::exists(covers, &key) {
        cover::write(covers, &key, bytes).ok()?;
        *wrote_cover = true;
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tags::tests::{data, moov};

    fn probe(job: &Job, covers: &Path) -> Option<Probed> {
        Sidecars::default().probe(job, covers)
    }

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::DynamicImage::new_rgb8(40, 30)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    fn job(path: &Path, known: Option<Known>) -> Job {
        Job {
            media: MediaId(1),
            root: None,
            path: path.to_owned(),
            known,
            content_id: None,
        }
    }

    #[test]
    fn replacing_the_path_during_identification_discards_the_open_files_id() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.ec3");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/44100-2ch.ec3"),
            &path,
        )
        .unwrap();
        // Renaming the open file is allowed even on Windows. The handle
        // stays valid, but its ID no longer describes the file at this path.
        let result = identify_one(&job(&path, None), &mut || {
            std::fs::rename(&path, dir.path().join("original.ec3")).unwrap();
            std::fs::write(&path, b"replacement").unwrap();
            true
        });
        assert!(matches!(
            result,
            Err(crate::media::content_id::IdError::Changed)
        ));
    }

    #[test]
    fn a_bare_stream_falls_back_to_its_file_and_folder_names() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Long Night");
        std::fs::create_dir(&album).unwrap();
        let path = album.join("03 Night Signal.ec3");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/48000-6ch.ec3"),
            &path,
        )
        .unwrap();
        std::fs::write(album.join("cover.png"), png()).unwrap();
        let covers = dir.path().join("covers");
        let probed = probe(&job(&path, None), &covers).unwrap();
        let info = probed.info;
        assert_eq!(info.tags, Tags::default());
        assert_eq!(
            info.title(&path),
            (Cow::Borrowed("03 Night Signal"), Origin::FileName)
        );
        assert_eq!(
            info.album(&path),
            Some((Cow::Borrowed("Long Night"), Origin::Folder))
        );
        assert_eq!(
            info.format.as_ref().map(|f| f.codec),
            Some(crate::media::MediaCodec::Eac3)
        );
        let key = info.cover.unwrap();
        assert!(cover::exists(&covers, &key));
    }

    #[test]
    fn a_current_result_is_skipped_until_its_covers_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ec3");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/48000-2ch.ec3"),
            &path,
        )
        .unwrap();
        std::fs::write(dir.path().join("folder.jpg"), {
            let mut bytes = Vec::new();
            image::DynamicImage::new_rgb8(8, 8)
                .write_to(
                    &mut std::io::Cursor::new(&mut bytes),
                    image::ImageFormat::Jpeg,
                )
                .unwrap();
            bytes
        })
        .unwrap();
        let covers = dir.path().join("covers");
        let first = probe(&job(&path, None), &covers).unwrap();
        assert!(first.wrote_cover);
        let known = Known {
            version: PROBE_VERSION,
            stamp: first.stamp.clone(),
            cover: first.info.cover.clone(),
        };
        assert!(probe(&job(&path, Some(known.clone())), &covers).is_none());
        let stale = Known {
            version: PROBE_VERSION - 1,
            ..known.clone()
        };
        assert!(
            !probe(&job(&path, Some(stale)), &covers)
                .unwrap()
                .wrote_cover
        );
        std::fs::remove_dir_all(&covers).unwrap();
        let again = probe(&job(&path, Some(known)), &covers).unwrap();
        assert!(again.wrote_cover);
        assert!(cover::exists(&covers, again.info.cover.as_deref().unwrap()));
    }

    #[test]
    fn sidecar_changes_and_repaired_higher_priority_images_refresh_the_cover() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.m4a");
        std::fs::write(&path, moov(&[data(*b"\xa9nam", b"Title")])).unwrap();
        let covers = dir.path().join("covers");
        let front = dir.path().join("front.png");
        let cover = dir.path().join("cover.jpg");
        let scan = |known, expected| {
            let result = probe(&job(&path, known), &covers).expect("changed sidecar");
            assert_eq!(result.info.cover, expected);
            let known = Known {
                version: PROBE_VERSION,
                stamp: result.stamp,
                cover: result.info.cover,
            };
            assert!(probe(&job(&path, Some(known.clone())), &covers).is_none());
            Some(known)
        };
        let missing = scan(None, None);
        std::fs::write(&cover, b"bad image").unwrap();
        std::fs::write(&front, png()).unwrap();
        let fallback = scan(missing, Some(cover::key(&png())));
        image::DynamicImage::new_rgb8(8, 8).save(&cover).unwrap();
        let repaired = scan(fallback, Some(cover::key(&std::fs::read(&cover).unwrap())));
        std::fs::remove_file(cover).unwrap();
        let removed = scan(repaired, Some(cover::key(&png())));
        std::fs::remove_file(front).unwrap();
        scan(removed, None);
    }

    #[test]
    fn relocation_invalidates_even_an_identical_stamp_and_readding_rechecks_the_file() {
        use super::super::{Mutation, store::Store};

        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let db = dir.join("db");
        let mut store = Store::open(&db).unwrap();
        let list = store.summaries().unwrap()[0].id;
        let watched = [Some(list), None];
        let old = dir.join("old.m4a");
        let new = dir.join("new.m4a");
        let write = |path: &Path, title: &[u8]| {
            std::fs::write(path, moov(&[data(*b"\xa9nam", title)])).unwrap();
        };
        write(&old, b"Old");
        write(&new, b"New");
        std::fs::File::options()
            .write(true)
            .open(&new)
            .unwrap()
            .set_modified(std::fs::metadata(&old).unwrap().modified().unwrap())
            .unwrap();
        assert_eq!(FileStamp::of(&old).unwrap(), FileStamp::of(&new).unwrap());

        let scan = |store: &mut Store, jobs: &[Job], title: &str| {
            assert_eq!(jobs.len(), 1);
            let result = probe(&jobs[0], &dir.join("covers")).unwrap();
            let applied = store.save_probes(vec![result], watched).unwrap();
            assert_eq!(applied[0].1.tags.title.as_deref(), Some(title));
        };
        let added = store.mutate(Mutation::Add(list, vec![old])).unwrap();
        scan(&mut store, &added.probes, "Old");
        let moved = store
            .mutate(Mutation::Relocate(added.probes[0].media, new.clone()))
            .unwrap();
        assert!(moved.probes[0].known.is_none());
        assert!(store.list(list).unwrap().unwrap().entries[0].info.is_none());
        // Restart before the worker has a chance to run the relocation job.
        drop(store);
        let mut store = Store::open(&db).unwrap();
        let startup = store.probe_jobs(watched).unwrap();
        scan(&mut store, &startup, "New");

        let entry = store.list(list).unwrap().unwrap().entries[0].id;
        store.mutate(Mutation::Remove(list, vec![entry])).unwrap();
        write(&new, b"Changed");
        let readded = store
            .mutate(Mutation::Add(list, vec![new.clone(), new]))
            .unwrap();
        assert!(readded.probes[0].known.is_some());
        scan(&mut store, &readded.probes, "Changed");
    }

    #[test]
    fn a_missing_file_keeps_what_was_known() {
        let dir = tempfile::tempdir().unwrap();
        assert!(probe(&job(&dir.path().join("gone.ac4"), None), dir.path()).is_none());
    }

    #[test]
    fn mp4_tags_and_the_embedded_cover_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tagged.m4a");
        // A file that is only a tagged moov: not playable, but its tags and
        // cover are still what the row shows.
        let bytes = moov(&[
            data(*b"\xa9nam", b"Night Signal"),
            data(*b"\xa9alb", b"Long Night"),
            data(*b"covr", &png()),
        ]);
        std::fs::write(&path, bytes).unwrap();
        let covers = dir.path().join("covers");
        let probed = probe(&job(&path, None), &covers).unwrap();
        let info = probed.info;
        assert_eq!(info.format, None);
        assert_eq!(
            info.title(&path),
            (Cow::Borrowed("Night Signal"), Origin::Tag)
        );
        assert_eq!(
            info.album(&path),
            Some((Cow::Borrowed("Long Night"), Origin::Tag))
        );
        assert!(cover::exists(&covers, info.cover.as_deref().unwrap()));
        let known = Known {
            version: PROBE_VERSION,
            stamp: probed.stamp,
            cover: info.cover,
        };
        std::fs::write(dir.path().join("cover.png"), png()).unwrap();
        let mut sidecars = Sidecars::default();
        assert!(sidecars.probe(&job(&path, Some(known)), &covers).is_none());
        assert!(sidecars.directory.is_none());
    }

    #[test]
    fn the_worker_hands_back_batches_and_stops_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ec3");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/44100-2ch.ec3"),
            &path,
        )
        .unwrap();
        let (sender, results) = mpsc::channel();
        let pressure = Arc::new(Pressure::default());
        let prober = Prober::start(
            dir.path().join("covers"),
            Arc::clone(&pressure),
            move |scanned| {
                let _ = sender.send(scanned);
            },
        );
        prober.queue(vec![job(&path, None)]);
        let Scanned::Probed(batch) = results.recv_timeout(Duration::from_secs(10)).unwrap() else {
            panic!("tags come before the content ID");
        };
        assert_eq!(batch.len(), 1);
        assert_eq!(
            batch[0].info.format.as_ref().unwrap().sample_rate,
            Some(44_100)
        );
        let Scanned::Identified(found) = results.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!("then the content ID");
        };
        assert_eq!(
            found[0].content_id,
            crate::media::content_id::compute(
                &MediaSource::new(&path).open().unwrap(),
                &mut || true
            )
            .unwrap()
        );

        // After an underrun the tags still arrive, the ID waits, and
        // dropping the prober does not wait out the quiet time.
        pressure.underrun();
        prober.queue(vec![job(&path, None)]);
        assert!(matches!(
            results.recv_timeout(Duration::from_secs(10)),
            Ok(Scanned::Probed(_))
        ));
        assert!(results.recv_timeout(Duration::from_millis(600)).is_err());
        let started = Instant::now();
        drop(prober);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn removing_a_root_during_a_quiet_period_releases_the_scan_thread() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.ec3");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/44100-2ch.ec3"),
            &path,
        )
        .unwrap();
        let (sender, results) = mpsc::channel();
        let pressure = Arc::new(Pressure::default());
        pressure.underrun();
        let prober = Prober::start(
            dir.path().join("covers"),
            Arc::clone(&pressure),
            move |result| {
                let _ = sender.send(result);
            },
        );
        prober.set_roots([RootId(1)].into_iter());
        prober.scan(RootScan {
            root: RootId(1),
            path: dir.path().to_owned(),
            known: HashSet::new(),
        });
        assert!(matches!(
            results.recv_timeout(Duration::from_secs(5)),
            Ok(Scanned::Walked { .. })
        ));
        prober.set_roots(std::iter::empty());
        prober.queue(vec![job(&path, None)]);
        assert!(matches!(
            results.recv_timeout(Duration::from_secs(3)),
            Ok(Scanned::Probed(_))
        ));
        pressure.quiet_until_ms.store(0, Ordering::Release);
        assert!(matches!(
            results.recv_timeout(Duration::from_secs(3)),
            Ok(Scanned::Identified(_))
        ));
        drop(prober);
        assert!(results.try_recv().is_err());
    }

    #[test]
    fn a_folder_walk_reports_known_paths_and_reads_new_files_whole() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        std::fs::create_dir(&music).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc");
        let known = music.join("known.ec3");
        let new = music.join("new.ec3");
        std::fs::copy(fixture.join("48000-2ch.ec3"), &known).unwrap();
        std::fs::copy(fixture.join("32000-2ch.ec3"), &new).unwrap();
        let (sender, results) = mpsc::channel();
        let prober = Prober::start(
            dir.path().join("covers"),
            Arc::new(Pressure::default()),
            move |scanned| {
                let _ = sender.send(scanned);
            },
        );
        prober.set_roots([RootId(7)].into_iter());
        prober.scan(RootScan {
            root: RootId(7),
            path: music,
            known: [known.clone()].into_iter().collect(),
        });
        let Scanned::Walked { root, known: found } =
            results.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!("the walk reports first");
        };
        assert_eq!((root, found), (RootId(7), vec![known]));
        let Scanned::Discovered(discovered) =
            results.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!("then each new file");
        };
        assert_eq!(discovered.len(), 1);
        let discovered = &discovered[0];
        assert_eq!(discovered.path, new);
        assert_eq!(
            discovered.info.format.as_ref().unwrap().sample_rate,
            Some(32_000)
        );
        assert!(stamp_matches(&discovered.probe_stamp, &discovered.stamp));
        assert_eq!(
            discovered.content_id.as_deref(),
            Some(
                crate::media::content_id::compute(
                    &MediaSource::new(&new).open().unwrap(),
                    &mut || true
                )
                .unwrap()
                .as_str()
            )
        );
        assert!(results.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
