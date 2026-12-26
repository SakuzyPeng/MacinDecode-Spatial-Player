//! A single database owner. UI messages contain identities and immutable snapshots,
//! never a SQLite connection or a media file handle.
pub mod catalog;
mod cover;
mod folder;
pub mod overrides;
mod probe;
mod schema;
mod store;
mod walk;

pub use cover::{SIZES as COVER_SIZES, key as cover_key, path as cover_path};
pub use probe::{MediaInfo, Origin};
#[cfg(test)]
pub(crate) use schema::tests::v1_fixture;
pub use store::{CONTAINS_ROOTS, QueueChange, QueueStart, RelinkPrompt, Root};

use std::path::PathBuf;
use std::sync::{
    Arc,
    mpsc::{self, Receiver, Sender},
};
use std::thread::{self, JoinHandle};

use crate::i18n::{Text, tr};
use crate::playlist::{
    EntryId, MediaId, PlaybackMode, PlaylistId, PlaylistSnapshot, PlaylistSummary, QueueEdit,
    SavedBrowse, SessionState,
};
use crate::preferences::{AppPreferences, DataDirectory, PreferencesStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    LibraryOnly,
    Trash,
}

#[derive(Debug)]
pub enum Destination {
    List(PlaylistId),
    New(String),
}

#[derive(Debug)]
pub enum Mutation {
    /// Insert the selected files in displayed order. Creation and optional
    /// removal from the source playlist are in the same transaction.
    AddMedia {
        to: Destination,
        media: Vec<MediaId>,
        move_from: Option<PlaylistId>,
    },
    Create(String),
    Rename(PlaylistId, String),
    Delete(PlaylistId),
    OrderPlaylists(Vec<PlaylistId>),
    Mode(PlaylistId, PlaybackMode),
    Add(PlaylistId, Vec<PathBuf>),
    Remove(PlaylistId, Vec<EntryId>),
    Reorder(PlaylistId, Vec<EntryId>),
    Transfer {
        from: PlaylistId,
        to: PlaylistId,
        entries: Vec<EntryId>,
        remove: bool,
    },
    Relocate(MediaId, PathBuf),
    TrashFile(catalog::VersionFile),
    MediaError(MediaId, Option<String>),
    /// Add a library folder; `merge` confirms replacing folders inside it.
    AddRoot {
        path: PathBuf,
        merge: bool,
    },
    RemoveRoot(crate::playlist::RootId),
    /// Choose one original, or explicitly dismiss this exact offer.
    ResolveRelink {
        prompt: Box<RelinkPrompt>,
        from: Option<MediaId>,
    },
    /// Fill the queue with these rows and play the one at `start`.
    PlayNow {
        media: Vec<MediaId>,
        start: usize,
    },
    /// Change the queue without a break in what plays.
    Queue(QueueEdit),
    /// Apply one edit to each of these songs, by content ID. An album edit
    /// names all its songs.
    EditMetadata {
        content_ids: Vec<String>,
        patch: overrides::TrackMetadataPatch,
    },
    /// Remove every edit of these songs.
    RevertMetadata(Vec<String>),
    FavouriteSongs {
        content_ids: Vec<String>,
        on: bool,
    },
    /// Add an album as one group of its songs, or remove every group any of
    /// them is in.
    FavouriteAlbum {
        content_ids: Vec<String>,
        on: bool,
    },
    FavouriteArtist {
        name: String,
        on: bool,
    },
}
enum Command {
    #[cfg(macinrender_output)]
    MeasurementPaths {
        id: PlaylistId,
        reply: Sender<Result<Vec<PathBuf>, String>>,
    },
    #[cfg(macinrender_output)]
    TrackLoudness {
        key: String,
        save: Option<String>,
        reply: Sender<Result<Option<String>, String>>,
    },
    Watch {
        serial: u64,
        browse: Option<PlaylistId>,
        playing: Option<PlaylistId>,
    },
    Mutate(Mutation, u64),
    RemoveFiles(Vec<catalog::VersionFile>, Removal),
    OpenContainingFolder(PathBuf),
    Browse(PlaylistId, SavedBrowse),
    Select(SessionState),
    Checkpoint(Checkpoint),
    Preferences(Box<AppPreferences>),
    FileIndex(crate::file_catalog::Kind, Vec<crate::file_catalog::Entry>),
    /// A batch from the `library-scan` thread, not from the interface.
    Scanned(probe::Scanned),
    /// Walk every library folder again.
    Rescan,
    Retry,
    Shutdown,
}

/// A periodic or final save only owns the playhead and the browsed list.
/// A queue transaction may already have changed the cursor and pending songs
/// while its receipt is still on the way to the UI.
struct Checkpoint {
    browse: Option<PlaylistId>,
    media: Option<MediaId>,
    frame: u64,
    sample_rate: u32,
    stamp: Option<crate::media::FileStamp>,
}

impl Checkpoint {
    fn apply(self, session: &mut SessionState) {
        session.browse = self.browse;
        if self.media == session.cursor.as_ref().map(|c| c.entry.media) {
            session.frame = self.frame;
            session.sample_rate = self.sample_rate;
            session.stamp = self.stamp;
        }
    }
}

