//! The passages between pages (`app::passage`), pass by pass as `ui` draws
//! them. Nothing here needs a GPU: the scene is a callback with a place.
use super::*;
use crate::app::passage::Cover;
use crate::media::format::{Container, Format};
use crate::media::{MediaCodec, tags::Tags};
use crate::playlist::MediaId;
use crate::scene_view::{ObjectView, SceneViewFrame, SceneViewMirror};
use egui::{Event, Rect, Shape, Vec2, pos2, vec2};
use shell::Page;

/// Seconds between two passes.
const STEP: f64 = 0.01;

struct Window {
    app: PlayerApp,
    ctx: egui::Context,
    frame: Option<SceneViewFrame>,
    size: Vec2,
    time: f64,
    _dir: tempfile::TempDir,
}

impl Window {
    /// Twenty albums, the ninth of them with a cover, and four objects.
    fn library() -> Self {
        use crate::library::catalog::{self, Row};
        let dir = tempfile::tempdir().unwrap();
        write_copies(dir.path(), "ninth");
        let (mut app, ctx) = open(dir.path());
        crate::theme::install(&ctx);
        settle(&mut app, &ctx);
        let rows: Vec<_> = (1..=20)
            .map(|i| Row {
                media: MediaId(i),
                path: format!("/m/Artist/Album {i:02}/song.m4a").into(),
                root: None,
                unavailable: false,
                stamp: None,
                content_id: None,
                info: Arc::new(crate::library::MediaInfo {
                    tags: Tags {
                        artist: Some("Artist".into()),
                        album: Some(format!("Album {i:02}")),
                        ..Default::default()
                    },
                    format: Some(Format::new(MediaCodec::Apac, Container::Mp4)),
                    cover: (i == 9).then(|| "ninth".into()),
                }),
            })
            .collect();
        app.library.catalog = Arc::new(catalog::build(&rows, &["/m".into()]));
        Self::new(dir, app, ctx)
    }

    fn new(dir: tempfile::TempDir, mut app: PlayerApp, ctx: egui::Context) -> Self {
        app.scene_renderer_ready = true;
        app.preferences.lyrics.switch_ms = 0;
        app.preferences.lyrics.style.mode = crate::lyrics::Mode::Off;
        // A build without a decoder says so after a second.
        app.status = StatusLine::quiet();
        let key = app.decoder.playback_key();
        let mirror = SceneViewMirror::new();
        let objects = (1..=4).map(|i| ObjectView {
            element_id: i,
            active: true,
            gain: 1.,
            ..Default::default()
        });
        mirror.write(key, objects, 0, 48_000);
        let frame = mirror.read(key);
        Self {
            app,
            ctx,
            frame,
            size: vec2(1180., 760.),
            time: 0.,
            _dir: dir,
        }
    }

    fn ninth(&self) -> Page {
        let albums = &self.app.library.catalog.albums;
        Page::Album(
            albums
                .iter()
                .find(|a| a.title.named() == Some("Album 09"))
                .unwrap()
                .key
                .clone(),
        )
    }

    fn pass_after(&mut self, step: f64, events: Vec<Event>) -> egui::FullOutput {
        self.time += step;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            focused: true,
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, self.frame.as_ref());
        let mut output = self.ctx.run_ui(input, |ui| app.draw_pages(ui, frame));
        output.textures_delta.clear();
        output
    }

    fn pass(&mut self) -> egui::FullOutput {
        self.pass_after(STEP, vec![])
    }

    /// The page without a passage, and with the covers that are read for it.
    fn rest(&mut self) -> egui::FullOutput {
        for _ in 0..4 {
            self.pass_after(0.5, vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..12 {
            self.pass_after(0.5, vec![]);
        }
        assert!(!self.app.passage.running());
        self.pass_after(0.5, vec![])
    }

    /// The passes of the passage that has been asked for.
    fn passage(&mut self) -> Vec<egui::FullOutput> {
        let mut passes = Vec::new();
        while self.app.passage.running() {
            passes.push(self.pass());
            assert!(passes.len() < 60, "a passage without an end");
        }
        // The page itself, in the pass that ends it.
        passes.pop();
        passes
    }

    fn ask(&mut self, page: Page) -> egui::FullOutput {
        self.app.shell.ask(page);
        self.pass()
    }

    fn button(at: egui::Pos2, pressed: bool) -> Vec<Event> {
        let button = Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![Event::PointerMoved(at), button]
    }

    fn click(&mut self, at: egui::Pos2) {
        self.pass_after(STEP, vec![Event::PointerMoved(at)]);
        self.pass_after(STEP, Self::button(at, true));
        self.pass_after(STEP, Self::button(at, false));
    }
}

/// The square copies of a cover that the library's pages read.
fn write_copies(dir: &Path, key: &str) {
    let covers = dir.join("covers");
    std::fs::create_dir_all(&covers).unwrap();
    for size in crate::library::COVER_SIZES {
        image::DynamicImage::new_rgb8(size, size)
            .save(covers.join(format!("{key}-{size}.jpg")))
            .unwrap();
    }
}

/// The ground of the scene: the thumbnail's, the stage's, or what is on its
/// way between the two.
fn surface(output: &egui::FullOutput) -> Rect {
    let scene = output
        .shapes
        .iter()
        .position(|s| matches!(s.shape, Shape::Callback(_)))
        .expect("a scene");
    output.shapes[..scene]
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == crate::theme::STAGE => Some(r.rect),
            _ => None,
        })
        .expect("its ground")
}

