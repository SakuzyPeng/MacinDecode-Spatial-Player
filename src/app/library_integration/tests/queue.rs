//! The queue: what an edit does to playback and to the list it follows, and
//! the panel and the stage's pane where it is edited by hand.
use super::shortcuts::{Window, middle, says};
use super::*;
use crate::playlist::{MediaId, PlaylistSnapshot};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, vec2};

/// Songs one to five in a list of their own, and `others` in the default one.
struct Library {
    app: PlayerApp,
    ctx: egui::Context,
    list: PlaylistId,
    songs: Vec<Entry>,
    others: Vec<Entry>,
    _dir: tempfile::TempDir,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = open(dir.path());
        settle(&mut app, &ctx);
        let fill = |app: &mut PlayerApp, names: [&str; 5]| {
            let list = app.library.desired_browse.unwrap();
            let files = names.map(|name| dir.path().join(format!("{name}.ac4")));
            app.library.mutate(Mutation::Add(list, files.to_vec()));
            settle(app, &ctx);
            let shown = app.library.browse.clone().unwrap();
            (list, shown.entries.clone())
        };
        let (_, others) = fill(&mut app, ["a", "b", "c", "d", "e"]);
        app.library.mutate(Mutation::Create("Songs".into()));
        settle(&mut app, &ctx);
        let (list, songs) = fill(&mut app, ["one", "two", "three", "four", "five"]);
        Self {
            app,
            ctx,
            list,
            songs,
            others,
            _dir: dir,
        }
    }

    fn settle(&mut self) {
        settle(&mut self.app, &self.ctx);
    }

    fn queue(&mut self, song: &Entry) {
        self.app.play_next(vec![song.media]);
        self.settle();
    }

    fn playing(&self) -> &PlaylistSnapshot {
        self.app.library.playing.as_ref().unwrap()
    }

    /// The followed list, by the names of its files.
    fn order(&self) -> Vec<&str> {
        let entries = self.playing().entries.iter();
        entries.map(|e| name(&e.source)).collect()
    }

    fn current(&self) -> &str {
        name(&self.app.cursor.as_ref().unwrap().entry.source)
    }

    fn step(&mut self, step: PlaylistStep) -> String {
        self.app.select_neighbor(step);
        self.settle();
        self.current().to_owned()
    }

    fn mode(&mut self, list: PlaylistId, mode: PlaybackMode) {
        self.app.library.mutate(Mutation::Mode(list, mode));
        self.settle();
    }
}

fn name(source: &SelectedSource) -> &str {
    source.path().file_stem().unwrap().to_str().unwrap()
}

#[test]
fn a_song_plays_next_without_a_break_and_the_followed_list_stays_as_it_is() {
    let mut lib = Library::new();
    let (songs, others) = (lib.songs.clone(), lib.others.clone());
    lib.app.play_browsed_entry(songs[1].id);
    lib.settle();
    let request = lib.app.decoder.request_id();
    let browsed = lib.app.library.desired_browse;

    lib.app.play_next(vec![others[0].media, others[1].media]);
    lib.settle();
    lib.queue(&others[2]);
    let order = ["one", "two", "c", "a", "b", "three", "four", "five"];
    assert_eq!(lib.order(), order);
    // The file that is open goes on, in its place in the queue.
    assert_eq!(lib.app.decoder.request_id(), request);
    assert_eq!(lib.current(), "two");
    let cursor = lib.app.cursor.clone().unwrap();
    let queue = lib.playing().summary.clone();
    assert!(queue.now_playing && cursor.attached);
    assert_eq!(cursor.playlist, Some(queue.id));
    assert_eq!(lib.playing().entries[1].id, cursor.entry.id);
    // Nothing about the list or about what is browsed has changed.
    assert_eq!(lib.app.library.desired_browse, browsed);
    let kept = lib.app.library.browse.clone().unwrap();
    let kept: Vec<_> = kept.entries.iter().map(|e| e.id).collect();
    assert_eq!(kept, songs.iter().map(|e| e.id).collect::<Vec<_>>());

    // Two versions stay side by side to go back and forth between.
    assert_eq!(lib.app.checkpoint.queued.len(), 3);
    for (step, name) in [
        (PlaylistStep::Next, "c"),
        (PlaylistStep::Next, "a"),
        (PlaylistStep::Previous, "c"),
        (PlaylistStep::Next, "a"),
        (PlaylistStep::Next, "b"),
        (PlaylistStep::Next, "three"),
    ] {
        assert_eq!(lib.step(step), name);
    }
    assert!(lib.app.checkpoint.queued.is_empty());
    assert_eq!(lib.order(), order);

    // It is all there after a restart.
    lib.queue(&others[3]);
    lib.app.flush_persistence();
    let Library { app, _dir: dir, .. } = lib;
    drop(app);
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let list = app.library.playing.clone().unwrap();
    assert!(list.summary.now_playing);
    assert_eq!(list.entries.len(), 9);
    assert_eq!(name(&app.cursor.as_ref().unwrap().entry.source), "three");
    assert_eq!(app.checkpoint.queued, [others[3].media]);
}