/// Retry only a failed write. Replaying an older successful selection would
/// undo the cursor repair in a subsequent playlist transaction.
fn save_session(
    store: &store::Store,
    unsaved: &mut Option<SessionState>,
    state: SessionState,
) -> store::Result<()> {
    let saved = store.save_session(&state);
    *unsaved = saved.is_err().then_some(state);
    saved
}

/// A measurement thread can wait for the database owner without involving a
/// UI tick or changing the playlist's pending-edits counter.
#[cfg(macinrender_output)]
#[derive(Clone)]
pub(crate) struct LoudnessCache(Sender<Command>);

#[cfg(macinrender_output)]
impl LoudnessCache {
    pub fn lookup(&self, key: &str) -> Result<Option<String>, String> {
        self.request(key, None)
    }

    pub fn store(&self, key: &str, value: String) -> Result<(), String> {
        self.request(key, Some(value)).map(drop)
    }

    fn request(&self, key: &str, save: Option<String>) -> Result<Option<String>, String> {
        let (reply, result) = mpsc::channel();
        self.0
            .send(Command::TrackLoudness {
                key: key.to_owned(),
                save,
                reply,
            })
            .map_err(|_| "Library worker unavailable".to_owned())?;
        result.recv().map_err(|_| "Library closed".to_owned())?
    }
}

struct Snapshot {
    serial: u64,
    revision: u64,
    summaries: Vec<PlaylistSummary>,
    browse: Option<Arc<PlaylistSnapshot>>,
    playing: Option<Arc<PlaylistSnapshot>>,
}
/// Why a file could not be removed. A failure of the whole request names none.
#[derive(Debug, Clone)]
pub struct RemovalFailure {
    pub file: Option<catalog::VersionFile>,
    pub error: String,
}

enum Event {
    Boot(Box<AppPreferences>, SessionState, Option<PathBuf>),
    Snapshot(Snapshot),
    Message(String),
    CatalogEdit(store::CatalogEdit),
    RemovalFailed(usize, usize, Vec<RemovalFailure>),
    Error(String),
    Availability(Vec<probe::Availability>),
    MediaError {
        revision: u64,
        media: MediaId,
        error: Option<String>,
    },
    Probed {
        revision: u64,
        items: Vec<(MediaId, Arc<MediaInfo>)>,
    },
    CoversWritten(Vec<String>),
    Recovered,
    Roots(Vec<store::Root>),
    Relink(Vec<store::RelinkPrompt>),
    PendingRelinks(Vec<store::RelinkPrompt>),
    FileIndex(crate::file_catalog::Kind, Vec<crate::file_catalog::Entry>),
    Catalog(Arc<catalog::Catalog>),
    Play(u64, QueueStart),
    Queue {
        watch_serial: u64,
        play_serial: u64,
        change: QueueChange,
    },
    Done,
}
pub enum Notice {
    Boot(Box<AppPreferences>, SessionState),
    /// A `PlayNow` list was written: play this entry of it.
    Play(QueueStart),
    CoversWritten(Vec<String>),
    PlayingChanged {
        old: Option<Arc<PlaylistSnapshot>>,
        new: Option<Arc<PlaylistSnapshot>>,
    },
    /// The queue was edited, and playback goes on in it.
    Queue {
        old: Option<Arc<PlaylistSnapshot>>,
        change: QueueChange,
    },
}

pub struct LibraryController {
    sender: Sender<Command>,
    receiver: Receiver<Event>,
    worker: Option<JoinHandle<()>>,
    serial: u64,
    /// A later explicit source choice supersedes a pending `PlayNow` even if
    /// the user hasn't switched which playlists are being watched.
    play_serial: u64,
    play_pending: bool,
    revision: u64,
    pending: usize,
    pub summaries: Vec<PlaylistSummary>,
    pub media_errors: std::collections::HashMap<MediaId, Option<String>>,
    /// Observed independently of playback errors and playlist revisions.
    missing_files: std::collections::HashMap<MediaId, PathBuf>,
    // The playlist is immutable, but a file can vanish while its snapshot stays live.
    missing_count: Option<(std::sync::Weak<PlaylistSnapshot>, usize)>,
    /// Probe results that arrived after the current snapshot was read; they
    /// win over the entry's own `info`.
    pub media_info: std::collections::HashMap<MediaId, Arc<MediaInfo>>,
    pub browse: Option<Arc<PlaylistSnapshot>>,
    pub playing: Option<Arc<PlaylistSnapshot>>,
    pub desired_browse: Option<PlaylistId>,
    pub desired_playing: Option<PlaylistId>,
    pub ready: bool,
    pub error: Option<String>,
    pub removal_failures: Option<(usize, usize, Vec<RemovalFailure>)>,
    pub v1_backup: Option<PathBuf>,
    /// Session restoration can post a warning before the first snapshot.
    /// Loading and ready are only defaults while there is no message.
    message: Option<Text>,
    pressure: Arc<probe::Pressure>,
    last_underruns: Option<(u64, u64)>,
    /// Library folders, in order.
    pub roots: Vec<store::Root>,
    /// Moved files waiting for the user's decision; one per found file.
    pub relink_prompts: Vec<store::RelinkPrompt>,
    pub sofa_index: Option<Vec<crate::file_catalog::Entry>>,
    pub hptf_index: Option<Vec<crate::file_catalog::Entry>>,
    /// Albums, songs and artists; rebuilt after the library settles.
    pub catalog: Arc<catalog::Catalog>,
}
impl LibraryController {
    #[cfg(macinrender_output)]
    pub(crate) fn measurement_paths(
        &self,
        id: PlaylistId,
    ) -> Receiver<Result<Vec<PathBuf>, String>> {
        let (reply, rx) = mpsc::channel();
        let _ = self.sender.send(Command::MeasurementPaths { id, reply });
        rx
    }

