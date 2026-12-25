//! The `library.sqlite3` schema and its upgrades.
//!
//! A new library is created by running every version's script in order, so a
//! fresh database and an upgraded one end with the same schema, byte for byte
//! in `sqlite_master`. An upgrade first copies the whole database, committed WAL
//! frames included, through the SQLite backup API, verifies the copy, and only
//! then changes the schema, in one transaction (`docs/PLAYLISTS.md`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, backup::Backup};

use super::store::Result;

/// `MAC4` in ASCII.
pub(super) const APPLICATION_ID: u32 = 0x4d41_4334;
/// The version this build writes. Anything newer is refused untouched.
pub(super) const VERSION: u32 = 2;

/// Version 1: playlists, media, entries, the session and the key/value
/// metadata (managed-folder indexes, loudness results, the platform).
/// Keep the original indentation inside the statements. SQLite stores it
/// verbatim in `sqlite_master.sql`.
const V1: &str = r#"
                CREATE TABLE playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
                    position INTEGER NOT NULL, mode TEXT NOT NULL DEFAULT '"Sequential"', browse TEXT NOT NULL DEFAULT '{}');
                CREATE TABLE media (id INTEGER PRIMARY KEY AUTOINCREMENT, path BLOB NOT NULL UNIQUE,
                    name TEXT NOT NULL, error TEXT);
                CREATE TABLE entries (id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    media_id INTEGER NOT NULL REFERENCES media(id), position INTEGER NOT NULL,
                    UNIQUE(playlist_id, media_id));
                CREATE INDEX entries_order ON entries(playlist_id, position, id);
                CREATE INDEX entries_media ON entries(media_id);
                CREATE TABLE session (id INTEGER PRIMARY KEY CHECK(id=1), state TEXT NOT NULL);
                CREATE TABLE metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
"#;

/// Version 2 adds the library: folders to scan, a content identity per media
/// row, the rebuildable probe cache, and the user's edits and favourites,
/// which are keyed by content identity and deliberately have no foreign key
/// to `media`, so they outlive a file that is moved away and come back with
/// it. Nothing here fills a row; the scanner does that later, and a v2
/// library with these tables empty is a valid state.
const V2: &str = "
CREATE TABLE library_roots (id INTEGER PRIMARY KEY AUTOINCREMENT, path BLOB NOT NULL UNIQUE,
    position INTEGER NOT NULL);
ALTER TABLE media ADD COLUMN content_id TEXT;
ALTER TABLE media ADD COLUMN root_id INTEGER REFERENCES library_roots(id) ON DELETE SET NULL;
CREATE INDEX media_content ON media(content_id);
CREATE INDEX media_root ON media(root_id);
CREATE TABLE media_probe (media_id INTEGER PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE,
    probe_version INTEGER NOT NULL, stamp TEXT NOT NULL, tags TEXT NOT NULL, format TEXT NOT NULL,
    cover_key TEXT);
CREATE TABLE track_overrides (content_id TEXT PRIMARY KEY, fields TEXT NOT NULL,
    updated_at INTEGER NOT NULL);
CREATE TABLE favorite_tracks (content_id TEXT PRIMARY KEY, added_at INTEGER NOT NULL);
CREATE TABLE favorite_album_groups (group_id INTEGER NOT NULL, content_id TEXT NOT NULL,
    PRIMARY KEY (group_id, content_id));
CREATE TABLE favorite_artists (name TEXT PRIMARY KEY, added_at INTEGER NOT NULL);
ALTER TABLE playlists ADD COLUMN kind TEXT NOT NULL DEFAULT 'user'
    CHECK (kind IN ('user', 'now-playing'));
";

/// Creates the current schema in an empty database, in one transaction.
pub(super) fn create(connection: &mut Connection) -> Result<()> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(V1)?;
    tx.execute_batch(V2)?;
    tx.execute(
        "INSERT INTO playlists(name,position) VALUES ('Default',0)",
        [],
    )?;
    tx.execute(
        "INSERT INTO metadata(key,value) VALUES ('platform',?1)",
        [std::env::consts::OS],
    )?;
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    Ok(())
}