#[test]
fn queued_songs_come_before_any_drawn_at_random() {
    let mut lib = Library::new();
    let (list, songs, others) = (lib.list, lib.songs.clone(), lib.others.clone());
    lib.mode(list, PlaybackMode::Shuffle);
    lib.app.play_browsed_entry(songs[3].id);
    lib.settle();
    lib.app.select_neighbor(PlaylistStep::Next);
    lib.settle();
    let first = lib.current().to_owned();
    assert_eq!(lib.app.shuffle_history.len(), 1);
    lib.app.play_next(vec![others[0].media, others[1].media]);
    lib.settle();
    // The queue is played the way the list was, back to where it came from.
    assert_eq!(lib.app.effective_playback_mode(), PlaybackMode::Shuffle);
    let id = lib.app.shuffle_choice().unwrap().0;
    assert_eq!(name(&lib.playing().entry(id).unwrap().source), "a");
    assert_eq!(lib.step(PlaylistStep::Next), "a");
    assert_eq!(lib.step(PlaylistStep::Next), "b");
    assert!(lib.app.checkpoint.queued.is_empty());
    assert_ne!(lib.step(PlaylistStep::Next), "b");
    for name in ["b", "a", first.as_str(), "four"] {
        assert_eq!(lib.step(PlaylistStep::Previous), name);
    }
}

#[test]
fn what_was_queued_outlives_the_music_it_was_queued_behind() {
    let mut lib = Library::new();
    let (songs, others) = (lib.songs.clone(), lib.others.clone());
    let media = |songs: &[Entry]| -> Vec<MediaId> { songs.iter().map(|e| e.media).collect() };
    lib.app.play_browsed_entry(songs[0].id);
    lib.settle();
    lib.app.play_next(vec![others[0].media, others[1].media]);
    lib.settle();
    assert_eq!(lib.step(PlaylistStep::Next), "a");

    // Playing from the library fills the queue anew.
    lib.app.play_now(media(&songs[2..]), 1);
    lib.settle();
    assert_eq!(lib.current(), "four");
    assert_eq!(lib.order(), ["three", "four", "b", "five"]);
    // So does another list, which is not touched for it.
    lib.app.play_browsed_entry(songs[1].id);
    lib.settle();
    assert_eq!(lib.current(), "two");
    assert_eq!(lib.order(), ["one", "two", "b", "three", "four", "five"]);
    assert_eq!(lib.app.library.browse.as_ref().unwrap().entries.len(), 5);
    // Once it is taken out or passed over, it is not brought along.
    let b = lib.playing().entries[2].id;
    let queue = lib.playing().summary.id;
    lib.app.library.mutate(Mutation::Remove(queue, vec![b]));
    lib.settle();
    lib.queue(&others[2]);
    let four = lib.playing().entries[4].clone();
    assert_eq!(name(&four.source), "four");
    lib.app.activate_entry(queue, four, true, false);
    lib.settle();
    lib.app.play_browsed_entry(songs[0].id);
    lib.settle();
    assert_eq!(lib.order(), ["one", "two", "three", "four", "five"]);
    assert!(!lib.playing().summary.now_playing);
}

#[test]
fn a_song_queued_after_the_last_one_or_before_the_first_is_ready_to_play() {
    let mut lib = Library::new();
    let others = lib.others.clone();
    assert!(lib.app.cursor.is_none());
    lib.app.play_next(vec![others[0].media, others[1].media]);
    lib.settle();
    assert_eq!(lib.current(), "a");
    assert!(!lib.app.playback_intent, "it waits to be played");
    assert_eq!(lib.order(), ["a", "b"]);
    assert_eq!(lib.app.checkpoint.queued, [others[1].media]);
    assert!(lib.app.can_select_neighbor(PlaylistStep::Next));

    // The song that plays was taken out of its list, and one comes after it.
    lib.queue(&others[2]);
    let current = lib.app.cursor.as_ref().unwrap().entry.media;
    let edit = crate::playlist::QueueEdit::Remove(current);
    lib.app.library.mutate(Mutation::Queue(edit));
    lib.settle();
    assert_eq!(lib.current(), "a");
    assert!(!lib.app.cursor.as_ref().unwrap().attached);
    lib.queue(&others[3]);
    assert_eq!(lib.order(), ["d", "c", "b"]);
    assert_eq!(lib.step(PlaylistStep::Next), "d");
}