    #[cfg(macinrender_output)]
    pub(crate) fn loudness_cache(&self) -> LoudnessCache {
        LoudnessCache(self.sender.clone())
    }

    pub fn new(
        directory: Arc<DataDirectory>,
        legacy: AppPreferences,
        context: eframe::egui::Context,
    ) -> Self {
        let (sender, commands) = mpsc::channel();
        let (events, receiver) = mpsc::channel();
        let own = sender.clone();
        let pressure = Arc::new(probe::Pressure::default());
        let scan_pressure = Arc::clone(&pressure);
        let worker = thread::Builder::new()
            .name("player-library".into())
            .spawn(move || {
                run(
                    &directory,
                    legacy,
                    &commands,
                    &own,
                    &events,
                    &context,
                    scan_pressure,
                );
            });
        let (worker, error) = match worker {
            Ok(worker) => (Some(worker), None),
            Err(e) => (None, Some(format!("Cannot start library worker: {e}"))),
        };
        Self {
            sender,
            receiver,
            worker,
            serial: 0,
            play_serial: 0,
            play_pending: false,
            revision: 0,
            pending: 0,
            summaries: Vec::new(),
            media_errors: std::collections::HashMap::new(),
            missing_files: std::collections::HashMap::new(),
            missing_count: None,
            media_info: std::collections::HashMap::new(),
            browse: None,
            playing: None,
            desired_browse: None,
            desired_playing: None,
            ready: false,
            v1_backup: None,
            removal_failures: None,
            error,
            message: None,
            sofa_index: None,
            hptf_index: None,
            pressure,
            last_underruns: None,
            roots: Vec::new(),
            relink_prompts: Vec::new(),
            catalog: Arc::default(),
        }
    }
    pub fn rescan(&mut self) {
        self.send(Command::Rescan);
    }
    /// Reading whole tracks for content IDs shares the disk with playback.
    /// Called every tick: an underrun on the current request pauses that
    /// reading for `probe::PLAYBACK_QUIET`.
    pub fn report_playback(&mut self, playing: bool, request: u64, underruns: u64) {
        if playing
            && self
                .last_underruns
                .is_some_and(|(id, count)| id == request && underruns > count)
        {
            self.pressure.underrun();
        }
        self.last_underruns = Some((request, underruns));
    }
    fn send(&mut self, command: Command) {
        if self.sender.send(command).is_ok() {
            self.pending += 1;
        } else {
            self.play_pending = false;
            self.error = Some("Library worker is unavailable; changes were not saved".into());
        }
    }
    pub fn busy(&self) -> bool {
        self.pending > 0 || (!self.ready && self.error.is_none())
    }
    pub fn file_missing(&self, entry: &crate::playlist::Entry) -> bool {
        self.missing_files
            .get(&entry.media)
            .is_some_and(|path| path == entry.source.path())
    }
    pub fn missing_count(&mut self, list: &Arc<PlaylistSnapshot>) -> usize {
        let snapshot = Arc::downgrade(list);
        if let Some((prior, count)) = &self.missing_count
            && prior.ptr_eq(&snapshot)
        {
            return *count;
        }
        let count = if self.missing_files.is_empty() {
            0
        } else {
            list.entries
                .iter()
                .filter(|entry| self.file_missing(entry))
                .count()
        };
        self.missing_count = Some((snapshot, count));
        count
    }
    pub fn message(&self) -> String {
        match &self.message {
            Some(text) => text.get(),
            None if self.ready => tr::library_ready(),
            None => tr::library_loading(),
        }
    }
    pub fn set_message(&mut self, message: impl Into<Text>) {
        self.message = Some(message.into());
    }
    pub fn remove_files(&mut self, files: Vec<catalog::VersionFile>, mode: Removal) {
        if !files.is_empty() {
            self.send(Command::RemoveFiles(files, mode));
        }
    }
    pub fn mutate(&mut self, mutation: Mutation) {
        if matches!(mutation, Mutation::PlayNow { .. }) {
            self.play_serial = self.play_serial.wrapping_add(1);
            self.play_pending = true;
        }
        self.send(Command::Mutate(mutation, self.play_serial));
    }
    pub fn play_pending(&self) -> bool {
        self.play_pending
    }
    pub fn open_containing_folder(&mut self, path: PathBuf) {
        self.send(Command::OpenContainingFolder(path));
    }
    pub fn save_browse(&mut self, id: PlaylistId, state: SavedBrowse) {
        self.send(Command::Browse(id, state));
    }
    pub fn select(&mut self, state: SessionState) {
        // Even a new choice in the same saved list supersedes an older
        // request to follow a copy of it.
        self.play_serial = self.play_serial.wrapping_add(1);
        self.play_pending = false;
        self.send(Command::Select(state));
    }
    pub fn checkpoint(&mut self, state: &SessionState) {
        // Even if the new choice names this same file, it starts at zero.
        if self.play_pending {
            return;
        }
        self.send(Command::Checkpoint(Checkpoint {
            browse: state.browse,
            media: state.cursor.as_ref().map(|c| c.entry.media),
            frame: state.frame,
            sample_rate: state.sample_rate,
            stamp: state.stamp.clone(),
        }));
    }
    pub fn save_preferences(&mut self, prefs: AppPreferences) {
        self.send(Command::Preferences(Box::new(prefs)));
    }
    pub fn save_file_index(
        &mut self,
        kind: crate::file_catalog::Kind,
        files: Vec<crate::file_catalog::Entry>,
    ) {
        self.send(Command::FileIndex(kind, files));
    }
    /// The one place that has to know which folder an index belongs to.
    fn index_slot(
        &mut self,
        kind: crate::file_catalog::Kind,
    ) -> &mut Option<Vec<crate::file_catalog::Entry>> {
        if kind == crate::file_catalog::HPTF {
            &mut self.hptf_index
        } else {
            &mut self.sofa_index
        }
    }
    pub fn retry(&mut self) {
        self.send(Command::Retry);
    }
    pub fn watch(&mut self, browse: Option<PlaylistId>, playing: Option<PlaylistId>) {
        if self.desired_browse == browse && self.desired_playing == playing {
            return;
        }
        self.desired_browse = browse;
        self.desired_playing = playing;
        if self.browse.as_ref().map(|p| p.summary.id) != browse {
            self.browse = self
                .playing
                .as_ref()
                .filter(|p| Some(p.summary.id) == browse)
                .cloned();
        }
        if self.playing.as_ref().map(|p| p.summary.id) != playing {
            self.playing = self
                .browse
                .as_ref()
                .filter(|p| Some(p.summary.id) == playing)
                .cloned();
        }
        self.watch_desired();
    }
    fn watch_desired(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.send(Command::Watch {
            serial: self.serial,
            browse: self.desired_browse,
            playing: self.desired_playing,
        });
    }
    /// Playback goes on in the queue, unless something else has been chosen to
    /// play since it was edited.
    fn queue_changed(
        &mut self,
        serial: u64,
        play_serial: u64,
        change: QueueChange,
    ) -> Option<Notice> {
        if self.desired_playing != change.from || self.play_serial != play_serial {
            // The worker followed the queue before emitting this receipt.
            // Reject its snapshot too if no newer watch is in flight.
            if serial == self.serial && self.desired_playing != Some(change.list.summary.id) {
                self.watch_desired();
            }
            return None;
        }
        let switched = self.desired_playing != Some(change.list.summary.id);
        self.desired_playing = Some(change.list.summary.id);
        let old = self.playing.replace(Arc::clone(&change.list));
        // The worker has since been told to watch the list the queue was
        // copied from.
        if switched && serial != self.serial {
            self.watch_desired();
        }
        Some(Notice::Queue { old, change })
    }
    fn install_snapshot(&mut self, snapshot: Snapshot) -> Option<Notice> {
        if snapshot.revision < self.revision {
            return None;
        }
        self.revision = snapshot.revision;
        self.summaries = snapshot.summaries;
        if snapshot.serial != self.serial {
            return None;
        }
        self.media_errors.clear();
        self.media_info.clear();
        let old = self.playing.take();
        self.playing = snapshot.playing;
        self.browse = snapshot.browse;
        self.desired_browse = self.browse.as_ref().map(|p| p.summary.id);
        self.desired_playing = self.playing.as_ref().map(|p| p.summary.id);
        self.ready = true;
        Some(Notice::PlayingChanged {
            old,
            new: self.playing.clone(),
        })
    }
    pub fn poll(&mut self) -> Vec<Notice> {
        let mut notices = Vec::new();
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                Event::Boot(prefs, session, v1_backup) => {
                    self.v1_backup = v1_backup;
                    self.desired_browse = session.browse;
                    self.desired_playing = session.cursor.as_ref().and_then(|c| c.playlist);
                    notices.push(Notice::Boot(prefs, session));
                }
                Event::Snapshot(snapshot) => notices.extend(self.install_snapshot(snapshot)),
                Event::RemovalFailed(count, failed, errors) => {
                    self.removal_failures = Some((count, failed, errors));
                }
                Event::CatalogEdit(edit) => match edit {
                    store::CatalogEdit::Saved => self.set_message(tr::edit_saved),
                    store::CatalogEdit::Reverted => self.set_message(tr::edit_reverted),
                    store::CatalogEdit::Favourite => {}
                    store::CatalogEdit::Removed => self.set_message(tr::library_file_removed),
                    store::CatalogEdit::Trashed => self.set_message(tr::library_file_trashed),
                },
                Event::Message(message) => {
                    if !message.is_empty() {
                        self.set_message(message);
                    }
                }
                Event::FileIndex(kind, files) => *self.index_slot(kind) = Some(files),
                Event::Error(error) => self.error = Some(error),
                Event::Availability(changes) => {
                    self.missing_count = None;
                    for change in changes {
                        if change.error == Some(std::io::ErrorKind::NotFound) {
                            self.missing_files.insert(change.media, change.path);
                        } else {
                            self.missing_files.remove(&change.media);
                        }
                    }
                }
                Event::MediaError {
                    revision,
                    media,
                    error,
                } => {
                    if revision >= self.revision {
                        self.revision = revision;
                        self.media_errors.insert(media, error);
                    }
                }
                Event::Probed { revision, items } => {
                    if revision >= self.revision {
                        self.media_info.extend(items);
                    }
                }
                Event::CoversWritten(keys) => notices.push(Notice::CoversWritten(keys)),
                Event::Roots(roots) => self.roots = roots,
                Event::PendingRelinks(prompts) => self.relink_prompts = prompts,
                Event::Relink(prompts) => {
                    for prompt in prompts {
                        self.relink_prompts.retain(|p| p.found.0 != prompt.found.0);
                        self.relink_prompts.push(prompt);
                    }
                }
                Event::Catalog(catalog) => self.catalog = catalog,
                Event::Play(serial, start) => {
                    if serial == self.play_serial {
                        self.play_pending = false;
                        // Subscribe before reading the next event. Old-list
                        // snapshots are stale now, edits of the queue are not.
                        self.watch(self.desired_browse, Some(start.list));
                        notices.push(Notice::Play(start));
                    }
                }
                Event::Queue {
                    watch_serial,
                    play_serial,
                    change,
                } => {
                    notices.extend(self.queue_changed(watch_serial, play_serial, change));
                }
                Event::Recovered => {
                    self.error = None;
                    self.set_message(tr::library_recovered);
                }
                Event::Done => {
                    self.pending = self.pending.saturating_sub(1);
                    if self.pending == 0 {
                        // A failed replacement has no Play receipt.
                        self.play_pending = false;
                    }
                }
            }
        }
        notices
    }
    pub fn shutdown(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.sender.send(Command::Shutdown);
            let _ = worker.join();
            // Surface any failed final write instead of silently reporting a
            // clean shutdown. The native shutdown path can display this error.
            let _ = self.poll();
        }
    }
}
impl Drop for LibraryController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// When to rebuild the catalog: once the library thread has been quiet for
/// `CATALOG_QUIET`, and during a long scan at least every `CATALOG_MAX_AGE`.
const CATALOG_QUIET: std::time::Duration = std::time::Duration::from_millis(250);
const CATALOG_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(2);

