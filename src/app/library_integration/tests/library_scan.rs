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

#[test]
fn unanswered_relink_survives_restart_and_the_next_checkpoint_tracks_the_merge() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let db = Connection::open(dir.path().join("library.sqlite3")).unwrap();
    let list = app.library.desired_browse.unwrap();
    let a = dir.path().join("a.ec3");
    let b = dir.path().join("b.ec3");
    fs::copy(fixture("48000-6ch.ec3"), &a).unwrap();
    fs::copy(&a, &b).unwrap();
    app.library
        .mutate(Mutation::Add(list, vec![a.clone(), b.clone()]));
    until(&mut app, &context, |_| verified_count(&db) == 2);
    fs::rename(&a, music.join("new.ec3")).unwrap();
    fs::remove_file(&b).unwrap();
    app.library.mutate(Mutation::AddRoot {
        path: music,
        merge: false,
    });
    until(&mut app, &context, |app| {
        !app.library.relink_prompts.is_empty()
    });
    let prompt = app.library.relink_prompts[0].clone();
    assert_eq!(prompt.missing.len(), 2);
    app.flush_persistence();
    app.library.shutdown();
    drop(app);

    let (mut app, context) = open(dir.path());
    until(&mut app, &context, |app| {
        !app.library.relink_prompts.is_empty()
    });
    assert_eq!(app.library.relink_prompts, std::slice::from_ref(&prompt));
    let entry = app.library.browse.as_ref().unwrap().entries[0].clone();
    app.activate_entry(list, entry.clone(), false, false);
    settle(&mut app, &context);
    let into = prompt.found.0;
    app.handle_playlist_action(Action::Mutate(Mutation::ResolveRelink {
        prompt: Box::new(prompt),
        from: Some(entry.media),
    }));
    assert_eq!(app.library.relink_prompts.len(), 1, "wait for the database");
    settle(&mut app, &context);
    assert!(app.library.relink_prompts.is_empty());
    assert_eq!(app.cursor.as_ref().unwrap().entry.media, into);
    app.flush_persistence();
    settle(&mut app, &context);
    let state: String = db
        .query_row("SELECT state FROM session WHERE id=1", [], |r| r.get(0))
        .unwrap();
    let saved = serde_json::from_str::<SessionState>(&state)
        .unwrap()
        .cursor
        .unwrap();
    assert!(saved.attached);
    assert_eq!(saved.entry.id, entry.id);
    assert_eq!(saved.entry.media, into);
    assert!(saved.entry.source.path().ends_with("Music/new.ec3"));
}

#[test]
fn a_long_relink_offer_can_be_dismissed_at_once_and_scrolls_to_its_last_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let db = Connection::open(dir.path().join("library.sqlite3")).unwrap();
    let list = app.library.desired_browse.unwrap();
    let paths: Vec<_> = (0..40)
        .map(|i| dir.path().join(format!("old-{i}.ec3")))
        .collect();
    for path in &paths {
        fs::copy(fixture("44100-2ch.ec3"), path).unwrap();
    }
    app.library.mutate(Mutation::Add(list, paths.clone()));
    until(&mut app, &ctx, |_| verified_count(&db) == 40);
    for path in &paths {
        fs::remove_file(path).unwrap();
    }
    let found = dir.path().join("new.ec3");
    fs::copy(fixture("44100-2ch.ec3"), &found).unwrap();
    app.library.mutate(Mutation::Add(list, vec![found]));
    until(&mut app, &ctx, |app| !app.library.relink_prompts.is_empty());
    assert_eq!(app.library.relink_prompts[0].missing.len(), 40);
    // The offer is on the settings page, under Library folders.
    app.shell.page = crate::app::shell::Page::Settings;
    app.settings_section = crate::app::settings_window::SettingsSection::Library;
    let _ = ui_frame(&mut app, &ctx, 0.5, vec![]);
    let painted = painted_text(&ui_frame(&mut app, &ctx, 0.8, vec![]));
    // The section name lives in the fixed band. Scroll over the offer itself.
    let pos = painted
        .iter()
        .find(|(s, rect, clip)| s == &tr::playlist_moved_files() && clip.contains_rect(*rect))
        .unwrap()
        .1
        .center();
    // Declining does not take a way past every candidate.
    let dismiss = painted
        .iter()
        .find(|(s, rect, clip)| s == &tr::playlist_moved_dismiss() && clip.contains_rect(*rect))
        .unwrap()
        .1
        .center();
    let mut time = 1.;
    let bounds = loop {
        let _ = ui_frame(&mut app, &ctx, time, scroll_at(pos, -180.));
        time += 0.1;
        let painted = painted_text(&ui_frame(&mut app, &ctx, time, vec![]));
        let found = painted
            .iter()
            .find(|(s, rect, clip)| s == "old-39.ec3" && clip.contains_rect(*rect));
        if let Some((_, rect, _)) = found {
            break *rect;
        }
        time += 0.1;
        assert!(time < 12.);
    };
    assert!(bounds.left() > crate::app::settings_window::SIDEBAR_WIDTH);
    for _ in 0..60 {
        let _ = ui_frame(&mut app, &ctx, time, scroll_at(pos, 180.));
        time += 0.1;
    }
    click_widget(&mut app, &ctx, dismiss, time + 0.2);
    settle(&mut app, &ctx);
    assert!(app.library.relink_prompts.is_empty());
}

fn scanned_album() -> (tempfile::TempDir, PlayerApp, egui::Context) {
    scan_album_with(|music| {
        // Two different streams: identical copies would be one song.
        for (source, name) in [("48000-6ch.ec3", "01 a.ec3"), ("48000-2ch.ec3", "02 b.ec3")] {
            fs::copy(fixture(source), music.join(name)).unwrap();
        }
    })
}