/// Two short streams that really play: what is queued follows when the song
/// is over. Once everything is, Play goes on with what was queued since, and
/// only without that starts the last song again.
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
#[test]
fn a_queued_song_follows_the_one_that_is_over() {
    use crate::app::transport::TransportAction;
    use crate::backend::OutputPhase;

    let (_dir, mut app, ctx) = library_scan::playback_album();
    #[cfg(macinrender_output)]
    {
        let mut settings = app.output.settings().clone();
        crate::backend::TEST_SOFA.clone_into(&mut settings.sofa);
        settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
        settings.head_source = crate::head_tracking::HeadSource::Off;
        app.output.install_settings(settings);
    }
    let songs = &app.library.catalog.songs;
    let songs: Vec<_> = songs.iter().map(|song| song.file.media).collect();
    let at = |app: &PlayerApp, song: usize| {
        let cursor = app.cursor.as_ref();
        cursor.is_some_and(|cursor| cursor.entry.media == songs[song])
    };
    let over = |app: &PlayerApp| {
        app.output.snapshot().phase() == OutputPhase::Ended && !app.playback_intent
    };
    app.play_now(vec![songs[0]], 0);
    until(&mut app, &ctx, |app| at(app, 0));
    app.run_transport(TransportAction::Pause);
    app.play_next(vec![songs[1]]);
    settle(&mut app, &ctx);
    assert!(at(&app, 0));
    app.run_transport(TransportAction::Play);
    until(&mut app, &ctx, |app| at(app, 1));
    until(&mut app, &ctx, over);

    app.play_next(vec![songs[0]]);
    settle(&mut app, &ctx);
    assert!(at(&app, 1) && over(&app));
    app.run_transport(TransportAction::Play);
    assert!(at(&app, 0));
    until(&mut app, &ctx, over);
    app.run_transport(TransportAction::Play);
    assert!(at(&app, 0) && app.playback_intent);
    until(&mut app, &ctx, over);
}

/// A checkpoint from before the receipt names the list the queue was copied
/// from. If it got to the database between two edits, the second would copy
/// that list again and drop the song of the first.
#[test]
fn songs_queued_in_quick_succession_all_arrive() {
    let mut lib = Library::new();
    let (songs, others) = (lib.songs.clone(), lib.others.clone());
    lib.app.play_browsed_entry(songs[1].id);
    lib.settle();
    for other in &others {
        lib.app.play_next(vec![other.media]);
        lib.app.last_session_save -= Duration::from_secs(10);
        lib.app.persist_state(&lib.ctx, false);
    }
    // The browsed list changes before any receipt has arrived.
    lib.app.switch_playlist(PlaylistId(1));
    lib.settle();
    let order = [
        "one", "two", "e", "d", "c", "b", "a", "three", "four", "five",
    ];
    assert_eq!(lib.order(), order);
    assert!(lib.playing().summary.now_playing);
    assert_eq!(lib.current(), "two");
    assert!(lib.app.cursor.as_ref().unwrap().attached);
}

/// A window beside whose songs the queue is open.
fn window() -> Window {
    let mut window = Window::new();
    let (app, ctx) = (&mut window.app, &window.ctx);
    let list = app.library.desired_browse.unwrap();
    let names = ["one", "two", "three", "four", "five", "six"];
    let files = names.map(|name| std::env::temp_dir().join(format!("queue/{name}.ac4")));
    app.library.mutate(Mutation::Add(list, files.to_vec()));
    settle(app, ctx);
    let songs = app.library.browse.as_ref().unwrap().entries.clone();
    app.play_now(songs.iter().map(|e| e.media).collect(), 1);
    settle(app, ctx);
    app.shell.open(shell::Page::Songs);
    app.shell.queue_open = true;
    window.draw(vec![]);
    window.draw(vec![]);
    window
}

fn order(window: &Window) -> Vec<&str> {
    let entries = &window.app.library.playing.as_ref().unwrap().entries;
    entries.iter().map(|e| name(&e.source)).collect()
}

/// The title of a row, not that of the same song in the playback bar or over
/// the stage's pane.
fn row(output: &egui::FullOutput, title: &str) -> Rect {
    let mut texts = painted_text(output).into_iter();
    let begins = |x: f32| [48., 968.].iter().any(|left| (x - left).abs() < 3.);
    texts
        .find(|(said, place, _)| said == title && begins(place.left()))
        .unwrap_or_else(|| panic!("no row {title}"))
        .1
}