struct CatalogSchedule {
    dirty: bool,
    built: Option<std::time::Instant>,
}
impl Default for CatalogSchedule {
    fn default() -> Self {
        Self {
            dirty: true,
            built: None,
        }
    }
}
enum Next {
    Command(Box<Command>),
    Rebuild,
    Closed,
}
impl CatalogSchedule {
    fn next(&self, commands: &Receiver<Command>) -> Next {
        if !self.dirty {
            return commands
                .recv()
                .map_or(Next::Closed, |c| Next::Command(Box::new(c)));
        }
        // A busy queue, such as a long scan, still gets a fresh catalog once
        // per `CATALOG_MAX_AGE`; a single change after a quiet spell at once.
        if self.built.is_none_or(|at| at.elapsed() >= CATALOG_MAX_AGE) {
            return Next::Rebuild;
        }
        match commands.recv_timeout(CATALOG_QUIET) {
            Ok(command) => Next::Command(Box::new(command)),
            Err(mpsc::RecvTimeoutError::Timeout) => Next::Rebuild,
            Err(mpsc::RecvTimeoutError::Disconnected) => Next::Closed,
        }
    }
    fn touch(&mut self) {
        self.dirty = true;
    }
    fn built(&mut self) {
        self.dirty = false;
        self.built = Some(std::time::Instant::now());
    }
}