/// These tests start playback. A missing E-AC-3 decoder would replace the
/// artist with a warning and cancel the play request before the assertions.
pub(super) fn playback_album() -> (tempfile::TempDir, PlayerApp, egui::Context) {
    #[cfg(any(not(feature = "decode"), feature = "openjoc"))]
    {
        scanned_album()
    }
    #[cfg(all(feature = "decode", not(feature = "openjoc")))]
    {
        use crate::apac::test_media::{caf, fixtures, hex};
        scan_album_with(|music| {
            for (name, stream) in ["01 a.caf", "02 b.caf"].into_iter().zip(fixtures()) {
                let cookie = hex(stream["cookie"].as_str().unwrap());
                let packet = hex(stream["first"].as_str().unwrap());
                fs::write(music.join(name), caf(&cookie, &packet, 64)).unwrap();
            }
        })
    }
}

fn scan_album_with(populate: impl FnOnce(&Path)) -> (tempfile::TempDir, PlayerApp, egui::Context) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music").join("Album");
    fs::create_dir_all(&music).unwrap();
    populate(&music);
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    app.output.install_settings(settings);
    app.library.mutate(Mutation::AddRoot {
        path: dir.path().join("Music"),
        merge: false,
    });
    until(&mut app, &context, |app| {
        app.library.catalog.songs.len() == 2
    });
    (dir, app, context)
}

/// Files found in a library folder become songs on the library pages, and
/// playing one fills the queue and starts there, leaving the browsed list
/// alone.
#[test]
fn playing_from_the_library_goes_through_the_queue() {
    let (_dir, mut app, context) = playback_album();
    let browsed = app.library.desired_browse.unwrap();
    let catalog = Arc::clone(&app.library.catalog);
    assert_eq!(catalog.albums.len(), 1);
    let media: Vec<_> = catalog.albums[0]
        .songs
        .iter()
        .map(|&s| catalog.songs[s].file.media)
        .collect();

    app.play_now(media.clone(), 1);
    until(&mut app, &context, |app| {
        app.cursor
            .as_ref()
            .is_some_and(|c| c.entry.media == media[1])
    });
    settle(&mut app, &context);
    let now = &app.library.summaries[0];
    assert!(now.now_playing);
    assert_eq!(now.count, 2);
    assert_eq!(app.cursor.as_ref().unwrap().playlist, Some(now.id));
    assert_eq!(app.library.desired_browse, Some(browsed));
    assert!(app.playback_intent);
}

#[cfg(feature = "decode")]
#[test]
fn older_request_must_not_override_later_demo() {
    let (_dir, mut app, ctx) = scanned_album();
    let media = app.library.catalog.songs[0].file.media;
    app.play_now(vec![media], 0);
    app.activate_demo(true);
    assert!(app.demo);
    settle(&mut app, &ctx);
    assert!(
        app.demo,
        "the older play receipt switched to {:?}",
        app.cursor.as_ref().map(|c| c.entry.media)
    );
}

#[test]
fn late_queue_replacement_keeps_a_newer_explicit_playlist_choice() {
    let (dir, mut app, context) = scanned_album();
    let user = app.library.desired_browse.unwrap();
    let file = dir.path().join("Music/Album/01 a.ec3");
    app.library.mutate(Mutation::Add(user, vec![file]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(entry);
    settle(&mut app, &context);
    let other = app.library.catalog.songs[1].file.media;
    app.play_now(vec![other], 0);
    app.play_browsed_entry(entry);
    settle(&mut app, &context);
    let cursor = app.cursor.as_ref().unwrap();
    assert_eq!(cursor.entry.id, entry);
    assert_eq!(cursor.playlist, Some(user));
    assert!(cursor.attached);
    assert_eq!(app.library.desired_playing, Some(user));
    assert!(app.library.summaries[0].now_playing);
}

#[test]
fn successive_library_plays_use_the_last_queue_and_preserve_browsing() {
    let (_dir, mut app, context) = scanned_album();
    let media: Vec<_> = app
        .library
        .catalog
        .songs
        .iter()
        .map(|s| s.file.media)
        .collect();
    let user = app.library.desired_browse;
    app.play_now(media.clone(), 0);
    app.play_now(media.clone(), 1);
    settle(&mut app, &context);
    let now = app.library.playing.as_ref().unwrap();
    assert!(now.summary.now_playing);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, now.entries[1].id);
    app.play_now(media, 0);
    settle(&mut app, &context);
    let now = app.library.playing.as_ref().unwrap();
    let cursor = app.cursor.as_ref().unwrap();
    assert_eq!(cursor.entry.id, now.entries[0].id);
    assert!(cursor.attached);
    assert!(app.can_select_neighbor(PlaylistStep::Next));
    assert_eq!(app.library.desired_browse, user);
}

#[test]
fn stage_inspects_playing_media_even_with_an_empty_browsed_list() {
    let (_dir, mut app, ctx) = scanned_album();
    let media = app.library.catalog.songs[0].file.media;
    app.play_now(vec![media], 0);
    settle(&mut app, &ctx);
    assert!(app.selected_source().is_none());
    app.shell.enter_stage();
    app.bitstream_details_open = true;
    app.sync_inspection(&ctx);
    let path = app.cursor.as_ref().unwrap().entry.source.path().to_owned();
    assert_eq!(app.inspected_path(), Some(path.as_path()));
    assert!(app.bitstream_details_open && app.inspection.state(&path).is_some());
    #[cfg(feature = "openjoc")]
    until(&mut app, &ctx, |app| {
        matches!(
            app.inspection.state(&path),
            Some(crate::inspection::InspectionState::Ready(_))
        )
    });
    app.shell.leave_stage();
    app.sync_inspection(&ctx);
    assert!(!app.bitstream_details_open);
}

#[test]
fn keep_a_playable_copy_when_one_of_two_files_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(&music).unwrap();
    for file in ["a.ec3", "b.ec3"] {
        fs::copy(fixture("48000-6ch.ec3"), music.join(file)).unwrap();
    }
    {
        let (mut app, ctx) = open(dir.path());
        settle(&mut app, &ctx);
        app.library.mutate(Mutation::AddRoot {
            path: music.clone(),
            merge: false,
        });
        until(&mut app, &ctx, |a| {
            a.library.catalog.songs.len() == 2
                && a.library
                    .catalog
                    .songs
                    .iter()
                    .all(crate::library::catalog::Song::identified)
        });
        app.library.shutdown();
    }
    let parked = dir.path().join("offline.ec3");
    fs::rename(music.join("a.ec3"), &parked).unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let present = |app: &PlayerApp, name: &str| {
        app.library
            .catalog
            .songs
            .iter()
            .any(|s| s.file.path.ends_with(name) && !s.file.unavailable)
    };
    until(&mut app, &ctx, |app| {
        app.library.catalog.songs.len() == 2 && present(app, "b.ec3") && !present(app, "a.ec3")
    });
    // A dismissed relink is independent of which copy is available.
    let prompt = app.library.relink_prompts[0].clone();
    app.library.mutate(Mutation::ResolveRelink {
        prompt: Box::new(prompt),
        from: None,
    });
    settle(&mut app, &ctx);
    assert!(app.library.relink_prompts.is_empty());
    fs::rename(&parked, music.join("a.ec3")).unwrap();
    app.library.rescan();
    until(&mut app, &ctx, |app| present(app, "a.ec3"));
    fs::rename(music.join("a.ec3"), &parked).unwrap();
    app.library.rescan();
    until(&mut app, &ctx, |app| {
        !present(app, "a.ec3") && present(app, "b.ec3")
    });
    assert!(app.library.relink_prompts.is_empty());
}

