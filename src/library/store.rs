use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};

use super::catalog::VersionFile;
use super::overrides::artist_key;
use super::probe::{self, Identified, Job, Known, MediaInfo, Probed};
use super::{Destination, Mutation, schema};
use crate::media::FileStamp;
use crate::model::SelectedSource;
use crate::playlist::{
    Entry, EntryId, MediaId, PlaybackMode, PlaylistId, PlaylistSnapshot, PlaylistSummary,
    QueueEdit, QueueOrder, SavedBrowse, SessionState, decode_path, encode_path,
};
use crate::playlist::{PlaybackCursor, RootId};

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub(super) struct Store {
    connection: Connection,
    pub(super) v1_backup: Option<PathBuf>,
}
/// Catalog-only writes require neither a playlist snapshot nor cursor repair.
pub(super) enum CatalogEdit {
    Saved,
    Reverted,
    Favourite,
    Removed,
    Trashed,
}

#[derive(Default)]
pub(super) struct Change {
    pub catalog_edit: Option<CatalogEdit>,
    pub restored: bool,
    pub view: Option<PlaylistId>,
    pub message: String,
    pub media_error: Option<(MediaId, PathBuf, Option<String>)>,
    /// Only the entries added or relocated by this transaction.
    pub probes: Vec<Job>,
    /// A library folder to walk now.
    pub scan: Option<RootId>,
    /// Start playing this entry of this list.
    pub play: Option<QueueStart>,
    pub queue: Option<QueueChange>,
}

/// Playback selected by a committed replacement of the queue.
pub struct QueueStart {
    pub list: PlaylistId,
    pub entry: Entry,
    pub queued: Vec<MediaId>,
}

/// The queue after an edit, for playback to go on in.
#[derive(Debug, Clone)]
pub struct QueueChange {
    /// The list playback followed when the edit was made. It is as it was.
    pub from: Option<PlaylistId>,
    pub list: Arc<PlaylistSnapshot>,
    /// Put there by hand, and yet to play.
    pub queued: Vec<MediaId>,
    /// The first of the songs that were added.
    pub added: Option<EntryId>,
}

#[derive(Default)]
pub(super) struct ScanChange {
    pub prompts: Vec<RelinkPrompt>,
    pub retry: Vec<Job>,
    pub retry_paths: Vec<(RootId, PathBuf)>,
    pub relinked: bool,
}

/// A library folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    pub id: RootId,
    pub path: PathBuf,
}

mod relink;
pub use relink::RelinkPrompt;

