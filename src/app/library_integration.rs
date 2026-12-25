//! Connect persisted library identities to the existing decoder/output lifecycle.
use super::{
    AppPreferences, Arc, Context, DecodePhase, DialogWake, Duration, EntryId, Future, Instant,
    MediaSource, Mutation, NOTICE_DELAY, Path, PathBuf, Pin, PlaybackCursor, PlaybackMode,
    PlaybackSource, PlayerApp, PlaylistId, PlaylistStep, Poll, SelectedSource, SessionState,
    StatusKind, StatusLine, Waker, decoder_status_line, egui, scene3d,
    should_handle_completed_item, should_replay_current_on_completion, shuffled_source_index,
};
use crate::i18n::tr;
use crate::library::{Notice, QueueChange};
use crate::playlist::{Entry, MediaId, PlaylistSnapshot, QueueEdit, reordered};
use crate::playlist_ui::Action;
use std::collections::{HashMap, HashSet};
#[cfg(test)]
mod tests;

pub(super) struct FilePick {
    target: PickTarget,
    future: Pin<Box<dyn Future<Output = Vec<PathBuf>>>>,
}
enum PickTarget {
    Add(PlaylistId),
    Relocate(MediaId),
    Folder,
}

impl PlayerApp {
    pub(super) fn tick(&mut self, context: &egui::Context, showing: bool) {
        self.poll_library(context);
        self.poll_sofa_picker(context);
        self.poll_hptf_picker(context);
        self.poll_room_picker(context);
        self.poll_skin_picker(context);
        self.sync_inspection(context);
        if self.demo
            && let Some(reason) = self.output.settings().demo_incompatibility()
        {
            // Keep the selected demo and play intent parked until the user
            // chooses compatible settings, without opening a decoder or device.
            self.output.poll();
            self.status = StatusLine::warning(reason);
        } else {
            self.sync_decoder(context);
            if !self.restore_session_seek(context) {
                self.sync_output(context, showing);
            }
        }
        // Content IDs read whole files from the same disk playback reads.
        let output = self.output.snapshot();
        self.library.report_playback(
            output.is_playing(),
            self.decoder.request_id(),
            output.underruns(),
        );
        #[cfg(macinrender_output)]
        self.tick_leveling(context);
        self.sync_lyrics(context);
        self.time_notice(context);
        self.persist_state(context, false);
    }
    /// One notice may follow another within a single wait, so the time counts
    /// from the first of them.
    fn time_notice(&mut self, context: &egui::Context) {
        if self.status.kind != StatusKind::Notice {
            self.notice_since = None;
            return;
        }
        let waited = self.notice_since.get_or_insert_with(Instant::now).elapsed();
        if let Some(rest) = NOTICE_DELAY.checked_sub(waited) {
            context.request_repaint_after(rest);
        }
    }
    pub(super) fn retry_playback(&mut self) {
        if self.demo {
            self.activate_demo(true);
            return;
        }
        self.inspection_media = None;
        if let Some(cursor) = self.cursor.clone() {
            if let Some(list) = cursor.playlist {
                self.activate_entry(list, cursor.entry, true, false);
            } else {
                self.resume = None;
                self.decoder.close();
                self.media_source = None;
                self.output.pause();
                self.output.reset();
                self.playback_intent = true;
                self.playback_restore_pending = true;
                self.marked_failure_key = None;
            }
        }
    }

    pub(super) fn selected_source(&self) -> Option<&SelectedSource> {
        self.library
            .browse
            .as_ref()?
            .entry(self.browse.saved.focus?)
            .map(|e| &e.source)
    }
    /// What the bitstream window describes: the playing file on the stage,
    /// the selected row elsewhere.
    pub(super) fn inspected_source(&self) -> Option<&SelectedSource> {
        if self.shell.page == super::shell::Page::Stage {
            self.cursor.as_ref().map(|cursor| &cursor.entry.source)
        } else {
            self.selected_source()
        }
    }
    pub(super) fn inspected_path(&self) -> Option<&Path> {
        self.inspected_source().map(SelectedSource::path)
    }
    /// What playback should be drawing on right now.
    ///
    /// The demo takes precedence when it is on, because switching to it parks
    /// the cursor rather than replacing it: turning the demo off leaves the
    /// library exactly as it was.
    pub(super) fn playback_source(&mut self) -> Option<PlaybackSource> {
        if self.demo {
            return Some(PlaybackSource::Demo);
        }
        self.playback_media().map(PlaybackSource::Media)
    }