fn secondary(window: &mut Window, pos: Pos2) -> egui::FullOutput {
    for pressed in [true, false] {
        window.draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    window.draw(vec![]);
    window.draw(vec![])
}

fn drag(window: &mut Window, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    window.draw(vec![Event::PointerMoved(from), button(from, true)]);
    for i in 1..=4u8 {
        let at = from + (to - from) * (f32::from(i) / 4.);
        window.draw(vec![Event::PointerMoved(at)]);
    }
    window.draw(vec![button(to, false)]);
    settle(&mut window.app, &window.ctx);
    window.draw(vec![]);
}

#[test]
fn rows_are_taken_out_dragged_and_played_next_by_hand() {
    // On the stage the same rows do the same.
    for stage in [false, true] {
        let mut window = window();
        if stage {
            window.app.shell.enter_stage();
            window.app.shell.stage_pane = crate::app::stage_page::Pane::Queue;
            window.draw(vec![]);
        }
        let output = window.draw(vec![]);
        let place = |title: &str| row(&output, title).center();
        let step = place("two").y - place("one").y;
        if stage {
            // The six rows share the space between the tools and the table.
            let centres =
                ["one", "two", "three", "four", "five", "six"].map(|title| place(title).y);
            let mean = (centres[5] - centres[0]) / 5.;
            assert!(mean >= shell::CELL);
            assert!(
                centres
                    .windows(2)
                    .all(|pair| (pair[1] - pair[0] - mean).abs() < 1.5),
                "{centres:?}"
            );
        } else {
            assert!((step - shell::CELL).abs() < 3.);
        }

        // Above and below the middle of a row are the gaps on either side.
        drag(&mut window, place("five"), place("three") - vec2(0., 5.));
        let moved = ["one", "two", "five", "three", "four", "six"];
        assert_eq!(order(&window), moved);
        drag(&mut window, place("one"), place("four") + vec2(0., 30.));
        let moved = ["two", "five", "three", "one", "four", "six"];
        assert_eq!(order(&window), moved);
        // Where it is already, and off the list, nothing happens.
        drag(&mut window, place("four"), place("four") + vec2(0., 20.));
        drag(&mut window, place("four"), egui::pos2(500., 28.));
        assert_eq!(order(&window), moved);

        let output = window.draw(vec![]);
        let at = row(&output, "four").center();
        let output = secondary(&mut window, at);
        window.click_at(visible_label(&output, &tr::queue_play_next()).center());
        // The button says that something has come in, for a moment.
        assert_eq!(window.app.queue_icon(&window.ctx), shell::Icon::Done);
        settle(&mut window.app, &window.ctx);
        let moved = ["two", "four", "five", "three", "one", "six"];
        assert_eq!(order(&window), moved);
        assert_eq!(window.app.queue_icon(&window.ctx), shell::Icon::Done);
        let output = window.draw(vec![]);
        assert!(says(&output, &tr::queue_waiting(1)));

        // The way out is in the number's place while the pointer is there.
        let at = row(&output, "five");
        window.draw(vec![Event::PointerMoved(at.center())]);
        let output = window.draw(vec![]);
        let remove = named(&output, &tr::queue_remove());
        assert!(remove.x < at.left() && (remove.y - at.center().y).abs() < 16.);
        window.click_at(remove);
        settle(&mut window.app, &window.ctx);
        assert_eq!(order(&window), ["two", "four", "three", "one", "six"]);
        let output = window.wait(1.5);
        assert_eq!(window.app.queue_icon(&window.ctx), shell::Icon::Queue);

        // Two presses on a row go to it, and those in between are passed.
        let at = row(&output, "three").center();
        for pressed in [true, false, true, false] {
            window.draw(vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        settle(&mut window.app, &window.ctx);
        let cursor = window.app.cursor.as_ref().unwrap();
        assert_eq!(name(&cursor.entry.source), "three");
        assert!(window.app.checkpoint.queued.is_empty());
    }
}

/// On the stage the rows fill the pane, as long as there are enough of them.
/// A few keep the places they have in a full queue, and what is empty below
/// them is its end.
#[test]
fn a_few_songs_on_the_stage_keep_the_rows_of_a_full_queue() {
    let mut window = Window::new();
    let (app, ctx) = (&mut window.app, &window.ctx);
    let list = app.library.desired_browse.unwrap();
    let file = |i| std::env::temp_dir().join(format!("queue/song {i:02}.ac4"));
    let files = (0..30).map(file).collect();
    app.library.mutate(Mutation::Add(list, files));
    settle(app, ctx);
    let songs = app.library.browse.clone().unwrap();
    app.shell.enter_stage();
    app.shell.stage_pane = crate::app::stage_page::Pane::Queue;
    let mut places = |size: egui::Vec2, count: usize| {
        window.size = size;
        let entries = songs.entries[..count].to_vec();
        let queue = PlaylistSnapshot::new(songs.summary.clone(), entries, songs.browse.clone());
        window.app.library.playing = Some(Arc::new(queue));
        // A build without a decoder says so in a row above the table.
        window.app.status = StatusLine::quiet();
        let titles = painted_text(&window.draw(vec![]));
        let titles = titles.into_iter().filter(|(said, place, clip)| {
            said.starts_with("song ")
                && !said.contains('.')
                && (place.left() - 48.).abs() < 3.
                && clip.contains_rect(*place)
        });
        titles.map(|(_, place, _)| place).collect::<Vec<_>>()
    };
    for (height, fits) in [(620., 4), (871., 8), (1080., 12)] {
        let size = vec2(1180., height);
        places(size, 30);
        let full = places(size, 30);
        assert_eq!(full.len(), fits, "{height}");
        for count in [1, 2, 3, fits - 1, fits, fits + 1] {
            assert_eq!(places(size, count), full[..count.min(fits)], "{height}");
        }
    }

    // A song let go of below the last one goes there.
    let mut window = self::window();
    window.size.y = 871.;
    let songs = window.app.library.browse.clone().unwrap();
    let three = songs.entries[..3].iter().map(|e| e.media).collect();
    window.app.play_now(three, 1);
    settle(&mut window.app, &window.ctx);
    window.app.shell.enter_stage();
    window.app.shell.stage_pane = crate::app::stage_page::Pane::Queue;
    window.draw(vec![]);
    let output = window.draw(vec![]);
    let [one, three] = ["one", "three"].map(|title| row(&output, title).center());
    drag(&mut window, one, three + vec2(0., 150.));
    assert_eq!(order(&window), ["two", "three", "one"]);
}

/// The wheel does nothing while a row is dragged, so the list moves on by
/// itself: in the queue, and in the table of a playlist.
#[test]
fn a_list_scrolls_on_while_a_row_is_dragged_to_its_edge() {
    for table in [false, true] {
        let mut window = Window::new();
        let (app, ctx) = (&mut window.app, &window.ctx);
        let list = app.library.desired_browse.unwrap();
        let file = |i| std::env::temp_dir().join(format!("queue/song {i}.ac4"));
        let files: Vec<_> = (0..40).map(file).collect();
        app.library.mutate(Mutation::Add(list, files));
        settle(app, ctx);
        if table {
            app.shell.open(shell::Page::Playlists);
        } else {
            let songs = app.library.browse.as_ref().unwrap().entries.clone();
            app.play_now(songs.iter().map(|e| e.media).collect(), 0);
            settle(app, ctx);
            app.shell.open(shell::Page::Songs);
            app.shell.queue_open = true;
        }
        window.draw(vec![]);
        // The titles in view, and the part of the window they scroll in.
        let panel = if table { 0. } else { window.size.x - 270. };
        let shown = |output: &egui::FullOutput| {
            let mut titles = Vec::new();
            let mut body = Rect::NOTHING;
            for (said, place, clip) in painted_text(output) {
                if said.starts_with("song ") && place.left() > panel {
                    // In the table every row has a clip of its own.
                    body = body.union(clip);
                    if clip.contains_rect(place) {
                        titles.push((said, place));
                    }
                }
            }
            (titles, body)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let place_of = |window: &Window, title: &str| {
            let library = &window.app.library;
            let list = if table {
                &library.browse
            } else {
                &library.playing
            };
            let mut entries = list.as_ref().unwrap().entries.iter();
            entries.position(|e| name(&e.source) == title).unwrap()
        };
        let hold = |window: &mut Window, down: bool| {
            let output = window.wait(1.);
            // Without the file names, which end in ".ac4".
            let (mut titles, body) = shown(&output);
            titles.retain(|(said, _)| !said.contains('.'));
            let (row, edge) = if down {
                (1, body.bottom() - 4.)
            } else {
                (titles.len() - 1, body.top() + 4.)
            };
            let (title, from) = titles[row].clone();
            let from = from.center();
            let to = egui::pos2(from.x, edge);
            window.draw(vec![Event::PointerMoved(from), button(from, true)]);
            for i in 1..=4u8 {
                let at = from + (to - from) * (f32::from(i) / 4.);
                window.draw(vec![Event::PointerMoved(at)]);
            }
            for _ in 0..120 {
                window.draw(vec![]);
            }
            let there = shown(&window.draw(vec![])).0;
            assert!(there.iter().all(|(said, _)| *said != title), "{there:?}");
            window.draw(vec![button(to, false)]);
            settle(&mut window.app, &window.ctx);
            (place_of(window, &title), titles.len())
        };
        let (place, rows) = hold(&mut window, true);
        assert!(place > rows + 3, "{place} after {rows} rows");
        // And back up again, beyond the first row that is in view.
        let (place, _) = hold(&mut window, false);
        assert!(place < 2, "{place}");
    }
}

/// While the queue plays, which can be a copy of the list that is shown, the
/// file is marked there. A list that plays marks nothing in the others.
#[test]
fn the_playing_file_is_marked_in_the_list_its_queue_was_copied_from() {
    let mut window = Window::new();
    let (app, ctx) = (&mut window.app, &window.ctx);
    let names = ["one", "two", "three"];
    let files = names.map(|name| std::env::temp_dir().join(format!("queue/{name}.ac4")));
    let other = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(other, files.to_vec()));
    app.library.mutate(Mutation::Create("Songs".into()));
    settle(app, ctx);
    let list = app.library.desired_browse.unwrap();
    assert_ne!(list, other);
    app.library.mutate(Mutation::Add(list, files.to_vec()));
    settle(app, ctx);
    let songs = app.library.browse.as_ref().unwrap().entries.clone();
    app.play_browsed_entry(songs[0].id);
    settle(app, ctx);
    app.shell.open(shell::Page::Playlists);
    let marked = |window: &mut Window, list| {
        window.app.switch_playlist(list);
        settle(&mut window.app, &window.ctx);
        window.draw(vec![]);
        let output = window.draw(vec![]);
        // Its number gives way to the level mark.
        let texts = painted_text(&output);
        let bar = window.size.y - shell::BOTTOM_BAND;
        names.map(|name| {
            let mut titles = texts.iter().map(|(said, place, _)| (said, *place));
            let title = titles.find(|(said, place)| *said == name && place.bottom() < bar);
            let title = title.expect("a row").1;
            !texts.iter().any(|(said, place, _)| {
                let off = place.center() - title.center();
                said.parse::<u8>().is_ok()
                    && (title.left() - 120.0..title.left()).contains(&place.left())
                    && off.y.abs() < shell::CELL / 2.
            })
        })
    };
    assert_eq!(marked(&mut window, list), [true, false, false]);
    assert_eq!(marked(&mut window, other), [false; 3]);
    window.app.play_next(vec![songs[2].media]);
    settle(&mut window.app, &window.ctx);
    let playing = window.app.library.playing.clone().unwrap();
    assert!(playing.summary.now_playing);
    assert_eq!(marked(&mut window, list), [true, false, false]);
    window.app.select_neighbor(PlaylistStep::Next);
    settle(&mut window.app, &window.ctx);
    for shown in [list, other, playing.summary.id] {
        assert_eq!(marked(&mut window, shown), [false, false, true]);
    }
}

#[test]
fn the_queue_is_saved_as_a_list_and_cleared_around_the_current_song() {
    for stage in [false, true] {
        let mut window = window();
        if stage {
            window.app.shell.enter_stage();
            window.app.shell.stage_pane = crate::app::stage_page::Pane::Queue;
            window.draw(vec![]);
        }
        window.click(&tr::queue_save());
        window.draw(vec![Event::Text("A/B".into())]);
        window.click(&tr::playlist_create());
        settle(&mut window.app, &window.ctx);
        let saved = window.app.library.summaries.last().unwrap();
        assert_eq!((saved.name.as_str(), saved.count), ("A/B", 6));
        // It is still the queue that plays.
        let playing = |window: &Window| {
            let list = window.app.library.playing.clone().unwrap();
            list.summary.now_playing
        };
        assert!(playing(&window));

        window.click(&tr::queue_clear());
        settle(&mut window.app, &window.ctx);
        assert_eq!(order(&window), ["two"]);
        // With nothing else in it, there is nothing more to clear.
        let output = window.draw(vec![]);
        window.click_at(middle(&output, &tr::queue_clear()));
        settle(&mut window.app, &window.ctx);
        assert_eq!(order(&window), ["two"]);

        // While a saved list is followed, there is no need to save it. A row
        // dropped where it is changes nothing, and clearing leaves it alone.
        let list = window.app.library.summaries.last().unwrap().id;
        window.app.switch_playlist(list);
        settle(&mut window.app, &window.ctx);
        let entry = window.app.library.browse.as_ref().unwrap().entries[2].id;
        window.app.play_browsed_entry(entry);
        settle(&mut window.app, &window.ctx);
        assert!(!playing(&window));
        let output = window.draw(vec![]);
        assert!(output_mentions(&output, &tr::queue_following("A/B")));
        window.click_at(middle(&output, &tr::queue_save()));
        assert!(window.app.shell.pages.dialog.is_none());
        let at = row(&output, "four").center();
        drag(&mut window, at, at + vec2(0., 20.));
        assert!(!playing(&window));
        window.click(&tr::queue_clear());
        settle(&mut window.app, &window.ctx);
        assert!(playing(&window));
        assert_eq!(order(&window), ["three"]);
        let kept = window.app.library.browse.as_ref().unwrap();
        assert_eq!((kept.summary.id, kept.entries.len()), (list, 6));
    }
}

fn output_mentions(output: &egui::FullOutput, text: &str) -> bool {
    painted_text(output)
        .iter()
        .any(|(said, ..)| said.contains(text))
}

/// The rows stand on the lines of the page's own, and the buttons below the
/// two icons end where those do.
#[test]
fn the_panel_keeps_to_the_lines_of_the_page_in_every_width_and_language() {
    let mut window = window();
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for size in [vec2(1180., 760.), vec2(1512., 900.), vec2(920., 620.)] {
                window.size = size;
                window.draw(vec![]);
                let output = window.draw(vec![]);
                let below = size.x < 1100.;
                let right = size.x - 14.;
                let area = Rect::from_min_max(
                    egui::pos2(if below { 84. } else { size.x - 300. }, 0.),
                    egui::pos2(size.x, size.y - shell::BOTTOM_BAND),
                );
                let area = if below {
                    let height = 2. * shell::CELL + crate::ui_kit::table::HEADER;
                    area.with_min_y(area.bottom() - height)
                } else {
                    area.with_min_x(size.x - (size.x - 920.).min(300.))
                };
                for shape in &output.shapes {
                    if let egui::Shape::Text(text) = &shape.shape
                        && area.contains(text.visual_bounding_rect().center())
                    {
                        let words = &text.galley.job.text;
                        assert!(!text.galley.elided, "{words} at {}", size.x);
                    }
                }
                let boxes = crate::ui_kit::tests::boxes(&output, area, 30.);
                assert_eq!(boxes.len(), 4, "{boxes:?}");
                let ends = boxes.iter().filter(|b| (b.right() - right).abs() < 0.6);
                assert_eq!(ends.count(), if below { 1 } else { 2 }, "{boxes:?}");
                let head = if below { area.top() + 39. } else { 115. };
                let left = area.left() + 48.;
                let two = painted_text(&output);
                let two = two.iter().filter(|(said, ..)| said == "two");
                let mut two = two.filter(|(_, place, _)| (place.left() - left).abs() < 3.);
                let place = two.next().expect("the current song is in view").1;
                let off = (place.center().y - head) % shell::CELL - 18.5;
                assert!(off.abs() < 2., "{place:?} at {}", size.x);
            }
        });
    }
}