fn pictures(output: &egui::FullOutput) -> impl DoubleEndedIterator<Item = Rect> {
    output.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
            Some(mesh.calc_bounds())
        }
        _ => None,
    })
}

/// Every cover that is a picture. Nothing plays, so the bar has none.
fn covers(output: &egui::FullOutput) -> Vec<Rect> {
    pictures(output).collect()
}

/// How far `at` has come from one rectangle to the other, by its height.
fn share(from: Rect, to: Rect, at: Rect) -> f32 {
    (at.height() - from.height()) / (to.height() - from.height())
}

fn near(a: Rect, b: Rect, by: f32) -> bool {
    (a.min - b.min).abs().max_elem() <= by && (a.max - b.max).abs().max_elem() <= by
}

/// Every line of text with its place and its strength.
fn lines(output: &egui::FullOutput) -> Vec<(String, egui::Pos2, f32)> {
    fn visit(shape: &Shape, clip: Rect, all: &mut Vec<(String, egui::Pos2, f32)>) {
        match shape {
            Shape::Text(text) if clip.is_positive() => {
                let ink = text.visual_bounding_rect();
                if clip.contains(ink.center()) {
                    all.push((
                        text.galley.job.text.clone(),
                        ink.center().round(),
                        text.opacity_factor,
                    ));
                }
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, clip, all)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    for s in &output.shapes {
        visit(&s.shape, s.clip_rect, &mut all);
    }
    all
}

#[test]
fn the_scene_grows_out_of_the_thumbnail_from_any_page_and_goes_back_into_it() {
    let mut window = Window::library();
    window.app.output.pretend_to_play();
    let ninth = window.ninth();
    for (size, fold, bank, panel) in [
        (vec2(1180., 760.), false, false, false),
        (vec2(1512., 866.), true, false, false),
        (vec2(1512., 866.), false, true, true),
        (vec2(920., 620.), false, false, false),
        (vec2(920., 620.), false, false, true),
    ] {
        window.size = size;
        window.app.shell.stage_collapsed = fold;
        window.app.meter_bank_open = bank;
        for page in [
            Page::Albums,
            ninth.clone(),
            Page::Songs,
            Page::Artists,
            Page::Playlists,
            Page::Search,
            Page::Favourites,
            Page::Settings,
        ] {
            let place = format!("{page:?} at {size:?}, fold {fold}, panel {panel}");
            window.app.lyrics.open = panel;
            window.app.shell.open(page.clone());
            let small = surface(&window.rest());
            assert_eq!(small.size(), Vec2::splat(60.), "{place}");
            // The pass that asks still draws the whole page it is on.
            assert_eq!(surface(&window.ask(Page::Stage)), small, "{place}");
            let there = window.passage();
            let large = surface(&window.rest());
            assert!(large.width() > 200. && large.height() > 400., "{place}");
            window.ask(Page::Stage);
            let back = window.passage();
            assert_eq!(window.app.shell.page, page);
            assert_eq!(surface(&window.rest()), small, "{place}");

            for (passes, seconds, from, to) in
                [(&there, 0.30, small, large), (&back, 0.24, large, small)]
            {
                #[allow(clippy::cast_precision_loss, reason = "a few passes")]
                let taken = passes.len() as f64 * STEP;
                assert!((taken - seconds).abs() < 0.025, "{place}: {taken} s");
                let mut last = 0.;
                for pass in passes {
                    let at = surface(pass);
                    let way = share(from, to, at);
                    // Always on, never by a jump, and as one rectangle.
                    assert!((-0.001..0.13).contains(&(way - last)), "{place}: {way}");
                    assert!(
                        near(at, from.lerp_towards(&to, way), 0.6),
                        "{place}: {at:?}"
                    );
                    last = way;
                }
                assert!(share(from, to, surface(&passes[0])) < 0.02, "{place}");
                assert!(last > 0.98, "{place}: {last}");
            }
        }
    }
}

#[test]
fn text_comes_and_goes_without_a_step_and_only_what_is_on_the_scene_moves() {
    let mut window = Window::library();
    window.app.output.pretend_to_play();
    window.app.shell.open(Page::Songs);
    let library = lines(&window.rest());
    window.ask(Page::Stage);
    let passes = window.passage();
    let stage = lines(&window.rest());
    assert!(library.len() > 40 && stage.len() > 20);
    let scene = surface(&window.rest());
    // What stands in the same place on both pages has two lines to follow.
    let single = |all: &[(String, egui::Pos2, f32)], other: &[(String, egui::Pos2, f32)]| {
        let mut chosen = all.to_vec();
        chosen.retain(|(text, at, _)| {
            let same = |l: &&(String, egui::Pos2, f32)| l.0 == *text && l.1 == *at;
            all.iter().filter(same).count() == 1 && !other.iter().any(|l| same(&l))
        });
        chosen
    };
    let mut counted = 0;
    for (lines_of, entering) in [
        (single(&library, &stage), false),
        (single(&stage, &library), true),
    ] {
        for (text, at, _) in lines_of {
            if entering && scene.contains(at) {
                continue;
            }
            let mut last = if entering { 0. } else { 1. };
            for (i, pass) in passes.iter().enumerate() {
                let found = lines(pass);
                let mut strength = found
                    .iter()
                    .filter(|l| l.0 == text && l.1.distance(at) < 1.5)
                    .map(|l| l.2);
                let now = strength.next().unwrap_or(0.);
                assert!(strength.next().is_none(), "{text:?} twice in pass {i}");
                let step = if entering { now - last } else { last - now };
                assert!(step >= -0.001, "{text:?} turns back in pass {i}");
                // The line uncovers the column's text, or covers the page's, at
                // the strength it has by then.
                let uncovered = last == 0. && at.x < scene.left();
                if !uncovered && now > 0. {
                    assert!(step < 0.3, "{text:?} steps by {step} in pass {i}");
                }
                last = now;
            }
            if entering {
                assert!(last > 0.97, "{text:?} ends at {last}");
            }
            counted += 1;
        }
    }
    assert!(counted > 60, "{counted}");
}

#[test]
fn a_passage_answers_at_once_and_turns_round_where_it_is() {
    let mut window = Window::library();
    window.app.output.pretend_to_play();
    window.app.shell.open(Page::Settings);
    let small = surface(&window.rest());
    window.ask(Page::Stage);
    let mut reached = small;
    for _ in 0..11 {
        reached = surface(&window.pass());
    }
    assert!(reached.height() > 200. && reached.height() < 600.);
    // Back is where it will stand, though it has hardly come up yet.
    window.click(pos2(31., 28.5));
    assert_eq!(window.app.shell.page, Page::Settings);
    let turned = surface(&window.pass());
    assert!(
        turned.height() > reached.height(),
        "three passes further on"
    );
    let mut last = turned.height();
    let back = window.passage();
    for pass in &back {
        let height = surface(pass).height();
        assert!(height < last && last - height < 100., "{last} to {height}");
        last = height;
    }
    #[allow(clippy::cast_precision_loss, reason = "a few passes")]
    let taken = back.len() as f64 * STEP;
    assert!(taken < 0.2, "a whole way back: {taken} s");
    assert!(near(surface(back.last().unwrap()), small, 6.));
    assert_eq!(surface(&window.rest()), small);
}

#[test]
fn a_system_motion_preference_applies_only_to_its_own_player() {
    let mut regular = Window::library();
    let mut reduced = Window::library();
    reduced.app.system_reduced_motion.set(true).unwrap();
    regular.app.system_reduced_motion.set(false).unwrap();

    for (window, animate) in [(&mut reduced, false), (&mut regular, true)] {
        window.app.shell.open(Page::Albums);
        window.rest();
        let Page::Album(key) = window.ninth() else {
            unreachable!();
        };
        assert_eq!(window.app.cover_flies(&window.ctx, &key), animate);
        window.ask(Page::Stage);
        assert_eq!(window.app.passage.running(), animate);
    }
}

#[test]
fn the_rail_a_resize_and_reduced_motion_all_go_without_a_passage() {
    let mut window = Window::library();
    window.app.output.pretend_to_play();
    window.app.shell.open(Page::Albums);
    window.rest();
    for page in [Page::Songs, Page::Artists, Page::Settings, Page::Albums] {
        window.ask(page.clone());
        assert!(!window.app.passage.running(), "{page:?}");
        assert_eq!(window.app.shell.page, page);
    }
    // A window of another size has no place for what has been left.
    window.ask(Page::Stage);
    window.pass();
    assert!(window.app.passage.running());
    window.size = vec2(1000., 700.);
    let resized = surface(&window.pass());
    assert!(!window.app.passage.running());
    assert_eq!(resized, surface(&window.rest()));

    window.ctx.all_styles_mut(|style| style.animation_time = 0.);
    for _ in 0..2 {
        window.ask(Page::Stage);
        assert!(!window.app.passage.running());
        let first = lines(&window.pass());
        assert_eq!(first, lines(&window.rest()));
    }
    // A click on an album waits for the second one, as it does without a cover.
    window.app.shell.open(Page::Albums);
    let wall = window.rest();
    window.click(covers(&wall)[0].center());
    for _ in 0..25 {
        window.pass();
        assert_eq!(window.app.shell.page, Page::Albums);
    }
    for _ in 0..8 {
        window.pass();
    }
    assert_eq!(window.app.shell.page, window.ninth());
}

#[test]
fn a_cover_flies_between_its_place_and_the_albums_page() {
    let mut window = Window::library();
    window.app.shell.open(Page::Albums);
    let ninth = window.ninth();
    for list in [false, true] {
        window.app.shell.open(Page::Albums);
        window.rest();
        if list {
            let output = window.rest();
            window.click(visible_label(&output, "List").center());
        }
        let wall = window.rest();
        let [from] = covers(&wall)[..] else {
            panic!("{:?}", covers(&wall))
        };
        assert!(
            (from.width() - if list { 28. } else { 174. }).abs() < 1.,
            "{from:?}"
        );
        window.click(from.center());
        // It waits for a moment, in case this is a double-click.
        let mut waited = 0;
        while window.app.shell.page == Page::Albums {
            assert_eq!(covers(&window.pass()), [from]);
            waited += 1;
        }
        assert!((11..=13).contains(&waited), "{waited}");
        assert_eq!(window.app.shell.page, ninth);
        let there = window.passage();
        let head = covers(&window.rest())[0];
        assert!((head.width() - 173.).abs() < 1. && head.left() == shell::RAIL_WIDTH);
        window.click(pos2(shell::RAIL_WIDTH + 29., 28.5));
        assert_eq!(window.app.shell.page, Page::Albums);
        let back = window.passage();
        assert_eq!(covers(&window.rest()), [from]);
        for (passes, start, end) in [(&there, from, head), (&back, head, from)] {
            assert!((20..28).contains(&passes.len()), "{}", passes.len());
            let far = start.center().distance(end.center());
            let mut last = 0.;
            for pass in passes {
                // One cover, on its way, and never behind the bar or the band.
                let [at] = covers(pass)[..] else {
                    panic!("{:?}", covers(pass))
                };
                let way = start.center().distance(at.center()) / far;
                assert!((-0.001..0.16).contains(&(way - last)), "{last} to {way}");
                assert!(near(at, start.lerp_towards(&end, way), 0.6), "{at:?}");
                last = way;
            }
            assert!(last > 0.98, "{last}");
        }
    }
    // The rail's own cell takes it back to the wall as well, and no further.
    window.app.shell.push(ninth.clone());
    window.rest();
    window.ask(Page::Albums);
    assert!(window.app.passage.running());
    window.passage();
    window.app.shell.push(ninth);
    window.rest();
    window.ask(Page::Artists);
    assert!(!window.app.passage.running());
}

#[test]
fn an_offscreen_poster_is_not_a_destination_for_a_cover() {
    let mut window = Window::library();
    window.app.shell.open(Page::Albums);
    // Six columns. The last poster is in the fourth row, which the scroll
    // area still draws beyond its clip when the window gets shorter.
    window.size.y = 1120.;
    let wall = window.rest();
    let label = visible_label(&wall, "Album 20");
    window.click(label.center());
    window.rest();
    let Page::Album(key) = window.app.shell.page.clone() else {
        panic!("expected an album page");
    };
    window.size.y = 760.;
    window.rest();
    window.click(pos2(shell::RAIL_WIDTH + 29., 28.5));
    window.pass();
    assert_eq!(window.app.shell.page, Page::Albums);
    assert!(!window.app.passage.running());
    assert!(!window.app.passage.parts.shows(&key));
}

#[test]
fn an_album_placeholder_keeps_its_icon_size_between_the_list_and_the_header() {
    let mut window = Window::library();
    window.app.shell.open(Page::Albums);
    let wall = window.rest();
    window.click(visible_label(&wall, "List").center());
    let list = window.rest();
    window.click(visible_label(&list, "Album 01").center());
    for _ in 0..16 {
        window.pass();
    }
    assert!(matches!(window.app.shell.page, Page::Album(_)));
    let opening = window.passage();
    let album = window.rest();
    let center = window.app.passage.parts.covers[0].1.at.center();
    let squares = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.stroke.color == crate::theme::LABEL
                        && r.rect.center().distance(center) < 65. =>
                {
                    Some(r.rect.size())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let size = squares(&album);
    assert_eq!(size.len(), 4);
    window.click(pos2(shell::RAIL_WIDTH + 29., 28.5));
    let closing = window.passage();
    for frame in [opening.last().unwrap(), closing.first().unwrap()] {
        let drawn = squares(frame);
        assert_eq!(drawn.len(), 4);
        for (a, b) in drawn.iter().zip(&size) {
            assert!((*a - *b).length() < 0.01, "{a:?} vs {b:?}");
        }
    }
}

#[test]
fn stage_request_on_the_album_deadline_returns_to_the_visible_page() {
    let mut window = Window::library();
    window.app.shell.open(Page::Albums);
    let at = covers(&window.rest())[0].center();
    window.click(at);
    assert_eq!(window.app.shell.page, Page::Albums);

    // Page shortcuts queue the turn before draw_pages runs.
    window.app.shell.ask(Page::Stage);
    window.pass_after(0.123, vec![]);
    assert_eq!(window.app.shell.page, Page::Stage);
    window.rest();
    window.ask(Page::Stage);
    window.rest();
    assert_eq!(window.app.shell.page, Page::Albums);
    assert!(!window.app.shell.can_go_back());
}

#[test]
fn a_double_click_on_a_cover_plays_and_leaves_the_wall_as_it_was() {
    for gap in [0.05, 0.11, 0.16, 0.2] {
        let (dir, app, ctx) = library_scan::playback_album();
        let mut window = Window::new(dir, app, ctx);
        window.app.shell.open(Page::Albums);
        let wall = window.rest();
        let title = visible_label(&wall, "Album");
        let at = title.left_top() - vec2(-60., 60.);
        window.click(at);
        assert!(
            window
                .app
                .library
                .playing
                .as_ref()
                .is_none_or(|l| l.entries.is_empty())
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        for _ in 0..(gap / STEP) as usize {
            window.pass();
        }
        window.pass_after(STEP, Window::button(at, true));
        for _ in 0..5 {
            window.pass();
        }
        window.pass_after(STEP, Window::button(at, false));
        settle(&mut window.app, &window.ctx);
        assert_eq!(window.app.shell.page, Page::Albums, "after {gap} s");
        let queue = window.app.library.playing.as_ref().expect("a queue");
        assert_eq!(queue.entries.len(), 2, "after {gap} s");
        window.passage();
        window.rest();
        assert_eq!(window.app.shell.page, Page::Albums, "after {gap} s");
    }
    // Too slow for a double-click: the page comes, goes and comes again.
    let (dir, app, ctx) = library_scan::playback_album();
    let mut window = Window::new(dir, app, ctx);
    window.app.shell.open(Page::Albums);
    let wall = window.rest();
    let at = visible_label(&wall, "Album").left_top() - vec2(-60., 60.);
    window.click(at);
    for _ in 0..26 {
        window.pass();
    }
    assert!(matches!(window.app.shell.page, Page::Album(_)));
    window.pass_after(STEP, Window::button(at, true));
    assert_eq!(window.app.shell.page, Page::Albums);
    for _ in 0..8 {
        window.pass();
    }
    window.pass_after(STEP, Window::button(at, false));
    assert!(matches!(window.app.shell.page, Page::Album(_)));
    assert!(
        window
            .app
            .library
            .playing
            .as_ref()
            .is_none_or(|l| l.entries.is_empty())
    );
}

#[test]
fn only_a_completed_primary_double_click_takes_the_album_back() {
    use egui::PointerButton::{Middle, Primary, Secondary};

    let mut window = Window::library();
    for button in [Secondary, Middle, Primary] {
        window.app.shell.open(Page::Albums);
        let at = covers(&window.rest())[0].center();
        window.click(at);
        for _ in 0..16 {
            window.pass();
        }
        let album = window.ninth();
        assert_eq!(window.app.shell.page, album);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        window.pass_after(STEP, vec![press(at, true)]);
        let end = if button == Primary {
            // A second primary press starts reversing, but a drag cancels it.
            assert_eq!(window.app.shell.page, Page::Albums);
            let moved = at + vec2(32., 0.);
            window.pass_after(STEP, vec![Event::PointerMoved(moved)]);
            moved
        } else {
            assert_eq!(window.app.shell.page, album, "{button:?}");
            at
        };
        window.pass_after(STEP, vec![press(end, false)]);
        window.rest();
        assert_eq!(window.app.shell.page, album, "{button:?}");
        assert!(
            window
                .app
                .library
                .playing
                .as_ref()
                .is_none_or(|q| q.entries.is_empty())
        );
        window.app.shell.go_back();
        assert_eq!(window.app.shell.page, Page::Albums);
        assert!(!window.app.shell.can_go_back());
    }
}

#[test]
fn without_a_running_scene_the_thumbnails_cover_goes_to_its_mount() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_track(dir.path(), false, [30, 20]);
    write_copies(dir.path(), "mine");
    let info = crate::library::MediaInfo {
        cover: Some("mine".into()),
        ..Default::default()
    };
    let media = app.cursor.as_ref().unwrap().entry.media;
    app.library.media_info.insert(media, Arc::new(info));
    let mut window = Window::new(dir, app, ctx);
    window.app.shell.open(Page::Songs);
    let deadline = Instant::now() + Duration::from_secs(10);
    while pictures(&window.rest()).next().is_none() {
        assert!(Instant::now() < deadline, "the bar never got its cover");
    }
    let thumbnail = window.app.passage.parts.thumbnail.as_ref().unwrap();
    assert!(thumbnail.still.is_some());
    let small = thumbnail.at;
    window.ask(Page::Stage);
    let there = window.passage();
    let mounted = |window: &Window| -> Rect {
        let cover: &Cover = window.app.passage.parts.mounted.as_ref().unwrap();
        cover.at
    };
    window.rest();
    let large = mounted(&window);
    assert!((large.width() / large.height() - 1.5).abs() < 0.02);
    window.ask(Page::Stage);
    let back = window.passage();
    // It starts as wide as the square, at its own ratio.
    let start = Rect::from_center_size(
        small.center(),
        vec2(60., 60. * large.height() / large.width()),
    );
    for (passes, from, to) in [(&there, start, large), (&back, large, start)] {
        let mut last = 0.;
        for pass in passes {
            let at = pictures(pass).next_back().expect("the cover on its way");
            let way = share(from, to, at);
            assert!((-0.01..0.15).contains(&(way - last)), "{last} to {way}");
            assert!(near(at, from.lerp_towards(&to, way), 1.), "{at:?}");
            last = way;
        }
        assert!(last > 0.98, "{last}");
    }

    // Without the column it has no mount, and gives way to the scene around it.
    window.app.shell.stage_collapsed = true;
    window.rest();
    window.ask(Page::Stage);
    let there = window.passage();
    let mut last = Some(1.);
    for (i, pass) in there.iter().enumerate() {
        let ground = pass
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == crate::theme::STAGE => Some(r.rect),
                _ => None,
            })
            .expect("the scene's ground");
        let mut found = pass.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                let ink = f32::from(mesh.vertices[0].color.a()) / 255.;
                Some((mesh.calc_bounds(), ink))
            }
            _ => None,
        });
        let Some((at, ink)) = found.next() else {
            assert!(i > 5, "gone at once");
            last = None;
            continue;
        };
        let before = last.expect("it does not come back");
        assert!(found.next().is_none());
        assert!(at.center().distance(ground.center()) < 0.6, "{at:?}");
        assert!(
            (at.size() - Vec2::splat(ground.size().min_elem()))
                .abs()
                .max_elem()
                < 0.6
        );
        assert!((0.0..0.35).contains(&(before - ink)), "{before} to {ink}");
        last = Some(ink);
    }
    assert!(last.is_none());
}