    /// Start or stop the built-in demo, with the same source-change hygiene an
    /// ordinary track change gets.
    pub(super) fn activate_demo(&mut self, on: bool) {
        self.library.cancel_pending_play();
        // Before parking the cursor, so the position being left is the one
        // that gets stored rather than the demo's absence of one.
        self.save_checkpoint();
        self.output.pause();
        if let Some(previous) = self.pending_output_change.take() {
            self.output.reset();
            self.output.install_settings(previous);
        } else {
            self.output.suspend_for_source_change();
        }
        self.decoder.close();
        self.media_source = None;
        self.resume = None;
        self.audio_settings_error = None;
        self.timeline_preview = 0.0;
        self.timeline_dragging = false;
        self.playback_intent = on;
        self.playback_restore_pending = true;
        self.automatic_reconfigure_guard = None;
        self.waiting_for_device = None;
        self.marked_failure_key = None;
        self.automatic_candidate = false;
        if on {
            self.cursor = None;
        } else {
            self.cursor.clone_from(&self.checkpoint.cursor);
            self.resume = self.cursor.as_ref().map(|_| self.checkpoint.clone());
        }
        self.demo = on;
        self.status = if on {
            StatusLine::notice(tr::status_demo_opening)
        } else {
            StatusLine::quiet()
        };
    }

    pub(super) fn playback_media(&mut self) -> Option<MediaSource> {
        let path = self.cursor.as_ref().map(|c| c.entry.source.path());
        if self.media_source.as_ref().map(MediaSource::path) != path {
            self.media_source = self
                .inspection_media
                .as_ref()
                .filter(|source| Some(source.path()) == path && !source.cached_open_failed())
                .cloned()
                .or_else(|| path.map(MediaSource::new));
        }
        self.media_source.clone()
    }
    pub(super) fn inspected_media(&mut self) -> Option<MediaSource> {
        let path = self.inspected_path().map(Path::to_path_buf);
        // The inspection-only build has no playback consumer. Let its worker
        // release the open file after publishing the report, as before.
        if !cfg!(feature = "decode") {
            return path.as_deref().map(MediaSource::new);
        }
        if path.as_deref() == self.cursor.as_ref().map(|c| c.entry.source.path()) {
            return self.playback_media();
        }
        if self.inspection_media.as_ref().map(MediaSource::path) != path.as_deref() {
            self.inspection_media = path.as_deref().map(MediaSource::new);
        }
        self.inspection_media.clone()
    }

    fn restore_preferences(&mut self, prefs: AppPreferences, context: &egui::Context) {
        // Before the first snapshot persist_state leaves the initial
        // preference baseline untouched. Keep any intervening edit.
        let edited_language = (self.preferences.language != self.preferences_observed.language)
            .then_some(self.preferences.language);
        let initial_keys = self.preferences_observed.shortcuts;
        let edited_keys = self.preferences.shortcuts;
        self.preferences = prefs;
        self.output.manual_head(self.preferences.manual_head);
        self.output
            .install_settings(self.preferences.output.clone());
        self.volume = self.preferences.volume;
        self.muted = self.preferences.muted;
        self.camera = scene3d::camera::Camera::from_state(self.preferences.camera);
        self.object_numbers_visible = self.preferences.object_numbers;
        self.object_loudness_visible = self.preferences.object_loudness;
        self.fade_silent_objects = self.preferences.fade_silent_objects;
        self.meter_bank_open = self.preferences.meter_bank;
        self.room_view_enabled = self.preferences.room_view;
        // The restored settings may put the stage in a room: it
        // opens there rather than walking in.
        self.room_switch = scene3d::switch::RoomSwitch::default();
        self.meter_readout = self.preferences.meter_readout;
        self.restore_skin(context);
        self.preferences_observed = self.preferences.clone();
        // Record the restored settings before replaying edits so the
        // regular preference writer will save those changes.
        if let Some(language) = edited_language {
            self.preferences.language = language;
        }
        self.preferences
            .shortcuts
            .apply_edits(&initial_keys, &edited_keys);
        crate::i18n::set_language(self.preferences.language.resolve());
    }