#[test]
fn shuffle_queue_can_prioritize_adjacent_song() {
    let mut w = window();
    let id = w.app.library.playing.as_ref().unwrap().summary.id;
    w.app
        .library
        .mutate(Mutation::Mode(id, PlaybackMode::Shuffle));
    settle(&mut w.app, &w.ctx);
    assert_eq!(w.app.effective_playback_mode(), PlaybackMode::Shuffle);
    let output = w.draw(vec![]);
    let at = row(&output, "three").center();
    let output = secondary(&mut w, at);
    w.click_at(visible_label(&output, &tr::queue_play_next()).center());
    settle(&mut w.app, &w.ctx);
    let next = &w.app.library.playing.as_ref().unwrap().entries[2];
    assert_eq!(w.app.checkpoint.queued, [next.media]);
    assert_eq!(w.app.shuffle_choice().unwrap().0, next.id);
}

#[test]
fn esc_in_queue_save_keeps_playlist_manager_open() {
    let mut w = window();
    w.app.shell.open(shell::Page::Playlists);
    w.draw(vec![]);
    w.click(&tr::playlist_manage());
    assert!(w.app.playlist_ui.managing());
    w.click(&tr::queue_save());
    assert!(w.app.shell.pages.dialog.is_some());
    w.press(egui::Key::Escape, Modifiers::NONE);
    assert!(w.app.shell.pages.dialog.is_none());
    assert!(w.app.playlist_ui.managing());
    w.press(egui::Key::Escape, Modifiers::NONE);
    assert!(!w.app.playlist_ui.managing());
}

