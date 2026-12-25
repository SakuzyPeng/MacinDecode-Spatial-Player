//! Playlist identities and navigation. This module never opens files or devices.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::media::FileStamp;
use crate::model::SelectedSource;

macro_rules! identity {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name(pub i64);
    };
}
identity!(PlaylistId);
identity!(MediaId);
identity!(EntryId);
identity!(RootId);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackMode {
    #[default]
    Sequential,
    RepeatOne,
    RepeatAll,
    Shuffle,
}
impl PlaybackMode {
    pub const ALL: [Self; 4] = [
        Self::Sequential,
        Self::RepeatOne,
        Self::RepeatAll,
        Self::Shuffle,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sequential => "Sequential",
            Self::RepeatOne => "Repeat one",
            Self::RepeatAll => "Repeat all",
            Self::Shuffle => "Shuffle",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: EntryId,
    pub media: MediaId,
    pub source: SelectedSource,
    #[serde(default)]
    pub error: Option<String>,
    /// Tags, format and cover from the last probe; `None` until the file has
    /// been probed. Not part of the saved session: it is read from the library.
    #[serde(skip)]
    pub info: Option<std::sync::Arc<crate::library::MediaInfo>>,
}

#[derive(Debug, Clone)]
pub struct PlaylistSummary {
    pub id: PlaylistId,
    pub name: String,
    pub count: usize,
    pub mode: PlaybackMode,
    /// The queue: filled by playing from the library, never renamed or
    /// deleted, and named by the interface rather than by `name`.
    pub now_playing: bool,
}

impl PlaylistSummary {
    /// The name to show: the stored one, or the interface's for the queue.
    pub fn display_name(&self) -> String {
        if self.now_playing {
            crate::i18n::tr::playlist_now_playing()
        } else {
            self.name.clone()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedBrowse {
    pub focus: Option<EntryId>,
    pub scroll_entry: Option<EntryId>,
    pub scroll_offset: f32,
}

#[derive(Debug)]
pub struct PlaylistSnapshot {
    pub summary: PlaylistSummary,
    pub entries: Vec<Entry>,
    pub positions: HashMap<EntryId, usize>,
    pub browse: SavedBrowse,
}
impl PlaylistSnapshot {
    pub fn new(summary: PlaylistSummary, entries: Vec<Entry>, browse: SavedBrowse) -> Self {
        let positions = entries.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        Self {
            summary,
            entries,
            positions,
            browse,
        }
    }
    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.get(*self.positions.get(&id)?)
    }
}

#[derive(Debug, Default)]
pub struct BrowseState {
    pub playlist: Option<PlaylistId>,
    pub saved: SavedBrowse,
    pub selected: HashSet<EntryId>,
    pub range_anchor: Option<EntryId>,
    pub restore_scroll: bool,
}
impl BrowseState {
    pub fn install(&mut self, list: &PlaylistSnapshot) {
        if self.playlist != Some(list.summary.id) {
            self.playlist = Some(list.summary.id);
            self.saved = list.browse.clone();
            self.selected.clear();
            self.restore_scroll = true;
        }
        if self
            .saved
            .focus
            .is_none_or(|id| !list.positions.contains_key(&id))
        {
            self.saved.focus = list.entries.first().map(|e| e.id);
        }
        self.selected.retain(|id| list.positions.contains_key(id));
        if self.selected.is_empty() {
            self.selected.extend(self.saved.focus);
        }
    }
    pub fn select(&mut self, list: &PlaylistSnapshot, id: EntryId, toggle: bool, range: bool) {
        if range {
            let anchor = self.range_anchor.or(self.saved.focus).unwrap_or(id);
            if let (Some(&a), Some(&b)) = (list.positions.get(&anchor), list.positions.get(&id)) {
                if !toggle {
                    self.selected.clear();
                }
                self.selected
                    .extend(list.entries[a.min(b)..=a.max(b)].iter().map(|e| e.id));
            }
        } else {
            if !toggle {
                self.selected.clear();
            }
            if !toggle || !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.range_anchor = Some(id);
        }
        self.saved.focus = Some(id);
    }
    pub fn ordered_selection(&self, list: &PlaylistSnapshot) -> Vec<EntryId> {
        list.entries
            .iter()
            .filter(|e| self.selected.contains(&e.id))
            .map(|e| e.id)
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackCursor {
    pub playlist: Option<PlaylistId>,
    pub entry: Entry,
    pub attached: bool,
    pub next_anchor: Option<EntryId>,
    #[serde(default)]
    pub previous_anchor: Option<EntryId>,
}
impl PlaybackCursor {
    pub fn new(playlist: PlaylistId, entry: Entry) -> Self {
        Self {
            playlist: Some(playlist),
            entry,
            attached: true,
            next_anchor: None,
            previous_anchor: None,
        }
    }
    /// Keep the open media alive when membership changes. Anchors follow stable
    /// identities, including when multiple pending transactions remove successors.
    pub fn reconcile(&mut self, old: Option<&PlaylistSnapshot>, new: Option<&PlaylistSnapshot>) {
        let Some(new) = new.filter(|p| Some(p.summary.id) == self.playlist) else {
            self.playlist = None;
            self.attached = false;
            self.next_anchor = None;
            self.previous_anchor = None;
            return;
        };
        if self.attached
            && let Some(entry) = new.entry(self.entry.id)
        {
            // A merge can keep the playlist entry but change which media
            // row receives playback errors. Preserve the open source.
            self.entry.media = entry.media;
            return;
        }
        let old_index = old.and_then(|p| p.positions.get(&self.entry.id)).copied();
        let next_index = if self.attached {
            old_index.map(|i| i + 1)
        } else {
            old.and_then(|p| self.next_anchor.and_then(|id| p.positions.get(&id)))
                .copied()
        };
        let previous_index = if self.attached {
            old_index
        } else {
            old.and_then(|p| self.previous_anchor.and_then(|id| p.positions.get(&id)))
                .map(|i| i + 1)
        };
        if self.attached
            || self
                .next_anchor
                .is_some_and(|id| !new.positions.contains_key(&id))
        {
            self.next_anchor = old.zip(next_index).and_then(|(p, i)| {
                p.entries[i..]
                    .iter()
                    .find(|e| new.positions.contains_key(&e.id))
                    .map(|e| e.id)
            });
        }
        if self.attached
            || self
                .previous_anchor
                .is_some_and(|id| !new.positions.contains_key(&id))
        {
            self.previous_anchor = old.zip(previous_index).and_then(|(p, i)| {
                p.entries[..i]
                    .iter()
                    .rev()
                    .find(|e| new.positions.contains_key(&e.id))
                    .map(|e| e.id)
            });
        }
        self.attached = false;
    }
    /// Go on in the queue after an edit, which may just have copied it from
    /// the list this cursor was in. A copy's entries are new, so the files
    /// tell which is which. `added` is the first song the edit put there.
    pub fn follow(
        &mut self,
        old: Option<&PlaylistSnapshot>,
        queue: &PlaylistSnapshot,
        added: Option<EntryId>,
    ) {
        self.playlist = Some(queue.summary.id);
        let place: HashMap<_, _> = queue.entries.iter().map(|e| (e.media, e.id)).collect();
        if let Some(&id) = place.get(&self.entry.media) {
            self.entry.id = id;
            self.attached = true;
            self.next_anchor = None;
            self.previous_anchor = None;
            return;
        }
        // The gap this song left between its neighbours in the old order.
        let index = |id: Option<EntryId>| old?.positions.get(&id?).copied();
        let (previous, next) = if self.attached {
            let gap = index(Some(self.entry.id));
            (gap, gap.map(|i| i + 1))
        } else {
            let previous = index(self.previous_anchor);
            (previous.map(|i| i + 1), index(self.next_anchor))
        };
        let still = |e: &Entry| place.get(&e.media).copied();
        self.next_anchor = old
            .zip(next)
            .and_then(|(p, i)| p.entries[i..].iter().find_map(still));
        self.previous_anchor = old
            .zip(previous)
            .and_then(|(p, i)| p.entries[..i].iter().rev().find_map(still));
        self.attached = false;
        // What was put in front of the next song is the next one now.
        let at = |id: Option<EntryId>| queue.positions.get(&id?).copied();
        if let Some(added) = at(added)
            && at(self.next_anchor).is_none_or(|next| added < next)
        {
            self.next_anchor = Some(queue.entries[added].id);
        }
    }
    pub fn neighbor(&self, list: &PlaylistSnapshot, next: bool, wrap: bool) -> Option<EntryId> {
        if self.playlist != Some(list.summary.id) {
            return None;
        }
        if !self.attached {
            return (if next {
                self.next_anchor
            } else {
                self.previous_anchor
            })
            .filter(|id| list.positions.contains_key(id))
            .or_else(|| {
                wrap.then(|| {
                    if next {
                        list.entries.first()
                    } else {
                        list.entries.last()
                    }
                })
                .flatten()
                .map(|e| e.id)
            });
        }
        let index = *list.positions.get(&self.entry.id)?;
        let index = if next {
            index.checked_add(1).filter(|i| *i < list.entries.len())
        } else {
            index.checked_sub(1)
        }
        .or_else(|| {
            (wrap && list.entries.len() > 1).then(|| if next { 0 } else { list.entries.len() - 1 })
        })?;
        Some(list.entries[index].id)
    }
}

/// A change to the queue. While playback follows another list, the queue
/// starts as a copy of that one, so the songs go by their files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEdit {
    /// Right after the current song or, if not `next`, behind what was queued
    /// there before.
    Add {
        media: Vec<MediaId>,
        next: bool,
    },
    Remove(MediaId),
    /// In front of another song, or to the end.
    Move {
        media: MediaId,
        before: Option<MediaId>,
    },
    /// Leave only the current song.
    Clear,
}

/// The songs of the queue in order, and which of them were put there by hand
/// and have yet to play.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct QueueOrder {
    pub songs: Vec<MediaId>,
    pub queued: Vec<MediaId>,
}

impl QueueOrder {
    /// `current` is the song that plays, if it is in the queue, and `gap` how
    /// many songs come before the next one.
    pub fn apply(&mut self, edit: QueueEdit, current: Option<MediaId>, gap: usize) {
        match edit {
            QueueEdit::Add { media, next } => {
                let mut seen = HashSet::new();
                let mut media = media;
                media.retain(|&m| Some(m) != current && seen.insert(m));
                let waiting: HashSet<_> = self.queued.iter().collect();
                let last = self.songs.iter().rposition(|m| waiting.contains(m));
                let gap = match last {
                    Some(last) if !next => gap.max(last + 1),
                    _ => gap,
                };
                self.queued.retain(|m| !seen.contains(m));
                self.queued.extend(&media);
                self.insert(media, gap);
            }
            QueueEdit::Remove(media) => {
                self.songs.retain(|&m| m != media);
                self.queued.retain(|&m| m != media);
            }
            QueueEdit::Move { media, before } => {
                let end = self.songs.len();
                let gap = before.map_or(Some(end), |b| self.songs.iter().position(|&m| m == b));
                if let Some(gap) = gap
                    && self.songs.contains(&media)
                {
                    self.insert(vec![media], gap);
                }
            }
            QueueEdit::Clear => {
                self.songs.retain(|&m| Some(m) == current);
                self.queued.clear();
            }
        }
    }

    /// The gap counts the songs as they were, also those that move.
    fn insert(&mut self, media: Vec<MediaId>, gap: usize) {
        let moving: HashSet<_> = media.iter().copied().collect();
        let gap = gap.min(self.songs.len());
        let moved = self.songs[..gap].iter().filter(|m| moving.contains(m));
        let gap = gap - moved.count();
        self.songs.retain(|m| !moving.contains(m));
        self.songs.splice(gap..gap, media);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionState {
    pub browse: Option<PlaylistId>,
    pub cursor: Option<PlaybackCursor>,
    /// Songs put in the queue by hand that have not played yet, in queue order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub queued: Vec<MediaId>,
    pub frame: u64,
    pub sample_rate: u32,
    pub stamp: Option<FileStamp>,
}

impl SessionState {
    /// Both dragging a row and choosing Play next can put an older request
    /// behind a newer one. Carry that visible order over to the next list.
    pub fn sync_queued(&mut self, list: Option<&PlaylistSnapshot>) {
        if self.queued.is_empty() {
            return;
        }
        let waiting: HashSet<_> = self.queued.drain(..).collect();
        if let Some(list) = list {
            self.queued.extend(
                list.entries
                    .iter()
                    .map(|entry| entry.media)
                    .filter(|id| waiting.contains(id)),
            );
        }
    }
}

/// A drop position refers to a gap in the original order. Removing selected
/// entries first must not change which gap the pointer named.
pub fn reordered(ids: &[EntryId], selected: &HashSet<EntryId>, gap: usize) -> Vec<EntryId> {
    let gap = gap.min(ids.len());
    let insert = ids[..gap]
        .iter()
        .filter(|id| !selected.contains(id))
        .count();
    let moving: Vec<_> = ids
        .iter()
        .copied()
        .filter(|id| selected.contains(id))
        .collect();
    let mut result: Vec<_> = ids
        .iter()
        .copied()
        .filter(|id| !selected.contains(id))
        .collect();
    result.splice(insert..insert, moving);
    result
}

#[cfg(unix)]
pub fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}
#[cfg(windows)]
pub fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}
#[cfg(unix)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "shared interface with fallible Windows UTF-16 decoding"
)]
pub fn decode_path(bytes: Vec<u8>) -> Result<PathBuf, String> {
    use std::os::unix::ffi::OsStringExt;
    Ok(std::ffi::OsString::from_vec(bytes).into())
}
#[cfg(windows)]
#[allow(
    clippy::needless_pass_by_value,
    reason = "shares the owned interface with zero-copy Unix path decoding"
)]
pub fn decode_path(bytes: Vec<u8>) -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    if !bytes.len().is_multiple_of(2) {
        return Err("Invalid Windows path encoding".into());
    }
    let wide: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    Ok(std::ffi::OsString::from_wide(&wide).into())
}
pub mod native_path {
    use super::{Deserialize, Path, PathBuf, Serialize, decode_path, encode_path};
    pub fn serialize<S: serde::Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        encode_path(path).serialize(serializer)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<PathBuf, D::Error> {
        decode_path(Vec::<u8>::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_cursor_neighbors_obey_list_boundaries_and_repeat_all_wraps() {
        let list = list(&[1, 2, 3]);
        let middle = PlaybackCursor::new(list.summary.id, list.entries[1].clone());
        assert_eq!(middle.neighbor(&list, false, false), Some(EntryId(1)));
        assert_eq!(middle.neighbor(&list, true, false), Some(EntryId(3)));
        let first = PlaybackCursor::new(list.summary.id, list.entries[0].clone());
        let end_cursor = PlaybackCursor::new(list.summary.id, list.entries[2].clone());
        assert_eq!(first.neighbor(&list, false, false), None);
        assert_eq!(end_cursor.neighbor(&list, true, false), None);
        assert_eq!(first.neighbor(&list, false, true), Some(EntryId(3)));
        assert_eq!(end_cursor.neighbor(&list, true, true), Some(EntryId(1)));
    }
    #[cfg(windows)]
    #[test]
    fn windows_paths_preserve_unpaired_utf16_and_reject_incomplete_code_units() {
        use std::os::windows::ffi::OsStringExt;
        let path: PathBuf = std::ffi::OsString::from_wide(&[0xd800, 46, 97, 99, 52]).into();
        assert_eq!(decode_path(encode_path(&path)).unwrap(), path);
        assert!(decode_path(vec![0]).is_err());
    }
    fn list(ids: &[i64]) -> PlaylistSnapshot {
        PlaylistSnapshot::new(
            PlaylistSummary {
                id: PlaylistId(1),
                name: "A".into(),
                count: ids.len(),
                mode: PlaybackMode::Sequential,
                now_playing: false,
            },
            ids.iter()
                .map(|id| Entry {
                    id: EntryId(*id),
                    media: MediaId(*id),
                    source: SelectedSource::from_path(format!("{id}.ac4").into()).unwrap(),
                    error: None,
                    info: None,
                })
                .collect(),
            SavedBrowse::default(),
        )
    }
    fn media(ids: &[i64]) -> Vec<MediaId> {
        ids.iter().copied().map(MediaId).collect()
    }
    /// A list whose entries have other identities than those of [`list`].
    fn copy(songs: &[i64]) -> PlaylistSnapshot {
        let mut copy = list(songs);
        copy.summary.id = PlaylistId(2);
        copy.positions.clear();
        for (index, entry) in copy.entries.iter_mut().enumerate() {
            entry.id.0 += 100;
            copy.positions.insert(entry.id, index);
        }
        copy
    }
    #[test]
    fn songs_go_next_or_behind_those_queued_before() {
        let current = Some(MediaId(2));
        let mut queue = QueueOrder {
            songs: media(&[1, 2, 3, 4]),
            queued: Vec::new(),
        };
        for (songs, next, order) in [
            (&[8][..], true, &[1, 2, 8, 3, 4][..]),
            (&[9], false, &[1, 2, 8, 9, 3, 4]),
            (&[7], true, &[1, 2, 7, 8, 9, 3, 4]),
            (&[5, 6], false, &[1, 2, 7, 8, 9, 5, 6, 3, 4]),
        ] {
            let songs = media(songs);
            queue.apply(QueueEdit::Add { media: songs, next }, current, 2);
            assert_eq!(queue.songs, media(order));
        }
        // Songs that are there already move, once. The current one stays.
        let again = QueueEdit::Add {
            media: media(&[4, 2, 1, 4]),
            next: true,
        };
        queue.apply(again, current, 2);
        assert_eq!(queue.songs, media(&[2, 4, 1, 7, 8, 9, 5, 6, 3]));
        let mut queued = queue.queued.clone();
        queued.sort_unstable_by_key(|id| id.0);
        assert_eq!(queued, media(&[1, 4, 5, 6, 7, 8, 9]));
        // Those that have played do not count as queued, wherever they are.
        queue.queued = media(&[2]);
        let last = QueueEdit::Add {
            media: media(&[10]),
            next: false,
        };
        queue.apply(last, Some(MediaId(7)), 4);
        assert_eq!(queue.songs, media(&[2, 4, 1, 7, 10, 8, 9, 5, 6, 3]));
    }
    #[test]
    fn a_queue_is_put_in_order_and_cleared_around_the_current_song() {
        let mut queue = QueueOrder {
            songs: media(&[1, 2, 3, 4]),
            queued: media(&[3, 4]),
        };
        let mut change = |edit: QueueEdit, order: &[i64], queued: &[i64]| {
            queue.apply(edit, Some(MediaId(2)), 2);
            assert_eq!(queue.songs, media(order));
            assert_eq!(queue.queued, media(queued));
        };
        let move_to = |song: i64, before: Option<i64>| QueueEdit::Move {
            media: MediaId(song),
            before: before.map(MediaId),
        };
        change(move_to(4, Some(1)), &[4, 1, 2, 3], &[3, 4]);
        change(move_to(4, None), &[1, 2, 3, 4], &[3, 4]);
        change(move_to(1, Some(3)), &[2, 1, 3, 4], &[3, 4]);
        change(move_to(3, Some(3)), &[2, 1, 3, 4], &[3, 4]);
        // Neither of these is in it any more.
        change(move_to(9, Some(1)), &[2, 1, 3, 4], &[3, 4]);
        change(move_to(1, Some(9)), &[2, 1, 3, 4], &[3, 4]);
        change(QueueEdit::Remove(MediaId(3)), &[2, 1, 4], &[4]);
        change(QueueEdit::Clear, &[2], &[]);
        queue.apply(QueueEdit::Clear, None, 0);
        assert!(queue.songs.is_empty());
    }
    #[test]
    fn a_cursor_goes_on_in_a_copy_of_its_list() {
        let old = list(&[1, 2, 3, 4]);
        let at = |index: usize| PlaybackCursor::new(PlaylistId(1), old.entries[index].clone());
        let mut cursor = at(1);
        cursor.follow(Some(&old), &copy(&[1, 2, 9, 3, 4]), Some(EntryId(109)));
        assert_eq!(cursor.playlist, Some(PlaylistId(2)));
        assert_eq!((cursor.entry.id, cursor.attached), (EntryId(102), true));

        // The current song was taken out in the same step: its neighbours
        // are found by their files.
        let mut cursor = at(1);
        let queue = copy(&[1, 3, 4]);
        cursor.follow(Some(&old), &queue, None);
        assert!(!cursor.attached);
        assert_eq!(cursor.neighbor(&queue, true, false), Some(EntryId(103)));
        assert_eq!(cursor.neighbor(&queue, false, false), Some(EntryId(101)));
        // What is queued now comes before the song that would have been next.
        let before = copy(&[1, 3, 4]);
        let queue = copy(&[1, 8, 3, 4]);
        cursor.follow(Some(&before), &queue, Some(EntryId(108)));
        assert_eq!(cursor.neighbor(&queue, true, false), Some(EntryId(108)));
        assert_eq!(cursor.neighbor(&queue, false, false), Some(EntryId(101)));
        // Behind another it waits, and the song itself can come back.
        let more = copy(&[1, 8, 7, 3, 4]);
        cursor.follow(Some(&queue), &more, Some(EntryId(107)));
        assert_eq!(cursor.neighbor(&more, true, false), Some(EntryId(108)));
        cursor.follow(Some(&more), &copy(&[1, 8, 7, 2]), Some(EntryId(102)));
        assert_eq!((cursor.entry.id, cursor.attached), (EntryId(102), true));

        // The last song, or one whose list is gone, goes on with what is new.
        for (mut cursor, old) in [(at(3), Some(&old)), (at(0), None)] {
            let queue = copy(&[9]);
            cursor.follow(old, &queue, Some(EntryId(109)));
            assert!(!cursor.attached);
            assert_eq!(cursor.neighbor(&queue, true, false), Some(EntryId(109)));
        }
    }
    #[test]
    fn deleting_current_and_successors_preserves_media_and_advances_anchor() {
        let a = list(&[1, 2, 3, 4]);
        let mut cursor = PlaybackCursor::new(PlaylistId(1), a.entries[1].clone());
        let b = list(&[1, 3, 4]);
        cursor.reconcile(Some(&a), Some(&b));
        assert!(!cursor.attached);
        assert_eq!(cursor.entry.id, EntryId(2));
        assert_eq!(cursor.neighbor(&b, true, false), Some(EntryId(3)));
        let c = list(&[4, 1]);
        cursor.reconcile(Some(&b), Some(&c));
        assert_eq!(cursor.neighbor(&c, true, false), Some(EntryId(4)));
        cursor.reconcile(Some(&c), None);
        assert_eq!(cursor.playlist, None);
    }
    #[test]
    fn multi_row_drop_keeps_relative_order_and_original_gap() {
        let ids: Vec<_> = (1..=6).map(EntryId).collect();
        let selected = HashSet::from([EntryId(2), EntryId(4)]);
        assert_eq!(
            reordered(&ids, &selected, 5),
            [1, 3, 5, 2, 4, 6].map(EntryId)
        );
    }
    #[test]
    fn selection_is_separate_from_playback_and_shift_uses_stable_anchor() {
        let a = list(&[1, 2, 3, 4]);
        let mut browse = BrowseState::default();
        browse.install(&a);
        browse.select(&a, EntryId(2), false, false);
        browse.select(&a, EntryId(4), false, true);
        assert_eq!(browse.ordered_selection(&a), [2, 3, 4].map(EntryId));
    }
}