    pub(super) fn poll_library(&mut self, context: &egui::Context) {
        let old_catalog = Arc::clone(&self.library.catalog);
        let notices = self.library.poll();
        if !Arc::ptr_eq(&old_catalog, &self.library.catalog) {
            self.shell
                .follow_albums(&old_catalog, &self.library.catalog);
        }
        let refreshed = notices
            .iter()
            .any(|notice| matches!(notice, Notice::PlayingChanged { .. }));
        let refilled = notices
            .iter()
            .any(|notice| matches!(notice, Notice::Play(..)));
        for notice in notices {
            match notice {
                Notice::CoversWritten(keys) => self.covers.written(&keys),
                Notice::Play(list, entry) => self.play_other(list, entry),
                Notice::Queue { old, change } => self.follow_queue(old.as_deref(), change),
                Notice::Boot(prefs, session) => {
                    self.restore_preferences(*prefs, context);
                    self.cursor.clone_from(&session.cursor);
                    self.checkpoint = session.clone();
                    self.resume = self.cursor.as_ref().map(|_| session);
                    self.playback_intent = false;
                    self.playback_restore_pending = false;
                }
                Notice::PlayingChanged { old, new } => {
                    let cursor = if self.demo {
                        &mut self.checkpoint.cursor
                    } else {
                        &mut self.cursor
                    };
                    if let Some(cursor) = cursor {
                        cursor.reconcile(old.as_deref(), new.as_deref());
                        if cursor.playlist.is_none() {
                            self.automatic_candidate = false;
                        }
                    }
                    self.shuffle_history
                        .retain(|id| new.as_ref().is_some_and(|p| p.positions.contains_key(id)));
                    // What was taken out of the queue is no longer waiting in
                    // it. If it was filled anew, `play_other` puts it back.
                    if !refilled {
                        self.checkpoint.sync_queued(new.as_deref());
                    }
                }
            }
        }
        #[cfg(macinrender_output)]
        if refreshed {
            self.playlist_ui
                .measurements
                .retain_lists(&self.library.summaries);
        }
        if refreshed && let Some(list) = &self.library.browse {
            self.browse.install(list);
        }
        self.playback_mode = self.effective_playback_mode();
        if let Some(mut picker) = self.file_picker.take() {
            let waker = Waker::from(Arc::new(DialogWake(context.clone())));
            let mut task = Context::from_waker(&waker);
            match picker.future.as_mut().poll(&mut task) {
                Poll::Pending => self.file_picker = Some(picker),
                Poll::Ready(paths) => {
                    if let Some(path) = paths.first() {
                        if let Some(parent) = path.parent() {
                            self.preferences.last_directory = parent.to_path_buf();
                        }
                        match picker.target {
                            PickTarget::Add(id) => self.library.mutate(Mutation::Add(id, paths)),
                            PickTarget::Relocate(id) => {
                                self.library.mutate(Mutation::Relocate(id, path.clone()));
                            }
                            PickTarget::Folder => {
                                // Kept so a refusal to nest can offer a merge.
                                self.folder_request = Some(path.clone());
                                self.library.mutate(Mutation::AddRoot {
                                    path: path.clone(),
                                    merge: false,
                                });
                            }
                        }
                    }
                }
            }
        }
        if self.library.busy() {
            context.request_repaint_after(Duration::from_millis(50));
        }
    }
    /// The queue was edited or, if playback followed another list, has just
    /// been copied from that one. The song that plays goes on, in its place
    /// there.
    fn follow_queue(&mut self, old: Option<&PlaylistSnapshot>, change: QueueChange) {
        let QueueChange {
            list,
            mut queued,
            added,
            ..
        } = change;
        let copies: HashMap<_, _> = list.entries.iter().map(|e| (e.media, e.id)).collect();
        let copy = |id: &EntryId| copies.get(&old?.entry(*id)?.media).copied();
        self.shuffle_history = self.shuffle_history.iter().filter_map(copy).collect();
        self.failed_candidates = self.failed_candidates.iter().filter_map(copy).collect();
        let cursor = if self.demo {
            &mut self.checkpoint.cursor
        } else {
            &mut self.cursor
        };
        if let Some(cursor) = cursor {
            // A copy changes the entry ID even while the decoder is still
            // building the index for the saved seek. Keep that seek bound to
            // this file, without reviving a restore for a different entry.
            let pending = self
                .resume
                .as_mut()
                .and_then(|session| session.cursor.as_mut())
                .filter(|saved| saved.entry.id == cursor.entry.id);
            cursor.follow(old, &list, added);
            if let Some(saved) = pending {
                saved.clone_from(cursor);
            }
        } else if let Some(entry) = added.and_then(|id| list.entry(id)).cloned() {
            // The first songs of all: the player has one ready and waits.
            if self.demo {
                *cursor = Some(PlaybackCursor::new(list.summary.id, entry));
            } else {
                self.open_entry(list.summary.id, entry, false, false, Vec::new());
            }
        }
        let current = self.playback_cursor().map(|cursor| cursor.entry.media);
        queued.retain(|&media| Some(media) != current);
        self.checkpoint.queued = queued;
        self.save_checkpoint();
    }