#[cfg(all(feature = "openjoc", macinrender_output))]
#[test]
fn edit_during_session_restore_keeps_the_seek() {
    use crate::backend::{OutputPhase, SpatialBackendKind};
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc");
    let frame = 6144;
    for edit in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = open(dir.path());
        settle(&mut app, &ctx);
        let list = app.library.desired_browse.unwrap();
        app.library.mutate(Mutation::Add(
            list,
            vec![fixture.join("48000-6ch.ec3"), fixture.join("48000-2ch.ec3")],
        ));
        settle(&mut app, &ctx);
        let songs = app.library.browse.as_ref().unwrap().entries.clone();
        app.activate_entry(list, songs[0].clone(), false, false);
        app.checkpoint.frame = frame;
        app.checkpoint.sample_rate = 48_000;
        app.flush_persistence();
        app.library.shutdown();
        drop(app);

        let (mut app, ctx) = open(dir.path());
        // Let the library worker finish while the decoder is still unavailable.
        let drain = |app: &mut PlayerApp| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while app.library.busy() {
                assert!(Instant::now() < deadline);
                app.poll_library(&ctx);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(app.library.error.is_none());
        };
        drain(&mut app);
        let mut settings = app.output.settings().clone();
        settings.null_output = true;
        settings.mode = SpatialBackendKind::SafBinaural;
        settings.head_source = crate::head_tracking::HeadSource::Off;
        crate::backend::TEST_SOFA.clone_into(&mut settings.sofa);
        app.output.install_settings(settings);
        assert_eq!(app.resume.as_ref().unwrap().frame, frame);
        assert!(app.restore_session_seek(&ctx));
        if edit {
            app.play_next(vec![songs[1].media]);
            drain(&mut app);
            assert!(app.library.playing.as_ref().unwrap().summary.now_playing);
        }
        assert_eq!(app.cursor.as_ref().unwrap().entry.media, songs[0].media);
        until(&mut app, &ctx, |app| {
            app.resume.is_none() && app.output.snapshot().phase() == OutputPhase::Paused
        });
        assert_eq!(
            app.output.snapshot().playhead_frames(),
            frame,
            "edit = {edit}"
        );
    }
}