/// Upgrades a version 1 library that has already passed the platform and
/// integrity checks. Returns the backup's path.
///
/// A failed backup changes nothing. A failed upgrade rolls back and leaves the
/// version 1 database as it was, beside a verified backup. Either way the
/// caller reports the error and does not start a new library.
pub(super) fn upgrade_from_v1(connection: &mut Connection, database: &Path) -> Result<PathBuf> {
    let (number, backup) = back_up(connection, database).map_err(|error| {
        format!("Could not back up the library before upgrading it; nothing was changed: {error}")
    })?;
    migrate_v1_to_v2(connection, number).map_err(|error| {
        format!(
            "Library upgrade failed; the version 1 database is unchanged and a backup is at {}: {error}",
            backup.display()
        )
    })?;
    Ok(backup)
}

fn migrate_v1_to_v2(connection: &mut Connection, backup_number: u16) -> Result<()> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // The data-directory lock keeps other writers out; this only guards
    // against upgrading twice if that ever stopped being true.
    let version: u32 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != 1 {
        return Err(format!("Expected a version 1 library, found version {version}").into());
    }
    tx.execute_batch(V2)?;
    // Commit the choice with the upgrade. A retry can reuse a gap in the
    // numbering, and the whole data directory can move after the upgrade.
    tx.execute(
        "INSERT INTO metadata(key,value) VALUES ('v1-backup-number',?1)",
        [backup_number],
    )?;
    tx.pragma_update(None, "user_version", 2)?;
    tx.commit()?;
    Ok(())
}

const BACKUP_NUMBERS: std::ops::RangeInclusive<u16> = 1..=1000;

fn backup_path(database: &Path, number: u16) -> PathBuf {
    if number == 1 {
        sibling(database, ".v1-backup")
    } else {
        sibling(database, &format!(".v1-backup.{number}"))
    }
}

/// Never infer a replacement from other copies if this one was removed.
pub(super) fn recorded_backup(connection: &Connection, database: &Path) -> Result<Option<PathBuf>> {
    let value: Option<String> = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='v1-backup-number'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(value
        .and_then(|s| s.parse().ok())
        .filter(|n| BACKUP_NUMBERS.contains(n))
        .map(|n| backup_path(database, n))
        .filter(|path| path.is_file()))
}

/// Copies the database beside itself as `<name>.v1-backup`, or
/// `<name>.v1-backup.2`, `.3`, … when an earlier backup is already there: an
/// earlier backup may be the only copy of an older state, so it is never
/// overwritten. The copy is a self-contained rollback-journal database, synced
/// and checked before it takes its final name.
fn back_up(source: &Connection, database: &Path) -> Result<(u16, PathBuf)> {
    let partial = sibling(database, ".v1-backup.partial");
    // Only an interrupted earlier attempt leaves this behind.
    match fs::remove_file(&partial) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let mut partial = tempfile::TempPath::try_from_path(partial)?;
    {
        let mut copy = Connection::open(&partial)?;
        Backup::new(source, &mut copy)?.run_to_completion(256, Duration::ZERO, None)?;
        // The copied header says WAL. A backup is one file that can be moved
        // or copied on its own, so turn it back into a rollback journal.
        let mode: String = copy.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
        if !mode.eq_ignore_ascii_case("delete") {
            return Err(format!("The backup stayed in {mode} journal mode").into());
        }
        copy.close().map_err(|(_, error)| error)?;
    }
    // Windows requires write access to flush a file. Reopen the completed
    // copy without creating or truncating it.
    fs::File::options().write(true).open(&partial)?.sync_all()?;
    verify_backup(&partial)?;
    for number in BACKUP_NUMBERS {
        let target = backup_path(database, number);
        match partial.persist_noclobber(&target) {
            Ok(()) => {
                #[cfg(unix)]
                if let Some(parent) = target.parent() {
                    fs::File::open(parent)?.sync_all()?;
                }
                return Ok((number, target));
            }
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                partial = error.path;
            }
            Err(error) => return Err(error.error.into()),
        }
    }
    Err("No free backup name".into())
}