#[cfg(macinrender_output)]
#[test]
fn loudness_lookup_does_not_replace_the_catalog() {
    let (_dir, mut app, ctx) = scanned_album();
    let before = Arc::clone(&app.library.catalog);
    app.library.loudness_cache().lookup("test-lookup").unwrap();
    std::thread::sleep(Duration::from_millis(600));
    app.poll_library(&ctx);
    assert!(
        Arc::ptr_eq(&before, &app.library.catalog),
        "read-only cache lookup replaced the catalog"
    );
}

#[test]
fn album_double_click_plays_and_a_single_click_opens_details() {
    let (_dir, mut app, ctx) = scanned_album();
    app.shell.page = shell::Page::Albums;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let wall = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let album = painted_text(&wall)
        .into_iter()
        .find(|(label, ..)| label == "Album")
        .unwrap()
        .1
        .center();
    click_widget(&mut app, &ctx, album, 0.2);
    let _ = ui_frame(&mut app, &ctx, 0.26, vec![]);
    click_widget(&mut app, &ctx, album, 0.3);
    settle(&mut app, &ctx);
    let _ = ui_frame(&mut app, &ctx, 0.9, vec![]);
    assert_eq!(app.shell.page, shell::Page::Albums);
    let now = app.library.playing.as_ref().unwrap();
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, now.entries[0].id);
    click_widget(&mut app, &ctx, album, 1.1);
    let _ = ui_frame(&mut app, &ctx, 1.6, vec![]);
    assert!(matches!(app.shell.page, shell::Page::Album(_)));
}

#[test]
fn playlist_status_tracks_removal_and_return_separately_from_decode_errors() {
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("song.ec3");
    fs::copy(fixture("48000-6ch.ec3"), &song).unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, vec![song.clone()]));
    settle(&mut app, &ctx);
    let list = app.library.browse.clone().unwrap();
    let entry = &list.entries[0];
    let db = Connection::open(dir.path().join("library.sqlite3")).unwrap();
    until(&mut app, &ctx, |_| verified_count(&db) == 1);
    fs::remove_file(&song).unwrap();
    app.library.rescan();
    until(&mut app, &ctx, |a| a.library.file_missing(entry));
    let labels = |app: &mut PlayerApp, time| {
        painted_text(&ui_frame(app, &ctx, time, vec![]))
            .into_iter()
            .map(|(s, ..)| s)
            .collect::<Vec<_>>()
    };
    let missing = labels(&mut app, 0.1);
    for label in [
        tr::playlist_file_not_found(),
        tr::playlist_locate(),
        tr::library_missing_count(1),
    ] {
        assert!(missing.contains(&label), "{label}: {missing:?}");
    }
    fs::copy(fixture("48000-6ch.ec3"), &song).unwrap();
    app.library.rescan();
    until(&mut app, &ctx, |a| !a.library.file_missing(entry));
    // The diagnostic text must not determine availability.
    let error = "Invalid media (os error 2)".to_owned();
    app.library
        .mutate(Mutation::MediaError(entry.media, Some(error.clone())));
    settle(&mut app, &ctx);
    let present = labels(&mut app, 0.2);
    assert!(present.contains(&error));
    assert!(!present.contains(&tr::playlist_locate()));
    assert!(!present.contains(&tr::library_missing_count(1)));
    // A playback failure also rechecks the path without a full scan.
    fs::remove_file(&song).unwrap();
    app.library.mutate(Mutation::MediaError(
        entry.media,
        Some("Cannot open".into()),
    ));
    until(&mut app, &ctx, |a| a.library.file_missing(entry));
    assert!(Arc::ptr_eq(&list, app.library.browse.as_ref().unwrap()));
    let replacement = dir.path().join("replacement.ec3");
    fs::copy(fixture("48000-6ch.ec3"), &replacement).unwrap();
    app.library
        .mutate(Mutation::Relocate(entry.media, replacement));
    settle(&mut app, &ctx);
    assert!(
        !app.library
            .file_missing(&app.library.browse.as_ref().unwrap().entries[0])
    );
}