#[test]
fn play_next_order_survives_change_of_playlist() {
    let mut lib = Library::new();
    let (songs, others) = (lib.songs.clone(), lib.others.clone());
    lib.app.play_browsed_entry(songs[0].id);
    lib.settle();
    lib.queue(&others[0]);
    lib.queue(&others[1]);
    assert_eq!(
        lib.order(),
        ["one", "b", "a", "two", "three", "four", "five"]
    );
    lib.app.play_browsed_entry(songs[1].id);
    lib.settle();
    assert_eq!(
        lib.order(),
        ["one", "two", "b", "a", "three", "four", "five"]
    );
    lib.app.library.mutate(Mutation::Queue(QueueEdit::Move {
        media: others[0].media,
        before: Some(others[1].media),
    }));
    lib.settle();
    lib.app.play_now(vec![songs[4].media], 0);
    lib.settle();
    assert_eq!(lib.order(), ["five", "a", "b"]);
}

#[test]
fn immediate_exit_after_queue_edit() {
    let mut lib = Library::new();
    lib.app.play_browsed_entry(lib.songs[0].id);
    lib.settle();
    let media = lib.others[0].media;
    lib.app.play_next(vec![media]);
    lib.app.flush_persistence();
    lib.app.library.shutdown();
    let Library { app, _dir: dir, .. } = lib;
    drop(app);
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let list = app.library.playing.as_ref().unwrap();
    assert!(list.summary.now_playing);
    assert_eq!(app.checkpoint.queued, [media]);
}

