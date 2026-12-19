use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};

use super::probe::{self, Identified, Job, Known, MediaInfo, Probed};
use super::{Mutation, schema};
use crate::model::SelectedSource;
use crate::playlist::{
    Entry, EntryId, MediaId, PlaybackMode, PlaylistId, PlaylistSnapshot, PlaylistSummary,
    SavedBrowse, SessionState, decode_path, encode_path,
};

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub(super) struct Store {
    connection: Connection,
    pub(super) v1_backup: Option<PathBuf>,
}
pub(super) struct Change {
    pub view: Option<PlaylistId>,
    pub message: String,
    pub media_error: Option<(MediaId, Option<String>)>,
    /// Only the entries added or relocated by this transaction.
    pub probes: Vec<Job>,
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
            "SELECT m.id,p.probe_version,p.stamp,p.cover_key,m.path,m.content_id
             FROM media m LEFT JOIN media_probe p ON p.media_id=m.id
             ORDER BY m.id IN (SELECT media_id FROM entries WHERE playlist_id IN (?1,?2)) DESC, m.id",
        )?;
        let rows = query.query_map(watched.map(|id| id.map(|id| id.0)), |row| {
            Ok((media_with_probe(row)?, row.get::<_, Vec<u8>>(4)?))
        })?;
        rows.map(|row| {
            let ((media, known, content_id), path) = row?;
            Ok(Job {
                media,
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
                if old.is_some_and(|old| !probe::same_file(&old, &result.stamp)) {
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
    /// probe of the file queues it again. Returns the rows that got an ID.
    pub fn save_identified(&mut self, batch: Vec<Identified>) -> Result<Vec<(MediaId, String)>> {
        let tx = self.connection.transaction()?;
        let mut saved = Vec::new();
        {
            let mut current = tx.prepare(
                "SELECT m.path,p.stamp FROM media m JOIN media_probe p ON p.media_id=m.id
                 WHERE m.id=?1",
            )?;
            let mut store = tx.prepare("UPDATE media SET content_id=?1 WHERE id=?2")?;
            for found in batch {
                let Some((path, stamp)) = current
                    .query_row([found.media.0], |r| {
                        Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))
                    })
                    .optional()?
                else {
                    continue;
                };
                if path != encode_path(&found.path) || !probe::stamp_matches(&stamp, &found.stamp) {
                    continue;
                }
                store.execute(params![found.content_id, found.media.0])?;
                saved.push((found.media, found.content_id));
            }
        }
        tx.commit()?;
        Ok(saved)
    }

    pub fn summaries(&self) -> Result<Vec<PlaylistSummary>> {
        let mut query = self.connection.prepare("SELECT p.id,p.name,p.mode,(SELECT count(*) FROM entries e WHERE e.playlist_id=p.id) FROM playlists p ORDER BY p.position,p.id")?;
        let rows = query.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (id, name, mode, count) = row?;
            Ok(PlaylistSummary {
                id: PlaylistId(id),
                name,
                count: usize::try_from(count)?,
                mode: serde_json::from_str(&mode)?,
            })
        })
        .collect()
    }
    pub fn list(&self, id: PlaylistId) -> Result<Option<Arc<PlaylistSnapshot>>> {
        read_list(&self.connection, id)
    }
    pub fn session(&self) -> Result<SessionState> {
        self.connection
            .query_row("SELECT state FROM session WHERE id=1", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .map_or_else(
                || Ok(SessionState::default()),
                |s| Ok(serde_json::from_str(&s)?),
            )
    }
    pub fn save_session(&self, state: &SessionState) -> Result<()> {
        let mut state = state.clone();
        if let Some(cursor) = &mut state.cursor {
            let membership = self
                .connection
                .query_row(
                    "SELECT playlist_id FROM entries WHERE id=?1",
                    [cursor.entry.id.0],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .map(PlaylistId);
            // A UI checkpoint may have been queued before the UI received a
            // deletion acknowledgment. Keep the cursor repaired by that transaction.
            if membership != cursor.playlist || !cursor.attached {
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
    #[allow(
        clippy::too_many_lines,
        reason = "each command shares one transaction with the repaired playback cursor"
    )]
    pub fn mutate(&mut self, mutation: Mutation) -> Result<Change> {
        if let Mutation::MediaError(id, error) = mutation {
            self.connection.execute(
                "UPDATE media SET error=?1 WHERE id=?2",
                params![error, id.0],
            )?;
            return Ok(Change {
                view: None,
                message: String::new(),
                media_error: Some((id, error)),
                probes: Vec::new(),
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
        let message = match mutation {
            Mutation::Create(name) => {
                let name = checked_name(&name)?;
                tx.execute("INSERT INTO playlists(name,position) VALUES(?1,(SELECT COALESCE(max(position),-1)+1 FROM playlists))", [name])?;
                view = Some(PlaylistId(tx.last_insert_rowid()));
                "Playlist created".into()
            }
            Mutation::Rename(id, name) => {
                tx.execute(
                    "UPDATE playlists SET name=?1 WHERE id=?2",
                    params![checked_name(&name)?, id.0],
                )?;
                "Playlist renamed".into()
            }
            Mutation::Delete(id) => {
                tx.execute("DELETE FROM playlists WHERE id=?1", [id.0])?;
                tx.execute("INSERT INTO playlists(name,position) SELECT 'Default',0 WHERE NOT EXISTS(SELECT 1 FROM playlists)", [])?;
                "Playlist deleted; media files were kept".into()
            }
            Mutation::OrderPlaylists(order) => {
                let existing = tx
                    .prepare("SELECT id FROM playlists ORDER BY position,id")?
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
                    media_insert.execute(params![encoded, source.display_name()])?;
                    let (media, known, content_id) =
                        media_id.query_row([encoded], media_with_probe)?;
                    if insert.execute(params![id.0, media.0, next])? == 0 {
                        duplicates += 1;
                    } else {
                        probes.push(Job {
                            media,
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
                if tx.execute(
                    // The file at the new path is not known to be the same
                    // content until its ID has been computed again.
                    "UPDATE media SET path=?1,name=?2,error=NULL,content_id=NULL WHERE id=?3",
                    params![key, source.display_name(), id.0],
                )? != 0
                {
                    // Equal size and mtime say nothing across different paths.
                    // Invalidate before the new snapshot or a possible restart.
                    tx.execute("DELETE FROM media_probe WHERE media_id=?1", [id.0])?;
                    probes.push(Job {
                        media: id,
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
        };
        if let Some(cursor) = &mut session.cursor {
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
            }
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
        tx.commit()?;
        Ok(Change {
            view,
            message,
            media_error: None,
            probes,
        })
    }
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

fn read_list(connection: &Connection, id: PlaylistId) -> Result<Option<Arc<PlaylistSnapshot>>> {
    let row = connection
        .query_row(
            "SELECT name,mode,browse FROM playlists WHERE id=?1",
            [id.0],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((name, mode, browse)) = row else {
        return Ok(None);
    };
    let mut query = connection.prepare(
        "SELECT e.id,m.id,m.path,m.error,p.tags,p.format,p.cover_key
         FROM entries e JOIN media m ON e.media_id=m.id
         LEFT JOIN media_probe p ON p.media_id=m.id
         WHERE e.playlist_id=?1 ORDER BY e.position,e.id",
    )?;
    let rows = query.query_map([id.0], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Vec<u8>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
        ))
    })?;
    let entries: Vec<Entry> = rows
        .map(|row| {
            let (entry, media, path, error, tags, format, cover) = row?;
            let source = stored_source(path)?;
            Ok(Entry {
                id: EntryId(entry),
                media: MediaId(media),
                source,
                error,
                info: tags.map(|tags| Arc::new(stored_info(&tags, format.as_deref(), cover))),
            })
        })
        .collect::<Result<_>>()?;
    Ok(Some(Arc::new(PlaylistSnapshot::new(
        PlaylistSummary {
            id,
            name,
            mode: serde_json::from_str(&mode)?,
            count: entries.len(),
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
        let media = store.list(list).unwrap().unwrap().entries[0].media;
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
        assert!(
            store
                .save_identified(vec![identified(&first, "c1-a")])
                .unwrap()
                .is_empty()
        );
        store
            .save_probes(vec![probe(&first)], [None, None])
            .unwrap();
        assert_eq!(
            store
                .save_identified(vec![identified(&first, "c1-a")])
                .unwrap()
                .len(),
            1
        );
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
        store
            .save_probes(vec![probe(&second)], [None, None])
            .unwrap();
        assert_eq!(content_id(&store), None);
        assert!(
            store
                .save_identified(vec![identified(&first, "c1-a")])
                .unwrap()
                .is_empty()
        );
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
    }
}