fn verify_backup(path: &Path) -> Result<()> {
    let copy = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let check: String = copy.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    let version: u32 = copy.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let application: u32 = copy.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if check != "ok" || version != 1 || (application != 0 && application != APPLICATION_ID) {
        return Err(format!(
            "The backup did not verify (check {check}, version {version}, application {application:#x})"
        )
        .into());
    }
    Ok(())
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::store::Store;
    use super::*;
    use crate::model::SelectedSource;
    use crate::playlist::{
        Entry, EntryId, MediaId, PlaybackCursor, PlaybackMode, PlaylistId, SessionState,
        encode_path,
    };
    use rusqlite::params;

    /// Builds a version 1 library the way version 1 of the program did, with
    /// two lists, an error, a resume cursor, loudness results and a folder
    /// index, and keeps a connection open so the last rows stay in the WAL:
    /// the backup has to carry committed frames that were never checkpointed.
    pub(crate) fn v1_fixture(path: &Path) -> Connection {
        let connection = Connection::open(path).unwrap();
        // Frozen from d878f1b's Store::open. Keep this independent of
        // the current creation script, including the old application ID.
        connection
            .execute_batch(
                r#"BEGIN IMMEDIATE;
                CREATE TABLE playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
                    position INTEGER NOT NULL, mode TEXT NOT NULL DEFAULT '"Sequential"', browse TEXT NOT NULL DEFAULT '{}');
                CREATE TABLE media (id INTEGER PRIMARY KEY AUTOINCREMENT, path BLOB NOT NULL UNIQUE,
                    name TEXT NOT NULL, error TEXT);
                CREATE TABLE entries (id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    media_id INTEGER NOT NULL REFERENCES media(id), position INTEGER NOT NULL,
                    UNIQUE(playlist_id, media_id));
                CREATE INDEX entries_order ON entries(playlist_id, position, id);
                CREATE INDEX entries_media ON entries(media_id);
                CREATE TABLE session (id INTEGER PRIMARY KEY CHECK(id=1), state TEXT NOT NULL);
                CREATE TABLE metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                INSERT INTO playlists(name,position) VALUES ('Default',0);
                PRAGMA application_id=1296122676;
                PRAGMA user_version=1;
                COMMIT;"#,
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO metadata(key,value) VALUES ('platform',?1)",
                [std::env::consts::OS],
            )
            .unwrap();
        connection
            .execute_batch(
                "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO playlists(name,position,mode,browse) VALUES ('对比',1,?1,?2)",
                [
                    serde_json::to_string(&PlaybackMode::RepeatOne).unwrap(),
                    r#"{"focus":3,"scroll_entry":3,"scroll_offset":12.5}"#.to_owned(),
                ],
            )
            .unwrap();
        let folder = path.parent().unwrap();
        let media = ["1.ac4", "2.ec3", "3.caf"].map(|name| folder.join(name));
        for (index, file) in media.iter().enumerate() {
            connection
                .execute(
                    "INSERT INTO media(path,name,error) VALUES (?1,?2,?3)",
                    params![
                        encode_path(file),
                        file.file_name().unwrap().to_string_lossy(),
                        (index == 1).then_some("File not found"),
                    ],
                )
                .unwrap();
        }
        connection
            .execute_batch(
                "INSERT INTO entries(playlist_id,media_id,position) VALUES (1,1,0),(1,2,1),(2,3,0),(2,1,1);
                 INSERT INTO metadata(key,value) VALUES
                     ('track-loudness-v1/abc','{\"integrated\":-17.5,\"peak\":0.8}'),
                     ('sofa-index-v1','[]');",
            )
            .unwrap();
        // Resume from the first entry of the second list, 2 s in.
        let entry = Entry {
            id: EntryId(3),
            media: MediaId(3),
            source: SelectedSource::from_path(media[2].clone()).unwrap(),
            error: None,
            info: None,
        };
        let session = SessionState {
            queued: Vec::new(),
            browse: Some(PlaylistId(2)),
            cursor: Some(PlaybackCursor::new(PlaylistId(2), entry)),
            frame: 96_000,
            sample_rate: 48_000,
            stamp: None,
        };
        connection
            .execute(
                "INSERT INTO session(id,state) VALUES (1,?1)",
                [serde_json::to_string(&session).unwrap()],
            )
            .unwrap();
        connection
    }

    /// Every version 1 row, column by column, in a stable order.
    fn v1_rows(connection: &Connection) -> Vec<String> {
        let tables = [
            ("playlists", "id,name,position,mode,browse"),
            ("media", "id,hex(path),name,error"),
            ("entries", "id,playlist_id,media_id,position"),
            ("session", "id,state"),
            ("metadata WHERE key <> 'v1-backup-number'", "key,value"),
        ];
        let mut rows = Vec::new();
        for (table, columns) in tables {
            let mut query = connection
                .prepare(&format!("SELECT {columns} FROM {table} ORDER BY 1"))
                .unwrap();
            let count = query.column_count();
            let found = query
                .query_map([], |row| {
                    (0..count)
                        .map(|i| {
                            row.get::<_, rusqlite::types::Value>(i)
                                .map(|v| format!("{v:?}"))
                        })
                        .collect::<std::result::Result<Vec<_>, _>>()
                })
                .unwrap()
                .map(|row| format!("{table}: {}", row.unwrap().join(" | ")));
            rows.extend(found);
        }
        rows
    }

    fn schema(path: &Path) -> Vec<(String, String, Option<String>)> {
        let connection = Connection::open(path).unwrap();
        let mut query = connection
            .prepare("SELECT type,name,sql FROM sqlite_master ORDER BY type,name")
            .unwrap();
        query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(std::result::Result::unwrap)
            .collect()
    }

    fn pragma(path: &Path, name: &str) -> u32 {
        Connection::open(path)
            .unwrap()
            .pragma_query_value(None, name, |row| row.get(0))
            .unwrap()
    }

    fn columns(path: &Path, table: &str) -> Vec<String> {
        let connection = Connection::open(path).unwrap();
        let mut query = connection
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap();
        query
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(std::result::Result::unwrap)
            .collect()
    }

    #[test]
    fn upgrade_keeps_every_version_1_row_and_leaves_a_verified_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let holder = v1_fixture(&path);
        assert!(
            fs::metadata(sibling(&path, "-wal")).unwrap().len() > 0,
            "the fixture's last rows must still be in the WAL"
        );
        let before = v1_rows(&holder);

        let store = Store::open(&path).unwrap();
        let summaries = store.summaries().unwrap();
        assert_eq!(
            summaries
                .iter()
                .map(|s| (s.name.as_str(), s.count))
                .collect::<Vec<_>>(),
            [("Default", 2), ("对比", 2)]
        );
        let session = store.session().unwrap();
        assert_eq!(session.frame, 96_000);
        let cursor = session.cursor.unwrap();
        assert_eq!(
            (cursor.playlist, cursor.entry.id),
            (Some(summaries[1].id), EntryId(3))
        );
        let list = store.list(summaries[1].id).unwrap().unwrap();
        assert_eq!(list.summary.mode, PlaybackMode::RepeatOne);
        assert_eq!(list.entries[0].source.display_name(), "3.caf");
        drop(store);
        drop(holder);

        assert_eq!(pragma(&path, "user_version"), 2);
        let upgraded = Connection::open(&path).unwrap();
        assert_eq!(v1_rows(&upgraded), before);
        let added: (i64, i64, i64) = upgraded
            .query_row(
                "SELECT count(content_id),count(root_id),
                        (SELECT count(*) FROM playlists WHERE kind<>'user') FROM media",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(added, (0, 0, 0));

        let backup = sibling(&path, ".v1-backup");
        let copy = Connection::open_with_flags(&backup, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(v1_rows(&copy), before);
        assert!(recorded_backup(&copy, &path).unwrap().is_none());
        let mode: String = copy
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "delete");
        drop(copy);
        assert_eq!(pragma(&backup, "user_version"), 1);
        assert!(!sibling(&path, ".v1-backup.partial").exists());
        assert!(!columns(&backup, "media").contains(&"content_id".to_owned()));
    }

    #[test]
    fn a_new_library_and_an_upgraded_one_have_the_same_schema() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = dir.path().join("fresh.sqlite3");
        let upgraded = dir.path().join("upgraded.sqlite3");
        drop(Store::open(&fresh).unwrap());
        drop(v1_fixture(&upgraded));
        drop(Store::open(&upgraded).unwrap());
        assert_eq!(schema(&fresh), schema(&upgraded));
        assert_eq!(pragma(&fresh, "user_version"), VERSION);
        assert_eq!(pragma(&fresh, "application_id"), APPLICATION_ID);
    }

    #[test]
    fn reopening_an_upgraded_library_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        drop(v1_fixture(&path));
        drop(Store::open(&path).unwrap());
        let first = schema(&path);
        drop(Store::open(&path).unwrap());
        assert_eq!(schema(&path), first);
        assert!(sibling(&path, ".v1-backup").exists());
        assert!(!sibling(&path, ".v1-backup.2").exists());
    }

    #[test]
    fn upgrading_again_identifies_the_copy_with_the_latest_v1_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let first = sibling(&path, ".v1-backup");
        let second = sibling(&path, ".v1-backup.2");
        drop(v1_fixture(&path));
        assert_eq!(Store::open(&path).unwrap().v1_backup.as_ref(), Some(&first));

        // Restore the first backup, edit the library in v1, and leave a
        // higher-numbered old copy. Neither the lowest nor highest is right.
        fs::copy(&first, &path).unwrap();
        fs::copy(&first, sibling(&path, ".v1-backup.3")).unwrap();
        let restored = Connection::open(&path).unwrap();
        restored
            .execute(
                "INSERT INTO playlists(name,position) VALUES ('Later',2)",
                [],
            )
            .unwrap();
        let expected = v1_rows(&restored);
        drop(restored);
        assert_eq!(
            Store::open(&path).unwrap().v1_backup.as_ref(),
            Some(&second)
        );
        assert_eq!(v1_rows(&Connection::open(&second).unwrap()), expected);
        assert_ne!(v1_rows(&Connection::open(&first).unwrap()), expected);

        // Reopening must use the recorded name, even after a directory move.
        let moved = dir.path().join("moved");
        fs::create_dir(&moved).unwrap();
        for file in [&path, &first, &second] {
            fs::rename(file, moved.join(file.file_name().unwrap())).unwrap();
        }
        let path = moved.join("library.sqlite3");
        let backup = moved.join("library.sqlite3.v1-backup.2");
        assert_eq!(
            Store::open(&path).unwrap().v1_backup.as_ref(),
            Some(&backup)
        );
        fs::remove_file(backup).unwrap();
        assert!(Store::open(&path).unwrap().v1_backup.is_none());
    }

    #[test]
    fn unreadable_v1_data_is_rejected_before_backup_or_any_journal_change() {
        for damage in [
            "UPDATE session SET state='{'",
            "DROP TABLE entries",
            "ALTER TABLE entries RENAME COLUMN position TO other",
            "ALTER TABLE media RENAME COLUMN name TO other",
            "UPDATE playlists SET mode='42' WHERE id=2",
            "UPDATE playlists SET browse='[' WHERE id=1",
            "UPDATE media SET path=x'' WHERE id=1",
            "DELETE FROM media WHERE id=1",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("library.sqlite3");
            let connection = v1_fixture(&path);
            // A restored backup is in DELETE mode. Even switching to WAL
            // would change the header before we know this library is usable.
            connection
                .execute_batch("PRAGMA journal_mode=DELETE; PRAGMA foreign_keys=OFF;")
                .unwrap();
            connection.execute_batch(damage).unwrap();
            drop(connection);
            let before = fs::read(&path).unwrap();

            assert!(Store::open(&path).is_err(), "{damage}");
            assert!(fs::read(&path).unwrap() == before, "{damage}");
            assert_eq!(pragma(&path, "user_version"), 1, "{damage}");
            assert!(!sibling(&path, ".v1-backup").exists(), "{damage}");
            assert!(!sibling(&path, ".v1-backup.partial").exists(), "{damage}");
        }
    }

    #[test]
    fn a_failed_upgrade_rolls_back_and_a_retry_keeps_the_first_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let holder = v1_fixture(&path);
        // A stray table with a name version 2 creates fails the upgrade after
        // its first statements have run.
        holder
            .execute_batch("CREATE TABLE favorite_artists (name TEXT)")
            .unwrap();
        let before = v1_rows(&holder);

        let error = Store::open(&path).err().unwrap().to_string();
        assert!(error.contains("version 1 database is unchanged"), "{error}");
        assert!(error.contains(".v1-backup"), "{error}");
        assert_eq!(pragma(&path, "user_version"), 1);
        assert!(!columns(&path, "media").contains(&"content_id".to_owned()));
        assert!(
            !schema(&path)
                .iter()
                .any(|(_, name, _)| name == "library_roots")
        );
        assert_eq!(v1_rows(&holder), before);
        let first_backup = fs::read(sibling(&path, ".v1-backup")).unwrap();

        holder.execute_batch("DROP TABLE favorite_artists").unwrap();
        drop(Store::open(&path).unwrap());
        assert_eq!(pragma(&path, "user_version"), 2);
        assert_eq!(
            fs::read(sibling(&path, ".v1-backup")).unwrap(),
            first_backup
        );
        assert!(sibling(&path, ".v1-backup.2").exists());
    }

    #[test]
    fn a_failed_backup_leaves_the_library_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let holder = v1_fixture(&path);
        let before = v1_rows(&holder);
        // A directory where the partial copy goes cannot be removed as a file.
        fs::create_dir(sibling(&path, ".v1-backup.partial")).unwrap();

        let error = Store::open(&path).err().unwrap().to_string();
        assert!(error.contains("nothing was changed"), "{error}");
        assert_eq!(pragma(&path, "user_version"), 1);
        assert_eq!(v1_rows(&holder), before);
        assert!(!sibling(&path, ".v1-backup").exists());
    }

    #[test]
    fn a_newer_library_is_refused_and_left_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        {
            let connection = Connection::open(&path).unwrap();
            connection
                .execute_batch(&format!(
                    "CREATE TABLE future (x); INSERT INTO future VALUES (1);
                     PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version={};",
                    VERSION + 1
                ))
                .unwrap();
        }
        let bytes = fs::read(&path).unwrap();
        let error = Store::open(&path).err().unwrap().to_string();
        assert!(error.starts_with("Unsupported library version"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(!sibling(&path, ".v1-backup").exists());
    }

    #[test]
    fn version_2_tables_keep_user_data_when_media_rows_go() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        drop(Store::open(&path).unwrap());
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        connection
            .execute_batch(
                "INSERT INTO library_roots(path,position) VALUES (x'2f6d75736963',0);
                 INSERT INTO media(path,name,content_id,root_id) VALUES (x'2f6d757369632f612e616334','a.ac4','c1-x',1);
                 INSERT INTO media_probe(media_id,probe_version,stamp,tags,format) VALUES (1,1,'s','{}','{}');
                 INSERT INTO track_overrides(content_id,fields,updated_at) VALUES ('c1-x','{}',1);
                 INSERT INTO favorite_tracks(content_id,added_at) VALUES ('c1-x',1);",
            )
            .unwrap();
        connection.execute("DELETE FROM library_roots", []).unwrap();
        let root: Option<i64> = connection
            .query_row("SELECT root_id FROM media", [], |r| r.get(0))
            .unwrap();
        assert_eq!(root, None, "removing a root keeps its media rows");
        connection.execute("DELETE FROM media", []).unwrap();
        let left: (i64, i64, i64) = connection
            .query_row(
                "SELECT (SELECT count(*) FROM media_probe),(SELECT count(*) FROM track_overrides),
                        (SELECT count(*) FROM favorite_tracks)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            left,
            (0, 1, 1),
            "the probe cache goes, the user's edits stay"
        );
        assert!(
            connection
                .execute("UPDATE playlists SET kind='queue'", params![])
                .is_err()
        );
    }
}