struct Watch {
    serial: u64,
    revision: u64,
    browse: Option<PlaylistId>,
    playing: Option<PlaylistId>,
}
impl Watch {
    fn snapshot(&mut self, store: &store::Store) -> store::Result<Snapshot> {
        let summaries = store.summaries()?;
        if !summaries.iter().any(|p| Some(p.id) == self.browse) {
            self.browse = summaries.first().map(|p| p.id);
        }
        if !summaries.iter().any(|p| Some(p.id) == self.playing) {
            self.playing = None;
        }
        let browse = self.browse.map(|id| store.list(id)).transpose()?.flatten();
        let playing = if self.playing == self.browse {
            browse.clone()
        } else {
            self.playing.map(|id| store.list(id)).transpose()?.flatten()
        };
        Ok(Snapshot {
            serial: self.serial,
            revision: self.revision,
            summaries,
            browse,
            playing,
        })
    }
}
#[allow(
    clippy::too_many_lines,
    reason = "one worker owns startup recovery and the serialized command lifecycle"
)]
fn run(
    directory: &DataDirectory,
    legacy: AppPreferences,
    commands: &Receiver<Command>,
    own: &Sender<Command>,
    events: &Sender<Event>,
    context: &eframe::egui::Context,
    pressure: Arc<probe::Pressure>,
) {
    let emit = |event| {
        let _ = events.send(event);
        context.request_repaint();
    };
    let (mut preferences, prefs, warning) = PreferencesStore::load(&directory.path, legacy);
    let prefs = prefs.relocated(directory);
    if let Some(warning) = warning {
        emit(Event::Error(warning));
    }
    let path = directory.path.join("library.sqlite3");
    let mut store = match store::Store::open(&path) {
        Ok(s) => Some(s),
        Err(e) => {
            emit(Event::Error(format!("Cannot open library: {e}")));
            None
        }
    };
    let session = match store.as_ref().map(store::Store::session).transpose() {
        Ok(session) => session.unwrap_or_default(),
        Err(e) => {
            emit(Event::Error(format!("Cannot restore session: {e}")));
            SessionState::default()
        }
    };
    let mut watch = Watch {
        serial: 0,
        revision: 0,
        browse: session.browse,
        playing: session.cursor.as_ref().and_then(|c| c.playlist),
    };
    let mut requested_preferences = prefs.clone();
    let mut unsaved_session = None;
    emit(Event::Boot(
        Box::new(prefs),
        session,
        store.as_ref().and_then(|s| s.v1_backup.clone()),
    ));
    for kind in [crate::file_catalog::SOFA, crate::file_catalog::HPTF] {
        emit(Event::FileIndex(
            kind,
            store
                .as_ref()
                .and_then(|store| store.file_index(kind).ok())
                .unwrap_or_default(),
        ));
    }
    if let Some(store) = &store {
        match watch.snapshot(store) {
            Ok(s) => emit(Event::Snapshot(s)),
            Err(e) => emit(Event::Error(e.to_string())),
        }
    }
    let prober = {
        let own = own.clone();
        probe::Prober::start(directory.path.join("covers"), pressure, move |scanned| {
            let _ = own.send(Command::Scanned(scanned));
        })
    };
    let queue_all = |store: &store::Store, watch: &Watch| match store
        .probe_jobs([watch.browse, watch.playing])
    {
        Ok(jobs) => prober.queue(jobs),
        Err(e) => emit(Event::Error(format!(
            "Cannot list files to read tags from: {e}"
        ))),
    };
    let refresh_prompts = |store: &store::Store| match store.pending_relinks() {
        Ok(prompts) => emit(Event::PendingRelinks(prompts)),
        Err(e) => emit(Event::Error(format!("Cannot check moved files: {e}"))),
    };
    let scan_all = |store: &store::Store, watch: &Watch| match store.roots() {
        Ok(roots) => {
            prober.set_roots(roots.iter().map(|r| r.id));
            queue_all(store, watch);
            refresh_prompts(store);
            for root in &roots {
                match store.root_scan(root.id) {
                    Ok(Some(scan)) => prober.scan(scan),
                    Ok(None) => {}
                    Err(e) => emit(Event::Error(format!("Cannot scan a library folder: {e}"))),
                }
            }
            emit(Event::Roots(roots));
        }
        Err(e) => emit(Event::Error(format!("Cannot list library folders: {e}"))),
    };
    if let Some(store) = &store {
        scan_all(store, &watch);
    }
    let mut catalog = CatalogSchedule::default();
    let mut unavailable = std::collections::HashMap::new();
    loop {
        let command = match catalog.next(commands) {
            Next::Command(command) => *command,
            Next::Rebuild => {
                if let Some(store) = &store {
                    match store
                        .catalog_rows(&unavailable)
                        .and_then(|rows| Ok((rows, store.edits_and_favourites()?)))
                    {
                        Ok(((rows, roots), (edits, favourites))) => {
                            emit(Event::Catalog(Arc::new(catalog::build_with(
                                &rows,
                                &roots,
                                &edits,
                                &favourites,
                            ))));
                        }
                        Err(e) => emit(Event::Error(format!("Cannot list the library: {e}"))),
                    }
                }
                catalog.built();
                continue;
            }
            Next::Closed => break,
        };
        if matches!(command, Command::Shutdown) {
            break;
        }
        // Only successful changes to catalog inputs invalidate it. In
        // particular loudness lookups and queue edits can be frequent.
        if let Command::Scanned(probe::Scanned::Availability(changes)) = command {
            for change in &changes {
                match change.error {
                    Some(_) if unavailable.get(&change.media) != Some(&change.path) => {
                        unavailable.insert(change.media, change.path.clone());
                        catalog.touch();
                    }
                    None if unavailable.remove(&change.media).is_some() => catalog.touch(),
                    _ => {}
                }
            }
            emit(Event::Availability(changes));
            continue;
        }
        if let Command::Scanned(probe::Scanned::Identified(found)) = command {
            if let Some(store) = &mut store {
                match store.save_identified(found) {
                    Ok(change) => {
                        catalog.touch();
                        prober.queue(change.retry);
                        if !change.prompts.is_empty() {
                            emit(Event::Relink(change.prompts));
                        }
                    }
                    Err(e) => emit(Event::Error(format!("Cannot save content IDs: {e}"))),
                }
            }
            continue;
        }
        if let Command::Scanned(probe::Scanned::Walked { root, known }) = command {
            if let Some(store) = &mut store {
                match store.attach_root(root, &known) {
                    Ok(true) => catalog.touch(),
                    Ok(false) => {}
                    Err(e) => emit(Event::Error(format!("Cannot update a library folder: {e}"))),
                }
            }
            continue;
        }
        if let Command::Scanned(probe::Scanned::Discovered(found)) = command {
            let written: Vec<_> = found
                .iter()
                .filter(|p| p.wrote_cover)
                .filter_map(|p| p.info.cover.clone())
                .collect();
            if !written.is_empty() {
                emit(Event::CoversWritten(written));
            }
            if let Some(store) = &mut store {
                match store.save_discovered(found) {
                    Ok(change) => {
                        catalog.touch();
                        prober.retry(change.retry_paths);
                        if !change.prompts.is_empty() {
                            emit(Event::Relink(change.prompts));
                        }
                        // A relink changes paths in playlists; a new file only
                        // joins the library, which no list shows yet.
                        if change.relinked {
                            watch.revision = watch.revision.saturating_add(1);
                            emit(Event::Message(
                                "Moved file relinked in every playlist".into(),
                            ));
                            match watch.snapshot(store) {
                                Ok(s) => emit(Event::Snapshot(s)),
                                Err(e) => emit(Event::Error(e.to_string())),
                            }
                        }
                    }
                    Err(e) => emit(Event::Error(format!("Cannot add a found file: {e}"))),
                }
            }
            continue;
        }
        if let Command::Scanned(probe::Scanned::Probed(batch)) = command {
            // Artwork is shared by content. Even an unwatched or relocated
            // entry can have rebuilt a thumbnail needed by a visible row.
            let written: Vec<_> = batch
                .iter()
                .filter(|p| p.wrote_cover)
                .filter_map(|p| p.info.cover.clone())
                .collect();
            if !written.is_empty() {
                emit(Event::CoversWritten(written));
            }
            if let Some(store) = &mut store {
                match store.save_probes(batch, [watch.browse, watch.playing]) {
                    Ok(items) => {
                        // Only watched playlists receive deltas, but a
                        // hidden playlist can change the catalog too.
                        catalog.touch();
                        if !items.is_empty() {
                            emit(Event::Probed {
                                revision: watch.revision,
                                items,
                            });
                        }
                    }
                    Err(e) => emit(Event::Error(format!("Cannot save tags: {e}"))),
                }
            }
            continue;
        }
        #[cfg(macinrender_output)]
        if let Command::MeasurementPaths { id, reply } = command {
            let paths = store
                .as_ref()
                .ok_or_else(|| "Library unavailable".to_owned())
                .and_then(|db| db.measurement_paths(id).map_err(|e| e.to_string()));
            let _ = reply.send(paths);
            context.request_repaint();
            continue;
        }
        #[cfg(macinrender_output)]
        if let Command::TrackLoudness { key, save, reply } = command {
            let result = store
                .as_ref()
                .ok_or_else(|| "Library unavailable".to_owned())
                .and_then(|db| {
                    db.track_loudness(&key, save.as_deref())
                        .map_err(|e| e.to_string())
                });
            let _ = reply.send(result);
            continue;
        }
        let result = (|| -> store::Result<bool> {
            match command {
                Command::OpenContainingFolder(path) => {
                    if let Err(error) = folder::open_containing_folder(&path) {
                        emit(Event::Message(format!(
                            "Cannot open the folder for {}: {error}",
                            path.display()
                        )));
                    }
                    Ok(false)
                }
                Command::FileIndex(kind, files) => {
                    store
                        .as_ref()
                        .ok_or("Library is unavailable")?
                        .save_file_index(kind, &files)?;
                    Ok(false)
                }
                Command::Preferences(prefs) => {
                    requested_preferences = *prefs;
                    preferences.save(&requested_preferences)?;
                    Ok(false)
                }
                Command::Retry => {
                    let (replacement, _, warning) =
                        PreferencesStore::load(&directory.path, requested_preferences.clone());
                    preferences = replacement;
                    if let Some(warning) = warning {
                        return Err(warning.into());
                    }
                    preferences.save(&requested_preferences)?;
                    if let Some(store) = &store {
                        if let Some(state) = &unsaved_session {
                            store.save_session(state)?;
                            unsaved_session = None;
                        }
                    } else {
                        let reopened = store::Store::open(&path)?;
                        let session = reopened.session()?;
                        watch.browse = session.browse;
                        watch.playing = session.cursor.as_ref().and_then(|c| c.playlist);
                        emit(Event::Boot(
                            Box::new(requested_preferences.clone()),
                            session,
                            reopened.v1_backup.clone(),
                        ));
                        scan_all(&reopened, &watch);
                        store = Some(reopened);
                        catalog.touch();
                    }
                    emit(Event::Recovered);
                    Ok(true)
                }
                other => {
                    let store = store
                        .as_mut()
                        .ok_or("Library is unavailable; changes were not saved")?;
                    match other {
                        Command::Watch {
                            serial,
                            browse,
                            playing,
                        } => {
                            watch.serial = serial;
                            watch.browse = browse;
                            watch.playing = playing;
                            Ok(true)
                        }
                        Command::RemoveFiles(files, Removal::LibraryOnly) => {
                            match store.exclude_files(&files) {
                                Ok(()) => {
                                    catalog.touch();
                                    emit(Event::CatalogEdit(store::CatalogEdit::Removed));
                                }
                                Err(e) => {
                                    emit(Event::RemovalFailed(
                                        0,
                                        files.len(),
                                        vec![RemovalFailure {
                                            file: None,
                                            error: e.to_string(),
                                        }],
                                    ));
                                }
                            }
                            Ok(false)
                        }
                        Command::RemoveFiles(files, Removal::Trash) => {
                            // An OS trash operation is individually fallible. Commit
                            // successful moves separately but publish just one snapshot.
                            let mut removed = 0;
                            let mut failures = Vec::new();
                            for file in files {
                                match store.mutate(Mutation::TrashFile(file.clone())) {
                                    Ok(_) => removed += 1,
                                    Err(e) => failures.push(RemovalFailure {
                                        file: Some(file),
                                        error: e.to_string(),
                                    }),
                                }
                            }
                            if failures.is_empty() {
                                emit(Event::CatalogEdit(store::CatalogEdit::Trashed));
                            } else {
                                emit(Event::RemovalFailed(removed, failures.len(), failures));
                            }
                            if removed == 0 {
                                return Ok(false);
                            }
                            catalog.touch();
                            refresh_prompts(store);
                            watch.revision = watch.revision.saturating_add(1);
                            Ok(true)
                        }
                        Command::Mutate(mutation, play_serial) => {
                            let folders = matches!(
                                mutation,
                                Mutation::AddRoot { .. } | Mutation::RemoveRoot(_)
                            );
                            let refresh = folders
                                || matches!(
                                    mutation,
                                    Mutation::ResolveRelink { .. }
                                        | Mutation::Relocate(..)
                                        | Mutation::TrashFile(_)
                                );
                            let affects_catalog = folders
                                || matches!(
                                    mutation,
                                    Mutation::Relocate(..)
                                        | Mutation::TrashFile(_)
                                        | Mutation::ResolveRelink { from: Some(_), .. }
                                );
                            let change = store.mutate(mutation);
                            // Wait for the transaction. A rolled-back merge must
                            // leave any still-valid prompt available for retry.
                            if refresh
                                || change
                                    .as_ref()
                                    .is_ok_and(|c| c.probes.iter().any(|j| j.content_id.is_some()))
                            {
                                refresh_prompts(store);
                            }
                            let change = change?;
                            if let Some(edit) = change.catalog_edit {
                                catalog.touch();
                                emit(Event::CatalogEdit(edit));
                                return Ok(false);
                            }
                            if affects_catalog || change.restored {
                                catalog.touch();
                            }
                            if folders {
                                let roots = store.roots()?;
                                prober.set_roots(roots.iter().map(|r| r.id));
                                emit(Event::Roots(roots));
                            }
                            prober.queue(change.probes);
                            if let Some(root) = change.scan
                                && let Some(scan) = store.root_scan(root)?
                            {
                                prober.scan(scan);
                            }
                            watch.revision = watch.revision.saturating_add(1);
                            if let Some(view) = change.view {
                                watch.browse = Some(view);
                            }
                            if let Some(start) = change.play {
                                unsaved_session = None;
                                emit(Event::Play(play_serial, start));
                            }
                            if let Some(queue) = change.queue {
                                unsaved_session = None;
                                watch.playing = Some(queue.list.summary.id);
                                emit(Event::Queue {
                                    watch_serial: watch.serial,
                                    play_serial,
                                    change: queue,
                                });
                            }
                            if let Some((media, path, error)) = change.media_error {
                                prober.check(media, path);
                                emit(Event::MediaError {
                                    revision: watch.revision,
                                    media,
                                    error,
                                });
                                Ok(false)
                            } else {
                                emit(Event::Message(change.message));
                                Ok(true)
                            }
                        }
                        Command::Browse(id, state) => {
                            store.save_browse(id, &state)?;
                            Ok(false)
                        }
                        Command::Select(state) => {
                            save_session(store, &mut unsaved_session, state)?;
                            Ok(false)
                        }
                        Command::Checkpoint(position) => {
                            let mut state = match unsaved_session.take() {
                                Some(pending) => pending,
                                None => store.session()?,
                            };
                            position.apply(&mut state);
                            save_session(store, &mut unsaved_session, state)?;
                            Ok(false)
                        }
                        Command::Rescan => {
                            scan_all(store, &watch);
                            Ok(false)
                        }
                        #[cfg(macinrender_output)]
                        Command::TrackLoudness { .. } | Command::MeasurementPaths { .. } => {
                            unreachable!()
                        }
                        Command::Preferences(_)
                        | Command::OpenContainingFolder(_)
                        | Command::FileIndex(..)
                        | Command::Scanned(_)
                        | Command::Retry
                        | Command::Shutdown => {
                            unreachable!()
                        }
                    }
                }
            }
        })();
        match result {
            Ok(true) => {
                if let Some(store) = &store {
                    match watch.snapshot(store) {
                        Ok(s) => emit(Event::Snapshot(s)),
                        Err(e) => emit(Event::Error(e.to_string())),
                    }
                }
            }
            Ok(false) => {}
            Err(e) => emit(Event::Error(format!("Not saved: {e}"))),
        }
        emit(Event::Done);
    }
}