#[test]
fn locate_on_an_unprobed_missing_file_never_starts_playback() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(id, vec![dir.path().join("missing.ac4")]));
    settle(&mut app, &ctx);
    let list = app.library.browse.clone().unwrap();
    until(&mut app, &ctx, |a| a.library.file_missing(&list.entries[0]));
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let pos = painted_text(&ui_frame(&mut app, &ctx, 0.1, vec![]))
        .into_iter()
        .find(|(s, ..)| *s == tr::playlist_locate())
        .unwrap()
        .1
        .center();
    // Keep the picker unpolled so the test never opens a native dialog.
    let _ = click_widget(&mut app, &ctx, pos, 1.0);
    assert!(app.file_picker.is_some());
    let _ = click_widget(&mut app, &ctx, pos, 1.15);
    assert!(app.cursor.is_none());
}

fn right_click(app: &mut PlayerApp, ctx: &egui::Context, pos: egui::Pos2, time: f64) {
    for (pressed, at) in [(true, time), (false, time + 0.04)] {
        let _ = ui_frame(
            app,
            ctx,
            at,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
}

fn text_at(output: &egui::FullOutput, label: &str) -> egui::Rect {
    // The last one drawn: a menu is drawn over the page.
    painted_text(output)
        .into_iter()
        .rfind(|(text, ..)| text == label)
        .unwrap_or_else(|| panic!("{label:?} is not on screen"))
        .1
}

/// Stage 4 end to end: a song's menu opens Edit info, saving rewrites the
/// catalog but not the file, and the bookmarks reach the Favourites page.
#[test]
fn edit_info_and_favourites_go_through_the_library_and_leave_files_alone() {
    let (dir, mut app, ctx) = scanned_album();
    until(&mut app, &ctx, |a| {
        a.library
            .catalog
            .songs
            .iter()
            .all(crate::library::catalog::Song::identified)
    });
    // The scanner walks the canonical root, even when the temp directory
    // is reached through a symlink (e.g. /var on macOS).
    let file = dir
        .path()
        .join("Music/Album/01 a.ec3")
        .canonicalize()
        .unwrap();
    let before = fs::metadata(&file).unwrap();
    let catalog = Arc::clone(&app.library.catalog);
    let song = catalog
        .songs
        .iter()
        .position(|s| s.file.path == file)
        .unwrap();
    app.shell.page = shell::Page::Album(catalog.albums[catalog.songs[song].album].key.clone());
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let page = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let row = text_at(&page, &catalog.songs[song].title).center();
    right_click(&mut app, &ctx, row, 0.2);
    let menu = ui_frame(&mut app, &ctx, 0.3, vec![]);
    click_widget(
        &mut app,
        &ctx,
        text_at(&menu, &tr::edit_info()).center(),
        0.4,
    );
    let dialog = app.shell.pages.edit.as_mut().expect("the dialog is open");
    dialog.set(&tr::library_column_title(), "Renamed");
    let open = ui_frame(&mut app, &ctx, 0.5, vec![]);
    click_widget(
        &mut app,
        &ctx,
        text_at(&open, &tr::edit_save()).center(),
        0.6,
    );
    assert!(app.shell.pages.edit.is_none());
    until(&mut app, &ctx, |a| {
        a.library
            .catalog
            .songs
            .iter()
            .any(|s| s.title == "Renamed" && s.edited)
    });
    let after = fs::metadata(&file).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());

    // Favourite the song from its menu, then the album from its bookmark.
    let page = ui_frame(&mut app, &ctx, 1.0, vec![]);
    right_click(&mut app, &ctx, text_at(&page, "Renamed").center(), 1.1);
    let menu = ui_frame(&mut app, &ctx, 1.2, vec![]);
    click_widget(
        &mut app,
        &ctx,
        text_at(&menu, &tr::favourite_add()).center(),
        1.3,
    );
    until(&mut app, &ctx, |a| {
        a.library.catalog.songs.iter().any(|s| s.favourite)
    });
    let page = ui_frame(&mut app, &ctx, 1.5, vec![]);
    // The album's bookmark follows Shuffle play in the head's action row.
    let shuffle = text_at(&page, &tr::library_shuffle_play());
    click_widget(
        &mut app,
        &ctx,
        egui::pos2(shuffle.right() + 35.0, shuffle.center().y),
        1.6,
    );
    until(&mut app, &ctx, |a| a.library.catalog.albums[0].favourite);

    app.shell.open(shell::Page::Favourites);
    let _ = ui_frame(&mut app, &ctx, 2.0, vec![]);
    let favourites = ui_frame(&mut app, &ctx, 2.1, vec![]);
    let _ = text_at(&favourites, "Renamed");
    let albums = format!("{} 1", tr::nav_albums());
    let _ = text_at(&favourites, &format!("{} 1", tr::nav_songs()));
    click_widget(&mut app, &ctx, text_at(&favourites, &albums).center(), 2.2);
    assert_eq!(
        app.shell.pages.favourites_tab(),
        crate::app::pages::FavouritesTab::Albums
    );
}

#[test]
fn undo_does_not_restore_other_song_title() {
    let (_dir, mut app, ctx) = scanned_album();
    let cat = Arc::clone(&app.library.catalog);
    app.shell.open(shell::Page::Albums);
    let enter = |app: &mut PlayerApp, i: usize, t: f64| {
        app.shell.pages.edit = Some(crate::app::edit_dialog::EditDialog::song(&cat, i));
        let _ = ui_frame(app, &ctx, t, vec![]);
        let opened = ui_frame(app, &ctx, t + 0.1, vec![]);
        let title = text_at(&opened, &cat.songs[i].title).center();
        let _ = click_widget(app, &ctx, title, t + 0.2);
        assert!(
            ctx.memory(|m| m.focused().is_some()),
            "unable to focus title"
        );
    };
    enter(&mut app, 0, 0.0);
    let changed = ui_frame(&mut app, &ctx, 0.3, vec![egui::Event::Text("XYZ".into())]);
    assert!(
        painted_text(&changed)
            .iter()
            .any(|(s, ..)| s.contains("XYZ"))
    );
    click_widget(
        &mut app,
        &ctx,
        text_at(&changed, &tr::edit_cancel()).center(),
        0.5,
    );
    assert!(app.shell.pages.edit.is_none());
    let _ = ui_frame(&mut app, &ctx, 0.6, vec![]);
    enter(&mut app, 1, 0.9);
    let typed = ui_frame(&mut app, &ctx, 1.21, vec![egui::Event::Text("ABC".into())]);
    assert!(painted_text(&typed).iter().any(|(s, ..)| s.contains("ABC")));
    let _ = ui_frame(
        &mut app,
        &ctx,
        1.3,
        vec![egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    let frame = ui_frame(&mut app, &ctx, 1.4, vec![]);
    let labels = painted_text(&frame)
        .into_iter()
        .map(|(s, ..)| s)
        .collect::<Vec<_>>();
    assert!(
        labels.contains(&cat.songs[1].title),
        "expected title {:?} after undo, labels={labels:?}",
        cat.songs[1].title
    );
}

#[test]
fn playing_copy_still_has_bookmark() {
    let (dir, mut app, ctx) = scanned_album();
    let user = app.library.desired_browse.unwrap();
    let original = dir.path().join("Music/Album/01 a.ec3");
    let copy = dir.path().join("copy.ec3");
    fs::copy(original, &copy).unwrap();
    app.library.mutate(Mutation::Add(user, vec![copy]));
    until(&mut app, &ctx, |a| {
        a.library.catalog.songs.len() == 3
            && a.library
                .catalog
                .songs
                .iter()
                .all(crate::library::catalog::Song::identified)
    });
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(entry);
    settle(&mut app, &ctx);
    assert!(app.cursor.is_some());
    assert!(
        app.playing_song().is_some(),
        "copy is playing, but has no matching song"
    );
}

#[test]
fn the_playback_bar_prefers_edited_titles_and_artists() {
    let (_dir, mut app, ctx) = playback_album();
    let song = &app.library.catalog.songs[0];
    let media = song.file.media;
    let ids = song.content_ids().map(str::to_owned).collect();
    app.library.mutate(Mutation::EditMetadata {
        content_ids: ids,
        patch: crate::library::overrides::TrackMetadataPatch {
            title: Some("Edited title".to_string()),
            artist: Some("Edited artist".to_string()),
            ..Default::default()
        },
    });
    until(&mut app, &ctx, |a| {
        a.library
            .catalog
            .songs
            .iter()
            .any(|s| s.title == "Edited title")
    });
    app.play_now(vec![media], 0);
    settle(&mut app, &ctx);
    app.shell.open(shell::Page::Songs);
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let labels = painted_text(&frame)
        .into_iter()
        .filter(|(_, r, _)| r.top() > 670.0 && r.left() < 480.)
        .map(|(s, ..)| s)
        .collect::<Vec<_>>();
    assert!(
        labels.contains(&"Edited title".into()) && labels.contains(&"Edited artist".into()),
        "bar={labels:?}"
    );
    app.shell.enter_stage();
    let frame = ui_frame(&mut app, &ctx, 0.2, vec![]);
    visible_label(&frame, "Edited title");
    assert!(
        painted_text(&frame)
            .iter()
            .any(|(s, ..)| s.starts_with("Edited artist"))
    );
    app.shell.stage_pane = crate::app::stage_page::Pane::Queue;
    let frame = ui_frame(&mut app, &ctx, 0.3, vec![]);
    assert_eq!(
        painted_text(&frame)
            .iter()
            .filter(|(s, ..)| s == "Edited title")
            .count(),
        2
    );
}

#[test]
fn album_rename_keeps_the_current_detail() {
    let (_dir, mut app, ctx) = scanned_album();
    let before = app.library.catalog.albums[0].key.clone();
    app.shell.push(shell::Page::Album(before));
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let page = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(
        &mut app,
        &ctx,
        text_at(&page, &tr::edit_info()).center(),
        0.2,
    );
    app.shell
        .pages
        .edit
        .as_mut()
        .unwrap()
        .set(&tr::library_column_album(), "New Album");
    let open = ui_frame(&mut app, &ctx, 0.4, vec![]);
    click_widget(
        &mut app,
        &ctx,
        text_at(&open, &tr::edit_save()).center(),
        0.6,
    );
    until(&mut app, &ctx, |a| {
        a.library.catalog.albums[0].title.named() == Some("New Album")
    });
    let current = shell::Page::Album(app.library.catalog.albums[0].key.clone());
    assert_eq!(app.shell.page, current);
    let _ = ui_frame(&mut app, &ctx, 1.0, vec![]);
    let after = ui_frame(&mut app, &ctx, 1.1, vec![]);
    let text = painted_text(&after)
        .into_iter()
        .map(|(s, ..)| s)
        .collect::<Vec<_>>();
    assert!(
        text.iter().any(|s| s == "New Album") && !text.contains(&tr::library_not_found()),
        "page={:?},text={text:?}",
        app.shell.page
    );
}

#[test]
fn edit_messages_follow_the_ui_language_and_leave_playlist_snapshots_alone() {
    use crate::i18n::{Language, with_language};

    let (_dir, mut app, ctx) = scanned_album();
    let before = app.library.browse.clone().unwrap();
    let ids: Vec<String> = app.library.catalog.songs[0]
        .content_ids()
        .map(str::to_owned)
        .collect();
    for (mutation, message) in [
        (
            Mutation::EditMetadata {
                content_ids: ids.clone(),
                patch: crate::library::overrides::TrackMetadataPatch {
                    title: Some("Edited".to_owned()),
                    ..Default::default()
                },
            },
            tr::edit_saved as fn() -> String,
        ),
        (Mutation::RevertMetadata(ids), tr::edit_reverted),
    ] {
        app.library.mutate(mutation);
        settle(&mut app, &ctx);
        assert_eq!(app.library.message(), message());
        with_language(Language::SimplifiedChinese, || {
            assert_eq!(app.library.message(), message());
        });
        assert!(Arc::ptr_eq(&before, app.library.browse.as_ref().unwrap()));
    }
}

#[test]
fn playing_sorted_search_results_enqueues_the_displayed_order() {
    let (_dir, mut app, ctx) = scanned_album();
    crate::theme::install(&ctx);
    let original = app.library.desired_browse;
    let mut expected = app
        .library
        .catalog
        .songs
        .iter()
        .map(|song| (song.title.to_lowercase(), song.file.media))
        .collect::<Vec<_>>();
    expected.sort_by(|a, b| b.0.cmp(&a.0));
    app.shell.open(shell::Page::Search);
    app.shell.pages.set_query("E-AC-3");
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    for (label, time) in [("Title", 0.2), ("Title ▲", 0.8), ("Play results", 1.4)] {
        let output = ui_frame(&mut app, &ctx, time, vec![]);
        click_widget(&mut app, &ctx, text_at(&output, label).center(), time + 0.1);
    }
    settle(&mut app, &ctx);
    let playing = app.library.playing.as_ref().unwrap();
    assert!(playing.summary.now_playing);
    assert_eq!(
        playing.entries.iter().map(|e| e.media).collect::<Vec<_>>(),
        expected.iter().map(|v| v.1).collect::<Vec<_>>()
    );
    assert_eq!(app.cursor.as_ref().unwrap().entry.media, expected[0].1);
    assert_eq!(app.library.desired_browse, original);
}

fn matching_editions() -> (tempfile::TempDir, PlayerApp, egui::Context) {
    editions_with_extra_copies(0)
}

fn editions_with_extra_copies(copies: i64) -> (tempfile::TempDir, PlayerApp, egui::Context) {
    use crate::library::catalog::{self, Row};
    use crate::media::MediaCodec;
    use crate::media::format::{Container, Format};
    let (dir, mut app, ctx) = scanned_album();
    crate::theme::install(&ctx);
    let list = app.library.desired_browse.unwrap();
    let versions = app.library.catalog.songs.clone();
    app.library
        .mutate(Mutation::Add(list, vec![versions[0].file.path.clone()]));
    settle(&mut app, &ctx);
    let mut rows = versions
        .iter()
        .zip([("5.1", 1024), ("7.1", 1664)])
        .map(|(v, (layout, rate))| {
            let mut format = Format::new(MediaCodec::Eac3, Container::Mp4);
            format.joc = true;
            format.objects = Some(16);
            format.layout = Some(layout.into());
            format.data_rate_kbps = Some(rate);
            format.duration_ms = Some(325_888);
            Row {
                media: v.file.media,
                path: v.file.path.clone(),
                root: None,
                unavailable: false,
                stamp: v.file.stamp.clone(),
                content_id: v.content_id.clone(),
                info: Arc::new(crate::library::MediaInfo {
                    tags: crate::media::tags::Tags {
                        title: Some("Two versions".into()),
                        album: Some("Edition".into()),
                        artist: Some("Performer".into()),
                        track: Some(1),
                        ..Default::default()
                    },
                    format: Some(format),
                    cover: None,
                }),
            }
        })
        .collect::<Vec<_>>();
    for i in 0..copies {
        let mut copy = rows[1].clone();
        copy.media = crate::playlist::MediaId(100 + i);
        copy.path.set_file_name(format!(
            "02 b - Alternate edition with a long file name {i:02}.ec3"
        ));
        rows.push(copy);
    }
    app.library.catalog = Arc::new(catalog::build(&rows, &[]));
    (dir, app, ctx)
}

#[test]
fn matching_editions_have_independent_rows_details_and_playback() {
    let (_dir, mut app, ctx) = matching_editions();
    let catalog = Arc::clone(&app.library.catalog);
    let first = &catalog.songs[0].file;
    let second = &catalog.songs[1].file;
    app.shell.open(shell::Page::Songs);
    ui_frame(&mut app, &ctx, 0., vec![]);
    let page = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let a = text_at(&page, "01 a.ec3");
    let b = text_at(&page, "02 b.ec3");
    assert!((b.center().y - a.center().y - 58.).abs() < 1.);
    assert!((a.left() - b.left()).abs() < 1.);
    assert!((text_at(&page, "1024 kb/s").center().y - a.center().y).abs() < 2.);
    assert!((text_at(&page, "1664 kb/s").center().y - b.center().y).abs() < 2.);
    text_at(&page, "5.1 · 16 objects");
    text_at(&page, "7.1 · 16 objects");
    assert!(!painted_text(&page).iter().any(|(s, ..)| s.contains(" +1")));
    click_widget(&mut app, &ctx, b.center(), 0.3);
    let selected = ui_frame(&mut app, &ctx, 0.38, vec![]);
    text_at(&selected, &second.path.to_string_lossy());
    click_widget(&mut app, &ctx, b.center(), 0.43);
    settle(&mut app, &ctx);
    assert_eq!(app.cursor.as_ref().unwrap().entry.media, second.media);
    let list = app.library.playing.as_ref().unwrap();
    assert_eq!(
        list.entries.iter().map(|e| e.media).collect::<Vec<_>>(),
        [first.media, second.media]
    );
    assert_eq!(
        app.library.browse.as_ref().unwrap().entries[0].media,
        first.media
    );
}

#[test]
fn file_selection_confirms_only_visible_paths_and_keeps_removed_files_off_rescans() {
    let (_dir, mut app, ctx) = matching_editions();
    let catalog = Arc::clone(&app.library.catalog);
    let files = [&catalog.songs[0].file, &catalog.songs[1].file];
    app.shell.open(shell::Page::Songs);
    ui_frame(&mut app, &ctx, 0., vec![]);
    let page = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let a = text_at(&page, "01 a.ec3").center();
    let b = text_at(&page, "02 b.ec3").center();
    click_widget(&mut app, &ctx, a, 0.2);
    click_with_modifiers(&mut app, &ctx, b, 0.7, egui::Modifiers::SHIFT);
    let selected = ui_frame(&mut app, &ctx, 0.9, vec![]);
    text_at(&selected, &tr::playlist_selected_count(2));
    right_click(&mut app, &ctx, b, 1.1);
    let menu = ui_frame(&mut app, &ctx, 1.3, vec![]);
    text_at(&menu, &tr::library_play_selection());
    let next = text_at(&menu, &tr::queue_play_next());
    let playlists = text_at(&menu, &tr::library_add_to_playlist());
    // The playlist submenu follows Play next directly.
    let spacing = playlists.center().y - next.center().y;
    assert!((spacing - crate::ui_kit::menu::ROW).abs() < 1.);
    click_widget(
        &mut app,
        &ctx,
        text_at(&menu, &tr::library_trash_file()).center(),
        1.5,
    );
    ui_frame(&mut app, &ctx, 1.7, vec![]);
    let confirm = ui_frame(&mut app, &ctx, 1.8, vec![]);
    text_at(&confirm, &tr::library_trash_confirm(2));
    for file in files {
        text_at(&confirm, &file.path.to_string_lossy());
    }
    click_widget(
        &mut app,
        &ctx,
        text_at(&confirm, &tr::playlist_cancel()).center(),
        2.,
    );
    ui_frame(&mut app, &ctx, 2.2, vec![]);
    click_widget(&mut app, &ctx, b, 2.5);
    right_click(&mut app, &ctx, b, 3.);
    let menu = ui_frame(&mut app, &ctx, 3.2, vec![]);
    click_widget(
        &mut app,
        &ctx,
        text_at(&menu, &tr::library_remove_file()).center(),
        3.4,
    );
    ui_frame(&mut app, &ctx, 3.6, vec![]);
    let confirm = ui_frame(&mut app, &ctx, 3.7, vec![]);
    text_at(&confirm, &tr::library_remove_confirm(1));
    text_at(&confirm, &files[1].path.to_string_lossy());
    click_widget(
        &mut app,
        &ctx,
        text_at(&confirm, &tr::playlist_remove()).center(),
        4.,
    );
    app.library.rescan();
    until(&mut app, &ctx, |app| {
        !app.library.busy() && app.library.catalog.song_for(files[1].media).is_none()
    });
    assert!(app.library.catalog.song_for(files[0].media).is_some());
    assert!(files.iter().all(|file| file.path.is_file()));
    assert!(app.cursor.is_none());
    let id = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(id, vec![files[1].path.clone()]));
    until(&mut app, &ctx, |app| {
        app.library.catalog.song_for(files[1].media).is_some()
    });
}

fn open_audition_menu(app: &mut PlayerApp, ctx: &egui::Context) -> egui::FullOutput {
    ui_frame(app, ctx, 0., vec![]);
    let frame = ui_frame(app, ctx, 0.1, vec![]);
    right_click(app, ctx, text_at(&frame, "01 a.ec3").center(), 0.2);
    let menu = ui_frame(app, ctx, 0.4, vec![]);
    let pos = text_at(&menu, &tr::library_audition()).center();
    ui_frame(app, ctx, 0.5, vec![egui::Event::PointerMoved(pos)]);
    ui_frame(app, ctx, 0.8, vec![]);
    ui_frame(app, ctx, 1., vec![])
}

#[test]
fn playlist_audition_scrolls_to_the_last_version() {
    let (_dir, mut app, ctx) = editions_with_extra_copies(16);
    let catalog = Arc::clone(&app.library.catalog);
    let versions = &catalog.songs[catalog.songs[0].siblings.clone()];
    assert_eq!(versions.len(), 18);
    let first = versions[1].file.path.to_string_lossy();
    let last = versions.last().unwrap().file.path.to_string_lossy();
    let menu = open_audition_menu(&mut app, &ctx);
    let pos = visible_label(&menu, &first).center();
    let visible = |frame: &egui::FullOutput| {
        painted_text(frame).iter().any(|(label, rect, clip)| {
            label == &last && clip.contains_rect(*rect) && ctx.content_rect().contains_rect(*rect)
        })
    };
    assert!(!visible(&menu));
    for step in 1..=16 {
        let time = 1. + f64::from(step) * 0.2;
        ui_frame(&mut app, &ctx, time, scroll_at(pos, -240.));
        if visible(&ui_frame(&mut app, &ctx, time + 0.1, vec![])) {
            return;
        }
    }
    panic!("last version is unreachable: {last}");
}

#[test]
fn playlist_audition_targets_the_other_path_without_replacing_the_saved_file() {
    let (_dir, mut app, ctx) = matching_editions();
    let catalog = Arc::clone(&app.library.catalog);
    let first = &catalog.songs[0].file;
    let second = &catalog.songs[1].file;
    let submenu = open_audition_menu(&mut app, &ctx);
    // What it is, over where it is.
    let format = painted_text(&submenu)
        .into_iter()
        .rfind(|(text, ..)| text.contains("7.1"))
        .expect("the other version");
    let path = text_at(&submenu, &second.path.to_string_lossy());
    assert!(format.1.bottom() <= path.top() && path.top() - format.1.bottom() < 12.);
    click_widget(&mut app, &ctx, path.center(), 1.2);
    settle(&mut app, &ctx);
    assert_eq!(app.cursor.as_ref().unwrap().entry.media, second.media);
    assert!(app.library.playing.as_ref().unwrap().summary.now_playing);
    assert_eq!(
        app.library.browse.as_ref().unwrap().entries[0].media,
        first.media
    );
}

#[test]
fn add_album_files_to_new_playlist_in_displayed_order() {
    let (_dir, mut app, ctx) = matching_editions();
    let catalog = Arc::clone(&app.library.catalog);
    app.shell
        .open(shell::Page::Album(catalog.albums[0].key.clone()));
    ui_frame(&mut app, &ctx, 0., vec![]);
    let page = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(
        &mut app,
        &ctx,
        text_at(&page, &tr::library_add_to_playlist()).center(),
        0.2,
    );
    let popup = ui_frame(&mut app, &ctx, 0.4, vec![]);
    text_at(&popup, &tr::queue_play_next());
    click_widget(
        &mut app,
        &ctx,
        text_at(&popup, &tr::library_create_add()).center(),
        0.6,
    );
    ui_frame(&mut app, &ctx, 0.8, vec![]);
    let dialog = ui_frame(
        &mut app,
        &ctx,
        1.,
        vec![egui::Event::Text("Test files".into())],
    );
    text_at(&dialog, &tr::playlist_selected_count(2));
    click_widget(
        &mut app,
        &ctx,
        text_at(&dialog, &tr::playlist_create()).center(),
        1.2,
    );
    settle(&mut app, &ctx);
    let target = app
        .library
        .summaries
        .iter()
        .find(|s| s.name == "Test files")
        .expect("new playlist");
    assert_eq!(target.count, 2);
    app.switch_playlist(target.id);
    settle(&mut app, &ctx);
    let list = app.library.browse.as_ref().unwrap();
    assert_eq!(
        list.entries.iter().map(|e| e.media).collect::<Vec<_>>(),
        catalog
            .songs
            .iter()
            .map(|s| s.file.media)
            .collect::<Vec<_>>()
    );
}

/// A dialog stands on the lines of the page it covers: its dividers run on
/// from the song table and the playback bar, its frame from the rows.
#[test]
fn dialogs_continue_the_lines_of_the_song_table_and_the_playback_bar() {
    use crate::ui_kit::tests::{painted_frame_at, rules_at, window};
    let (_dir, mut app, ctx) = scanned_album();
    until(&mut app, &ctx, |a| a.library.catalog.songs.len() == 2);
    app.shell.page = shell::Page::Songs;
    let catalog = app.library.catalog.clone();
    let songs: Vec<_> = catalog.songs.iter().collect();
    let mut time = 10.;
    for (width, height, density) in [(920., 620., 1.), (1180., 760., 2.), (1512., 866., 1.25)] {
        let mut draw = |app: &mut PlayerApp| {
            let mut last = None;
            for _ in 0..4 {
                time += 0.5;
                let input = egui::RawInput {
                    time: Some(time),
                    ..window(egui::vec2(width, height), density)
                };
                let mut output = ctx.run_ui(input, |ui| draw_window(app, ui));
                output.textures_delta.clear();
                last = Some(output);
            }
            last.unwrap()
        };
        let page = draw(&mut app);
        // The table's header, and the playback bar at the bottom.
        let table = rules_at(&page, 86.);
        let bar = rules_at(&page, height - 40.);
        let dialog =
            crate::app::files::Dialog::removal(&songs, crate::library::Removal::LibraryOnly);
        app.handle_playlist_action(crate::playlist_ui::Action::FileDialog(dialog));
        let output = draw(&mut app);
        app.shell.pages.dialog = None;
        // The temporary directory can make either path wrap. Locate the
        // frame by its question and check both edges against the grid.
        let question = text_at(&output, &tr::library_remove_confirm(songs.len()));
        let frame = painted_frame_at(&output, question.center());
        let cells = (frame.height() - 1.) / 58.;
        assert!(
            cells >= 5. && (cells - cells.round()).abs() < 0.001,
            "{width}: {frame:?}"
        );
        assert!(frame.bottom() <= height - shell::BOTTOM_BAND);
        let rows = (frame.top() + 1. - 57.) / 58.;
        assert!((rows - rows.round()).abs() < 0.001, "{width}: {frame:?}");
        let on = |lines: &[f32], x: f32| lines.iter().any(|line| (line - x).abs() < 0.01);
        assert!(on(&table, frame.right()) && on(&bar, frame.right()));
        // A divider beside its line would be one the page does not have.
        for x in rules_at(&output, frame.top() + 1. + 2.5 * 58.) {
            assert!(on(&table, x) || on(&bar, x), "{width}: {x} is not a line");
        }
    }
}
