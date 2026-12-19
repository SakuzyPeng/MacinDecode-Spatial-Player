use super::*;
use rusqlite::Connection;
use std::fs;

#[test]
fn a_moved_file_found_in_a_library_folder_is_relinked_in_its_playlist() {
    let dir = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/48000-6ch.ec3");
    let old = dir.path().join("Downloads").join("song.ec3");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::copy(&fixture, &old).unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, vec![old.clone()]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].clone();

    // Wait until the scan thread has verified the file's content ID: only an
    // ID read from the file itself may relink it later.
    let database = dir.path().join("library.sqlite3");
    let verified = || {
        rusqlite::Connection::open(&database)
            .unwrap()
            .query_row(
                "SELECT content_id FROM media WHERE id=?1",
                [entry.media.0],
                |r| r.get::<_, Option<String>>(0),
            )
            .unwrap()
            .is_some()
    };
    until(&mut app, &context, |_| verified());

    let music = dir.path().join("Music").join("Album");
    std::fs::create_dir_all(&music).unwrap();
    let moved = music.join("02 Song.ec3");
    std::fs::rename(&old, &moved).unwrap();
    app.library.mutate(Mutation::AddRoot {
        path: dir.path().join("Music"),
        merge: false,
    });
    until(&mut app, &context, |app| {
        app.library
            .browse
            .as_ref()
            .is_some_and(|list| list.entries[0].source.path().ends_with("Album/02 Song.ec3"))
    });
    let list = app.library.browse.as_ref().unwrap();
    assert_eq!(list.entries.len(), 1);
    assert_eq!(
        (list.entries[0].id, list.entries[0].media),
        (entry.id, entry.media)
    );
    assert_eq!(app.library.roots.len(), 1);
    assert!(app.library.relink_prompts.is_empty());
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/openjoc")
        .join(name)
}

fn verified_count(db: &Connection) -> i64 {
    db.query_row("SELECT count(content_id) FROM media", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn rescan_and_startup_reidentify_a_replaced_file_in_the_same_pass() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let song = music.join("a.ec3");
    fs::copy(fixture("48000-6ch.ec3"), &song).unwrap();
    let (mut app, mut context) = open(dir.path());
    settle(&mut app, &context);
    let db = Connection::open(dir.path().join("library.sqlite3")).unwrap();
    app.library.mutate(Mutation::AddRoot {
        path: music,
        merge: false,
    });
    until(&mut app, &context, |_| verified_count(&db) == 1);
    for (source, restart) in [("32000-2ch.ec3", false), ("48000-6ch.ec3", true)] {
        fs::copy(fixture(source), &song).unwrap();
        let expected = crate::media::content_id::compute(
            &MediaSource::new(&song).open().unwrap(),
            &mut || true,
        )
        .unwrap();
        if restart {
            app.flush_persistence();
            app.library.shutdown();
            drop(app);
            (app, context) = open(dir.path());
        } else {
            app.library.rescan();
        }
        until(&mut app, &context, |_| {
            db.query_row("SELECT content_id FROM media WHERE name='a.ec3'", [], |r| {
                r.get::<_, Option<String>>(0)
            })
            .unwrap()
            .as_ref()
                == Some(&expected)
        });
    }
}

#[test]
fn reopening_the_database_on_retry_also_scans_its_folders() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    app.library.mutate(Mutation::AddRoot {
        path: music.clone(),
        merge: false,
    });
    settle(&mut app, &context);
    let roots = app.library.roots.clone();
    assert_eq!(roots.len(), 1);
    app.flush_persistence();
    app.library.shutdown();
    drop(app);

    let db = dir.path().join("library.sqlite3");
    let hold = dir.path().join("unavailable");
    fs::rename(&db, &hold).unwrap();
    fs::create_dir(&db).unwrap();
    let (mut app, context) = open(dir.path());
    until(&mut app, &context, |app| app.library.error.is_some());
    fs::remove_dir(&db).unwrap();
    fs::rename(&hold, &db).unwrap();
    fs::copy(fixture("44100-2ch.ec3"), music.join("b.ec3")).unwrap();
    app.library.retry();
    settle(&mut app, &context);
    assert_eq!(app.library.roots, roots);
    let db = Connection::open(db).unwrap();
    until(&mut app, &context, |_| verified_count(&db) == 1);
}