#[test]
fn rapid_play_next_requests_keep_the_first_song_loaded_while_idle() {
    let mut lib = Library::new();
    let others = lib.others.clone();
    assert!(lib.app.cursor.is_none());
    lib.app.play_next(vec![others[0].media]);
    lib.app.play_next(vec![others[1].media]);
    lib.settle();
    assert_eq!(lib.order(), ["a", "b"]);
    assert_eq!(lib.app.checkpoint.queued, [others[1].media]);
    lib.queue(&others[2]);
    assert_eq!(lib.order(), ["a", "c", "b"]);
    assert_eq!(
        lib.app.checkpoint.queued,
        [others[2].media, others[1].media]
    );
}

#[test]
fn queue_edit_while_play_now_pending() {
    let mut lib = Library::new();
    lib.app.play_browsed_entry(lib.songs[0].id);
    lib.settle();
    let others = lib.others.clone();
    lib.app.play_now(vec![others[0].media, others[1].media], 0);
    lib.app.play_next(vec![others[2].media]);
    lib.settle();
    assert_eq!(lib.order(), ["a", "c", "b"]);
    assert_eq!(lib.current(), "a");
    assert!(lib.app.cursor.as_ref().unwrap().attached);
}

#[test]
fn replacement_and_edits_survive_exit_before_any_receipts() {
    let mut lib = Library::new();
    lib.app.play_browsed_entry(lib.songs[0].id);
    lib.settle();
    let [a, b, c, d, _] = std::array::from_fn(|i| lib.others[i].media);
    lib.app.play_next(vec![b]);
    // Choose the second occurrence of A. The already queued B moves after it.
    lib.app.play_now(vec![b, a, a, d], 2);
    lib.app.play_next(vec![c]);
    lib.app.flush_persistence();
    lib.app.library.shutdown();
    let Library { app, _dir: dir, .. } = lib;
    drop(app);
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let list = app.library.playing.as_ref().unwrap();
    let order: Vec<_> = list.entries.iter().map(|e| e.media).collect();
    assert_eq!(order, [a, c, b, d]);
    let cursor = app.cursor.as_ref().unwrap();
    assert!(cursor.attached);
    assert_eq!(cursor.entry.id, list.entries[0].id);
    assert_eq!(app.checkpoint.queued, [c, b]);
    assert!(!app.playback_intent);
}

#[cfg(feature = "decode")]
#[test]
fn demo_parks_the_previous_song_when_it_cancels_a_replacement() {
    let mut lib = Library::new();
    let entry = lib.songs[2].id;
    lib.app.play_browsed_entry(entry);
    lib.settle();
    lib.app.play_now(vec![lib.others[0].media], 0);
    lib.app.activate_demo(true);
    lib.app.flush_persistence();
    lib.app.library.shutdown();
    let Library { app, _dir: dir, .. } = lib;
    drop(app);
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, entry);
}

#[test]
fn an_earlier_queue_copy_cannot_override_a_new_choice_in_the_same_playlist() {
    let mut lib = Library::new();
    lib.app.play_browsed_entry(lib.songs[0].id);
    lib.settle();
    lib.app.play_next(vec![lib.others[0].media]);
    lib.app.play_browsed_entry(lib.songs[2].id);
    lib.settle();
    assert_eq!(lib.playing().summary.id, lib.list);
    assert_eq!(lib.current(), "three");
    assert!(lib.app.cursor.as_ref().unwrap().attached);
    assert_eq!(lib.step(PlaylistStep::Next), "four");
}