/// Only an error that says the file is not there makes a row count as
/// moved; a permission error or a busy drive is not evidence of a move.
fn is_missing(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Rows other than `except` holding content `id` whose files are gone.
fn missing_with(
    tx: &Connection,
    id: &str,
    except: Option<MediaId>,
) -> Result<Vec<(MediaId, PathBuf)>> {
    let mut query =
        tx.prepare("SELECT id,path FROM media WHERE content_id=?1 AND id<>?2 ORDER BY id")?;
    let rows = query.query_map(params![id, except.map_or(-1, |m| m.0)], |r| {
        Ok((MediaId(r.get(0)?), r.get::<_, Vec<u8>>(1)?))
    })?;
    let mut missing = Vec::new();
    for row in rows {
        let (media, path) = row?;
        let path = decode_path(path)?;
        if is_missing(&path) {
            missing.push((media, path));
        }
    }
    Ok(missing)
}

fn upsert_probe(tx: &Connection, media: MediaId, stamp: &str, info: &MediaInfo) -> Result<()> {
    tx.execute(
        "INSERT INTO media_probe(media_id,probe_version,stamp,tags,format,cover_key)
         VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(media_id) DO UPDATE SET probe_version=excluded.probe_version,
             stamp=excluded.stamp,tags=excluded.tags,format=excluded.format,
             cover_key=excluded.cover_key",
        params![
            media.0,
            probe::PROBE_VERSION,
            stamp,
            serde_json::to_string(&info.tags)?,
            serde_json::to_string(&info.format)?,
            info.cover,
        ],
    )?;
    Ok(())
}

/// A media row's ID, stored probe and verified content ID. The queries name
/// `m.content_id` so it can be read by name.
fn media_with_probe(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<(MediaId, Option<Known>, Option<String>)> {
    let known = if let Some(version) = row.get(1)? {
        Some(Known {
            version,
            stamp: row.get(2)?,
            cover: row.get(3)?,
        })
    } else {
        None
    };
    Ok((MediaId(row.get(0)?), known, row.get("content_id")?))
}

impl Store {
    #[cfg(macinrender_output)]
    pub fn measurement_paths(&self, id: PlaylistId) -> Result<Vec<PathBuf>> {
        // No Watch change, positions map or media IO. Later list edits do
        // not change the set of files in an already accepted batch.
        let mut query = self.connection.prepare(
            "SELECT m.path FROM entries e JOIN media m ON e.media_id=m.id
             WHERE e.playlist_id=?1 ORDER BY e.position,e.id",
        )?;
        query
            .query_map([id.0], |r| r.get::<_, Vec<u8>>(0))?
            .map(|row| Ok(decode_path(row?)?))
            .collect()
    }

    #[cfg(macinrender_output)]
    pub fn track_loudness(&self, key: &str, value: Option<&str>) -> Result<Option<String>> {
        let key = format!("track-loudness-v1/{key}");
        if let Some(value) = value {
            self.connection.execute(
                "INSERT INTO metadata(key,value) VALUES(?1,?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )?;
            return Ok(None);
        }
        Ok(self
            .connection
            .query_row("SELECT value FROM metadata WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Each managed folder keeps its own versioned derived index beside the
    /// others; `sofa-index-v1` is what earlier versions already wrote.
    fn index_key(kind: crate::file_catalog::Kind) -> String {
        format!("{}-index-v1", kind.slug)
    }
    pub fn file_index(
        &self,
        kind: crate::file_catalog::Kind,
    ) -> Result<Vec<crate::file_catalog::Entry>> {
        let value: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM metadata WHERE key=?1",
                [Self::index_key(kind)],
                |row| row.get(0),
            )
            .optional()?;
        value.map_or_else(|| Ok(Vec::new()), |value| Ok(serde_json::from_str(&value)?))
    }
    pub fn save_file_index(
        &self,
        kind: crate::file_catalog::Kind,
        files: &[crate::file_catalog::Entry],
    ) -> Result<()> {
        self.connection.execute(
            "INSERT INTO metadata(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            rusqlite::params![Self::index_key(kind), serde_json::to_string(files)?],
        )?;
        Ok(())
    }
    pub fn open(path: &Path) -> Result<Self> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(2))?;
        let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let application: u32 =
            connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
        // Version 1 builds match "Unsupported library version" on a version 2
        // library, which is how they refuse it without touching it.
        if version > schema::VERSION || (application != 0 && application != schema::APPLICATION_ID)
        {
            return Err(
                "Unsupported library version or application; original database preserved".into(),
            );
        }
        if version == 0 {
            let tables: i64 = connection.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )?;
            if tables != 0 {
                return Err("Unrecognized library schema; original database preserved".into());
            }
            schema::create(&mut connection)?;
        }
        let platform: String =
            connection.query_row("SELECT value FROM metadata WHERE key='platform'", [], |r| {
                r.get(0)
            })?;
        if platform != std::env::consts::OS {
            return Err("This library contains paths from a different operating system".into());
        }
        // Journal recovery belongs to SQLite. A malformed database must never
        // be replaced with a fresh empty library.
        let check: String = connection.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(format!("Library integrity check failed: {check}").into());
        }
        // Switching a restored backup from DELETE to WAL changes the file
        // header. Finish the read-only checks before even that change.
        let mut store = Self {
            connection,
            v1_backup: None,
        };
        store
            .session()
            .map_err(|e| format!("Invalid library session: {e}"))?;
        if version == 1 {
            validate_v1(&store.connection).map_err(|e| {
                format!("Invalid version 1 library; original database preserved: {e}")
            })?;
        }
        store.connection.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
        )?;
        store.v1_backup = match version {
            1 => Some(schema::upgrade_from_v1(&mut store.connection, path)?),
            2 => schema::recorded_backup(&store.connection, path)?,
            _ => None,
        };
        Ok(store)
    }
    /// At startup, probe the two watched playlists first.
    pub fn probe_jobs(&self, watched: [Option<PlaylistId>; 2]) -> Result<Vec<Job>> {
        let mut query = self.connection.prepare(
            "SELECT m.id,p.probe_version,p.stamp,p.cover_key,m.path,m.content_id,m.root_id
             FROM media m LEFT JOIN media_probe p ON p.media_id=m.id
             ORDER BY m.id IN (SELECT media_id FROM entries WHERE playlist_id IN (?1,?2)) DESC, m.id",
        )?;
        let rows = query.query_map(watched.map(|id| id.map(|id| id.0)), |row| {
            Ok((
                media_with_probe(row)?,
                row.get::<_, Vec<u8>>(4)?,
                row.get::<_, Option<i64>>(6)?,
            ))
        })?;
        rows.map(|row| {
            let ((media, known, content_id), path, root) = row?;
            Ok(Job {
                media,
                root: root.map(RootId),
                path: decode_path(path)?,
                known,
                content_id,
            })
        })
        .collect()
    }

    /// Stores a batch of probe results in one transaction and returns what
    /// the interface should show. A result whose row has since moved to
    /// another path, or gone, is dropped: it describes some other file now.
    pub fn save_probes(
        &mut self,
        batch: Vec<Probed>,
        watched: [Option<PlaylistId>; 2],
    ) -> Result<Vec<(MediaId, Arc<MediaInfo>)>> {
        let [browse, playing] = watched.map(|id| id.map(|id| id.0));
        let tx = self.connection.transaction()?;
        let mut applied = Vec::new();
        {
            let mut current = tx.prepare(
                "SELECT path, EXISTS(SELECT 1 FROM entries
                    WHERE media_id=?1 AND playlist_id IN (?2,?3))
                 FROM media WHERE id=?1",
            )?;
            let mut previous = tx.prepare("SELECT stamp FROM media_probe WHERE media_id=?1")?;
            let mut forget_id = tx.prepare("UPDATE media SET content_id=NULL WHERE id=?1")?;
            let mut save = tx.prepare(
                "INSERT INTO media_probe(media_id,probe_version,stamp,tags,format,cover_key)
                 VALUES(?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(media_id) DO UPDATE SET probe_version=excluded.probe_version,
                     stamp=excluded.stamp,tags=excluded.tags,format=excluded.format,
                     cover_key=excluded.cover_key",
            )?;
            for result in batch {
                let Some((path, visible)) = current
                    .query_row(params![result.media.0, browse, playing], |r| {
                        Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, bool>(1)?))
                    })
                    .optional()?
                else {
                    continue;
                };
                if path != encode_path(&result.path) {
                    continue;
                }
                // The file at a confirmed path changed: the ID read from its
                // old bytes no longer says what it is.
                let old: Option<String> = previous
                    .query_row([result.media.0], |r| r.get(0))
                    .optional()?;
                if old.is_none_or(|old| !probe::same_file(&old, &result.stamp)) {
                    forget_id.execute([result.media.0])?;
                }
                save.execute(params![
                    result.media.0,
                    probe::PROBE_VERSION,
                    result.stamp,
                    serde_json::to_string(&result.info.tags)?,
                    // `null` when the file is not a readable stream: the
                    // column records that it was probed and found nothing.
                    serde_json::to_string(&result.info.format)?,
                    result.info.cover,
                ])?;
                // Hidden playlists pick up the stored result on their next snapshot.
                if visible {
                    applied.push((result.media, Arc::new(result.info)));
                }
            }
        }
        tx.commit()?;
        Ok(applied)
    }

    /// Stores content IDs read by the scan thread. An ID is kept only if its
    /// row still has the path it was read from and the stored probe still
    /// describes the same file state; otherwise it is dropped and the next
    /// probe of the file queues it again.
    pub fn save_identified(&mut self, batch: Vec<Identified>) -> Result<ScanChange> {
        let tx = self.connection.transaction()?;
        let mut change = ScanChange::default();
        {
            let mut current = tx.prepare(
                "SELECT m.path,p.stamp,m.root_id FROM media m JOIN media_probe p ON p.media_id=m.id
                 WHERE m.id=?1",
            )?;
            let mut store = tx.prepare("UPDATE media SET content_id=?1 WHERE id=?2")?;
            for found in batch {
                let Some((path, stamp, root)) = current
                    .query_row([found.media.0], |r| {
                        Ok((
                            r.get::<_, Vec<u8>>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<i64>>(2)?,
                        ))
                    })
                    .optional()?
                else {
                    continue;
                };
                if path != encode_path(&found.path) {
                    continue;
                }
                let Ok(live) = FileStamp::of(&found.path) else {
                    continue;
                };
                if live != found.stamp || !probe::stamp_matches(&stamp, &found.stamp) {
                    if !probe::stamp_matches(&stamp, &live) {
                        tx.execute(
                            "UPDATE media SET content_id=NULL WHERE id=?1",
                            [found.media.0],
                        )?;
                    }
                    change.retry.push(Job {
                        media: found.media,
                        path: found.path,
                        root: root.map(RootId),
                        known: None,
                        content_id: None,
                    });
                    continue;
                }
                store.execute(params![found.content_id, found.media.0])?;
                if !missing_with(&tx, &found.content_id, Some(found.media))?.is_empty() {
                    change
                        .prompts
                        .extend(relink::for_content(&tx, &found.content_id)?);
                }
            }
        }
        tx.commit()?;
        Ok(change)
    }

    /// Inserting a scan batch never changes playlist membership. Even when
    /// paths move, only the attached session entry can need a repair.
    pub fn save_discovered(&mut self, batch: Vec<probe::Discovered>) -> Result<ScanChange> {
        let tx = self.connection.transaction()?;
        let mut change = ScanChange::default();
        for found in batch {
            discover(&tx, found, &mut change)?;
        }
        if change.relinked {
            let mut session = read_session(&tx)?;
            if let Some(cursor) = &mut session.cursor
                && cursor.attached
                && sync_attached_entry(&tx, cursor)?
            {
                tx.execute(
                    "UPDATE session SET state=?1 WHERE id=1",
                    [serde_json::to_string(&session)?],
                )?;
            }
        }
        tx.commit()?;
        Ok(change)
    }

    pub fn summaries(&self) -> Result<Vec<PlaylistSummary>> {
        let mut query = self.connection.prepare("SELECT p.id,p.name,p.mode,(SELECT count(*) FROM entries e WHERE e.playlist_id=p.id),p.kind FROM playlists p ORDER BY p.kind<>'now-playing',p.position,p.id")?;
        let rows = query.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (id, name, mode, count, kind) = row?;
            Ok(PlaylistSummary {
                id: PlaylistId(id),
                name,
                count: usize::try_from(count)?,
                mode: serde_json::from_str(&mode)?,
                now_playing: kind == NOW_PLAYING,
            })
        })
        .collect()
    }
    pub fn list(&self, id: PlaylistId) -> Result<Option<Arc<PlaylistSnapshot>>> {
        read_list(&self.connection, id)
    }
    pub fn session(&self) -> Result<SessionState> {
        read_session(&self.connection)
    }
    pub fn save_session(&self, state: &SessionState) -> Result<()> {
        let mut state = state.clone();
        if let Some(cursor) = &mut state.cursor {
            // A UI checkpoint may have been queued before the UI received a
            // deletion acknowledgment. Keep the cursor repaired by that transaction.
            if !cursor.attached || !sync_attached_entry(&self.connection, cursor)? {
                if let Some(repaired) = self
                    .session()?
                    .cursor
                    .filter(|old| old.entry.id == cursor.entry.id && !old.attached)
                {
                    *cursor = repaired;
                } else if cursor.attached {
                    let list = cursor
                        .playlist
                        .map(|id| self.list(id))
                        .transpose()?
                        .flatten();
                    cursor.reconcile(None, list.as_deref());
                }
            }
        }
        self.connection.execute("INSERT INTO session(id,state) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET state=excluded.state", [serde_json::to_string(&state)?])?;
        Ok(())
    }
    pub fn save_browse(&self, id: PlaylistId, state: &SavedBrowse) -> Result<()> {
        self.connection.execute(
            "UPDATE playlists SET browse=?1 WHERE id=?2",
            params![serde_json::to_string(state)?, id.0],
        )?;
        Ok(())
    }
    /// A library-only batch is a single database edit. Never read playlists,
    /// open media, or commit a partial selection if a target is stale.
    pub fn exclude_files(&mut self, files: &[VersionFile]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO metadata(key,value) VALUES('excluded-path-v1/' || hex(?1),'1')",
            )?;
            for file in files {
                let path = verified_path(&tx, file)
                    .map_err(|e| format!("{}: {e}", file.path.display()))?;
                insert.execute([path])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn mutate(&mut self, mutation: Mutation) -> Result<Change> {
        self.mutate_with_trash(mutation, super::folder::move_to_trash)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "each command shares one transaction with the repaired playback cursor"
    )]
    fn mutate_with_trash(
        &mut self,
        mutation: Mutation,
        trash: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<Change> {
        if matches!(
            mutation,
            Mutation::EditMetadata { .. }
                | Mutation::RevertMetadata(_)
                | Mutation::FavouriteSongs { .. }
                | Mutation::FavouriteAlbum { .. }
                | Mutation::FavouriteArtist { .. }
        ) {
            return Ok(Change {
                catalog_edit: Some(self.edit_library(mutation)?),
                ..Change::default()
            });
        }
        if let Mutation::MediaError(id, error) = mutation {
            let path = self
                .connection
                .query_row(
                    "UPDATE media SET error=?1 WHERE id=?2 RETURNING path",
                    params![error, id.0],
                    |row| row.get::<_, Vec<u8>>(0),
                )
                .optional()?;
            return Ok(Change {
                media_error: path
                    .map(decode_path)
                    .transpose()?
                    .map(|path| (id, path, error)),
                ..Change::default()
            });
        }
        let mut session = self.session()?;
        let old_playing = session
            .cursor
            .as_ref()
            .and_then(|cursor| cursor.playlist)
            .map(|id| self.list(id))
            .transpose()?
            .flatten();
        let tx = self.connection.transaction()?;
        let mut view = None;
        let mut probes = Vec::new();
        let mut scan = None;
        let mut play = None;
        let mut queue = None;
        let mut restored = false;
        let mut trash_file = None;
        let message = match mutation {
            Mutation::AddMedia {
                to,
                media,
                move_from,
            } => {
                if media.is_empty() {
                    return Err("Select files first".into());
                }
                let to = match to {
                    Destination::List(id) => {
                        require_playlist(&tx, id)?;
                        refuse_now_playing(&tx, id, "used as a destination")?;
                        id
                    }
                    Destination::New(name) => create_playlist(&tx, &name)?,
                };
                if let Some(from) = move_from {
                    if from == to {
                        return Err("Choose a different destination playlist".into());
                    }
                    refuse_now_playing(&tx, from, "moved")?;
                }
                let mut next = next_position(&tx, to)?;
                let mut insert = tx.prepare(
                    "INSERT INTO entries(playlist_id,media_id,position) VALUES(?1,?2,?3)
                     ON CONFLICT(playlist_id,media_id) DO NOTHING",
                )?;
                let mut delete =
                    tx.prepare("DELETE FROM entries WHERE playlist_id=?1 AND media_id=?2")?;
                let mut added = 0;
                let total = media.len();
                for id in media {
                    if insert.execute(params![to.0, id.0, next])? == 1 {
                        added += 1;
                        next += 1;
                    }
                    if let Some(from) = move_from
                        && delete.execute(params![from.0, id.0])? != 1
                    {
                        return Err("The source playlist changed. Select the files again".into());
                    }
                }
                format!("Added {added} · already present {}", total - added)
            }
            Mutation::Create(name) => {
                view = Some(create_playlist(&tx, &name)?);
                "Playlist created".into()
            }
            Mutation::Rename(id, name) => {
                refuse_now_playing(&tx, id, "renamed")?;
                tx.execute(
                    "UPDATE playlists SET name=?1 WHERE id=?2",
                    params![checked_name(&name)?, id.0],
                )?;
                "Playlist renamed".into()
            }
            Mutation::Delete(id) => {
                refuse_now_playing(&tx, id, "deleted")?;
                tx.execute("DELETE FROM playlists WHERE id=?1", [id.0])?;
                tx.execute("INSERT INTO playlists(name,position) SELECT 'Default',0 WHERE NOT EXISTS(SELECT 1 FROM playlists WHERE kind='user')", [])?;
                "Playlist deleted; media files were kept".into()
            }
            Mutation::OrderPlaylists(order) => {
                let existing = tx
                    .prepare("SELECT id FROM playlists WHERE kind='user' ORDER BY position,id")?
                    .query_map([], |r| r.get::<_, i64>(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                validate_order(&existing, &order.iter().map(|id| id.0).collect::<Vec<_>>())?;
                let mut update = tx.prepare("UPDATE playlists SET position=?1 WHERE id=?2")?;
                for (position, id) in order.iter().enumerate() {
                    update.execute(params![i64::try_from(position)?, id.0])?;
                }
                "Playlist order saved".into()
            }
            Mutation::Mode(id, mode) => {
                tx.execute(
                    "UPDATE playlists SET mode=?1 WHERE id=?2",
                    params![serde_json::to_string(&mode)?, id.0],
                )?;
                format!("Playback mode: {}", mode.label())
            }
            Mutation::Add(id, paths) => {
                require_playlist(&tx, id)?;
                let mut next = next_position(&tx, id)?;
                let (mut added, mut duplicates, mut failed) = (0, 0, 0);
                // Explicitly adding a file restores it, even to a list that already has it.
                let mut restore =
                    tx.prepare("DELETE FROM metadata WHERE key='excluded-path-v1/' || hex(?1)")?;
                let mut media_insert = tx.prepare(
                    "INSERT INTO media(path,name) VALUES(?1,?2) ON CONFLICT(path) DO NOTHING",
                )?;
                let mut media_id = tx.prepare(
                    "SELECT m.id,p.probe_version,p.stamp,p.cover_key,m.content_id
                     FROM media m LEFT JOIN media_probe p ON p.media_id=m.id WHERE m.path=?1",
                )?;
                let mut insert = tx.prepare(
                    "INSERT OR IGNORE INTO entries(playlist_id,media_id,position) VALUES(?1,?2,?3)",
                )?;
                for path in paths {
                    let Ok(source) = normalized_source(&path) else {
                        failed += 1;
                        continue;
                    };
                    let encoded = encode_path(source.path());
                    restored |= restore.execute([&encoded])? != 0;
                    media_insert.execute(params![encoded, source.display_name()])?;
                    let (media, known, content_id) =
                        media_id.query_row([encoded], media_with_probe)?;
                    if insert.execute(params![id.0, media.0, next])? == 0 {
                        duplicates += 1;
                    } else {
                        probes.push(Job {
                            media,
                            root: None,
                            path: source.path().to_owned(),
                            known,
                            content_id,
                        });
                        added += 1;
                        next += 1;
                    }
                }
                format!("Added {added} · duplicates {duplicates} · rejected {failed}")
            }
            Mutation::Remove(id, entries) => {
                let mut remove =
                    tx.prepare("DELETE FROM entries WHERE playlist_id=?1 AND id=?2")?;
                let mut count = 0;
                for entry in entries {
                    count += remove.execute(params![id.0, entry.0])?;
                }
                format!("Removed {count} entries; media files were kept")
            }
            Mutation::Reorder(id, order) => {
                let existing = entry_order(&tx, id)?;
                validate_order(&existing, &order.iter().map(|id| id.0).collect::<Vec<_>>())?;
                let mut update =
                    tx.prepare("UPDATE entries SET position=?1 WHERE id=?2 AND playlist_id=?3")?;
                for (position, entry) in order.iter().enumerate() {
                    update.execute(params![i64::try_from(position)?, entry.0, id.0])?;
                }
                "Song order saved".into()
            }
            Mutation::Transfer {
                from,
                to,
                entries,
                remove,
            } => {
                if from == to {
                    return Err("Choose a different destination playlist".into());
                }
                require_playlist(&tx, from)?;
                require_playlist(&tx, to)?;
                let selected: HashSet<_> = entries.into_iter().collect();
                let mut query = tx.prepare(
                    "SELECT id,media_id FROM entries WHERE playlist_id=?1 ORDER BY position,id",
                )?;
                let rows = query
                    .query_map([from.0], |r| Ok((EntryId(r.get(0)?), r.get::<_, i64>(1)?)))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let mut position = next_position(&tx, to)?;
                let (mut added, mut merged) = (0, 0);
                let mut insert = tx.prepare(
                    "INSERT OR IGNORE INTO entries(playlist_id,media_id,position) VALUES(?1,?2,?3)",
                )?;
                let mut delete =
                    tx.prepare("DELETE FROM entries WHERE playlist_id=?1 AND id=?2")?;
                for (entry, media) in rows.into_iter().filter(|(id, _)| selected.contains(id)) {
                    if insert.execute(params![to.0, media, position])? == 0 {
                        merged += 1;
                    } else {
                        added += 1;
                        position += 1;
                    }
                    if remove {
                        delete.execute(params![from.0, entry.0])?;
                    }
                }
                format!(
                    "{} {added} · merged {merged}",
                    if remove { "Moved" } else { "Copied" }
                )
            }
            Mutation::TrashFile(file) => {
                verified_path(&tx, &file)?;
                tx.execute("DELETE FROM entries WHERE media_id=?1", [file.media.0])?;
                tx.execute("DELETE FROM media WHERE id=?1", [file.media.0])?;
                trash_file = Some(file);
                String::new()
            }
            Mutation::Relocate(id, path) => {
                let source = normalized_source(&path)?;
                let key = encode_path(source.path());
                let collision = tx
                    .query_row(
                        "SELECT id FROM media WHERE path=?1 AND id<>?2",
                        params![key, id.0],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?;
                if collision.is_some() {
                    return Err("That file is already a different library item; copy the existing item into the desired lists instead".into());
                }
                let root = root_for_path(&tx, source.path())?;
                if tx.execute(
                    // The file at the new path is not known to be the same
                    // content until its ID has been computed again.
                    "UPDATE media SET path=?1,name=?2,error=NULL,content_id=NULL,root_id=?4 WHERE id=?3",
                    params![key, source.display_name(), id.0,root.map(|r|r.0)],
                )? != 0
                {
                    // Equal size and mtime say nothing across different paths.
                    // Invalidate before the new snapshot or a possible restart.
                    tx.execute("DELETE FROM media_probe WHERE media_id=?1", [id.0])?;
                    probes.push(Job {
                        media: id,
                        root: None,
                        path: source.path().to_owned(),
                        known: None,
                        content_id: None,
                    });
                }
                "Media location updated in every playlist".into()
            }
            Mutation::MediaError(id, error) => {
                tx.execute(
                    "UPDATE media SET error=?1 WHERE id=?2",
                    params![error, id.0],
                )?;
                String::new()
            }
            Mutation::AddRoot { path, merge } => {
                let (root, message) = add_root(&tx, &path, merge)?;
                scan = Some(root);
                message
            }
            Mutation::RemoveRoot(root) => {
                // Files that were in the library only through this folder go;
                // anything in a playlist stays and keeps playing.
                tx.execute(
                    "DELETE FROM media WHERE root_id=?1
                     AND NOT EXISTS(SELECT 1 FROM entries WHERE media_id=media.id)",
                    [root.0],
                )?;
                tx.execute("UPDATE media SET root_id=NULL WHERE root_id=?1", [root.0])?;
                tx.execute("DELETE FROM library_roots WHERE id=?1", [root.0])?;
                "Library folder removed; files in playlists were kept".into()
            }
            Mutation::ResolveRelink { prompt, from } => relink::resolve(&tx, &prompt, from)?,
            Mutation::PlayNow { media, start } => {
                play = Some(play_now(&tx, &mut session, media, start)?);
                String::new()
            }
            Mutation::Queue(edit) => {
                queue = Some(edit_queue(&tx, &mut session, old_playing.clone(), edit)?);
                String::new()
            }
            Mutation::EditMetadata { .. }
            | Mutation::RevertMetadata(_)
            | Mutation::FavouriteSongs { .. }
            | Mutation::FavouriteAlbum { .. }
            | Mutation::FavouriteArtist { .. } => unreachable!("handled by edit_library"),
        };
        if queue.is_none()
            && play.is_none()
            && let Some(cursor) = &mut session.cursor
        {
            let new_playing = cursor
                .playlist
                .map(|id| read_list(&tx, id))
                .transpose()?
                .flatten();
            cursor.reconcile(old_playing.as_deref(), new_playing.as_deref());
            if cursor.attached
                && let Some(entry) = new_playing.as_ref().and_then(|p| p.entry(cursor.entry.id))
            {
                cursor.entry.source.clone_from(&entry.source);
                // A merge moves an entry onto another media row.
                cursor.entry.media = entry.media;
            }
            session.sync_queued(new_playing.as_deref());
        }
        if let Some(browse) = session.browse
            && tx
                .query_row(
                    "SELECT 1 FROM playlists WHERE id=?1",
                    [browse.0],
                    |_| Ok(()),
                )
                .optional()?
                .is_none()
        {
            session.browse = tx
                .query_row(
                    "SELECT id FROM playlists ORDER BY position,id LIMIT 1",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .map(PlaylistId);
        }
        tx.execute("INSERT INTO session(id,state) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET state=excluded.state", [serde_json::to_string(&session)?])?;
        // Prepare all SQL first. A failed OS move rolls the entire change back.
        if let Some(file) = &trash_file {
            if !file.path.is_absolute()
                || file.path.canonicalize()? != file.path
                || !file.path.symlink_metadata()?.is_file()
                || Some(&FileStamp::of(&file.path)?) != file.stamp.as_ref()
            {
                return Err("The file changed. Scan again before moving it to Trash".into());
            }
            trash(&file.path)?;
        }
        if let Err(error) = tx.commit() {
            if trash_file.is_some() {
                return Err(
                    format!("File moved to Trash but library update failed: {error}").into(),
                );
            }
            return Err(error.into());
        }
        Ok(Change {
            restored,
            view,
            message,
            probes,
            scan,
            play,
            queue,
            ..Change::default()
        })
    }

    /// Every probed row with a supported stream, and the library folders,
    /// for [`super::catalog::build`].
    pub fn catalog_rows(
        &self,
        unavailable: &HashMap<MediaId, PathBuf>,
    ) -> Result<(Vec<super::catalog::Row>, Vec<PathBuf>)> {
        let mut query = self.connection.prepare(
            "SELECT m.id,m.path,m.root_id,m.content_id,p.tags,p.format,p.cover_key,p.stamp
             FROM media m JOIN media_probe p ON p.media_id=m.id
             WHERE p.format<>'null'
               AND NOT EXISTS(SELECT 1 FROM metadata WHERE key='excluded-path-v1/' || hex(m.path))
             ORDER BY m.id",
        )?;
        let rows = query.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        let mut catalog = Vec::new();
        for row in rows {
            let (media, path, root, content_id, tags, format, cover, stamp) = row?;
            let info = stored_info(&tags, Some(&format), cover);
            // A probe this build cannot read is left for the next probe.
            if info.format.is_some() {
                let media = MediaId(media);
                let path = decode_path(path)?;
                catalog.push(super::catalog::Row {
                    media,
                    // A late result for a path since relocated cannot mark
                    // the replacement unavailable.
                    stamp: probe::media_stamp(&stamp),
                    unavailable: unavailable.get(&media) == Some(&path),
                    path,
                    root: root.map(RootId),
                    content_id,
                    info: Arc::new(info),
                });
            }
        }
        let roots = self.roots()?.into_iter().map(|r| r.path).collect();
        Ok((catalog, roots))
    }

    /// The user's edits and favourites, for the catalog.
    pub fn edits_and_favourites(
        &self,
    ) -> Result<(super::overrides::Overrides, super::overrides::Favourites)> {
        let mut edits = super::overrides::Overrides::new();
        let mut query = self
            .connection
            .prepare("SELECT content_id,fields FROM track_overrides")?;
        for row in query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (id, fields) = row?;
            // A record this build cannot read is kept, untouched, for one that can.
            if let Ok(fields) = serde_json::from_str(&fields) {
                edits.insert(id, fields);
            }
        }
        let strings = |sql: &str| -> Result<HashSet<String>> {
            let mut query = self.connection.prepare(sql)?;
            let values = query
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<_, _>>()?;
            Ok(values)
        };
        let favourites = super::overrides::Favourites {
            tracks: strings("SELECT content_id FROM favorite_tracks")?,
            album_members: strings("SELECT content_id FROM favorite_album_groups")?,
            artists: strings("SELECT name FROM favorite_artists")?,
        };
        Ok((edits, favourites))
    }

    fn edit_library(&mut self, mutation: Mutation) -> Result<CatalogEdit> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        let tx = self.connection.transaction()?;
        let edit = match mutation {
            Mutation::EditMetadata { content_ids, patch } => {
                for id in &content_ids {
                    let current: Option<String> = tx
                        .query_row(
                            "SELECT fields FROM track_overrides WHERE content_id=?1",
                            [id],
                            |r| r.get(0),
                        )
                        .optional()?;
                    let current: super::overrides::TrackOverride = current
                        .map(|fields| serde_json::from_str(&fields))
                        .transpose()?
                        .unwrap_or_default();
                    let merged = current.merged(&patch);
                    if merged.is_empty() {
                        tx.execute("DELETE FROM track_overrides WHERE content_id=?1", [id])?;
                    } else {
                        tx.execute(
                            "INSERT INTO track_overrides(content_id,fields,updated_at) VALUES(?1,?2,?3)
                             ON CONFLICT(content_id) DO UPDATE SET fields=excluded.fields,
                                 updated_at=excluded.updated_at",
                            params![id, serde_json::to_string(&merged)?, now],
                        )?;
                    }
                }
                CatalogEdit::Saved
            }
            Mutation::RevertMetadata(content_ids) => {
                for id in &content_ids {
                    tx.execute("DELETE FROM track_overrides WHERE content_id=?1", [id])?;
                }
                CatalogEdit::Reverted
            }
            Mutation::FavouriteSongs { content_ids, on } => {
                for id in &content_ids {
                    if on {
                        tx.execute(
                            "INSERT OR IGNORE INTO favorite_tracks(content_id,added_at) VALUES(?1,?2)",
                            params![id, now],
                        )?;
                    } else {
                        tx.execute("DELETE FROM favorite_tracks WHERE content_id=?1", [id])?;
                    }
                }
                CatalogEdit::Favourite
            }
            Mutation::FavouriteAlbum { content_ids, on } => {
                if on {
                    let group: i64 = tx.query_row(
                        "SELECT COALESCE(max(group_id),0)+1 FROM favorite_album_groups",
                        [],
                        |r| r.get(0),
                    )?;
                    for id in &content_ids {
                        tx.execute(
                            "INSERT OR IGNORE INTO favorite_album_groups(group_id,content_id) VALUES(?1,?2)",
                            params![group, id],
                        )?;
                    }
                } else {
                    // Every group any of these songs is in goes whole, so a
                    // song missing today cannot bring the favourite back.
                    // The index starts with group_id. Scan it once per batch
                    // instead of once for each track in a large compilation.
                    for ids in content_ids.chunks(500) {
                        let slots = vec!["?"; ids.len()].join(",");
                        tx.execute(
                            &format!("DELETE FROM favorite_album_groups WHERE group_id IN
                                (SELECT group_id FROM favorite_album_groups WHERE content_id IN ({slots}))"),
                            rusqlite::params_from_iter(ids),
                        )?;
                    }
                }
                CatalogEdit::Favourite
            }
            Mutation::FavouriteArtist { name, on } => {
                set_artist_favourite(&tx, &name, on, now)?;
                CatalogEdit::Favourite
            }
            _ => unreachable!("only catalog edits reach edit_library"),
        };
        tx.commit()?;
        Ok(edit)
    }

    pub fn roots(&self) -> Result<Vec<Root>> {
        let mut query = self
            .connection
            .prepare("SELECT id,path FROM library_roots ORDER BY position,id")?;
        let rows = query.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        rows.map(|row| {
            let (id, path) = row?;
            Ok(Root {
                id: RootId(id),
                path: decode_path(path)?,
            })
        })
        .collect()
    }

    /// What the scan thread needs to walk one folder: every path already in
    /// the library, so only new files are read in full.
    pub fn root_scan(&self, root: RootId) -> Result<Option<probe::RootScan>> {
        let Some(path) = self
            .roots()?
            .into_iter()
            .find(|r| r.id == root)
            .map(|r| r.path)
        else {
            return Ok(None);
        };
        let mut query = self.connection.prepare("SELECT path FROM media")?;
        let known = query
            .query_map([], |r| r.get::<_, Vec<u8>>(0))?
            .map(|row| Ok(decode_path(row?)?))
            .collect::<Result<_>>()?;
        Ok(Some(probe::RootScan { root, path, known }))
    }

    /// The folder that actually contains a path owns its row.
    pub fn attach_root(&mut self, root: RootId, paths: &[PathBuf]) -> Result<bool> {
        let mut changed = false;
        let tx = self.connection.transaction()?;
        {
            let mut attach = tx.prepare(
                "UPDATE media SET root_id=?1 WHERE path=?2 AND root_id IS NOT ?1
                 AND EXISTS(SELECT 1 FROM library_roots WHERE id=?1)",
            )?;
            for path in paths {
                changed |= attach.execute(params![root.0, encode_path(path)])? > 0;
            }
        }
        tx.commit()?;
        Ok(changed)
    }
}

fn read_session(connection: &Connection) -> Result<SessionState> {
    connection
        .query_row("SELECT state FROM session WHERE id=1", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .map_or_else(
            || Ok(SessionState::default()),
            |s| Ok(serde_json::from_str(&s)?),
        )
}

/// A checkpoint queued before a relink or merge can still have the same
/// entry and playlist IDs, but its media ID or source may be out of date.
fn sync_attached_entry(
    connection: &Connection,
    cursor: &mut crate::playlist::PlaybackCursor,
) -> Result<bool> {
    let Some(list) = cursor.playlist else {
        return Ok(false);
    };
    let row = connection.query_row(
        "SELECT m.id,m.path FROM entries e JOIN media m ON m.id=e.media_id WHERE e.id=?1 AND e.playlist_id=?2",
        params![cursor.entry.id.0,list.0],
        |row|Ok((MediaId(row.get(0)?),row.get::<_,Vec<u8>>(1)?))
    ).optional()?;
    let Some((media, path)) = row else {
        return Ok(false);
    };
    cursor.entry.media = media;
    cursor.entry.source = stored_source(path)?;
    Ok(true)
}

fn set_artist_favourite(tx: &Connection, name: &str, on: bool, now: i64) -> Result<()> {
    let key = artist_key(name);
    if on {
        tx.execute(
            "INSERT OR IGNORE INTO favorite_artists(name,added_at) VALUES(?1,?2)",
            params![key, now],
        )?;
    } else {
        // Remove legacy spellings too. Matching in Rust keeps the
        // same Unicode rules as the catalog without a schema change.
        let mut query = tx.prepare("SELECT name FROM favorite_artists")?;
        let mut aliases = Vec::new();
        for row in query.query_map([], |r| r.get::<_, String>(0))? {
            let stored = row?;
            if artist_key(&stored) == key {
                aliases.push(stored);
            }
        }
        for alias in aliases {
            tx.execute("DELETE FROM favorite_artists WHERE name=?1", [alias])?;
        }
    }
    Ok(())
}

fn root_for_path(tx: &Connection, path: &Path) -> Result<Option<RootId>> {
    let mut roots = tx.prepare("SELECT id,path FROM library_roots")?;
    let mut rows = roots.query([])?;
    while let Some(row) = rows.next()? {
        if path.starts_with(decode_path(row.get(1)?)?) {
            return Ok(Some(RootId(row.get(0)?)));
        }
    }
    Ok(None)
}

/// Adds a folder unless it lies inside one already in the library. A folder
/// that contains others replaces them only when `merge` confirms it; their
/// files move to the new folder without being read again.
fn add_root(tx: &Connection, path: &Path, merge: bool) -> Result<(RootId, String)> {
    let path = std::path::absolute(path)?;
    let path = path.canonicalize().unwrap_or(path);
    if !std::fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
        return Err("Choose a folder".into());
    }
    let mut query = tx.prepare("SELECT id,path FROM library_roots")?;
    let existing: Vec<(i64, PathBuf)> = query
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?
        .map(|row| {
            let (id, bytes) = row?;
            Ok((id, decode_path(bytes)?))
        })
        .collect::<Result<_>>()?;
    if let Some((_, outer)) = existing.iter().find(|(_, root)| path.starts_with(root)) {
        return Err(format!(
            "This folder is already in the library through {}",
            outer.display()
        )
        .into());
    }
    let inner: Vec<_> = existing
        .iter()
        .filter(|(_, root)| root.starts_with(&path))
        .collect();
    if !inner.is_empty() && !merge {
        return Err(format!(
            "{CONTAINS_ROOTS}{}",
            inner
                .iter()
                .map(|(_, root)| root.display().to_string())
                .collect::<Vec<_>>()
                .join("; ")
        )
        .into());
    }
    tx.execute(
        "INSERT INTO library_roots(path,position)
         VALUES(?1,(SELECT COALESCE(max(position),-1)+1 FROM library_roots))",
        [encode_path(&path)],
    )?;
    let root = RootId(tx.last_insert_rowid());
    for (id, _) in inner {
        tx.execute(
            "UPDATE media SET root_id=?1 WHERE root_id=?2",
            params![root.0, id],
        )?;
        tx.execute("DELETE FROM library_roots WHERE id=?1", [id])?;
    }
    Ok((root, "Library folder added".into()))
}

/// The prefix of the error that asks to merge folders inside a new one; the
/// interface matches it to offer the merge.
pub const CONTAINS_ROOTS: &str = "This folder contains library folders: ";

/// A file found under a library folder that the library does not have at
/// that path. Exactly one row with its content whose file is gone moves to
/// it; otherwise it is added, and missing rows sharing its content become a
/// prompt instead of a guess.
fn discover(tx: &Connection, found: probe::Discovered, change: &mut ScanChange) -> Result<()> {
    // A folder can be removed or merged after this result was sent.
    if !tx
        .prepare_cached("SELECT 1 FROM library_roots WHERE id=?1")?
        .exists([found.root.0])?
    {
        return Ok(());
    }
    let Ok(live) = FileStamp::of(&found.path) else {
        return Ok(());
    };
    if found.stamp != live || !probe::stamp_matches(&found.probe_stamp, &live) {
        change.retry_paths.push((found.root, found.path));
        return Ok(());
    }
    let encoded = encode_path(&found.path);
    let verified = found.content_id.as_deref();
    let name = found
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let existing: Option<i64> = tx
        .query_row("SELECT id FROM media WHERE path=?1", [&encoded], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(id) = existing {
        // Added by hand while the walk was running: the path is already an
        // item, so a moved row with this content is the user's call.
        let media = MediaId(id);
        tx.execute(
            "UPDATE media SET root_id=?1,content_id=?2 WHERE id=?3",
            params![found.root.0, verified, id],
        )?;
        upsert_probe(tx, media, &found.probe_stamp, &found.info)?;
        if let Some(content) = verified {
            change.prompts.extend(relink::for_content(tx, content)?);
        }
        return Ok(());
    }
    let missing = match verified {
        Some(content) => missing_with(tx, content, None)?,
        None => Vec::new(),
    };
    if let [(media, _)] = missing.as_slice() {
        tx.execute(
            "UPDATE media SET path=?1,name=?2,root_id=?3,error=NULL WHERE id=?4",
            params![encoded, name, found.root.0, media.0],
        )?;
        upsert_probe(tx, *media, &found.probe_stamp, &found.info)?;
        change.relinked = true;
        return Ok(());
    }
    tx.execute(
        "INSERT INTO media(path,name,content_id,root_id) VALUES(?1,?2,?3,?4)",
        params![encoded, name, verified, found.root.0],
    )?;
    let media = MediaId(tx.last_insert_rowid());
    upsert_probe(tx, media, &found.probe_stamp, &found.info)?;
    if let Some(content) = verified
        && missing.len() > 1
    {
        change.prompts.extend(relink::for_content(tx, content)?);
    }
    Ok(())
}

/// `quick_check` cannot tell whether the player can read the old schema or
/// its serialized values. The platform and session reads cover the other two
/// tables. Stream the rows once, without building snapshots or opening files.
fn validate_v1(connection: &Connection) -> Result<()> {
    connection.prepare("SELECT id,playlist_id,media_id,position FROM entries")?;
    if connection.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err("Broken playlist entry references".into());
    }
    let mut lists = connection.prepare("SELECT id,name,position,mode,browse FROM playlists")?;
    let mut rows = lists.query([])?;
    while let Some(row) = rows.next()? {
        row.get_ref(1)?.as_str()?;
        serde_json::from_str::<PlaybackMode>(row.get_ref(3)?.as_str()?)?;
        serde_json::from_str::<SavedBrowse>(row.get_ref(4)?.as_str()?)?;
    }
    let mut media = connection.prepare("SELECT id,path,name,error FROM media")?;
    let mut rows = media.query([])?;
    while let Some(row) = rows.next()? {
        stored_source(row.get(1)?)?;
        row.get_ref(3)?.as_str_or_null()?;
    }
    Ok(())
}

fn stored_source(bytes: Vec<u8>) -> Result<SelectedSource> {
    Ok(SelectedSource::from_path(decode_path(bytes)?).map_err(|e| e.to_string())?)
}

const ENTRY_QUERY: &str = "SELECT e.id,m.id,m.path,m.error,p.tags,p.format,p.cover_key
    FROM entries e JOIN media m ON e.media_id=m.id
    LEFT JOIN media_probe p ON p.media_id=m.id";

fn read_entry(row: &rusqlite::Row<'_>) -> Result<Entry> {
    let tags: Option<String> = row.get(4)?;
    let format: Option<String> = row.get(5)?;
    let cover: Option<String> = row.get(6)?;
    Ok(Entry {
        id: EntryId(row.get(0)?),
        media: MediaId(row.get(1)?),
        source: stored_source(row.get(2)?)?,
        error: row.get(3)?,
        info: tags.map(|tags| Arc::new(stored_info(&tags, format.as_deref(), cover))),
    })
}

fn read_list(connection: &Connection, id: PlaylistId) -> Result<Option<Arc<PlaylistSnapshot>>> {
    let row = connection
        .query_row(
            "SELECT name,mode,browse,kind FROM playlists WHERE id=?1",
            [id.0],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((name, mode, browse, kind)) = row else {
        return Ok(None);
    };
    let mut query = connection.prepare_cached(&format!(
        "{ENTRY_QUERY} WHERE e.playlist_id=?1 ORDER BY e.position,e.id"
    ))?;
    let mut rows = query.query([id.0])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        entries.push(read_entry(row)?);
    }
    Ok(Some(Arc::new(PlaylistSnapshot::new(
        PlaylistSummary {
            id,
            name,
            mode: serde_json::from_str(&mode)?,
            count: entries.len(),
            now_playing: kind == NOW_PLAYING,
        },
        entries,
        serde_json::from_str(&browse)?,
    ))))
}

/// A stored probe result. A row this build cannot read is shown as if it had
/// not been probed yet; the next probe of a newer version replaces it.
fn stored_info(tags: &str, format: Option<&str>, cover: Option<String>) -> MediaInfo {
    MediaInfo {
        tags: serde_json::from_str(tags).unwrap_or_default(),
        format: format.and_then(|format| serde_json::from_str(format).ok().flatten()),
        cover,
    }
}

fn require_playlist(connection: &Connection, id: PlaylistId) -> Result<()> {
    if connection
        .query_row("SELECT 1 FROM playlists WHERE id=?1", [id.0], |_| Ok(()))
        .optional()?
        .is_none()
    {
        return Err("The playlist no longer exists".into());
    }
    Ok(())
}
fn next_position(connection: &Connection, id: PlaylistId) -> Result<i64> {
    Ok(connection.query_row(
        "SELECT COALESCE(max(position),-1)+1 FROM entries WHERE playlist_id=?1",
        [id.0],
        |r| r.get(0),
    )?)
}
fn entry_order(connection: &Connection, id: PlaylistId) -> Result<Vec<i64>> {
    Ok(connection
        .prepare("SELECT id FROM entries WHERE playlist_id=?1 ORDER BY position,id")?
        .query_map([id.0], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?)
}
fn validate_order(existing: &[i64], order: &[i64]) -> Result<()> {
    let expected: HashSet<_> = existing.iter().copied().collect();
    let actual: HashSet<_> = order.iter().copied().collect();
    if order.len() != existing.len() || actual.len() != order.len() || actual != expected {
        return Err("The list changed while reordering; try the operation again".into());
    }
    Ok(())
}
const NOW_PLAYING: &str = "now-playing";

/// The queue's row among the lists, made at the top when it is first needed.
fn queue_list(tx: &Connection) -> Result<PlaylistId> {
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM playlists WHERE kind=?1",
            [NOW_PLAYING],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(PlaylistId(id));
    }
    tx.execute(
        "INSERT INTO playlists(name,position,kind)
         VALUES('Now Playing',(SELECT COALESCE(min(position),0)-1 FROM playlists),?1)",
        [NOW_PLAYING],
    )?;
    Ok(PlaylistId(tx.last_insert_rowid()))
}

/// Change the queue. While playback follows another list, the queue first
/// becomes a copy of that one, mode included, and the list itself stays as it
/// is. The cursor in `session` goes on in the queue.
fn edit_queue(
    tx: &Connection,
    session: &mut SessionState,
    followed: Option<Arc<PlaylistSnapshot>>,
    edit: QueueEdit,
) -> Result<QueueChange> {
    let list = queue_list(tx)?;
    let from = session.cursor.as_ref().and_then(|cursor| cursor.playlist);
    // Before anything has played, the queue is what was put there so far.
    let idle = session.cursor.is_none();
    let old = if idle { read_list(tx, list)? } else { followed };
    let here = idle || from == Some(list);
    if !here {
        tx.execute("DELETE FROM entries WHERE playlist_id=?1", [list.0])?;
        tx.execute(
            "UPDATE playlists SET mode=COALESCE((SELECT mode FROM playlists WHERE id=?1),mode)
             WHERE id=?2",
            params![from.map(|id| id.0), list.0],
        )?;
    }
    let entries = old.as_deref().map_or(&[][..], |old| &old.entries);
    let mut order = QueueOrder {
        songs: entries.iter().map(|entry| entry.media).collect(),
        queued: if here {
            std::mem::take(&mut session.queued)
        } else {
            Vec::new()
        },
    };
    let place = |id: Option<EntryId>| old.as_deref()?.positions.get(&id?).copied();
    let cursor = session.cursor.as_ref();
    let playing = cursor.filter(|cursor| cursor.attached);
    let gap = match (playing, cursor) {
        (Some(cursor), _) => place(Some(cursor.entry.id)).map(|index| index + 1),
        // The current song is no longer in the list, but its neighbours are.
        (None, Some(cursor)) => {
            place(cursor.next_anchor).or_else(|| Some(place(cursor.previous_anchor)? + 1))
        }
        (None, None) if matches!(edit, QueueEdit::Add { next: false, .. }) => Some(entries.len()),
        (None, None) => None,
    };
    let current = playing.map(|cursor| cursor.entry.media);
    let mut edit = edit;
    let mut added = None;
    if let QueueEdit::Add { media, .. } = &mut edit {
        *media = known_media(tx, std::mem::take(media))?;
        added = media.iter().copied().find(|&id| Some(id) != current);
    }
    order.apply(edit, current, gap.unwrap_or(0));
    if here {
        let kept: HashSet<_> = order.songs.iter().collect();
        let mut remove = tx.prepare("DELETE FROM entries WHERE playlist_id=?1 AND id=?2")?;
        for entry in entries.iter().filter(|entry| !kept.contains(&entry.media)) {
            remove.execute(params![list.0, entry.id.0])?;
        }
    }
    let mut put = tx.prepare(
        "INSERT INTO entries(playlist_id,media_id,position) VALUES(?1,?2,?3)
         ON CONFLICT(playlist_id,media_id) DO UPDATE SET position=excluded.position",
    )?;
    for (position, id) in order.songs.iter().enumerate() {
        put.execute(params![list.0, id.0, i64::try_from(position)?])?;
    }
    let new = read_list(tx, list)?.ok_or("The queue no longer exists")?;
    let added = added.and_then(|id| new.entries.iter().find(|e| e.media == id));
    let added_id = added.map(|entry| entry.id);
    if let Some(cursor) = &mut session.cursor {
        cursor.follow(old.as_deref(), &new, added_id);
    } else if let Some(entry) = added {
        // The player will load this song paused. Further edits can arrive
        // before the UI has seen the first receipt, including on shutdown.
        session.cursor = Some(PlaybackCursor::new(list, entry.clone()));
        session.frame = 0;
        session.sample_rate = 0;
        session.stamp = None;
    }
    session.queued = order.queued;
    if let Some(cursor) = &session.cursor {
        session.queued.retain(|&id| id != cursor.entry.media);
    }
    session.sync_queued(Some(&new));
    Ok(QueueChange {
        from,
        list: new,
        queued: session.queued.clone(),
        added: added_id,
    })
}

fn refuse_now_playing(connection: &Connection, id: PlaylistId, verb: &str) -> Result<()> {
    let kind: Option<String> = connection
        .query_row("SELECT kind FROM playlists WHERE id=?1", [id.0], |r| {
            r.get(0)
        })
        .optional()?;
    if kind.as_deref() == Some(NOW_PLAYING) {
        return Err(format!("The queue cannot be {verb}").into());
    }
    Ok(())
}

/// Ignore files which have gone since the menu opened and keep the first
/// occurrence of each file, including when the clicked row was a duplicate.
fn known_media(tx: &Connection, media: Vec<MediaId>) -> Result<Vec<MediaId>> {
    let mut known = tx.prepare("SELECT 1 FROM media WHERE id=?1")?;
    let mut seen = HashSet::new();
    let mut found = Vec::with_capacity(media.len());
    for id in media {
        if seen.insert(id) && known.exists([id.0])? {
            found.push(id);
        }
    }
    Ok(found)
}

/// Select the song, carry over the pending requests and commit the cursor
/// together. The next edit can now follow this song before the UI opens it.
fn play_now(
    tx: &Connection,
    session: &mut SessionState,
    media: Vec<MediaId>,
    start: usize,
) -> Result<QueueStart> {
    let requested = media.get(start).copied();
    let songs = known_media(tx, media)?;
    let index = songs
        .iter()
        .position(|&id| Some(id) == requested)
        .unwrap_or(0);
    let current = *songs
        .get(index)
        .ok_or("None of these files are in the library any more")?;
    let mut order = QueueOrder {
        songs,
        queued: Vec::new(),
    };
    if !session.queued.is_empty() {
        let waiting = known_media(tx, std::mem::take(&mut session.queued))?;
        order.apply(
            QueueEdit::Add {
                media: waiting,
                next: true,
            },
            Some(current),
            index + 1,
        );
    }

    let list = queue_list(tx)?;
    tx.execute("DELETE FROM entries WHERE playlist_id=?1", [list.0])?;
    let mut insert =
        tx.prepare("INSERT INTO entries(playlist_id,media_id,position) VALUES(?1,?2,?3)")?;
    for (position, id) in order.songs.iter().enumerate() {
        insert.execute(params![list.0, id.0, i64::try_from(position)?])?;
    }
    let mut query = tx.prepare_cached(&format!(
        "{ENTRY_QUERY} WHERE e.playlist_id=?1 AND e.media_id=?2"
    ))?;
    let mut rows = query.query([list.0, current.0])?;
    let entry = read_entry(rows.next()?.ok_or("The requested entry no longer exists")?)?;
    *session = SessionState {
        browse: session.browse,
        cursor: Some(PlaybackCursor::new(list, entry.clone())),
        queued: order.queued.clone(),
        ..SessionState::default()
    };
    Ok(QueueStart {
        list,
        entry,
        queued: order.queued,
    })
}

fn verified_path(tx: &Connection, file: &VersionFile) -> Result<Vec<u8>> {
    let path = encode_path(&file.path);
    let stamp: String = tx
        .prepare_cached(
            "SELECT p.stamp FROM media m JOIN media_probe p ON p.media_id=m.id
         WHERE m.id=?1 AND m.path=?2
           AND NOT EXISTS(SELECT 1 FROM metadata WHERE key='excluded-path-v1/' || hex(m.path))",
        )?
        .query_row(params![file.media.0, path], |r| r.get(0))
        .optional()?
        .ok_or("This file is no longer in the library")?;
    if probe::media_stamp(&stamp) != file.stamp {
        return Err("The file changed. Scan again before removing it".into());
    }
    Ok(path)
}

fn create_playlist(tx: &Connection, name: &str) -> Result<PlaylistId> {
    tx.execute("INSERT INTO playlists(name,position) VALUES(?1,(SELECT COALESCE(max(position),-1)+1 FROM playlists))", [checked_name(name)?])?;
    Ok(PlaylistId(tx.last_insert_rowid()))
}

fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.contains('\0') {
        return Err("Enter a non-empty playlist name".into());
    }
    Ok(name)
}
fn normalized_source(path: &Path) -> Result<SelectedSource> {
    let absolute = std::path::absolute(path)?;
    let path = absolute.canonicalize().unwrap_or_else(|_| {
        let mut normalized = PathBuf::new();
        for part in absolute.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    normalized.pop();
                }
                _ => normalized.push(part),
            }
        }
        normalized
    });
    Ok(SelectedSource::from_path(path).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deletion_repairs_resume_in_the_transaction_and_rejects_stale_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let mut store = Store::open(&path).unwrap();
        let id = store.summaries().unwrap()[0].id;
        store
            .mutate(Mutation::Add(
                id,
                (0..3)
                    .map(|i| dir.path().join(format!("{i}.ac4")))
                    .collect(),
            ))
            .unwrap();
        let list = store.list(id).unwrap().unwrap();
        let state = SessionState {
            queued: Vec::new(),
            browse: Some(id),
            cursor: Some(crate::playlist::PlaybackCursor::new(
                id,
                list.entries[0].clone(),
            )),
            frame: 480_000,
            sample_rate: 48_000,
            stamp: None,
        };
        store.save_session(&state).unwrap();
        store
            .mutate(Mutation::Remove(id, vec![list.entries[0].id]))
            .unwrap();
        store.save_session(&state).unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        let restored = store.session().unwrap();
        assert_eq!(restored.frame, 480_000);
        let cursor = restored.cursor.unwrap();
        assert!(!cursor.attached);
        assert_eq!(cursor.next_anchor, Some(list.entries[1].id));
    }
    #[test]
    fn failure_halfway_through_move_rolls_back_both_lists() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let a = store.summaries().unwrap()[0].id;
        let b = store
            .mutate(Mutation::Create("B".into()))
            .unwrap()
            .view
            .unwrap();
        store
            .mutate(Mutation::Add(
                a,
                (0..2)
                    .map(|i| dir.path().join(format!("{i}.ac4")))
                    .collect(),
            ))
            .unwrap();
        let list = store.list(a).unwrap().unwrap();
        store.connection.execute_batch(&format!("CREATE TRIGGER fail_transfer BEFORE INSERT ON entries WHEN NEW.playlist_id={} AND NEW.media_id={} BEGIN SELECT RAISE(ABORT,'injected failure'); END;",b.0,list.entries[1].media.0)).unwrap();
        assert!(
            store
                .mutate(Mutation::Transfer {
                    from: a,
                    to: b,
                    entries: list.entries.iter().map(|e| e.id).collect(),
                    remove: true
                })
                .is_err()
        );
        assert_eq!(store.list(a).unwrap().unwrap().entries.len(), 2);
        assert!(store.list(b).unwrap().unwrap().entries.is_empty());
    }
    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_survive_database_and_session_json() {
        use std::os::unix::ffi::OsStringExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join(std::ffi::OsString::from_vec(b"song-\xff.ac4".to_vec()));
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let id = store.summaries().unwrap()[0].id;
        store.mutate(Mutation::Add(id, vec![path.clone()])).unwrap();
        let list = store.list(id).unwrap().unwrap();
        assert_eq!(list.entries[0].source.path(), path);
        store
            .save_session(&SessionState {
                cursor: Some(crate::playlist::PlaybackCursor::new(
                    id,
                    list.entries[0].clone(),
                )),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            store.session().unwrap().cursor.unwrap().entry.source.path(),
            path
        );
    }
    #[test]
    fn transactions_deduplicate_move_and_preserve_identity() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("library.sqlite3")).unwrap();
        let a = store.summaries().unwrap()[0].id;
        let b = store
            .mutate(Mutation::Create("B".into()))
            .unwrap()
            .view
            .unwrap();
        let paths = vec![dir.path().join("中文 1.ac4"), dir.path().join("2.ac4")];
        store.mutate(Mutation::Add(a, paths.clone())).unwrap();
        store.mutate(Mutation::Add(a, paths.clone())).unwrap();
        let source = store.list(a).unwrap().unwrap();
        assert_eq!(source.entries.len(), 2);
        let ids = source.entries.iter().map(|e| e.id).collect::<Vec<_>>();
        store
            .mutate(Mutation::Transfer {
                from: a,
                to: b,
                entries: ids.clone(),
                remove: false,
            })
            .unwrap();
        store
            .mutate(Mutation::Transfer {
                from: a,
                to: b,
                entries: ids,
                remove: true,
            })
            .unwrap();
        assert!(store.list(a).unwrap().unwrap().entries.is_empty());
        let target = store.list(b).unwrap().unwrap();
        assert_eq!(target.entries.len(), 2);
        assert_eq!(target.entries[0].source.display_name(), "中文 1.ac4");
        assert!(
            store
                .mutate(Mutation::Reorder(b, vec![target.entries[0].id; 2]))
                .is_err()
        );
        assert_eq!(
            store.list(b).unwrap().unwrap().entries[1].id,
            target.entries[1].id
        );
        drop(store);
        assert_eq!(
            Store::open(&dir.path().join("library.sqlite3"))
                .unwrap()
                .summaries()
                .unwrap()
                .len(),
            2
        );
    }
    #[test]
    fn deleting_last_list_creates_a_fresh_identity_and_rolls_back_failed_moves() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let id = store.summaries().unwrap()[0].id;
        store
            .mutate(Mutation::Add(id, vec![dir.path().join("a.ac4")]))
            .unwrap();
        let entry = store.list(id).unwrap().unwrap().entries[0].id;
        assert!(
            store
                .mutate(Mutation::Transfer {
                    from: id,
                    to: PlaylistId(999),
                    entries: vec![entry],
                    remove: true
                })
                .is_err()
        );
        assert!(store.list(id).unwrap().unwrap().entry(entry).is_some());
        store.mutate(Mutation::Delete(id)).unwrap();
        assert_ne!(store.summaries().unwrap()[0].id, id);
    }
    #[test]
    fn probe_results_reach_list_snapshots_and_stale_ones_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let list = store.summaries().unwrap()[0].id;
        let paths: Vec<_> = (0..3)
            .map(|i| dir.path().join(format!("{i}.ac4")))
            .collect();
        let jobs = store
            .mutate(Mutation::Add(list, paths.clone()))
            .unwrap()
            .probes;
        assert_eq!(jobs.len(), 3);
        assert!(jobs.iter().all(|job| job.known.is_none()));
        let entries = store.list(list).unwrap().unwrap().entries.clone();
        assert!(entries.iter().all(|entry| entry.info.is_none()));

        let info = |title: &str| MediaInfo {
            tags: crate::media::tags::Tags {
                title: Some(title.into()),
                ..Default::default()
            },
            ..Default::default()
        };
        // The second file is relocated after it was read: that result
        // describes the old path and must not land on the row.
        store
            .mutate(Mutation::Relocate(
                entries[1].media,
                dir.path().join("moved.ac4"),
            ))
            .unwrap();
        let applied = store
            .save_probes(
                vec![
                    Probed {
                        media: entries[0].media,
                        path: paths[0].clone(),
                        stamp: "s0".into(),
                        info: info("Zero"),
                        wrote_cover: false,
                    },
                    Probed {
                        media: entries[1].media,
                        path: paths[1].clone(),
                        stamp: "s1".into(),
                        info: info("One"),
                        wrote_cover: false,
                    },
                ],
                [Some(list), None],
            )
            .unwrap();
        assert_eq!(applied.len(), 1);
        let entries = store.list(list).unwrap().unwrap().entries.clone();
        assert_eq!(
            entries[0].info.as_ref().unwrap().tags.title.as_deref(),
            Some("Zero")
        );
        assert!(entries[1].info.is_none());

        let all = store.probe_jobs([Some(list), None]).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].known.as_ref().unwrap().stamp, "s0");
        assert!(all[1..].iter().all(|job| job.known.is_none()));
    }

    #[test]
    fn hidden_probe_results_are_saved_without_sending_them_to_the_interface() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let browse = store.summaries().unwrap()[0].id;
        let playing = store
            .mutate(Mutation::Create("playing".into()))
            .unwrap()
            .view
            .unwrap();
        let hidden = store
            .mutate(Mutation::Create("hidden".into()))
            .unwrap()
            .view
            .unwrap();
        let mut batch = Vec::new();
        for list in [hidden, playing, browse] {
            let path = dir.path().join(format!("{}.ac4", list.0));
            let mut change = store.mutate(Mutation::Add(list, vec![path])).unwrap();
            assert_eq!(change.probes.len(), 1);
            let job = change.probes.pop().unwrap();
            batch.push(Probed {
                media: job.media,
                path: job.path,
                stamp: "stamp".into(),
                info: MediaInfo::default(),
                wrote_cover: false,
            });
        }
        let watched = [Some(browse), Some(playing)];
        let expected = [batch[1].media, batch[2].media];
        let applied = store.save_probes(batch, watched).unwrap();
        assert_eq!(
            applied.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            expected
        );
        assert!(
            store.list(hidden).unwrap().unwrap().entries[0]
                .info
                .is_some()
        );
        let startup = store.probe_jobs(watched).unwrap();
        assert_eq!([startup[0].media, startup[1].media], expected);
    }

    #[test]
    fn content_ids_follow_the_probed_file_state() {
        use crate::media::FileStamp;
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let list = store.summaries().unwrap()[0].id;
        let path = dir.path().join("a.ec3");
        std::fs::write(&path, [1u8; 16]).unwrap();
        store
            .mutate(Mutation::Add(list, vec![path.clone()]))
            .unwrap();
        let entry = store.list(list).unwrap().unwrap().entries[0].clone();
        let media = entry.media;
        let path = entry.source.path().to_owned();
        let content_id = |store: &Store| -> Option<String> {
            store
                .connection
                .query_row("SELECT content_id FROM media WHERE id=?1", [media.0], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        let probe = |stamp: &FileStamp| Probed {
            media,
            path: path.clone(),
            stamp: probe::stamp_json(stamp.clone()),
            info: MediaInfo::default(),
            wrote_cover: false,
        };
        let identified = |stamp: &FileStamp, id: &str| Identified {
            media,
            path: path.clone(),
            stamp: stamp.clone(),
            content_id: id.into(),
        };
        let first = FileStamp::of(&path).unwrap();

        // No probe row yet: nothing says which file state the ID is for.
        store
            .save_identified(vec![identified(&first, "c1-a")])
            .unwrap();
        assert_eq!(content_id(&store), None);
        store
            .save_probes(vec![probe(&first)], [None, None])
            .unwrap();
        store
            .save_identified(vec![identified(&first, "c1-a")])
            .unwrap();
        assert_eq!(content_id(&store).as_deref(), Some("c1-a"));

        // The same probe again keeps the ID.
        store
            .save_probes(vec![probe(&first)], [None, None])
            .unwrap();
        assert_eq!(content_id(&store).as_deref(), Some("c1-a"));

        // The file changes at its path: the next probe forgets the ID, and
        // an ID read from the old bytes is refused.
        std::fs::write(&path, [2u8; 32]).unwrap();
        let second = FileStamp::of(&path).unwrap();
        // The probe still describes the first version. A queued result
        // cannot bless it once the live file has changed.
        let changed = store
            .save_identified(vec![identified(&first, "c1-a")])
            .unwrap();
        assert_eq!(changed.retry.len(), 1);
        assert_eq!(content_id(&store), None);
        store
            .save_probes(vec![probe(&second)], [None, None])
            .unwrap();
        assert_eq!(content_id(&store), None);
        store
            .save_identified(vec![identified(&first, "c1-a")])
            .unwrap();
        assert_eq!(content_id(&store), None);
        store
            .save_identified(vec![identified(&second, "c1-b")])
            .unwrap();
        assert_eq!(content_id(&store).as_deref(), Some("c1-b"));

        // Locate file points the row at another file: its ID is unverified.
        store
            .mutate(Mutation::Relocate(media, dir.path().join("b.ec3")))
            .unwrap();
        assert_eq!(content_id(&store), None);
    }

    /// A library with `count` entries in one playlist, the files gone, each
    /// row holding `content` as its verified ID, and the resume cursor on the
    /// first entry. Returns the store, the playlist and the folder to scan.
    fn moved_library(dir: &Path, content: &[&str]) -> (Store, PlaylistId, RootId, Vec<Entry>) {
        let mut store = Store::open(&dir.join("db")).unwrap();
        let list = store.summaries().unwrap()[0].id;
        let old: Vec<_> = (0..content.len())
            .map(|i| dir.join(format!("old-{i}.ec3")))
            .collect();
        store.mutate(Mutation::Add(list, old)).unwrap();
        let entries = store.list(list).unwrap().unwrap().entries.clone();
        for (entry, id) in entries.iter().zip(content) {
            store
                .connection
                .execute(
                    "UPDATE media SET content_id=?1 WHERE id=?2",
                    params![id, entry.media.0],
                )
                .unwrap();
        }
        store
            .save_session(&SessionState {
                queued: Vec::new(),
                browse: Some(list),
                cursor: Some(crate::playlist::PlaybackCursor::new(
                    list,
                    entries[0].clone(),
                )),
                frame: 48_000,
                sample_rate: 48_000,
                stamp: None,
            })
            .unwrap();
        let music = dir.join("Music");
        std::fs::create_dir_all(&music).unwrap();
        let root = store
            .mutate(Mutation::AddRoot {
                path: music,
                merge: false,
            })
            .unwrap()
            .scan
            .unwrap();
        (store, list, root, entries)
    }

    fn found(dir: &Path, root: RootId, name: &str, content: &str) -> probe::Discovered {
        let path = dir.join("Music").join(name);
        std::fs::write(&path, b"audio").unwrap();
        discovery_at(&path, root, content)
    }

    fn discovery_at(path: &Path, root: RootId, content: &str) -> probe::Discovered {
        let path = path.canonicalize().unwrap();
        let stamp = crate::media::FileStamp::of(&path).unwrap();
        probe::Discovered {
            root,
            path,
            probe_stamp: probe::stamp_json(stamp.clone()),
            info: MediaInfo::default(),
            wrote_cover: false,
            stamp,
            content_id: Some(content.into()),
        }
    }

    #[test]
    fn a_batch_rechecks_each_file_before_relinking_and_repairs_stale_checkpoints() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, root, entries) = moved_library(dir.path(), &["c1-a", "c1-b"]);
        let old = store.session().unwrap();
        let a = found(dir.path(), root, "a.ec3", "c1-a");
        let b = found(dir.path(), root, "b.ec3", "c1-b");
        let gone = found(dir.path(), root, "gone.ec3", "c1-c");
        std::fs::remove_file(&gone.path).unwrap();
        std::fs::write(&b.path, b"different bytes after the scan").unwrap();
        let retry = b.path.clone();
        let change = store.save_discovered(vec![a, b, gone]).unwrap();
        assert_eq!(change.retry_paths, [(root, retry)]);
        let after = store.list(list).unwrap().unwrap();
        assert!(after.entries[0].source.path().ends_with("Music/a.ec3"));
        assert_eq!(after.entries[1].source, entries[1].source);
        assert_eq!(store.probe_jobs([None, None]).unwrap().len(), 2);
        store.save_session(&old).unwrap();
        assert_eq!(
            store.session().unwrap().cursor.unwrap().entry.source,
            after.entries[0].source
        );
    }

    #[test]
    fn one_moved_file_is_relinked_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, root, entries) = moved_library(dir.path(), &["c1-a", "c1-b"]);
        let change = store
            .save_discovered(vec![found(dir.path(), root, "a.ec3", "c1-a")])
            .unwrap();
        assert!(change.prompts.is_empty());
        assert!(change.relinked);
        let after = store.list(list).unwrap().unwrap();
        // Same entries, same media row, new path; the other entry untouched.
        assert_eq!(after.entries.len(), 2);
        assert_eq!(after.entries[0].id, entries[0].id);
        assert_eq!(after.entries[0].media, entries[0].media);
        assert!(after.entries[0].source.path().ends_with("Music/a.ec3"));
        assert_eq!(after.entries[1].source.path(), entries[1].source.path());
        let cursor = store.session().unwrap().cursor.unwrap();
        assert!(cursor.attached);
        assert_eq!(cursor.entry.id, entries[0].id);
        assert!(cursor.entry.source.path().ends_with("Music/a.ec3"));
        assert_eq!(store.session().unwrap().frame, 48_000);
    }

    #[test]
    fn a_found_path_that_is_already_an_item_is_only_offered() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, root, entries) = moved_library(dir.path(), &["c1-a"]);
        let discovered = found(dir.path(), root, "a.ec3", "c1-a");
        // The user added the moved file by hand before the walk reached it.
        store
            .mutate(Mutation::Add(list, vec![discovered.path.clone()]))
            .unwrap();
        let change = store.save_discovered(vec![discovered]).unwrap();
        assert_eq!(change.prompts.len(), 1);
        assert_eq!(
            change.prompts[0].missing,
            [(entries[0].media, entries[0].source.path().to_owned())]
        );
        let after = store.list(list).unwrap().unwrap();
        assert_eq!(after.entries.len(), 2, "nothing merged without asking");
        assert_eq!(after.entries[0].source.path(), entries[0].source.path());

        // Merging moves the old entry onto the found item; the list already
        // has that item, so the old entry goes and the cursor is repaired.
        let into = change.prompts[0].found.0;
        store
            .mutate(Mutation::ResolveRelink {
                from: Some(entries[0].media),
                prompt: Box::new(change.prompts[0].clone()),
            })
            .unwrap();
        let after = store.list(list).unwrap().unwrap();
        assert_eq!(after.entries.len(), 1);
        assert_eq!(after.entries[0].media, into);
        let cursor = store.session().unwrap().cursor.unwrap();
        assert!(
            !cursor.attached,
            "the playing entry was folded into another"
        );
    }

    #[test]
    fn a_stale_offer_cannot_remove_or_repoint_playlist_entries() {
        for reason in [
            "locate",
            "returned",
            "replaced",
            "unavailable",
            "different-id",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (mut store, list, root, entries) = moved_library(dir.path(), &["c1-a"]);
            let discovered = found(dir.path(), root, "found.ec3", "c1-a");
            store
                .mutate(Mutation::Add(list, vec![discovered.path.clone()]))
                .unwrap();
            let change = store.save_discovered(vec![discovered]).unwrap();
            let prompt = change.prompts[0].clone();
            let from = entries[0].media;
            let path = &prompt.found.1;
            match reason {
                "locate" => {
                    let other = dir.path().join("other.ec3");
                    std::fs::write(&other, b"another file").unwrap();
                    store.mutate(Mutation::Relocate(from, other)).unwrap();
                }
                "returned" => std::fs::write(entries[0].source.path(), b"original").unwrap(),
                "replaced" => std::fs::write(path, b"changed content").unwrap(),
                "unavailable" => std::fs::remove_file(path).unwrap(),
                "different-id" => {
                    store
                        .connection
                        .execute("UPDATE media SET content_id='c1-b' WHERE id=?1", [from.0])
                        .unwrap();
                }
                _ => unreachable!(),
            }
            let before = store.list(list).unwrap().unwrap();
            let result = store.mutate(Mutation::ResolveRelink {
                from: Some(from),
                prompt: Box::new(prompt),
            });
            assert!(result.is_err(), "{reason}");
            let after = store.list(list).unwrap().unwrap();
            assert_eq!(after.entries.len(), 2, "{reason}");
            assert_eq!(after.entries[0].source, before.entries[0].source);
            assert_eq!(after.entries[0].media, from);
        }
    }

    #[test]
    fn failed_merge_is_retryable_and_dismissals_apply_only_to_the_offered_set() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, root, entries) = moved_library(dir.path(), &["c1-a", "c1-a"]);
        let change = store
            .save_discovered(vec![found(dir.path(), root, "found.ec3", "c1-a")])
            .unwrap();
        let prompt = change.prompts[0].clone();
        store
            .connection
            .execute_batch(
                "CREATE TEMP TRIGGER refuse BEFORE UPDATE OF media_id ON entries
            BEGIN SELECT RAISE(ABORT,'injected failure'); END;",
            )
            .unwrap();
        assert!(
            store
                .mutate(Mutation::ResolveRelink {
                    from: Some(entries[0].media),
                    prompt: Box::new(prompt.clone())
                })
                .is_err()
        );
        assert_eq!(store.pending_relinks().unwrap(), change.prompts);
        assert_eq!(
            store.list(list).unwrap().unwrap().entries[0].media,
            entries[0].media
        );
        store
            .mutate(Mutation::ResolveRelink {
                from: None,
                prompt: Box::new(prompt),
            })
            .unwrap();
        drop(store);
        let store = Store::open(&dir.path().join("db")).unwrap();
        assert!(store.pending_relinks().unwrap().is_empty());
        std::fs::write(entries[0].source.path(), b"back").unwrap();
        let pending = store.pending_relinks().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].missing.len(), 1);
        assert_eq!(pending[0].missing[0].0, entries[1].media);
    }

    #[test]
    fn copies_of_one_moved_file_are_offered_not_guessed() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, root, entries) = moved_library(dir.path(), &["c1-a", "c1-a"]);
        let change = store
            .save_discovered(vec![found(dir.path(), root, "a.ec3", "c1-a")])
            .unwrap();
        assert_eq!(change.prompts.len(), 1);
        assert_eq!(change.prompts[0].missing.len(), 2);
        let after = store.list(list).unwrap().unwrap();
        assert_eq!(
            after
                .entries
                .iter()
                .map(|e| e.source.path())
                .collect::<Vec<_>>(),
            entries.iter().map(|e| e.source.path()).collect::<Vec<_>>()
        );
        // The found file joined the library as an item of its own.
        let count: i64 = store
            .connection
            .query_row(
                "SELECT count(*) FROM media WHERE root_id=?1",
                [root.0],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        // Merging one copy moves its entry, keeping its place and ID.
        let into = change.prompts[0].found.0;
        store
            .mutate(Mutation::ResolveRelink {
                from: Some(entries[1].media),
                prompt: Box::new(change.prompts[0].clone()),
            })
            .unwrap();
        let after = store.list(list).unwrap().unwrap();
        assert_eq!(after.entries[1].id, entries[1].id);
        assert_eq!(after.entries[1].media, into);
    }

    #[test]
    fn nothing_moves_while_a_file_is_still_there_or_unverified() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, root, entries) = moved_library(dir.path(), &["c1-a"]);
        // The old file is back where it was: the found one is a copy.
        std::fs::write(entries[0].source.path(), b"audio").unwrap();
        store
            .save_discovered(vec![found(dir.path(), root, "copy.ec3", "c1-a")])
            .unwrap();
        assert_eq!(
            store.list(list).unwrap().unwrap().entries[0].source.path(),
            entries[0].source.path()
        );
        std::fs::remove_file(entries[0].source.path()).unwrap();
        // An ID read from a state the stored probe does not describe is not
        // trusted to relink anything.
        let mut stale = found(dir.path(), root, "b.ec3", "c1-a");
        stale.probe_stamp =
            probe::stamp_json(crate::media::FileStamp::of(&dir.path().join("db")).unwrap());
        store.save_discovered(vec![stale]).unwrap();
        assert_eq!(
            store.list(list).unwrap().unwrap().entries[0].source.path(),
            entries[0].source.path()
        );
    }

    #[test]
    fn a_hand_added_copy_of_a_moved_file_prompts() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, _, entries) = moved_library(dir.path(), &["c1-a"]);
        let path = dir.path().join("added.ec3");
        std::fs::write(&path, b"audio").unwrap();
        store
            .mutate(Mutation::Add(list, vec![path.clone()]))
            .unwrap();
        let added = store.list(list).unwrap().unwrap().entries[1].clone();
        let path = added.source.path().to_owned();
        let stamp = crate::media::FileStamp::of(&path).unwrap();
        store
            .save_probes(
                vec![Probed {
                    media: added.media,
                    path: path.clone(),
                    stamp: probe::stamp_json(stamp.clone()),
                    info: MediaInfo::default(),
                    wrote_cover: false,
                }],
                [None, None],
            )
            .unwrap();
        let change = store
            .save_identified(vec![Identified {
                media: added.media,
                path,
                stamp,
                content_id: "c1-a".into(),
            }])
            .unwrap();
        assert_eq!(change.prompts.len(), 1);
        assert_eq!(change.prompts[0].missing[0].0, entries[0].media);
    }

    #[test]
    fn moved_files_belong_to_the_new_root_and_removed_roots_cannot_add_files() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, _, first, _) = moved_library(dir.path(), &["c1-a"]);
        let second_path = dir.path().join("Other");
        std::fs::create_dir(&second_path).unwrap();
        let second = store
            .mutate(Mutation::AddRoot {
                path: second_path.clone(),
                merge: false,
            })
            .unwrap()
            .scan
            .unwrap();
        let item = found(dir.path(), first, "song.ec3", "c1-b");
        let old = item.path.clone();
        store.save_discovered(vec![item]).unwrap();
        let new_path = second_path.canonicalize().unwrap().join("song.ec3");
        std::fs::rename(old, &new_path).unwrap();
        store
            .save_discovered(vec![discovery_at(&new_path, second, "c1-b")])
            .unwrap();
        let late = found(dir.path(), first, "late.ec3", "c1-c");
        store.mutate(Mutation::RemoveRoot(first)).unwrap();
        store.save_discovered(vec![late]).unwrap();
        let jobs = store.probe_jobs([None, None]).unwrap();
        assert_eq!(jobs.len(), 2);
        assert!(
            jobs.iter()
                .any(|j| j.path == new_path && j.root == Some(second))
        );
        store.mutate(Mutation::RemoveRoot(second)).unwrap();
        assert_eq!(store.probe_jobs([None, None]).unwrap().len(), 1);
    }

    #[test]
    fn library_folders_do_not_nest_unless_merged() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let outer = dir.path().join("Music");
        let inner = outer.join("Albums");
        std::fs::create_dir_all(&inner).unwrap();
        let add = |store: &mut Store, path: &Path, merge| {
            store.mutate(Mutation::AddRoot {
                path: path.to_owned(),
                merge,
            })
        };
        add(&mut store, &inner, false).unwrap();
        let error = add(&mut store, &outer, false).err().unwrap().to_string();
        assert!(error.starts_with(CONTAINS_ROOTS), "{error}");
        add(&mut store, &outer, true).unwrap();
        let roots = store.roots().unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].path, outer.canonicalize().unwrap());
        assert!(add(&mut store, &inner, false).is_err());
        store.mutate(Mutation::RemoveRoot(roots[0].id)).unwrap();
        assert!(store.roots().unwrap().is_empty());
    }

    #[test]
    #[ignore = "synthetic 100,000-entry capacity and IO benchmark"]
    fn capacity_one_hundred_thousand_entries() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let a = store.summaries().unwrap()[0].id;
        let b = store
            .mutate(Mutation::Create("B".into()))
            .unwrap()
            .view
            .unwrap();
        let start = std::time::Instant::now();
        store
            .mutate(Mutation::Add(
                a,
                (0..50_000)
                    .map(|i| dir.path().join(format!("{i}.ac4")))
                    .collect(),
            ))
            .unwrap();
        let inserted = start.elapsed();
        let load = std::time::Instant::now();
        let list = store.list(a).unwrap().unwrap();
        let loaded = load.elapsed();
        let ids: Vec<_> = list.entries.iter().map(|e| e.id).collect();
        let transfer = std::time::Instant::now();
        store
            .mutate(Mutation::Transfer {
                from: a,
                to: b,
                entries: ids.clone(),
                remove: false,
            })
            .unwrap();
        let transferred = transfer.elapsed();
        let reorder = std::time::Instant::now();
        store
            .mutate(Mutation::Reorder(a, ids.into_iter().rev().collect()))
            .unwrap();
        assert_eq!(
            store
                .summaries()
                .unwrap()
                .iter()
                .map(|p| p.count)
                .sum::<usize>(),
            100_000
        );
        assert_eq!(
            store.list(a).unwrap().unwrap().entries[0].id,
            list.entries[49_999].id
        );
        eprintln!(
            "capacity: add 50k={inserted:?}, load 50k={loaded:?}, copy 50k={transferred:?}, reorder 50k={:?}",
            reorder.elapsed()
        );
        // The first edit of the queue copies the list, the next ones do not.
        play(&store, b, &store.list(b).unwrap().unwrap().entries[25_000]);
        for (song, kind) in [(0, "copied"), (49_999, "edited")] {
            let start = std::time::Instant::now();
            let change = edit(&mut store, add(&[list.entries[song].media], true));
            let elapsed = start.elapsed();
            assert_eq!(change.list.entries.len(), 50_000);
            eprintln!("capacity: queue of 50k {kind} in {elapsed:?}");
        }
    }

    #[test]
    fn playing_from_the_library_replaces_the_now_playing_list_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let user = store.summaries().unwrap()[0].id;
        let files: Vec<_> = (0..3)
            .map(|i| dir.path().join(format!("{i}.ac4")))
            .collect();
        store.mutate(Mutation::Add(user, files)).unwrap();
        let media: Vec<_> = store
            .list(user)
            .unwrap()
            .unwrap()
            .entries
            .iter()
            .map(|e| e.media)
            .collect();
        // A cursor in the user's list: browsing and playing stay separate.
        let session = SessionState {
            browse: Some(user),
            ..SessionState::default()
        };
        store.save_session(&session).unwrap();

        let QueueStart { list, entry, .. } = store
            .mutate(Mutation::PlayNow {
                media: vec![media[2], media[0], media[1]],
                start: 1,
            })
            .unwrap()
            .play
            .unwrap();
        let summaries = store.summaries().unwrap();
        assert_eq!(summaries[0].id, list, "the queue is listed first");
        assert!(summaries[0].now_playing && !summaries[1].now_playing);
        let now = store.list(list).unwrap().unwrap();
        let order: Vec<_> = now.entries.iter().map(|e| e.media).collect();
        assert_eq!(order, [media[2], media[0], media[1]]);
        assert_eq!(now.entry(entry.id).unwrap().media, media[0]);
        assert_eq!(store.list(user).unwrap().unwrap().entries.len(), 3);
        assert_eq!(store.session().unwrap().browse, Some(user));

        // Played again, the same list is refilled, not a second one made.
        let QueueStart {
            list: again, entry, ..
        } = store
            .mutate(Mutation::PlayNow {
                media: vec![media[1]],
                start: 0,
            })
            .unwrap()
            .play
            .unwrap();
        assert_eq!(again, list);
        let now = store.list(list).unwrap().unwrap();
        assert_eq!(now.entries.len(), 1);
        assert_eq!(now.entries[0].id, entry.id);
        assert_eq!(store.summaries().unwrap().len(), 2);
    }

    /// A list of files named after their numbers, with the first ones in it.
    fn numbered(dir: &Path, songs: usize) -> (Store, PlaylistId, Vec<Entry>) {
        let mut store = Store::open(&dir.join("db")).unwrap();
        let list = store.summaries().unwrap()[0].id;
        let files = (0..songs).map(|i| dir.join(format!("{i}.ac4"))).collect();
        store.mutate(Mutation::Add(list, files)).unwrap();
        let entries = store.list(list).unwrap().unwrap().entries.clone();
        (store, list, entries)
    }

    fn play(store: &Store, list: PlaylistId, entry: &Entry) {
        let session = SessionState {
            cursor: Some(crate::playlist::PlaybackCursor::new(list, entry.clone())),
            ..SessionState::default()
        };
        store.save_session(&session).unwrap();
    }

    fn edit(store: &mut Store, edit: QueueEdit) -> QueueChange {
        store.mutate(Mutation::Queue(edit)).unwrap().queue.unwrap()
    }

    fn add(media: &[MediaId], next: bool) -> QueueEdit {
        QueueEdit::Add {
            media: media.to_vec(),
            next,
        }
    }

    fn songs(list: &PlaylistSnapshot) -> Vec<MediaId> {
        list.entries.iter().map(|e| e.media).collect()
    }

    #[test]
    fn queueing_a_song_copies_the_followed_list_and_leaves_it_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, user, entries) = numbered(dir.path(), 5);
        let id: Vec<_> = entries.iter().map(|e| e.media).collect();
        // The fifth is in the library and not in the list.
        store
            .mutate(Mutation::Remove(user, vec![entries[4].id]))
            .unwrap();
        store
            .mutate(Mutation::Mode(user, PlaybackMode::RepeatAll))
            .unwrap();
        // The queue still holds something else from before.
        store
            .mutate(Mutation::PlayNow {
                media: vec![id[3], id[4]],
                start: 0,
            })
            .unwrap();
        play(&store, user, &entries[1]);

        let change = edit(&mut store, add(&[id[4]], true));
        assert_eq!(change.from, Some(user));
        assert_eq!(songs(&change.list), [id[0], id[1], id[4], id[2], id[3]]);
        assert_eq!(change.queued, [id[4]]);
        assert_eq!(change.added, Some(change.list.entries[2].id));
        assert!(change.list.summary.now_playing);
        assert_eq!(change.list.summary.mode, PlaybackMode::RepeatAll);
        // The song that plays is the same file, in its place in the queue.
        let session = store.session().unwrap();
        let cursor = session.cursor.unwrap();
        assert_eq!(cursor.playlist, Some(change.list.summary.id));
        assert_eq!(cursor.entry.id, change.list.entries[1].id);
        assert_eq!((cursor.entry.media, cursor.attached), (id[1], true));
        assert_eq!(session.queued, [id[4]]);
        let kept = store.list(user).unwrap().unwrap();
        assert_eq!(songs(&kept), id[..4]);
        assert_eq!(kept.entries[1].id, entries[1].id);

        // From now on it is the same queue, whose entries keep their names.
        let before = change.list;
        let change = edit(&mut store, add(&[id[3], MediaId(999)], false));
        assert_eq!(change.from, Some(before.summary.id));
        assert_eq!(songs(&change.list), [id[0], id[1], id[4], id[3], id[2]]);
        assert_eq!(change.queued, [id[4], id[3]]);
        for entry in &change.list.entries {
            assert_eq!(before.entry(entry.id).unwrap().media, entry.media);
        }
        let change = edit(
            &mut store,
            QueueEdit::Move {
                media: id[2],
                before: Some(id[0]),
            },
        );
        assert_eq!(songs(&change.list), [id[2], id[0], id[1], id[4], id[3]]);
        let change = edit(&mut store, QueueEdit::Remove(id[4]));
        assert_eq!(songs(&change.list), [id[2], id[0], id[1], id[3]]);
        assert_eq!(change.queued, [id[3]]);
        let change = edit(&mut store, QueueEdit::Clear);
        assert_eq!(songs(&change.list), [id[1]]);
        assert!(change.queued.is_empty() && change.added.is_none());
        assert_eq!(store.list(user).unwrap().unwrap().entries.len(), 4);
        // An older program reads the session without the new field.
        assert!(
            !serde_json::to_string(&store.session().unwrap())
                .unwrap()
                .contains("queued")
        );
    }

    #[test]
    fn a_queue_goes_on_without_the_song_or_the_list_it_was_made_from() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, user, entries) = numbered(dir.path(), 4);
        let id: Vec<_> = entries.iter().map(|e| e.media).collect();
        let next = |store: &Store, change: &QueueChange| {
            let cursor = store.session().unwrap().cursor.unwrap();
            assert!(!cursor.attached);
            let entry = cursor.neighbor(&change.list, true, false).unwrap();
            change.list.entry(entry).unwrap().media
        };
        // Taken out while it plays from a saved list.
        play(&store, user, &entries[1]);
        let change = edit(&mut store, QueueEdit::Remove(id[1]));
        assert_eq!(songs(&change.list), [id[0], id[2], id[3]]);
        assert_eq!(next(&store, &change), id[2]);
        let change = edit(&mut store, add(&[id[3]], true));
        assert_eq!(songs(&change.list), [id[0], id[3], id[2]]);
        assert_eq!(next(&store, &change), id[3]);
        let change = edit(&mut store, add(&[id[0]], false));
        assert_eq!(songs(&change.list), [id[3], id[0], id[2]]);
        assert_eq!(next(&store, &change), id[3]);

        // The list it plays from is deleted.
        store.mutate(Mutation::Create("Other".into())).unwrap();
        play(&store, user, &entries[2]);
        store.mutate(Mutation::Delete(user)).unwrap();
        let change = edit(&mut store, add(&[id[1]], false));
        assert_eq!(change.from, None);
        assert_eq!(songs(&change.list), [id[1]]);
        assert_eq!(next(&store, &change), id[1]);
    }

    #[test]
    fn songs_queued_before_anything_has_played_wait_in_their_order() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, _, entries) = numbered(dir.path(), 3);
        let id: Vec<_> = entries.iter().map(|e| e.media).collect();
        let change = edit(&mut store, add(&[id[0]], false));
        assert_eq!((change.from, songs(&change.list)), (None, vec![id[0]]));
        assert_eq!(change.added, Some(change.list.entries[0].id));
        let ready = store.session().unwrap();
        assert_eq!(ready.cursor.unwrap().entry.media, id[0]);
        assert!(ready.queued.is_empty());
        let second = edit(&mut store, add(&[id[1]], false));
        assert_eq!(second.from, Some(change.list.summary.id));
        assert_eq!(second.queued, [id[1]]);
        let change = edit(&mut store, add(&[id[2]], true));
        assert_eq!(songs(&change.list), [id[0], id[2], id[1]]);
        assert_eq!(change.queued, [id[2], id[1]]);
        // Nothing to add is no reason to change anything.
        let change = edit(&mut store, add(&[MediaId(999)], true));
        assert_eq!(songs(&change.list), [id[0], id[2], id[1]]);
        assert_eq!(change.added, None);
    }

    #[test]
    fn the_now_playing_list_cannot_be_renamed_deleted_or_reordered() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let user = store.summaries().unwrap()[0].id;
        store
            .mutate(Mutation::Add(user, vec![dir.path().join("a.ac4")]))
            .unwrap();
        let media = store.list(user).unwrap().unwrap().entries[0].media;
        let QueueStart { list: now, .. } = store
            .mutate(Mutation::PlayNow {
                media: vec![media],
                start: 0,
            })
            .unwrap()
            .play
            .unwrap();
        assert!(store.mutate(Mutation::Rename(now, "x".into())).is_err());
        assert!(store.mutate(Mutation::Delete(now)).is_err());
        // The user's lists are ordered without it.
        store.mutate(Mutation::OrderPlaylists(vec![user])).unwrap();
        // Deleting the last user list still leaves a user list to add to.
        store.mutate(Mutation::Delete(user)).unwrap();
        let summaries = store.summaries().unwrap();
        assert_eq!(summaries.len(), 2);
        assert!(summaries[0].now_playing && !summaries[1].now_playing);
    }

    #[test]
    fn the_catalog_lists_probed_rows_with_a_supported_stream() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let user = store.summaries().unwrap()[0].id;
        let files: Vec<_> = ["a.m4a", "b.m4a", "c.m4a"]
            .iter()
            .map(|n| dir.path().join(n))
            .collect();
        store.mutate(Mutation::Add(user, files)).unwrap();
        let entries = store.list(user).unwrap().unwrap().entries.clone();
        let format = crate::media::format::Format::new(
            crate::media::MediaCodec::Ac4,
            crate::media::format::Container::Mp4,
        );
        for (entry, format) in entries.iter().zip([Some(format), None]) {
            upsert_probe(
                &store.connection,
                entry.media,
                "{}",
                &MediaInfo {
                    tags: crate::media::tags::Tags {
                        title: Some("Song".into()),
                        ..Default::default()
                    },
                    format,
                    cover: None,
                },
            )
            .unwrap();
        }
        // One supported, one unsupported and one not yet probed.
        let (rows, roots) = store.catalog_rows(&HashMap::new()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].media, entries[0].media);
        assert_eq!(rows[0].info.tags.title.as_deref(), Some("Song"));
        assert!(roots.is_empty());
    }

    /// A library of `names` in one playlist, each probed with an AC-4 format,
    /// the title "Song" and the content ID given beside it.
    fn identified(dir: &Path, files: &[(&str, &str)]) -> (Store, PlaylistId, Vec<Entry>) {
        let mut store = Store::open(&dir.join("db")).unwrap();
        let list = store.summaries().unwrap()[0].id;
        let paths: Vec<_> = files.iter().map(|(name, _)| dir.join(name)).collect();
        for path in &paths {
            std::fs::write(path, b"audio").unwrap();
        }
        store.mutate(Mutation::Add(list, paths)).unwrap();
        let entries = store.list(list).unwrap().unwrap().entries.clone();
        for (entry, (_, id)) in entries.iter().zip(files) {
            identify(&store, entry.media, id);
        }
        (store, list, entries)
    }

    fn identify(store: &Store, media: MediaId, id: &str) {
        let format = crate::media::format::Format::new(
            crate::media::MediaCodec::Ac4,
            crate::media::format::Container::Mp4,
        );
        upsert_probe(
            &store.connection,
            media,
            "{}",
            &MediaInfo {
                tags: crate::media::tags::Tags {
                    title: Some("Song".into()),
                    album: Some("Album".into()),
                    ..Default::default()
                },
                format: Some(format),
                cover: None,
            },
        )
        .unwrap();
        store
            .connection
            .execute(
                "UPDATE media SET content_id=?1 WHERE id=?2",
                params![id, media.0],
            )
            .unwrap();
    }

    fn catalog(store: &Store) -> super::super::catalog::Catalog {
        let (rows, roots) = store.catalog_rows(&HashMap::new()).unwrap();
        let (edits, favourites) = store.edits_and_favourites().unwrap();
        super::super::catalog::build_with(&rows, &roots, &edits, &favourites)
    }

    fn title_of(store: &Store, path: &str) -> String {
        let catalog = catalog(store);
        catalog
            .songs
            .iter()
            .find(|s| s.file.path.ends_with(path))
            .map(|song| song.title.clone())
            .unwrap()
    }

    #[test]
    fn add_to_playlist_preserves_order_and_rolls_back_a_failed_new_list_move() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, from, entries) =
            identified(dir.path(), &[("one.m4a", "a"), ("two.m4a", "b")]);
        let media = vec![entries[1].media, entries[0].media];
        store
            .mutate(Mutation::AddMedia {
                to: Destination::New("Compare".into()),
                media: media.clone(),
                move_from: None,
            })
            .unwrap();
        let id = store.summaries().unwrap()[1].id;
        store
            .mutate(Mutation::AddMedia {
                to: Destination::List(id),
                media: media.clone(),
                move_from: None,
            })
            .unwrap();
        assert_eq!(
            store
                .list(id)
                .unwrap()
                .unwrap()
                .entries
                .iter()
                .map(|e| e.media)
                .collect::<Vec<_>>(),
            media
        );
        assert!(
            store
                .mutate(Mutation::AddMedia {
                    to: Destination::New("invalid".into()),
                    media: vec![entries[0].media, MediaId(-1)],
                    move_from: Some(from)
                })
                .is_err()
        );
        assert_eq!(store.summaries().unwrap().len(), 2);
        assert_eq!(store.list(from).unwrap().unwrap().entries.len(), 2);
        store
            .mutate(Mutation::AddMedia {
                to: Destination::New("Moved".into()),
                media,
                move_from: Some(from),
            })
            .unwrap();
        assert!(store.list(from).unwrap().unwrap().entries.is_empty());
        assert_eq!(store.summaries().unwrap()[2].count, 2);
    }

    #[test]
    fn library_removal_excludes_only_one_path_until_explicitly_added_again() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, entries) = identified(
            dir.path(),
            &[("a.m4a", "one"), ("b.m4a", "one"), ("c.m4a", "two")],
        );
        let target = catalog(&store)
            .track(entries[1].media)
            .unwrap()
            .file
            .clone();
        let path = target.path.clone();
        let mut stale = target.clone();
        stale.media = entries[0].media;
        assert!(store.exclude_files(&[target.clone(), stale]).is_err());
        assert_eq!(catalog(&store).songs.len(), 3);
        store.exclude_files(std::slice::from_ref(&target)).unwrap();
        drop(store);
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"audio");
        assert_eq!(store.list(list).unwrap().unwrap().entries.len(), 3);
        let after = catalog(&store);
        assert!(after.song_for(target.media).is_none());
        assert_eq!(after.songs.len(), 2);
        assert!(after.song_for(entries[0].media).is_some());
        let restored = store.mutate(Mutation::Add(list, vec![path])).unwrap();
        assert!(restored.restored);
        assert_eq!(catalog(&store).songs.len(), 3);
        assert_eq!(store.list(list).unwrap().unwrap().entries.len(), 3);
    }

    #[test]
    fn trash_checks_the_displayed_file_and_rolls_back_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, entries) = identified(
            dir.path(),
            &[("a.m4a", "one"), ("b.m4a", "one"), ("c.m4a", "two")],
        );
        let target = &entries[1];
        let path = target.source.path();
        let stamp = probe::stamp_json(FileStamp::of(path).unwrap());
        store
            .connection
            .execute(
                "UPDATE media_probe SET stamp=?1 WHERE media_id=?2",
                params![stamp, target.media.0],
            )
            .unwrap();
        let file = catalog(&store)
            .track(entries[1].media)
            .unwrap()
            .file
            .clone();
        assert_eq!(file.media, target.media);
        let all = entries.iter().map(|e| e.media).collect();
        store
            .mutate(Mutation::PlayNow {
                media: all,
                start: 1,
            })
            .unwrap();
        let trash = || Mutation::TrashFile(file.clone());
        let mut stale = file.clone();
        stale.path = entries[0].source.path().to_owned();
        assert!(
            store
                .mutate_with_trash(Mutation::TrashFile(stale), |_| panic!("stale path"))
                .is_err()
        );
        assert!(
            store
                .mutate_with_trash(trash(), |p| {
                    assert_eq!(p, path);
                    Err("trash unavailable".into())
                })
                .is_err()
        );
        assert!(store.summaries().unwrap().iter().all(|p| p.count == 3));
        assert!(catalog(&store).song_for(target.media).is_some());
        let original = dir.path().join("original");
        std::fs::rename(path, &original).unwrap();
        std::fs::write(path, b"new audio").unwrap();
        assert!(
            store
                .mutate_with_trash(trash(), |_| panic!("replaced source"))
                .is_err()
        );
        assert_eq!(std::fs::read(path).unwrap(), b"new audio");
        std::fs::remove_file(path).unwrap();
        std::fs::rename(&original, path).unwrap();
        let bin = dir.path().join("test-trash");
        store
            .mutate_with_trash(trash(), |p| Ok(std::fs::rename(p, &bin)?))
            .unwrap();
        assert_eq!(std::fs::read(bin).unwrap(), b"audio");
        assert!(store.summaries().unwrap().iter().all(|p| p.count == 2));
        assert!(
            store
                .list(list)
                .unwrap()
                .unwrap()
                .entry(target.id)
                .is_none()
        );
        assert!(catalog(&store).song_for(target.media).is_none());
        assert!(entries[0].source.path().is_file());
        assert!(entries[2].source.path().is_file());
    }

    #[test]
    fn an_edit_is_kept_by_content_and_never_touches_the_audio_file() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, list, entries) =
            identified(dir.path(), &[("a.m4a", "c1-aaa"), ("b.m4a", "c1-bbb")]);
        let file = dir.path().join("a.m4a");
        let before = std::fs::metadata(&file).unwrap();
        store
            .mutate(Mutation::EditMetadata {
                content_ids: vec!["c1-aaa".into()],
                patch: super::super::overrides::TrackMetadataPatch {
                    title: Some("Corrected".into()),
                    year: Some(Some(2001)),
                    ..Default::default()
                },
            })
            .unwrap();
        let after = std::fs::metadata(&file).unwrap();
        assert_eq!(before.len(), after.len());
        assert_eq!(before.modified().unwrap(), after.modified().unwrap());
        assert_eq!(title_of(&store, "a.m4a"), "Corrected");
        // A different stream is a different song, even with the same tags.
        assert_eq!(title_of(&store, "b.m4a"), "Song");

        // The file leaves the library entirely and comes back elsewhere.
        store
            .mutate(Mutation::Remove(list, vec![entries[0].id]))
            .unwrap();
        store
            .connection
            .execute("DELETE FROM media WHERE id=?1", [entries[0].media.0])
            .unwrap();
        let moved = dir.path().join("moved.m4a");
        std::fs::rename(&file, &moved).unwrap();
        store.mutate(Mutation::Add(list, vec![moved])).unwrap();
        let back = store
            .list(list)
            .unwrap()
            .unwrap()
            .entries
            .last()
            .unwrap()
            .media;
        identify(&store, back, "c1-aaa");
        assert_eq!(title_of(&store, "moved.m4a"), "Corrected");

        // Reverting one field leaves the other; reverting all removes the record.
        store
            .mutate(Mutation::EditMetadata {
                content_ids: vec!["c1-aaa".into()],
                patch: super::super::overrides::TrackMetadataPatch {
                    title: Some(String::new()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(title_of(&store, "moved.m4a"), "Song");
        assert_eq!(catalog(&store).albums[0].year, Some(2001));
        store
            .mutate(Mutation::RevertMetadata(vec!["c1-aaa".into()]))
            .unwrap();
        assert!(store.edits_and_favourites().unwrap().0.is_empty());
    }

    #[test]
    fn unfavouriting_an_album_removes_every_group_any_of_its_songs_is_in() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, ..) = identified(dir.path(), &[("a.m4a", "c1-a"), ("b.m4a", "c1-b")]);
        let album = |ids: &[&str], on| Mutation::FavouriteAlbum {
            content_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            on,
        };
        // Added when it had three songs, one of them missing today.
        store
            .mutate(album(&["c1-a", "c1-b", "c1-gone"], true))
            .unwrap();
        store.mutate(album(&["c1-other", "c1-b"], true)).unwrap();
        store.mutate(album(&["c1-separate"], true)).unwrap();
        assert!(catalog(&store).albums[0].favourite);
        // Unfavourited from the two songs on screen.
        store.mutate(album(&["c1-a", "c1-b"], false)).unwrap();
        let (_, favourites) = store.edits_and_favourites().unwrap();
        assert_eq!(
            favourites.album_members,
            HashSet::from(["c1-separate".to_owned()])
        );
        assert!(!favourites.has_album(["c1-gone"]));
        assert!(!catalog(&store).albums[0].favourite);
    }

    #[test]
    fn song_and_artist_favourites_follow_content_and_name() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, ..) = identified(dir.path(), &[("a.m4a", "c1-a"), ("b.m4a", "c1-b")]);
        for _ in 0..2 {
            // Favouriting twice is not an error.
            store
                .mutate(Mutation::FavouriteSongs {
                    content_ids: vec!["c1-a".into()],
                    on: true,
                })
                .unwrap();
        }
        store
            .mutate(Mutation::FavouriteArtist {
                name: "Someone".into(),
                on: true,
            })
            .unwrap();
        // Same title and album, but the bookmark belongs to one stream.
        let catalog = catalog(&store);
        assert_eq!(catalog.songs.len(), 2);
        assert!(catalog.songs[0].favourite);
        assert!(!catalog.songs[1].favourite);
        assert_eq!(
            store.edits_and_favourites().unwrap().1.tracks,
            HashSet::from(["c1-a".to_owned()])
        );
        let (_, favourites) = store.edits_and_favourites().unwrap();
        assert!(favourites.artists.contains("someone"));
        store
            .connection
            .execute(
                "INSERT INTO favorite_artists(name,added_at) VALUES('Björk',1),('BJÖRK',2)",
                [],
            )
            .unwrap();
        store
            .mutate(Mutation::FavouriteArtist {
                name: "björk".into(),
                on: false,
            })
            .unwrap();
        assert_eq!(
            store.edits_and_favourites().unwrap().1.artists,
            HashSet::from(["someone".to_owned()])
        );
        store
            .mutate(Mutation::FavouriteSongs {
                content_ids: vec!["c1-a".into()],
                on: false,
            })
            .unwrap();
        assert!(store.edits_and_favourites().unwrap().1.tracks.is_empty());
    }
}