    /// Put songs in the queue: next or, if not, behind those that were put
    /// there before.
    pub(super) fn enqueue(&mut self, media: Vec<MediaId>, next: bool) {
        if !media.is_empty() {
            self.library
                .mutate(Mutation::Queue(QueueEdit::Add { media, next }));
        }
    }

    fn save_browse_now(&mut self) {
        if let Some(id) = self.browse.playlist {
            self.library.save_browse(id, self.browse.saved.clone());
            self.browse_observed = self.browse.saved.clone();
            self.browse_dirty_at = None;
        }
    }
    pub(super) fn switch_playlist(&mut self, id: PlaylistId) {
        self.playlist_ui.close_management();
        self.save_browse_now();
        let followed = self.followed_list();
        self.library.watch(Some(id), followed);
    }
    pub(super) fn choose_sources(&mut self) {
        let Some(id) = self.library.desired_browse else {
            return;
        };
        if self.file_picker.is_some() {
            return;
        }
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Add AC-4 / APAC / E-AC-3 media to playlist")
            .add_filter(
                "AC-4 / APAC / E-AC-3 media",
                &crate::model::SUPPORTED_EXTENSIONS,
            );
        if !self.preferences.last_directory.as_os_str().is_empty() {
            dialog = dialog.set_directory(&self.preferences.last_directory);
        }
        self.file_picker = Some(FilePick {
            target: PickTarget::Add(id),
            future: Box::pin(async move {
                dialog
                    .pick_files()
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|f| f.path().to_path_buf())
                    .collect()
            }),
        });
    }
    pub(super) fn append_sources(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        if let Some(id) = self.library.desired_browse {
            self.library
                .mutate(Mutation::Add(id, paths.into_iter().collect()));
        }
    }
    fn retry_entry(&mut self, id: EntryId) {
        if let Some(entry) = self
            .library
            .browse
            .as_ref()
            .and_then(|p| p.entry(id))
            .cloned()
        {
            self.inspection.retry(entry.source.path());
            self.library.mutate(Mutation::MediaError(entry.media, None));
            if self
                .cursor
                .as_ref()
                .is_some_and(|c| c.entry.media == entry.media)
            {
                self.play_browsed_entry(id);
            }
        }
    }

    pub(super) fn choose_folder(&mut self) {
        if self.file_picker.is_some() {
            return;
        }
        let title = tr::playlist_choose_folder();
        self.file_picker = Some(FilePick {
            target: PickTarget::Folder,
            future: Box::pin(async move {
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .pick_folder()
                    .await
                    .into_iter()
                    .map(|f| f.path().to_path_buf())
                    .collect()
            }),
        });
    }
    pub(super) fn handle_playlist_action(&mut self, action: Action) {
        match action {
            #[cfg(macinrender_output)]
            Action::Measure(id, engines) => self.measure_playlist(id, &engines),
            #[cfg(macinrender_output)]
            Action::CancelMeasurement(id) => self.cancel_measurement(id),
            Action::Add => self.choose_sources(),
            Action::AddFolder => self.choose_folder(),
            Action::MergeFolders(path) => {
                self.library.error = None;
                self.library.mutate(Mutation::AddRoot { path, merge: true });
            }
            Action::Rescan => self.library.rescan(),
            Action::Play(id) => self.play_browsed_entry(id),
            Action::Queue { media, next } => self.add_to_queue(media, next),
            Action::FileDialog(dialog) => self.shell.pages.dialog = Some(dialog),
            Action::Retry(id) => self.retry_entry(id),
            Action::OpenContainingFolder(path) => self.library.open_containing_folder(path),
            Action::Relocate(id) => {
                if self.file_picker.is_none() {
                    self.file_picker = Some(FilePick {
                        target: PickTarget::Relocate(id),
                        future: Box::pin(async move {
                            rfd::AsyncFileDialog::new()
                                .set_title("Locate AC-4 / APAC / E-AC-3 media")
                                .add_filter(
                                    "AC-4 / APAC / E-AC-3 media",
                                    &crate::model::SUPPORTED_EXTENSIONS,
                                )
                                .pick_file()
                                .await
                                .into_iter()
                                .map(|f| f.path().to_path_buf())
                                .collect()
                        }),
                    });
                }
            }
            Action::Mutate(mutation) => {
                self.save_browse_now();
                self.library.mutate(mutation);
            }
            action => {
                let Some(list) = self.library.browse.clone() else {
                    return;
                };
                let id = list.summary.id;
                let selection = self.browse.ordered_selection(&list);
                let mutation = match action {
                    Action::Remove => Mutation::Remove(id, selection),
                    Action::Transfer { to, remove } => Mutation::Transfer {
                        from: id,
                        to,
                        entries: selection,
                        remove,
                    },
                    Action::Drop { entries, gap } => Mutation::Reorder(
                        id,
                        reordered(
                            &list.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
                            &entries,
                            gap,
                        ),
                    ),
                    Action::MoveSelection(up) => {
                        let mut order: Vec<_> = list.entries.iter().map(|e| e.id).collect();
                        if up {
                            for index in 1..order.len() {
                                if self.browse.selected.contains(&order[index])
                                    && !self.browse.selected.contains(&order[index - 1])
                                {
                                    order.swap(index, index - 1);
                                }
                            }
                        } else {
                            for index in (0..order.len().saturating_sub(1)).rev() {
                                if self.browse.selected.contains(&order[index])
                                    && !self.browse.selected.contains(&order[index + 1])
                                {
                                    order.swap(index, index + 1);
                                }
                            }
                        }
                        Mutation::Reorder(id, order)
                    }
                    _ => unreachable!(),
                };
                self.save_browse_now();
                self.library.mutate(mutation);
            }
        }
    }
    /// Play from the library: the queue is filled with `media` and playback
    /// starts at `start` once the transaction has committed.
    pub(super) fn play_now(&mut self, media: Vec<MediaId>, start: usize) {
        if !media.is_empty() {
            self.library.mutate(Mutation::PlayNow { media, start });
        }
    }
    pub(super) fn play_browsed_entry(&mut self, id: EntryId) {
        if let Some(list) = self.library.browse.clone()
            && let Some(entry) = list.entry(id).cloned()
        {
            let list = list.summary.id;
            if self.followed_list() == Some(list) {
                self.activate_entry(list, entry, true, false);
            } else {
                self.play_other(list, entry);
            }
        }
    }
    /// Where playback is or, while the demo plays, where it goes on after it.
    fn playback_cursor(&self) -> Option<&PlaybackCursor> {
        let cursor = if self.demo {
            &self.checkpoint.cursor
        } else {
            &self.cursor
        };
        cursor.as_ref()
    }
    fn followed_list(&self) -> Option<PlaylistId> {
        self.playback_cursor().and_then(|cursor| cursor.playlist)
    }
    /// Play from another list, or from the queue once it is filled anew. What
    /// was queued by hand and has not played yet comes right after.
    fn play_other(&mut self, list: PlaylistId, entry: Entry) {
        let mut queued = std::mem::take(&mut self.checkpoint.queued);
        queued.retain(|&media| media != entry.media);
        self.activate_entry(list, entry, true, false);
        self.enqueue(queued, true);
    }
    /// What is still queued once this entry plays: not the entry itself and,
    /// unless the order is random, nothing that was passed over for it.
    fn queued_after(&self, list: PlaylistId, entry: &Entry) -> Vec<MediaId> {
        let mut queued = self.checkpoint.queued.clone();
        if queued.is_empty() || self.followed_list() != Some(list) {
            return Vec::new();
        }
        queued.retain(|&media| media != entry.media);
        if self.effective_playback_mode() != PlaybackMode::Shuffle
            && let Some(list) = &self.library.playing
            && let Some(&index) = list.positions.get(&entry.id)
        {
            let passed: HashSet<_> = list.entries[..index].iter().map(|e| e.media).collect();
            queued.retain(|media| !passed.contains(media));
        }
        queued
    }
    pub(super) fn activate_entry(
        &mut self,
        list: PlaylistId,
        entry: Entry,
        playing: bool,
        automatic: bool,
    ) {
        let queued = self.queued_after(list, &entry);
        self.save_checkpoint();
        if !automatic {
            self.library.cancel_pending_play();
        }
        self.open_entry(list, entry, playing, automatic, queued);
        self.library.select(self.checkpoint.clone());
    }

    /// Opening the file for a library receipt must not send the selection
    /// back to the worker. It may already have applied another queue edit.
    fn open_entry(
        &mut self,
        list: PlaylistId,
        entry: Entry,
        playing: bool,
        automatic: bool,
        queued: Vec<MediaId>,
    ) {
        self.demo = false;
        self.output.pause();
        if let Some(previous) = self.pending_output_change.take() {
            self.output.reset();
            self.output.install_settings(previous);
        } else {
            self.output.suspend_for_source_change();
        }
        self.decoder.close();
        self.media_source = None;
        self.resume = None;
        self.pending_output_change = None;
        self.audio_settings_error = None;
        self.timeline_preview = 0.0;
        self.timeline_dragging = false;
        self.playback_intent = playing;
        self.playback_restore_pending = true;
        self.automatic_reconfigure_guard = None;
        self.waiting_for_device = None;
        self.marked_failure_key = None;
        self.automatic_candidate = automatic;
        if !automatic {
            self.failed_candidates.clear();
            self.shuffle_history.clear();
        }
        let name = entry.source.display_name().to_string();
        self.status = StatusLine::notice(move || tr::status_opening(name.as_str()));
        self.cursor = Some(PlaybackCursor::new(list, entry));
        self.checkpoint = SessionState {
            browse: self.library.desired_browse,
            cursor: self.cursor.clone(),
            queued,
            ..Default::default()
        };
        self.library.watch(self.library.desired_browse, Some(list));
        if let Some(source) = self.playback_media()
            && matches!(
                self.inspection.state(source.path()),
                Some(crate::inspection::InspectionState::Failed(_))
            )
        {
            self.inspection.retry_source(source);
        }
        self.last_session_save = Instant::now();
        self.last_saved_intent = self.playback_intent;
    }
    pub(super) fn effective_playback_mode(&self) -> PlaybackMode {
        if self.demo {
            return self.demo_playback_mode;
        }
        let id = self.cursor.as_ref().and_then(|c| c.playlist).or_else(|| {
            self.cursor
                .is_none()
                .then_some(self.browse.playlist)
                .flatten()
        });
        self.library
            .summaries
            .iter()
            .find(|p| Some(p.id) == id)
            .map_or(PlaybackMode::Sequential, |p| p.mode)
    }
    pub(super) fn can_select_neighbor(&self, step: PlaylistStep) -> bool {
        let (Some(cursor), Some(list)) = (&self.cursor, &self.library.playing) else {
            return false;
        };
        match (self.effective_playback_mode(), step) {
            (PlaybackMode::Shuffle, PlaylistStep::Previous) => !self.shuffle_history.is_empty(),
            (PlaybackMode::Shuffle, PlaylistStep::Next) => {
                list.entries.len() > usize::from(cursor.attached)
            }
            (mode, step) => cursor
                .neighbor(
                    list,
                    step == PlaylistStep::Next,
                    mode == PlaybackMode::RepeatAll,
                )
                .is_some(),
        }
    }
    /// Preview and navigation share a pure draw. Only navigation commits
    /// the updated RNG and history. What was queued by hand comes before
    /// anything drawn, in the order it has in the queue.
    pub(super) fn shuffle_choice(&self) -> Option<(EntryId, u64)> {
        let list = self.library.playing.as_ref()?;
        let cursor = self.cursor.as_ref()?;
        let playable = |e: &&Entry| {
            (!cursor.attached || e.id != cursor.entry.id) && !self.failed_candidates.contains(&e.id)
        };
        let queued = &self.checkpoint.queued;
        if !queued.is_empty() {
            let index = list.positions.get(&cursor.entry.id);
            let (before, after) = list.entries.split_at(index.map_or(0, |i| i + 1));
            let mut entries = after.iter().chain(before).filter(playable);
            if let Some(entry) = entries.find(|e| queued.contains(&e.media)) {
                return Some((entry.id, self.shuffle_state));
            }
        }
        let mut candidates = list.entries.iter().filter(playable);
        let mut state = self.shuffle_state;
        let choice =
            shuffled_source_index(Some(0), candidates.clone().count() + 1, &mut state)? - 1;
        Some((candidates.nth(choice)?.id, state))
    }

    fn neighbor_entry(&mut self, step: PlaylistStep) -> Option<(PlaylistId, Entry)> {
        let list = self.library.playing.clone()?;
        let cursor = self.cursor.as_ref()?;
        let mode = self.effective_playback_mode();
        let id = match (mode, step) {
            (PlaybackMode::Shuffle, PlaylistStep::Previous) => self.shuffle_history.pop()?,
            (PlaybackMode::Shuffle, PlaylistStep::Next) => {
                let (id, state) = self.shuffle_choice()?;
                self.shuffle_state = state;
                if cursor.attached {
                    self.shuffle_history.push(cursor.entry.id);
                }
                id
            }
            (mode, step) => cursor.neighbor(
                &list,
                step == PlaylistStep::Next,
                mode == PlaybackMode::RepeatAll,
            )?,
        };
        Some((list.summary.id, list.entry(id)?.clone()))
    }
    pub(super) fn select_neighbor(&mut self, step: PlaylistStep) {
        if let Some((list, entry)) = self.neighbor_entry(step) {
            let history = std::mem::take(&mut self.shuffle_history);
            self.activate_entry(list, entry, self.playback_intent, false);
            self.shuffle_history = history;
        }
    }
    pub(super) fn handle_completed_playlist_item(
        &mut self,
        context: &egui::Context,
        matches: bool,
    ) -> bool {
        if !should_handle_completed_item(
            self.output.snapshot().phase(),
            self.playback_intent,
            matches,
        ) {
            return false;
        }
        let repeat = if self.demo {
            should_replay_current_on_completion(self.demo_playback_mode, 1)
        } else {
            self.library.playing.as_ref().is_some_and(|list| {
                self.cursor.as_ref().is_some_and(|c| c.attached)
                    && should_replay_current_on_completion(
                        self.effective_playback_mode(),
                        list.entries.len(),
                    )
            })
        };
        if repeat {
            self.replay_current_source();
            context.request_repaint();
            return true;
        }
        if let Some((list, entry)) = self.neighbor_entry(PlaylistStep::Next) {
            self.failed_candidates.clear();
            self.activate_entry(list, entry, true, true);
            context.request_repaint();
            return true;
        }
        self.playback_intent = false;
        self.playback_restore_pending = false;
        false
    }
    pub(super) fn handle_media_failure(&mut self, context: &egui::Context) -> bool {
        let key = (self.decoder.request_id(), self.decoder.playback_epoch());
        if self.marked_failure_key != Some(key) {
            self.marked_failure_key = Some(key);
            if let Some(cursor) = &self.cursor {
                // Stored with the media and read back in another session, so
                // written in English like every other worker's message.
                let error = crate::i18n::with_language(crate::i18n::Language::English, || {
                    decoder_status_line(self.decoder.snapshot()).text.get()
                });
                self.library
                    .mutate(Mutation::MediaError(cursor.entry.media, Some(error)));
                self.failed_candidates.insert(cursor.entry.id);
            }
        }
        if self
            .decoder
            .snapshot()
            .metrics()
            .and_then(crate::decoder::DecodeMetrics::openjoc_mode)
            .is_some()
        {
            self.automatic_candidate = false;
        }
        if self.automatic_candidate && self.playback_intent {
            if let Some((list, entry)) = self.neighbor_entry(PlaylistStep::Next)
                && !self.failed_candidates.contains(&entry.id)
            {
                self.activate_entry(list, entry, true, true);
                context.request_repaint();
                return true;
            }
            self.automatic_candidate = false;
        }
        false
    }
    pub(super) fn clear_successful_media_error(&mut self) {
        if self.output.snapshot().is_playing()
            && let Some(cursor) = &mut self.cursor
        {
            if cursor.entry.error.take().is_some() || self.marked_failure_key.take().is_some() {
                self.library
                    .mutate(Mutation::MediaError(cursor.entry.media, None));
            }
            self.failed_candidates.clear();
        }
    }
    /// True holds output setup until the restore seek has either been submitted
    /// or explicitly abandoned. No initial frame can become audible meanwhile.
    pub(super) fn restore_session_seek(&mut self, context: &egui::Context) -> bool {
        let Some(saved) = self.resume.clone() else {
            return false;
        };
        if self.cursor.as_ref().map(|c| c.entry.id) != saved.cursor.as_ref().map(|c| c.entry.id) {
            self.resume = None;
            return false;
        }
        if self.decoder.snapshot().phase() == DecodePhase::Failed {
            self.resume = None;
            return false;
        }
        let Some(metrics) = self.decoder.snapshot().metrics() else {
            context.request_repaint_after(Duration::from_millis(50));
            return true;
        };
        if metrics.waiting_for_seek_index() {
            context.request_repaint_after(Duration::from_millis(50));
            return true;
        }
        let stamp = self
            .media_source
            .as_ref()
            .and_then(MediaSource::cached_stamp);
        let changed = saved.stamp.is_some() && saved.stamp != stamp;
        let ended = metrics
            .duration_frames()
            .is_some_and(|duration| saved.frame >= duration);
        let invalid_rate = saved.sample_rate != 0 && saved.sample_rate != metrics.sample_rate();
        let can_seek = saved.frame == 0 || metrics.can_seek_to(saved.frame);
        self.resume = None;
        if changed || ended || invalid_rate || !can_seek {
            self.checkpoint.frame = 0;
            self.checkpoint.stamp = stamp;
            self.status = StatusLine::warning(if changed || invalid_rate {
                tr::status_media_changed
            } else if ended {
                tr::status_finished_item
            } else {
                tr::status_position_lost
            });
            self.library.set_message(self.status.text.clone());
            self.playback_intent = false;
        } else if saved.frame > 0 {
            match self.decoder.seek(saved.frame) {
                Ok(()) => self.status = StatusLine::quiet(),
                Err(error) => {
                    self.status = StatusLine::warning(error);
                    self.checkpoint.frame = 0;
                    self.library.set_message(self.status.text.clone());
                    self.playback_intent = false;
                }
            }
        }
        self.playback_restore_pending = true;
        false
    }
    fn current_preferences(&self) -> AppPreferences {
        let mut prefs = self.preferences.clone();
        if !self.output.settings_pending()
            && self.pending_output_change.is_none()
            && self.audio_settings_error.is_none()
        {
            prefs.output = self.output.settings().clone();
        }
        prefs.volume = self.volume;
        prefs.muted = self.muted;
        prefs.camera = self.camera.state();
        prefs.object_numbers = self.object_numbers_visible;
        prefs.object_loudness = self.object_loudness_visible;
        prefs.fade_silent_objects = self.fade_silent_objects;
        prefs.meter_bank = self.meter_bank_open;
        prefs.room_view = self.room_view_enabled;
        prefs.meter_readout = self.meter_readout;
        prefs
    }
    fn save_checkpoint(&mut self) {
        if !self.library.ready {
            return;
        }
        self.checkpoint.browse = self.library.desired_browse;
        // While the demo plays, this is the parked file session. Browse and
        // library edits still persist, but demo timing must never replace it.
        if !self.demo {
            self.checkpoint.cursor.clone_from(&self.cursor);
        }
        if let Some(cursor) = &mut self.checkpoint.cursor
            && cursor.attached
            && let Some(entry) = self
                .library
                .playing
                .as_ref()
                .and_then(|p| p.entry(cursor.entry.id))
        {
            cursor.entry.source.clone_from(&entry.source);
            cursor.entry.media = entry.media;
        }
        if !self.demo
            && self.resume.is_none()
            && self.output.is_configured_for_playback(
                self.decoder.request_id(),
                self.decoder.playback_epoch(),
            )
            && !matches!(
                self.decoder.snapshot().phase(),
                DecodePhase::Seeking | DecodePhase::Failed
            )
            && let Some(metrics) = self.decoder.snapshot().metrics()
        {
            self.checkpoint.frame = self
                .output
                .snapshot()
                .playhead_frames()
                .min(metrics.duration_frames().unwrap_or(u64::MAX));
            self.checkpoint.sample_rate = metrics.sample_rate();
            self.checkpoint.stamp = self
                .media_source
                .as_ref()
                .and_then(MediaSource::cached_stamp);
        }
        self.library.checkpoint(&self.checkpoint);
        self.last_session_save = Instant::now();
        self.last_saved_intent = self.playback_intent;
    }
    pub(super) fn persist_state(&mut self, context: &egui::Context, force: bool) {
        if !self.library.ready {
            return;
        }
        let now = Instant::now();
        let prefs = self.current_preferences();
        // Keep the last successful output choice across failed preparation and
        // device initialization; never snapshot the pending candidate.
        self.preferences.output = prefs.output.clone();
        if prefs != self.preferences_observed {
            self.preferences_observed = prefs.clone();
            self.preferences_dirty_at = Some(now);
        }
        if self.browse.saved != self.browse_observed {
            self.browse_observed = self.browse.saved.clone();
            self.browse_dirty_at = Some(now);
        }
        if force
            || self
                .preferences_dirty_at
                .is_some_and(|at| now.duration_since(at) >= Duration::from_millis(500))
        {
            self.library.save_preferences(prefs);
            self.preferences_dirty_at = None;
        }
        if force
            || self
                .browse_dirty_at
                .is_some_and(|at| now.duration_since(at) >= Duration::from_millis(500))
        {
            self.save_browse_now();
        }
        let due = self.last_saved_intent != self.playback_intent
            || now.duration_since(self.last_session_save) >= Duration::from_secs(5);
        if force || due {
            self.save_checkpoint();
        }
        if self.preferences_dirty_at.is_some() || self.browse_dirty_at.is_some() {
            context.request_repaint_after(Duration::from_millis(100));
        }
        if self.cursor.is_some() {
            context.request_repaint_after(Duration::from_secs(5));
        }
    }
    pub(super) fn flush_persistence(&mut self) {
        if !self.library.ready {
            return;
        }
        self.library.save_preferences(self.current_preferences());
        self.save_browse_now();
        self.save_checkpoint();
    }
}
