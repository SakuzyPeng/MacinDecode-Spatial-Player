use super::*;
use crate::app::stage_page::Pane;
use egui::{Event, Key, Modifiers};

fn escape() -> Event {
    Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn the_scene_starts_at_the_toolbar_and_the_sidebar_follows_the_meter_grid() {
    use crate::app::STAGE_BANK_WIDTH;
    use crate::scene_view::{ObjectView, SceneViewMirror};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    // A build without a decoder says so after a second, in one more row of
    // the table. On a busy machine this test takes longer than that.
    app.status = StatusLine::quiet();
    app.shell.enter_stage();
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Off;
    let key = app.decoder.playback_key();
    for (width, height, scale, channels) in [
        (1514., 866., 2., 15),
        (1180., 760., 1.5, 16),
        (1180., 760., 1.25, 15),
        (1180., 760., 1.5, 12),
        (920., 620., 1., 22),
        (1180., 780., 1., 25),
        (1180., 760., 1., 2),
        (1180., 760., 1., 0),
    ] {
        app.meter_bank_open = channels != 0;
        let mirror = SceneViewMirror::new();
        mirror.write(
            key,
            (0..channels).map(|i| ObjectView {
                element_id: i + 1,
                ..Default::default()
            }),
            0,
            48_000,
        );
        let frame = mirror.read(key);
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut output = ctx.run_ui(raw, |ui| {
            app.draw_stage_column(ui, frame.as_ref());
            app.draw_meter_bank(ui, frame.as_ref());
            app.draw_scene(ui, frame.as_ref());
        });
        output.textures_delta.clear();
        let bank_left = if app.meter_bank_open {
            width - STAGE_BANK_WIDTH
        } else {
            width
        };
        check_table_rules(&output, bank_left, height, scale, channels);
        let scene = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill == crate::theme::STAGE
                        && (r.rect.left() - shell::CONTROL_WIDTH).abs() < 1.
                        && (r.rect.right() - bank_left).abs() < 1. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("the scene spans the centre column");
        assert!((scene.top() - shell::TOP_BAND).abs() < 1., "{scene:?}");
        assert!((scene.bottom() - height).abs() < 1., "{scene:?}");
    }
}

fn check_table_rules(
    output: &egui::FullOutput,
    bank_left: f32,
    height: f32,
    scale: f32,
    channels: u64,
) {
    if matches!(channels, 12 | 15 | 16) {
        let rules: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::LineSegment { points: [a, b], .. } = &s.shape else {
                    return None;
                };
                ((a.y - b.y).abs() < 0.01
                    && b.x - a.x > 190.
                    && a.y > shell::TOP_BAND
                    && a.y < height - shell::BOTTOM_BAND)
                    .then_some(*a)
            })
            .collect();
        let mut left = rules
            .iter()
            .filter(|p| p.x < 1.)
            .map(|p| p.y)
            .collect::<Vec<_>>();
        left.sort_by(f32::total_cmp);
        // The first one closes the cover's board.
        assert_eq!(left.len(), 5);
        let table = left.into_iter().skip(1);
        for y in table.take(if channels == 16 { 4 } else { 1 }) {
            assert!(
                rules
                    .iter()
                    .any(|p| p.x >= bank_left && (p.y - y).abs() * scale < 0.51),
                "{channels} channels, {scale}x: no meter rule at {y}, {rules:?}"
            );
        }
    }
}

fn art(frame: &egui::FullOutput) -> egui::Rect {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                Some(mesh.calc_bounds())
            }
            _ => None,
        })
        .expect("sidebar artwork")
}

/// The board under the column's top band, down to its rule.
fn board(frame: &egui::FullOutput) -> egui::Rect {
    let sheet = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.brush.is_some() => Some(r.rect),
            _ => None,
        })
        .expect("board");
    let board = sheet.with_max_y(sheet.bottom() + 1.);
    assert!((board.top() - shell::TOP_BAND).abs() < 0.01 && board.left().abs() < 0.01);
    assert!((board.right() - shell::CONTROL_WIDTH + 1.).abs() < 0.01);
    let ruled = frame.shapes.iter().any(|s| match &s.shape {
        egui::Shape::LineSegment { points: [a, b], .. } => {
            [a.y, b.y]
                .iter()
                .all(|y| (y + 0.5 - board.bottom()).abs() < 0.01)
                && a.x <= board.left()
                && b.x >= board.right()
        }
        _ => false,
    });
    assert!(ruled, "no rule under {board:?}");
    board
}

/// The line around the window and the opening it surrounds.
fn window(frame: &egui::FullOutput) -> (egui::Rect, egui::Rect) {
    let line = frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.stroke.color == crate::theme::MUTED => Some(r.rect),
        _ => None,
    });
    let cut = frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Mesh(m) if m.vertices[0].color == crate::theme::BOARD_CUT[0] => {
            // Each face lists two corners outside, then two of the opening.
            Some(egui::Rect::from_points(
                &[2, 3, 10, 11].map(|i| m.vertices[i].pos),
            ))
        }
        _ => None,
    });
    (line.expect("line"), cut.expect("cut"))
}

#[test]
fn covers_are_mounted_in_line_with_the_buttons_and_portraits_grow_with_the_window() {
    let shapes = [[24, 24], [36, 24], [22, 36]];
    let mut boards = Vec::new();
    for shape in shapes {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = load_track(dir.path(), false, shape);
        for (height, scale) in [
            (760., 1.),
            (872., 2.),
            (872., 1.25),
            (1200., 1.5),
            (620., 1.),
        ] {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1180., height),
                )),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut frame = ctx.run_ui(raw, |ui| app.draw_stage_column(ui, None));
            frame.textures_delta.clear();
            let (board, picture, (line, opening)) = (board(&frame), art(&frame), window(&frame));
            let pixel = 1. / scale;
            assert!(picture.expand(0.01).contains_rect(opening));
            assert!(opening.expand(0.01).contains_rect(picture));
            // The picture keeps its ratio, centred on what shows of the sheet.
            let ratio = f32::from(u8::try_from(shape[0]).unwrap())
                / f32::from(u8::try_from(shape[1]).unwrap());
            assert!((picture.width() - picture.height() * ratio).abs() < 2.5 * pixel);
            let sheet = board.with_max_y(board.bottom() - 1.);
            let off = picture.center() - sheet.center();
            assert!(off.x.abs() < pixel && off.y.abs() < pixel, "{off:?}");
            // The line lies halfway between the picture and the nearest edge.
            for (side, gap) in [
                (line.left() - sheet.left(), picture.left() - line.left()),
                (sheet.right() - line.right(), line.right() - picture.right()),
                (line.top() - sheet.top(), picture.top() - line.top()),
                (
                    sheet.bottom() - line.bottom(),
                    line.bottom() - picture.bottom(),
                ),
            ] {
                assert!(
                    (gap - 8.).abs() < pixel && side > 8. - pixel,
                    "{side} {gap}"
                );
            }
            let nearest = (line.left() - sheet.left()).min(line.top() - sheet.top());
            assert!((nearest - 8.).abs() < 1. || height > 700., "{nearest}");
            // As wide as the row of buttons in the band above.
            let buttons = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.bottom() < shell::TOP_BAND => Some(r.rect),
                    _ => None,
                })
                .filter(|r| (r.width() - 30.).abs() < 0.1)
                .fold(egui::Rect::NOTHING, egui::Rect::union);
            if height > 700. && shape[0] >= shape[1] {
                assert!((picture.left() - buttons.left()).abs() < pixel);
                assert!((picture.right() - buttons.right()).abs() < pixel);
            }
            boards.push((shape, height, board.bottom(), picture));
        }
    }
    let [square, wide, tall] = [0, 5, 10].map(|i| &boards[i..i + 5]);
    for ((a, b), c) in square.iter().zip(wide).zip(tall) {
        // The rule below stays where it is unless the cover is a portrait.
        assert!((a.2 - b.2).abs() < 0.01 && c.2 >= a.2);
    }
    // A taller window shows more of a portrait, a square has all its width.
    let height = |i: usize| tall[i].3.height();
    assert!(height(1) > height(0) + 100. && height(3) > height(1));
    assert!((height(3) * 22. / 36. - 297.).abs() < 2.);
    assert!(square[..4].iter().all(|s| (s.3.width() - 297.).abs() < 1.));
    assert!(square[4].3.width() > 210.);
}

#[test]
fn narrow_covers_stay_visible_and_clickable_in_the_full_slot() {
    for shape in [[1600, 100], [1, 2048]] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = load_track(dir.path(), false, shape);
        app.preferences.lyrics.switch_ms = 0;
        let _ = ui_frame(&mut app, &ctx, 0., vec![]);
        let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
        let picture = art(&frame);
        assert!(picture.size().max_elem() > 250.);
        assert!((1. ..24.).contains(&picture.size().min_elem()));
        assert_eq!(window(&frame).1, picture);
        let offset = if shape[0] > shape[1] {
            egui::vec2(0., 10.)
        } else {
            egui::vec2(10., 0.)
        };
        click_widget(&mut app, &ctx, picture.center() + offset, 0.2);
        let _ = ui_frame(&mut app, &ctx, 0.4, vec![]);
        assert!(ctx.memory(|m| m.top_modal_layer().is_some()), "{shape:?}");
    }
}

/// The cover's place on screen and the size of the texture it is drawn from.
fn drawn(frame: &egui::FullOutput, ctx: &egui::Context) -> (egui::Rect, [usize; 2]) {
    let (bounds, id) = frame
        .shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                Some((mesh.calc_bounds(), mesh.texture_id))
            }
            _ => None,
        })
        .expect("artwork");
    (bounds, ctx.tex_manager().read().meta(id).unwrap().size)
}

#[test]
fn covers_are_drawn_from_the_smallest_copy_that_is_large_enough() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_track(dir.path(), false, [1200, 1200]);
    app.preferences.lyrics.switch_ms = 0;
    let frame = |app: &mut PlayerApp, time, scale, events| {
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180., 760.),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut frame = ctx.run_ui(raw, |ui| {
            app.draw_stage_column(ui, None);
            app.cover_dialog(ui.ctx());
        });
        frame.textures_delta.clear();
        drawn(&frame, &ctx)
    };
    let mut time = 0.;
    for (pane, scale, edge) in [
        (Pane::NowPlaying, 1., 300),
        (Pane::NowPlaying, 1.5, 600),
        (Pane::NowPlaying, 2., 600),
        (Pane::Queue, 1., 75),
        (Pane::Queue, 2., 150),
    ] {
        app.shell.stage_pane = pane;
        let _ = frame(&mut app, time, scale, vec![]);
        let (place, copy) = frame(&mut app, time + 0.1, scale, vec![]);
        assert_eq!(copy, [edge; 2], "{pane:?} at {scale}x");
        assert!(place.width() * scale <= 75. || copy[0] < 1200);
        time += 1.;
    }
    // Enlarged, it takes the picture itself.
    app.shell.stage_pane = Pane::NowPlaying;
    let (place, _) = frame(&mut app, time, 2., vec![]);
    for pressed in [true, false] {
        time += 0.05;
        let press = vec![
            Event::PointerMoved(place.center()),
            Event::PointerButton {
                pos: place.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ];
        let _ = frame(&mut app, time, 2., press);
    }
    let _ = frame(&mut app, time + 0.5, 2., vec![]);
    let (large, copy) = frame(&mut app, time + 1., 2., vec![]);
    assert!(
        large.width() > 500. && copy == [1200; 2],
        "{large:?} {copy:?}"
    );
}

fn probe_cover(app: &mut PlayerApp, media: crate::playlist::MediaId, key: Option<&str>) {
    let info = crate::library::MediaInfo {
        cover: key.map(str::to_owned),
        ..Default::default()
    };
    app.library.media_info.insert(media, info.into());
}

/// Leave the current request pending without racing the worker.
fn hold_load(app: &mut PlayerApp, ctx: &egui::Context) {
    app.lyrics.load = crate::lyrics::Loader::default();
    app.lyrics.load.request = Some(app.decoder.request_id());
    app.lyrics.load.path = app.cursor.as_ref().unwrap().entry.source.path().to_owned();
    app.sync_lyrics(ctx);
    assert!(app.lyrics.load.pending());
}

#[test]
fn a_cached_thumbnail_opens_on_the_first_click_and_upgrades_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.shell.stage_pane = Pane::Queue;
    app.preferences.lyrics.switch_ms = 0;
    let media = app.cursor.as_ref().unwrap().entry.media;
    probe_cover(&mut app, media, Some("cached"));
    hold_load(&mut app, &ctx);
    let covers = dir.path().join("covers");
    std::fs::create_dir_all(&covers).unwrap();
    for side in [64, 512] {
        image::DynamicImage::new_rgb8(side, side)
            .save(crate::library::cover_path(&covers, "cached", side))
            .unwrap();
    }

    let deadline = Instant::now() + Duration::from_secs(4);
    let mut time = 0.;
    while app.docked_cover(&ctx, egui::Vec2::splat(38.)).is_none() {
        assert!(Instant::now() < deadline);
        let _ = ui_frame(&mut app, &ctx, time, vec![]);
        time += 0.01;
        std::thread::sleep(Duration::from_millis(5));
    }
    let (place, size) = drawn(&ui_frame(&mut app, &ctx, time, vec![]), &ctx);
    assert_eq!(size, [64; 2]);
    click_widget(&mut app, &ctx, place.center(), time + 0.1);
    time += 0.2;
    loop {
        assert!(Instant::now() < deadline);
        app.sync_lyrics(&ctx);
        let frame = ui_frame(&mut app, &ctx, time, vec![]);
        assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
        let (bounds, size) = drawn(&frame, &ctx);
        if size == [512; 2] {
            assert!(bounds.width() > 500.);
            break;
        }
        time += 0.01;
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_album_keeps_its_cover_while_the_next_file_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_track(dir.path(), false, [24, 36]);
    let id = app.library.desired_browse.unwrap();
    for name in ["same.ac4", "other.ac4"] {
        let path = dir.path().join(name);
        std::fs::write(&path, [0xac, 0x40, 0]).unwrap();
        app.library.mutate(Mutation::Add(id, vec![path]));
        settle(&mut app, &ctx);
    }
    let entries = app.library.browse.as_ref().unwrap().entries.clone();
    let key = crate::library::cover_key(&std::fs::read(dir.path().join("cover.png")).unwrap());
    app.preferences.lyrics.style.wall_cover = true;
    app.preferences.lyrics.switch_ms = 0;
    // The decoder beats the probe on a newly added album.
    probe_cover(&mut app, entries[0].media, None);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    probe_cover(&mut app, entries[0].media, Some(&key));
    probe_cover(&mut app, entries[1].media, Some(&key));
    probe_cover(&mut app, entries[2].media, Some("another"));
    let first = drawn(&ui_frame(&mut app, &ctx, 0.1, vec![]), &ctx);
    // The next file is still being read, and its cover is the same.
    let mut time = 1.;
    let mut switch = |app: &mut PlayerApp, entry: &crate::playlist::Entry| {
        app.cursor = Some(PlaybackCursor::new(id, entry.clone()));
        hold_load(app, &ctx);
        time += 1.;
        ui_frame(app, &ctx, time, vec![])
    };
    let next = switch(&mut app, &entries[1]);
    assert_eq!(drawn(&next, &ctx), first);
    assert_eq!(app.display_mode(), crate::lyrics::Mode::Subtitles);
    let mut front = app.playback_lyrics(&ctx, 1.6).unwrap();
    let _ = scene3d::screen::place(app.camera, None, Some(&mut front), 0);
    assert!(front.album_plane.is_some() && front.cover.is_some());
    assert_eq!(front.assets.art_key.as_ref(), Some(&key));
    assert!(front.assets.title.is_empty() && front.assets.lyrics.is_none());
    assert!(app.lyrics.load.pending());
    // Another album has to wait for its own.
    let other = switch(&mut app, &entries[2]);
    assert!(app.playback_lyrics(&ctx, 1.6).is_none());
    let (_, opening) = window(&other);
    assert!((opening.width() - opening.height()).abs() < 0.01);
    let picture = other.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Mesh(mesh)
            if mesh.texture_id != egui::TextureId::default())
    });
    assert!(!picture, "the last album's cover is still there");
}

#[test]
fn a_scene_without_the_sidebar_can_hold_its_own_cover_until_the_file_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_track(dir.path(), false, [24, 36]);
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Page;
    let first = app.playback_lyrics(&ctx, 1.6).unwrap().assets;
    assert!(!first.title.is_empty());
    let media = app.cursor.as_ref().unwrap().entry.media;
    probe_cover(&mut app, media, first.art_key.as_deref());
    hold_load(&mut app, &ctx);
    let pending = app.playback_lyrics(&ctx, 1.6).unwrap().assets;
    assert!(pending.title.is_empty());
    assert!(Arc::ptr_eq(
        first.art.as_ref().unwrap(),
        pending.art.as_ref().unwrap()
    ));
    // A completed load with no artwork supersedes even a matching cached key.
    std::fs::remove_file(dir.path().join("cover.png")).unwrap();
    app.lyrics.load = crate::lyrics::Loader::default();
    app.sync_lyrics(&ctx);
    until(&mut app, &ctx, |a| !a.lyrics.load.pending());
    assert!(app.playback_lyrics(&ctx, 1.6).is_none());
    assert_eq!(app.cover_size(), egui::Vec2::splat(1.));
}

#[cfg(feature = "decode")]
#[test]
fn a_seek_tells_the_lyric_page_what_has_not_been_heard() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Page;
    app.preferences.lyrics.switch_ms = 0;
    // The built-in demo lends the track a clock and a way to seek.
    app.decoder
        .ensure_open_source(&crate::decoder::PlaybackSource::Demo);
    let deadline = Instant::now() + Duration::from_secs(20);
    let seekable = |app: &PlayerApp| {
        let metrics = app.decoder.snapshot().metrics();
        metrics.is_some_and(|metrics| metrics.can_seek_to(240_000))
    };
    while !seekable(&app) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
        app.decoder.poll();
    }
    app.lyrics.load.request = Some(app.decoder.request_id());
    let first = app.playback_lyrics(&ctx, 1.6).unwrap();
    assert_eq!((first.ms, first.since), (0, 0));
    app.decoder.seek(240_000).unwrap();
    let after = app.playback_lyrics(&ctx, 1.6).unwrap();
    assert_eq!((after.ms, after.since), (5_000, 5_000));
}

#[test]
fn a_rescan_cannot_lend_a_replaced_picture_to_the_old_album() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_track(dir.path(), false, [24, 36]);
    let id = app.library.desired_browse.unwrap();
    let path = dir.path().join("old.ac4");
    std::fs::write(&path, [0xac, 0x40, 0]).unwrap();
    app.library.mutate(Mutation::Add(id, vec![path]));
    settle(&mut app, &ctx);
    let entries = app.library.browse.as_ref().unwrap().entries.clone();
    // The database still lists both tracks under the old cover hash.
    for entry in &entries {
        probe_cover(&mut app, entry.media, Some("old"));
    }
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let key = crate::library::cover_key(&std::fs::read(dir.path().join("cover.png")).unwrap());
    probe_cover(&mut app, entries[0].media, Some(&key));
    let _ = ui_frame(&mut app, &ctx, 0.1, vec![]);
    assert_eq!(app.cover_size(), egui::vec2(24., 36.));
    app.cursor = Some(PlaybackCursor::new(id, entries[1].clone()));
    hold_load(&mut app, &ctx);
    assert_eq!(app.cover_size(), egui::Vec2::splat(1.));
}

#[test]
fn the_page_cover_switch_leaves_the_track_cover_in_place_and_clickable() {
    use crate::lyrics::Mode;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    app.preferences.lyrics.style.mode = Mode::Page;
    app.preferences.lyrics.switch_ms = 0;
    app.scene_renderer_ready = true;
    app.lyrics.open = true;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let before = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let left = art(&before);
    let switch = visible_label(&before, &tr::lyrics_album_cover()).center();
    assert_eq!(app.display_mode(), Mode::Page);
    click_widget(&mut app, &ctx, switch, 0.2);
    let after = ui_frame(&mut app, &ctx, 0.3, vec![]);
    assert_eq!(art(&after), left);
    assert_eq!(board(&after), board(&before));
    // With artwork alone the scene returns when the page copy is hidden.
    assert_eq!(app.display_mode(), Mode::Off);
    assert!(app.preferences.lyrics.style.cover);
    app.preferences.lyrics.style.mode = Mode::Wall;
    assert_eq!(app.display_mode(), Mode::Wall);
    app.preferences.lyrics.style.mode = Mode::Page;
    assert_eq!(app.display_mode(), Mode::Off);
    click_widget(&mut app, &ctx, left.center(), 0.4);
    let _ = ui_frame(&mut app, &ctx, 0.5, vec![]);
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
}

#[test]
fn a_track_without_a_cover_leaves_the_window_empty() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let (_, opening) = window(&frame);
    assert!((opening.width() - opening.height()).abs() < 0.01 && opening.width() > 240.);
    assert!(board(&frame).contains_rect(opening));
    let filled = frame.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Rect(r)
            if r.fill == crate::theme::STAGE && r.rect == opening)
    });
    assert!(filled, "an empty window shows plain paper");
    // Without the cover the whole head belongs to the credits.
    app.preferences.lyrics.style.cover = false;
    let frame = ui_frame(&mut app, &ctx, 0.2, vec![]);
    assert!(
        !frame
            .shapes
            .iter()
            .any(|s| { matches!(&s.shape, egui::Shape::Rect(r) if r.brush.is_some()) })
    );
}

#[test]
fn the_cover_beside_a_panel_title_keeps_its_ratio_inside_a_line() {
    for shape in [[24, 24], [36, 24], [22, 36]] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = load_track(dir.path(), false, shape);
        app.shell.stage_pane = Pane::Queue;
        let _ = ui_frame(&mut app, &ctx, 0., vec![]);
        let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
        let picture = art(&frame);
        let ratio =
            f32::from(u8::try_from(shape[0]).unwrap()) / f32::from(u8::try_from(shape[1]).unwrap());
        assert!((picture.width() - picture.height() * ratio).abs() < 2.);
        assert!((picture.width().max(picture.height()) - 38.).abs() < 0.01);
        assert!(frame.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect == picture && r.stroke.color == crate::theme::RULE)
        }));
        assert!(
            !frame
                .shapes
                .iter()
                .any(|s| { matches!(&s.shape, egui::Shape::Rect(r) if r.brush.is_some()) })
        );
    }
}

fn credit<'a>(frame: &'a egui::FullOutput, text: &str) -> &'a egui::epaint::TextShape {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == text => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing track credit {text}"))
}

#[test]
fn stage_credits_wrap_and_centre_between_artwork_and_table() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    let media = app.cursor.as_ref().unwrap().entry.media;
    let title = "アンノウン・マザーグース ~FANTASONIC MIX~";
    let artist = "wowaka、初音ミク";
    for (height, scale, cover, album) in [
        (880., 2., true, "Re:Start"),
        (620., 1., true, "Re:Start"),
        (
            880.,
            1.5,
            true,
            "Re:Start — Anniversary Edition, Live Performances and Remixes",
        ),
        (620., 2., false, "Re:Start"),
    ] {
        app.preferences.lyrics.style.cover = cover;
        let mut info = crate::library::MediaInfo::default();
        info.tags.title = Some(title.into());
        info.tags.artist = Some(artist.into());
        info.tags.album = Some(album.into());
        info.tags.year = Some(2017);
        app.library.media_info.insert(media, info.into());
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(920., height),
            )),
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut frame = ctx.run_ui(raw, |ui| app.draw_stage_column(ui, None));
        frame.textures_delta.clear();
        let top = if cover {
            board(&frame).bottom()
        } else {
            shell::TOP_BAND
        };
        let bottom = height - shell::BOTTOM_BAND - 124. - 1.;
        let name = credit(&frame, title);
        let detail = credit(&frame, &format!("{artist} — {album} · 2017"));
        assert!(name.galley.rows.len() >= 2 && !name.galley.elided);
        assert!(!detail.galley.elided);
        if album != "Re:Start" {
            assert!(detail.galley.rows.len() >= 2);
        }
        let centre = (shell::CONTROL_WIDTH - 1.) / 2.;
        for block in [name, detail] {
            for row in &block.galley.rows {
                let x = block.pos.x + row.rect().center().x;
                assert!(
                    (x - centre).abs() * scale <= 0.51,
                    "line centred at {x} instead of {centre}"
                );
            }
        }
        let a = name.visual_bounding_rect();
        let b = detail.visual_bounding_rect();
        assert!(a.bottom() < b.top() && a.top() > top && b.bottom() < bottom);
        let bounds = a.union(b);
        assert!(bounds.right() < shell::CONTROL_WIDTH);
        assert!(
            (bounds.center().y - top.midpoint(bottom)).abs() < 0.51,
            "{bounds:?} in {top}..{bottom}"
        );
    }
}

#[test]
fn oversized_stage_credits_scroll_without_moving_the_cover_or_controls() {
    check_scrolling_credits(egui::vec2(920., 620.), false);
    check_scrolling_credits(egui::vec2(1180., 880.), true);
}

fn check_scrolling_credits(size: egui::Vec2, warning: bool) {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    let media = app.cursor.as_ref().unwrap().entry.media;
    let mut info = crate::library::MediaInfo::default();
    info.tags.title = Some("A long track name ".repeat(30));
    info.tags.album = Some("Last credit".into());
    app.library.media_info.insert(media, info.into());
    let message = "Audio endpoint disconnected";
    if warning {
        app.status = StatusLine::warning(message);
    }
    let mut frame = |time, events| viewport_frame(&mut app, &ctx, time, events, Some(size));
    let _ = frame(0., vec![]);
    let first = frame(0.1, vec![]);
    let table = visible_label(&first, &tr::stage_row_codec());
    let bottom = if warning {
        visible_label(&first, message).top()
    } else {
        table.top()
    };
    let at = egui::pos2(150., art(&first).bottom().midpoint(bottom));
    let _ = frame(0.2, vec![Event::PointerMoved(at)]);
    let _ = frame(
        0.3,
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -3000.),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }],
    );
    let last = frame(0.6, vec![]);
    let album = visible_label(&last, "Last credit");
    assert!(album.bottom() < bottom && album.top() > art(&last).bottom());
    assert!((album.center().x - art(&last).center().x).abs() < 2.);
    assert_eq!(visible_label(&last, &tr::stage_row_codec()), table);
    assert_eq!(art(&first), art(&last));
}

#[test]
fn stage_buttons_switch_in_place_and_details_open_in_a_window() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    ctx.enable_accesskit();
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Subtitles;
    app.preferences.lyrics.style.wall_cover = true;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let large = art(&frame);
    assert!(large.width() > 240.);
    let details = named(&frame, &tr::stage_bitstream_details());
    let diagnostics = named(&frame, &tr::stage_diagnostics());
    let queue = named(&frame, &tr::shell_queue());
    let table = visible_label(&frame, &tr::stage_row_codec());
    click_widget(&mut app, &ctx, details, 0.2);
    let frame = ui_frame(&mut app, &ctx, 0.3, vec![]);
    assert_eq!(app.shell.stage_pane, Pane::Bitstream);
    assert!(!app.bitstream_details_open);
    assert!(art(&frame).width() <= 40.);
    visible_label(&frame, "header");
    visible_label(&frame, &tr::bitstream_inspecting());
    assert_eq!(visible_label(&frame, &tr::stage_row_codec()), table);
    let window = named(&frame, &tr::stage_open_window());
    click_widget(&mut app, &ctx, window, 0.4);
    assert!(app.bitstream_details_open);
    click_widget(&mut app, &ctx, diagnostics, 0.6);
    let frame = ui_frame(&mut app, &ctx, 0.7, vec![]);
    assert_eq!(app.shell.stage_pane, Pane::Diagnostics);
    visible_label(&frame, &tr::diag_container());
    assert_eq!(named(&frame, &tr::shell_queue()), queue);
    assert_eq!(visible_label(&frame, &tr::stage_row_codec()), table);
    click_widget(&mut app, &ctx, diagnostics, 1.0);
    assert_eq!(app.shell.stage_pane, Pane::NowPlaying);
    click_widget(&mut app, &ctx, queue, 1.2);
    let frame = ui_frame(&mut app, &ctx, 1.3, vec![]);
    assert_eq!(app.shell.stage_pane, Pane::Queue);
    assert!(!app.shell.queue_open);
    assert_eq!(visible_label(&frame, &tr::stage_row_codec()), table);
    let frame = ui_frame(&mut app, &ctx, 1.4, vec![escape()]);
    assert_eq!(app.shell.stage_pane, Pane::NowPlaying);
    assert_eq!(art(&frame), large);
    assert_eq!(app.shell.page, shell::Page::Stage);
    assert!(app.bitstream_details_open);
}

#[cfg(feature = "decode")]
fn apac_queue(dir: &Path) -> (PlayerApp, egui::Context) {
    use crate::apac::test_media::{caf, fixtures, hex};
    let (mut app, ctx) = open(dir);
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let streams = fixtures();
    let files = [("surround", 16), ("wide", 16), ("small", 12)].map(|(name, channels)| {
        let apac = streams.iter().find(|f| f["channels"] == channels).unwrap();
        let cookie = hex(apac["cookie"].as_str().unwrap());
        let packet = hex(apac["first"].as_str().unwrap());
        let file = dir.join(format!("{name}.caf"));
        std::fs::write(&file, caf(&cookie, &packet, 640)).unwrap();
        file
    });
    let playlist = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(playlist, files.to_vec()));
    settle(&mut app, &ctx);
    app.library.playing.clone_from(&app.library.browse);
    app.decoder.ensure_open(&files[0]);
    app.shell.enter_stage();
    app.shell.stage_pane = Pane::Queue;
    app.meter_bank_open = true;
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Off;
    (app, ctx)
}

#[cfg(feature = "decode")]
fn wait_for_layout(app: &mut PlayerApp) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.transport_state().seekable {
        app.decoder.poll();
        assert!(Instant::now() < deadline, "{:?}", app.decoder.snapshot());
        std::thread::sleep(Duration::from_millis(2));
    }
    app.decoder.snapshot().metrics().unwrap().object_count() as u64
}

// Publish explicitly so the test controls when the first frame arrives.
#[cfg(feature = "decode")]
fn publish_layout(app: &PlayerApp, count: u64) {
    app.output.scene_view().write(
        app.decoder.playback_key(),
        (1..=count).map(|element_id| crate::scene_view::ObjectView {
            element_id,
            ..Default::default()
        }),
        0,
        48_000,
    );
}

#[cfg(feature = "decode")]
fn queue_layout(
    app: &mut PlayerApp,
    ctx: &egui::Context,
    has_frame: bool,
) -> (Vec<f32>, egui::Rect) {
    let frame = app.read_stage();
    assert_eq!(frame.is_some(), has_frame);
    let raw = crate::ui_kit::tests::window(egui::vec2(1512., 871.), 2.);
    let mut output = ctx.run_ui(raw, |ui| {
        app.draw_stage_column(ui, frame.as_ref());
        app.draw_meter_bank(ui, frame.as_ref());
    });
    output.textures_delta.clear();
    (column_rules(&output), visible_label(&output, "surround"))
}

#[test]
#[cfg(feature = "decode")]
fn changing_tracks_keeps_the_grid_until_the_next_layout_is_presented() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = apac_queue(dir.path());
    // A room can briefly select the speaker mirror while it waits to learn
    // that the next track, too, has its own discrete channels.
    #[cfg(macinrender_output)]
    {
        use crate::backend::{BinauralRenderer, ObjectInput, SpatialBackendKind};
        let mut settings = app.output.settings().clone();
        settings.mode = SpatialBackendKind::SafBinaural;
        settings.binaural_renderer = BinauralRenderer::Room;
        settings.room_objects = ObjectInput::Speakers;
        settings.null_output = true;
        app.output.install_settings(settings);
    }
    let list = app.library.playing.clone().unwrap();
    let channels = wait_for_layout(&mut app);
    assert_eq!(channels, 15);
    let empty = queue_layout(&mut app, &ctx, false);
    publish_layout(&app, channels);
    let wide = queue_layout(&mut app, &ctx, true);
    assert_ne!(wide, empty);

    for (index, automatic, count) in [(1, false, 15), (2, true, 11)] {
        app.activate_entry(
            list.summary.id,
            list.entries[index].clone(),
            true,
            automatic,
        );
        // The decoder closes between entries. Its next signature may arrive
        // several passes before that entry's first presented frame.
        assert_eq!(queue_layout(&mut app, &ctx, false), wide);
        app.sync_decoder(&ctx);
        assert_eq!(queue_layout(&mut app, &ctx, false), wide);
        assert_eq!(wait_for_layout(&mut app), count);
        assert_eq!(queue_layout(&mut app, &ctx, false), wide);
        publish_layout(&app, count);
        let next = queue_layout(&mut app, &ctx, true);
        if count == channels {
            assert_eq!(next, wide);
        } else {
            assert_ne!(next.0, wide.0);
            assert_ne!(next, empty);
        }
        assert_eq!(queue_layout(&mut app, &ctx, true), next);
    }
}

#[test]
#[cfg(feature = "decode")]
fn seeking_holds_the_queue_and_meter_grid_without_replaying_an_old_frame() {
    use crate::app::transport::TransportAction;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = apac_queue(dir.path());
    let channels = wait_for_layout(&mut app);
    assert_eq!(channels, 15);
    let empty = queue_layout(&mut app, &ctx, false);
    publish_layout(&app, channels);
    let before = queue_layout(&mut app, &ctx, true);
    assert_ne!(before.0, empty.0);
    for action in [
        TransportAction::Forward,
        TransportAction::Forward,
        TransportAction::Backward,
    ] {
        let epoch = app.decoder.playback_epoch();
        app.run_transport(action);
        assert_ne!(app.decoder.playback_epoch(), epoch);
        assert_eq!(queue_layout(&mut app, &ctx, false), before);
    }
    app.meter_bank_open = false;
    assert_eq!(queue_layout(&mut app, &ctx, false), empty);
    app.meter_bank_open = true;
    publish_layout(&app, channels);
    assert_eq!(queue_layout(&mut app, &ctx, true), before);
    publish_layout(&app, 11);
    assert_ne!(queue_layout(&mut app, &ctx, true), before);
    app.decoder.close();
    assert_eq!(queue_layout(&mut app, &ctx, false), empty);
}

#[test]
fn stage_queue_follows_the_current_row_and_double_click_keeps_the_stage() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    ctx.enable_accesskit();
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        (0..60)
            .map(|i| dir.path().join(format!("track-{i}.ac4")))
            .collect(),
    ));
    settle(&mut app, &ctx);
    let list = app.library.browse.clone().unwrap();
    app.library.playing = Some(list.clone());
    app.cursor = Some(PlaybackCursor::new(id, list.entries[45].clone()));
    app.shell.enter_stage();
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let queue = named(&frame, &tr::shell_queue());
    click_widget(&mut app, &ctx, queue, 0.2);
    let frame = ui_frame(&mut app, &ctx, 0.3, vec![]);
    assert_eq!(app.shell.stage_pane, Pane::Queue);
    assert!(visible_label(&frame, "track-45").top() < shell::TOP_BAND + shell::CELL);
    let next = visible_label(&frame, "track-46").center();
    click_widget(&mut app, &ctx, next, 0.5);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, list.entries[45].id);
    click_widget(&mut app, &ctx, next, 0.63);
    let frame = ui_frame(&mut app, &ctx, 0.8, vec![]);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, list.entries[46].id);
    assert_eq!(app.shell.page, shell::Page::Stage);
    assert_eq!(app.shell.stage_pane, Pane::Queue);
    assert!(visible_label(&frame, "track-46").top() < shell::TOP_BAND + shell::CELL);
    app.cursor = Some(PlaybackCursor::new(id, list.entries[3].clone()));
    let frame = ui_frame(&mut app, &ctx, 0.9, vec![]);
    assert!(visible_label(&frame, "track-4").top() > shell::TOP_BAND + shell::CELL);
    click_widget(
        &mut app,
        &ctx,
        named(&frame, &tr::stage_back_to_track()),
        1.,
    );
    assert_eq!(app.shell.stage_pane, Pane::NowPlaying);
    click_widget(&mut app, &ctx, queue, 1.2);
    let frame = ui_frame(&mut app, &ctx, 1.3, vec![]);
    click_widget(
        &mut app,
        &ctx,
        named(&frame, &tr::shell_queue_open_list()),
        1.4,
    );
    assert_eq!(app.shell.page, shell::Page::Playlists);
    assert_eq!(app.library.desired_browse, Some(id));
}

#[test]
fn escape_closes_a_zoomed_cover_before_the_sidebar() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    app.preferences.lyrics.switch_ms = 0;
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Subtitles;
    app.preferences.lyrics.style.wall_cover = true;
    app.scene_renderer_ready = true;
    app.shell.stage_pane = Pane::Diagnostics;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(&mut app, &ctx, art(&frame).center(), 0.3);
    let _ = ui_frame(&mut app, &ctx, 0.45, vec![]);
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
    let _ = ui_frame(&mut app, &ctx, 0.5, vec![escape()]);
    let _ = ui_frame(&mut app, &ctx, 0.7, vec![]);
    assert_eq!(app.shell.stage_pane, Pane::Diagnostics);
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
}

#[test]
fn opening_a_long_warning_reveals_it_once_then_allows_scrolling() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    app.shell.stage_pane = Pane::Diagnostics;
    let mut time = 0.;
    let mut draw = |app: &mut PlayerApp, events| {
        time += 0.15;
        viewport_frame(app, &ctx, time, events, Some(egui::vec2(920., 620.)))
    };
    let wheel = || Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0., -3000.),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    };
    draw(&mut app, vec![]);
    let first = draw(&mut app, vec![]);
    let point = visible_label(&first, &tr::diag_container()).center();
    draw(&mut app, vec![Event::PointerMoved(point)]);
    draw(&mut app, vec![wheel()]);
    visible_label(&draw(&mut app, vec![]), &tr::diag_object_buffers());
    draw(&mut app, vec![escape()]);
    assert_eq!(app.shell.stage_pane, Pane::NowPlaying);

    // The message is too tall to pin above the readings in this window.
    let reason = "The audio endpoint was disconnected while it was playing. ".repeat(8);
    app.status = StatusLine::warning(reason.clone());
    let warning = draw(&mut app, vec![]);
    let (_, x, y) = lines(&warning, 0., 620.)
        .into_iter()
        .find(|line| line.0 == reason)
        .unwrap();
    let pos = egui::pos2(x + 20., y - 4.);
    for pressed in [true, false] {
        let press = Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        draw(&mut app, vec![Event::PointerMoved(pos), press]);
    }
    assert_eq!(app.shell.stage_pane, Pane::Diagnostics);
    let opened = draw(&mut app, vec![]);
    let text = visible_label(&opened, &reason);
    assert!(text.top() > visible_label(&opened, &tr::bitstream_copy_report()).bottom());
    assert!(text.bottom() < visible_label(&opened, &tr::stage_row_codec()).top());
    draw(&mut app, vec![Event::PointerMoved(point)]);
    draw(&mut app, vec![wheel()]);
    visible_label(&draw(&mut app, vec![]), &tr::diag_object_buffers());
}

#[test]
fn queue_and_diagnostics_end_with_a_whole_row_at_the_table_rule() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    let id = app.library.desired_browse.unwrap();
    let files = (0..30)
        .map(|n| dir.path().join(format!("track-{n}.ac4")))
        .collect();
    app.library.mutate(Mutation::Add(id, files));
    settle(&mut app, &ctx);
    app.library.playing = app.library.browse.clone();
    app.meter_bank_open = false;
    app.status = StatusLine::quiet();
    for pane in [Pane::Queue, Pane::Diagnostics] {
        app.shell.stage_pane = pane;
        for (height, scale) in [(620., 1.), (757., 1.25), (809., 1.5), (871., 2.)] {
            let raw = crate::ui_kit::tests::window(egui::vec2(1180., height), scale);
            let mut frame = ctx.run_ui(raw, |ui| app.draw_stage_column(ui, None));
            frame.textures_delta.clear();
            let bottom = height
                - shell::BOTTOM_BAND
                - 124.
                - if pane == Pane::Queue && app.stage_message().is_some() {
                    31.
                } else {
                    0.
                };
            // One rule belongs to the table or message. The pane's last
            // row must end at that same boundary, even at fractional scale.
            let rules = column_rules(&frame);
            assert_eq!(
                rules.iter().filter(|y| (**y - bottom).abs() < 0.1).count(),
                2,
                "{pane:?} {height} at {scale}x: {bottom} {rules:?}"
            );
            for (label, rect, clip) in painted_text(&frame) {
                if rect.left() < shell::CONTROL_WIDTH
                    && rect.center().y < bottom
                    && rect.center().y > shell::TOP_BAND + shell::CELL + 45.
                {
                    assert!(
                        rect.bottom() <= clip.bottom() + 0.5,
                        "{label} {rect:?} {clip:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn diagnostics_scroll_inside_the_minimum_stage_column_in_both_languages() {
    use crate::i18n::{self, Language};
    for language in [Language::English, Language::SimplifiedChinese] {
        i18n::with_language(language, || {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, ctx) = load_display_track(dir.path(), false);
            app.shell.stage_pane = Pane::Diagnostics;
            app.scene_renderer_ready = true;
            let mut frame = |time, events| {
                viewport_frame(&mut app, &ctx, time, events, Some(egui::vec2(920., 620.)))
            };
            let _ = frame(0., vec![]);
            let first = frame(0.1, vec![]);
            let codec = visible_label(&first, &tr::stage_row_codec());
            let top = visible_label(&first, &tr::diag_container());
            assert!(top.top() > shell::TOP_BAND + shell::CELL);
            let _ = frame(0.2, vec![Event::PointerMoved(top.center())]);
            let _ = frame(
                0.3,
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -3000.),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                }],
            );
            let last = frame(0.6, vec![]);
            let end = visible_label(&last, &tr::diag_object_buffers());
            assert!(end.bottom() < codec.top());
            assert_eq!(visible_label(&last, &tr::stage_row_codec()), codec);
            assert_eq!(art(&first), art(&last));
        });
    }
}

/// The first line of every text in the column between two heights: what it
/// says, where it begins and the baseline it stands on.
fn lines(frame: &egui::FullOutput, from: f32, to: f32) -> Vec<(&str, f32, f32)> {
    frame
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.pos.x < shell::CONTROL_WIDTH => {
                let row = text.galley.rows.first()?;
                let y = text.pos.y + row.pos.y + row.glyphs.first()?.pos.y;
                let shown = clipped.clip_rect.y_range().contains(y) && y > from && y < to;
                shown.then_some((text.galley.job.text.as_str(), text.pos.x, y))
            }
            _ => None,
        })
        .collect()
}

/// The lines that cross the whole column.
fn column_rules(frame: &egui::FullOutput) -> Vec<f32> {
    let rules = frame.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::LineSegment { points: [a, b], .. }
            if (a.y - b.y).abs() < 0.01 && a.x <= 0. && b.x >= shell::CONTROL_WIDTH - 1. =>
        {
            Some(a.y + 0.5)
        }
        _ => None,
    });
    rules.collect()
}

fn clipboard(frame: &egui::FullOutput) -> Option<String> {
    let commands = frame.platform_output.commands.iter();
    commands.rev().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

#[test]
fn diagnostics_line_up_with_the_column_and_are_copied_as_they_are_shown() {
    use crate::i18n::{self, Language};
    use crate::scene_view::{ObjectView, SceneViewMirror};
    use crate::ui_kit::tests::{boxes, window};
    for language in Language::ALL {
        i18n::with_language(language, || {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, ctx) = load_display_track(dir.path(), false);
            app.shell.stage_pane = Pane::Diagnostics;
            app.status = StatusLine::warning("The endpoint went away. ".repeat(8));
            let mirror = SceneViewMirror::new();
            let key = app.decoder.playback_key();
            mirror.write(key, [ObjectView::default()], 0, 48_000);
            let scene = mirror.read(key);
            let mut time = 0.;
            // High enough to show every reading at once.
            let mut draw = |scale, events: Vec<Event>| {
                time += 0.1;
                let mut raw = window(egui::vec2(1180., 1200.), scale);
                (raw.time, raw.events) = (Some(time), events);
                let mut frame = ctx.run_ui(raw, |ui| app.draw_stage_column(ui, scene.as_ref()));
                frame.textures_delta.clear();
                frame
            };
            for scale in [1., 1.25, 2.] {
                draw(scale, vec![]);
                let frame = draw(scale, vec![]);
                let tabs = egui::Rect::from_x_y_ranges(0. ..=shell::CONTROL_WIDTH, 0. ..=57.);
                let tabs = boxes(&frame, tabs, 30.);
                let top = shell::TOP_BAND + shell::CELL;
                let pane = egui::Rect::from_x_y_ranges(tabs[0].x_range(), 57. ..=1200.);
                // The button ends where the one that closes the pane does.
                let column = pane.with_min_x(0.).with_max_x(shell::CONTROL_WIDTH);
                let buttons = boxes(&frame, column.with_max_y(top + 45.), 30.);
                let [copy, close] = buttons[..] else {
                    panic!("{buttons:?}")
                };
                assert!((copy.right() - close.right()).abs() < 0.01);
                assert!((copy.width() - 102.).abs() < 0.01);

                let table = visible_label(&frame, &tr::stage_row_codec()).top();
                let shown = lines(&frame, copy.bottom(), table - 20.);
                let title = tr::diag_section_decoder().to_uppercase();
                let first = shown.iter().position(|line| line.0 == title).unwrap();
                let (messages, readings) = shown.split_at(first);
                let warning = messages[0];
                assert!(warning.0.ends_with("went away. "), "{warning:?}");
                // Names begin with the cover above, values behind the line
                // between two tabs, and each value on its name's baseline.
                let left = art(&frame).left() - 1.;
                let names: Vec<_> = readings
                    .iter()
                    .filter(|r| (r.1 - left).abs() < 1.)
                    .collect();
                let values: Vec<_> = readings
                    .iter()
                    .filter(|r| (r.1 - tabs[2].right() - 10.).abs() < 1.)
                    .collect();
                assert_eq!(names.len(), values.len() + 3, "{readings:?}");
                assert_eq!(names.len() + values.len(), readings.len());
                assert!(values.len() >= 17);
                let rules = column_rules(&frame);
                let mut said = Vec::new();
                for (value, _, level) in &values {
                    let (name, ..) = names
                        .iter()
                        .find(|n| (n.2 - level).abs() * scale < 0.51)
                        .unwrap_or_else(|| panic!("no name beside {value}"));
                    said.push(format!("{name}: {value}"));
                    // A row of one line is half a cell, and ruled across.
                    let rule = rules.iter().find(|y| **y > *level).unwrap();
                    assert!((rule - level - 10.).abs() < 1.5 || rule - level > 24.);
                }
                let elided = |s: &egui::epaint::ClippedShape| {
                    matches!(&s.shape, egui::Shape::Text(t) if t.galley.elided
                        && t.pos.y > copy.top() && t.pos.y < table - 20.)
                };
                assert!(!frame.shapes.iter().any(elided));

                // What is copied is what is shown, the warning included.
                let pos = copy.center();
                let press = |pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                draw(scale, vec![Event::PointerMoved(pos), press(true)]);
                let copied = draw(scale, vec![press(false)]);
                let text = clipboard(&copied).expect("the report on the clipboard");
                assert!(text.contains(env!("CARGO_PKG_VERSION")));
                assert!(text.contains(warning.0));
                for line in said {
                    assert!(text.lines().any(|l| l == line), "{line} in {text}");
                }
                visible_label(&draw(scale, vec![]), &tr::stage_copied());
                for _ in 0..20 {
                    draw(scale, vec![]);
                }
                visible_label(&draw(scale, vec![]), &tr::bitstream_copy_report());
            }
        });
    }
}

#[test]
fn a_message_takes_one_more_row_of_the_table_and_moves_nothing_else() {
    use crate::app::NOTICE_DELAY;
    for height in [620., 760., 1000.] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = load_display_track(dir.path(), false);
        let size = Some(egui::vec2(1180., height));
        let mut time = 0.;
        let mut draw = |app: &mut PlayerApp, events| {
            time += 0.1;
            viewport_frame(app, &ctx, time, events, size)
        };
        let texts = |frame: &egui::FullOutput| -> Vec<String> {
            let above = visible_label(frame, &tr::stage_row_codec()).top() - 1.;
            let found = lines(frame, art(frame).bottom(), above);
            found.into_iter().map(|line| line.0.to_owned()).collect()
        };
        draw(&mut app, vec![]);
        app.status = StatusLine::quiet();
        let quiet = draw(&mut app, vec![]);
        let credits = texts(&quiet);
        let rules = column_rules(&quiet);

        // Work that is soon over is not announced at all.
        app.status = StatusLine::notice("Opening the endpoint");
        app.time_notice(&ctx);
        assert_eq!(texts(&draw(&mut app, vec![])), credits);
        let since = app.notice_since.unwrap();
        app.status = StatusLine::notice("Buffering");
        app.time_notice(&ctx);
        assert_eq!(app.notice_since, Some(since));
        app.notice_since = Instant::now().checked_sub(NOTICE_DELAY);
        let notice = draw(&mut app, vec![]);
        // Nor does an empty row stay when the work ends between two ticks.
        app.status = StatusLine::quiet();
        assert_eq!(texts(&draw(&mut app, vec![])), credits);
        app.time_notice(&ctx);
        assert!(app.notice_since.is_none());

        // A warning is, and at once.
        let reason = "The audio endpoint was disconnected while it was playing. ".repeat(3);
        app.status = StatusLine::warning(reason.clone());
        let warning = draw(&mut app, vec![]);
        for (frame, text) in [(&notice, "Buffering"), (&warning, reason.as_str())] {
            // The smallest window keeps the title and lets the artist go.
            let kept = &credits[..if height > 700. { credits.len() } else { 1 }];
            assert_eq!(texts(frame).len(), kept.len() + 1);
            assert_eq!(art(frame), art(&quiet));
            let codec = visible_label(frame, &tr::stage_row_codec());
            assert_eq!(codec, visible_label(&quiet, &tr::stage_row_codec()));
            let found = lines(frame, 0., height);
            let line = |text: &str| *found.iter().find(|line| line.0 == text).unwrap();
            let message = line(text);
            // Its row is as high as the table's and in the same columns.
            let below = line(&tr::stage_row_codec()).2;
            let pitch = line(&tr::stage_row_output()).2 - below;
            assert!((below - message.2 - pitch).abs() < 1.1);
            assert!(
                found
                    .iter()
                    .any(|value| value.2 > below - 1. && (value.1 - message.1).abs() < 0.6),
                "{message:?} over {found:?}"
            );
            let added: Vec<_> = column_rules(frame)
                .into_iter()
                .filter(|y| !rules.iter().any(|old| (old - y).abs() < 0.01))
                .collect();
            assert_eq!(added.len(), 1, "{added:?}");
            // The credits stay clear of it.
            for credit in kept {
                let bounds = visible_label(frame, credit);
                assert!(bounds.bottom() < added[0] && bounds.top() > art(frame).bottom());
            }
            if height > 700. {
                assert_eq!(
                    visible_label(frame, &credits[0]),
                    visible_label(&quiet, &credits[0])
                );
            }
        }

        // The rest of a warning is in the diagnostics, which need no row.
        let (_, x, y) = *lines(&warning, 0., height)
            .iter()
            .find(|line| line.0 == reason)
            .unwrap();
        let pos = egui::pos2(x + 20., y - 4.);
        for pressed in [true, false] {
            let press = Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(&mut app, vec![Event::PointerMoved(pos), press]);
        }
        assert_eq!(app.shell.stage_pane, Pane::Diagnostics);
        let opened = draw(&mut app, vec![]);
        let shown: Vec<_> = opened
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == reason => Some(t.galley.elided),
                _ => None,
            })
            .collect();
        assert_eq!(shown, [false]);
    }
}

#[test]
fn nothing_playing_says_how_to_begin() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.shell.enter_stage();
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let title = visible_label(&frame, &tr::shell_nothing_playing());
    let hint = visible_label(&frame, &tr::status_add_or_drop());
    assert!(title.bottom() < hint.top());
    assert!((title.center().x - hint.center().x).abs() < 1.);
}

#[test]
fn the_scene_menu_opens_the_diagnostics_in_the_column() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.scene_renderer_ready = true;
    for (width, stays) in [(920., false), (1700., true)] {
        app.lyrics.open = true;
        app.shell.stage_pane = Pane::NowPlaying;
        let size = Some(egui::vec2(width, 760.));
        let start = f64::from(width);
        let _ = viewport_frame(&mut app, &ctx, start, vec![], size);
        let frame = viewport_frame(&mut app, &ctx, start + 0.1, vec![], size);
        let mut at = visible_label(&frame, "...").center();
        for step in [0.2, 0.6] {
            for (offset, pressed) in [(0., true), (0.05, false)] {
                let press = Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let events = vec![Event::PointerMoved(at), press];
                viewport_frame(&mut app, &ctx, start + step + offset, events, size);
            }
            let menu = viewport_frame(&mut app, &ctx, start + step + 0.2, vec![], size);
            if step < 0.5 {
                at = visible_label(&menu, &tr::scene_diagnostics()).center();
            }
        }
        assert_eq!(app.shell.stage_pane, Pane::Diagnostics);
        // Only a narrow window has no room for both.
        assert_eq!(app.lyrics.open, stays, "{width}");
        let frame = viewport_frame(&mut app, &ctx, start + 1., vec![], size);
        visible_label(&frame, &tr::diag_container());
    }
}

#[test]
fn the_track_divider_reclaims_the_column_and_restores_the_selected_pane() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), false);
    app.scene_renderer_ready = true;
    app.preferences.lyrics.style.mode = crate::lyrics::Mode::Page;
    app.preferences.lyrics.switch_ms = 0;
    app.lyrics.open = true;
    ctx.enable_accesskit();
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let open = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let fold = named(&open, &tr::stage_collapse_column());
    let edge = board(&open);
    assert!(fold.distance(edge.right_bottom()) < 1.);
    let scene_left = |frame: &egui::FullOutput| {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill == crate::theme::STAGE
                        && r.rect.width() > 400.
                        && (r.rect.top() - shell::TOP_BAND).abs() < 1. =>
                {
                    Some(r.rect.left())
                }
                _ => None,
            })
            .unwrap()
    };
    assert!((scene_left(&open) - shell::CONTROL_WIDTH).abs() < 1.);
    click_widget(&mut app, &ctx, fold, 0.2);
    let closed = ui_frame(&mut app, &ctx, 0.3, vec![]);
    assert!(app.shell.stage_collapsed && app.lyrics.open);
    assert!(scene_left(&closed).abs() < 1.);
    let expand = named(&closed, &tr::stage_expand_column());
    assert!(expand.x < 19. && (expand.y - fold.y).abs() < 1.);
    assert!(named(&closed, &tr::shell_back_to_library()).y > 660.);
    assert!(named(&closed, &tr::shell_queue()).y > 660.);
    click_widget(&mut app, &ctx, expand, 0.4);
    let restored = ui_frame(&mut app, &ctx, 0.5, vec![]);
    assert_eq!(board(&restored), edge);
    assert!(app.lyrics.open && !app.shell.stage_collapsed);

    app.shell.stage_pane = Pane::Queue;
    let queue = ui_frame(&mut app, &ctx, 0.6, vec![]);
    click_widget(
        &mut app,
        &ctx,
        named(&queue, &tr::stage_collapse_column()),
        0.7,
    );
    let folded = ui_frame(&mut app, &ctx, 0.8, vec![]);
    click_widget(
        &mut app,
        &ctx,
        named(&folded, &tr::stage_expand_column()),
        0.9,
    );
    assert_eq!(app.shell.stage_pane, Pane::Queue);
    assert!(!app.shell.stage_collapsed);
}

#[test]
fn queue_and_diagnostics_reopen_a_folded_column_without_dismissing_a_wide_inspector() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.scene_renderer_ready = true;
    app.lyrics.open = true;
    ctx.enable_accesskit();
    app.shell.stage_collapsed = true;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let closed = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(&mut app, &ctx, named(&closed, &tr::shell_queue()), 0.2);
    assert!(app.lyrics.open && !app.shell.stage_collapsed);
    assert_eq!(app.shell.stage_pane, Pane::Queue);
    app.shell.stage_collapsed = true;
    app.show_diagnostics(&ctx);
    assert!(app.lyrics.open && !app.shell.stage_collapsed);
    assert_eq!(app.shell.stage_pane, Pane::Diagnostics);
}

/// The 6 pt marks of messages in one colour.
fn message_marks(frame: &egui::FullOutput, colour: egui::Color32) -> Vec<egui::Rect> {
    let marks = frame.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.fill == colour && r.rect.size() == egui::Vec2::splat(6.) => {
            Some(r.rect)
        }
        _ => None,
    });
    marks.collect()
}

#[test]
fn a_folded_column_leaves_the_track_and_its_messages_beside_back() {
    use crate::app::NOTICE_DELAY;
    use crate::theme;
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("Album");
    std::fs::create_dir(&album).unwrap();
    let (mut app, ctx) = load_display_track(&album, false);
    ctx.enable_accesskit();
    app.scene_renderer_ready = true;
    app.shell.stage_collapsed = true;
    app.shell.stage_pane = Pane::Diagnostics;
    app.status = StatusLine::quiet();
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let quiet = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let [title, artist] = ["header", "Album"].map(|text| visible_label(&quiet, text));
    let back = named(&quiet, &tr::shell_back_to_library());
    let queue = named(&quiet, &tr::shell_queue());
    // Both lines begin together and are level with Back as a pair.
    assert!((title.left() - artist.left()).abs() < 1.5);
    assert!((title.top().midpoint(artist.bottom()) - back.y).abs() < 2.);
    assert!(title.left() > back.x + 25. && title.right() < queue.x - 25.);

    // What the column would say takes the place of the artist: work that goes
    // on for a while, and a warning at once.
    app.status = StatusLine::notice("Buffering");
    app.notice_since = Some(Instant::now());
    let soon = ui_frame(&mut app, &ctx, 0.2, vec![]);
    assert_eq!(visible_label(&soon, "Album"), artist);
    app.notice_since = Instant::now().checked_sub(NOTICE_DELAY);
    let notice = ui_frame(&mut app, &ctx, 0.3, vec![]);
    let at = visible_label(&notice, "Buffering").center();
    click_widget(&mut app, &ctx, at, 0.4);
    assert!(app.shell.stage_collapsed);
    let reason = ["The audio endpoint was disconnected while it was playing."; 3].join(" ");
    app.status = StatusLine::warning(reason.clone());
    let warning = ui_frame(&mut app, &ctx, 0.5, vec![]);
    for (frame, text, colour) in [
        (&notice, "Buffering", theme::MUTED),
        (&warning, &reason, theme::WARNING),
    ] {
        assert_eq!(visible_label(frame, "header"), title);
        assert!(!painted_text(frame).iter().any(|(said, ..)| said == "Album"));
        let line = visible_label(frame, text);
        assert!((line.center().y - artist.center().y).abs() < 2.);
        assert!(line.right() < queue.x - 25.);
        let [mark] = message_marks(frame, colour)[..] else {
            panic!("one mark for {text}");
        };
        assert!((mark.left() - title.left()).abs() < 1.5 && mark.right() < line.left());
        // Letters that reach below the line do not count.
        assert!((mark.center().y - artist.center().y).abs() < 1.);
    }

    // A press on the warning opens the column at the whole of it.
    let at = visible_label(&warning, &reason).left_center() + egui::vec2(20., 0.);
    click_widget(&mut app, &ctx, at, 0.6);
    assert!(!app.shell.stage_collapsed);
    let opened = ui_frame(&mut app, &ctx, 0.7, vec![]);
    let whole = opened.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Text(t) => t.galley.job.text == reason && !t.galley.elided,
        _ => false,
    });
    assert!(whole);

    // The lyrics panel leaves no room for words in the smallest window. The
    // mark is still there, and says the rest.
    app.shell.stage_pane = Pane::NowPlaying;
    app.lyrics.open = true;
    ctx.all_styles_mut(|style| {
        style.interaction.tooltip_delay = 0.;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let small = Some(egui::vec2(crate::MIN_WINDOW_WIDTH, 620.));
    let _ = viewport_frame(&mut app, &ctx, 0.8, vec![], small);
    let narrow = viewport_frame(&mut app, &ctx, 0.9, vec![], small);
    let said = |frame: &egui::FullOutput, text: &str| {
        let mut texts = painted_text(frame).into_iter();
        texts.any(|(said, ..)| said == text)
    };
    assert!(!said(&narrow, "header") && !said(&narrow, &reason));
    let [mark] = message_marks(&narrow, theme::WARNING)[..] else {
        panic!("one mark");
    };
    let back = named(&narrow, &tr::shell_back_to_library());
    assert!((mark.center().y - back.y).abs() < 0.1);
    let at = named(&narrow, &reason);
    assert_eq!(at, mark.center());
    for time in [1., 1.1] {
        let events = vec![Event::PointerMoved(at)];
        viewport_frame(&mut app, &ctx, time, events, small);
    }
    assert!(said(
        &viewport_frame(&mut app, &ctx, 1.2, vec![], small),
        &reason
    ));
    for (time, pressed) in [(1.3, true), (1.35, false)] {
        let press = Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        viewport_frame(&mut app, &ctx, time, vec![press], small);
    }
    assert!(!app.lyrics.open);
    assert_eq!(app.shell.stage_pane, Pane::Diagnostics);
}

/// Whatever is open beside the scene, nothing in the band touches anything
/// else in it, and a warning always leaves a mark.
#[test]
fn the_band_of_a_folded_column_keeps_its_parts_apart_in_every_window() {
    use crate::{i18n, theme};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    app.scene_renderer_ready = true;
    app.shell.stage_collapsed = true;
    let reason = "The audio endpoint was disconnected. ".repeat(3);
    app.status = StatusLine::warning(reason.clone());
    ctx.enable_accesskit();
    let height = 700.;
    let mut words = [0; 2];
    for language in i18n::Language::ALL {
        i18n::with_language(language, || {
            for (panel, bank, demo) in (0..8).map(|i| (i & 1 > 0, i & 2 > 0, i & 4 > 0)) {
                app.lyrics.open = panel;
                app.meter_bank_open = bank;
                app.demo = demo;
                for width in [920., 1004., 1060., 1180., 1512., 1920.] {
                    let raw = || crate::ui_kit::tests::window(egui::vec2(width, height), 1.);
                    let mut frame = egui::FullOutput::default();
                    for _ in 0..2 {
                        frame = ctx.run_ui(raw(), |ui| {
                            app.draw_stage_column(ui, None);
                            app.draw_meter_bank(ui, None);
                            app.draw_scene(ui, None);
                        });
                        frame.textures_delta.clear();
                    }
                    let end = scene_width(&frame, height);
                    let band = egui::Rect::from_min_max(
                        egui::pos2(0., height - shell::BOTTOM_BAND),
                        egui::pos2(end, height),
                    );
                    let marks = message_marks(&frame, theme::WARNING);
                    let [mark] = marks[..] else {
                        panic!("{width} {panel} {bank} {demo}: {marks:?}");
                    };
                    let mut parts = vec![mark];
                    let mut buttons = Vec::new();
                    for side in [26., 30.] {
                        buttons.extend(crate::ui_kit::tests::boxes(&frame, band, side));
                    }
                    assert!(buttons.len() >= 10, "{buttons:?}");
                    let press = named_area(&frame, &reason);
                    assert!(press.contains_rect(mark) && press.height() >= 20.);
                    assert!(!buttons.iter().any(|b| b.intersects(press)), "{press:?}");
                    for (_, place, _) in painted_text(&frame) {
                        let inside = buttons.iter().any(|b| b.contains(place.center()));
                        if band.contains(place.center()) && !inside {
                            parts.push(place);
                        }
                    }
                    // The mark, two times, and the title over the message.
                    let spoken = parts.len() == 5;
                    assert!(spoken || parts.len() == 3, "{width}: {parts:?}");
                    words[usize::from(spoken)] += 1;
                    parts.extend(buttons);
                    for (i, a) in parts.iter().enumerate() {
                        assert!(band.contains_rect(*a), "{a:?} outside {band:?}");
                        for b in &parts[..i] {
                            assert!(!a.intersects(*b), "{width}: {a:?} touches {b:?}");
                        }
                    }
                }
            }
        });
    }
    assert!(words.iter().all(|count| *count > 0), "{words:?}");
}

/// Where the scene ends to the right, by the rule over the band below it.
fn scene_width(frame: &egui::FullOutput, height: f32) -> f32 {
    let rule = height - shell::BOTTOM_BAND + 1.;
    let ends = frame.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::LineSegment { points: [a, b], .. }
            if a.x <= 0. && (a.y - rule).abs() < 1.1 && (b.y - a.y).abs() < 0.01 =>
        {
            Some(b.x)
        }
        _ => None,
    });
    ends.fold(0., f32::max)
}

#[test]
fn narrow_stage_queue_recovers_the_sidebar_from_the_lyrics_inspector() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = load_display_track(dir.path(), true);
    ctx.enable_accesskit();
    app.lyrics.open = true;
    app.scene_renderer_ready = true;
    let mut frame =
        |time, events| viewport_frame(&mut app, &ctx, time, events, Some(egui::vec2(920., 620.)));
    let _ = frame(0., vec![]);
    let first = frame(0.1, vec![]);
    let pos = named(&first, &tr::shell_queue());
    for (time, pressed) in [(0.2, true), (0.25, false)] {
        frame(
            time,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    let last = frame(0.3, vec![]);
    assert!(!app.lyrics.open);
    assert_eq!(app.shell.page, shell::Page::Stage);
    assert_eq!(app.shell.stage_pane, Pane::Queue);
    visible_label(&last, &tr::stage_row_codec());
    named(&last, &tr::stage_back_to_track());
}

#[test]
fn stage_camera_group_centres_on_the_scene_between_translated_controls() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.shell.enter_stage();
    app.scene_renderer_ready = true;
    app.meter_bank_open = true;
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for width in [1180., 1512., 1600., 1920.] {
                let mut draw = || {
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width, 760.),
                            )),
                            ..Default::default()
                        },
                        |ui| {
                            app.draw_stage_column(ui, None);
                            app.draw_meter_bank(ui, None);
                            app.draw_scene(ui, None);
                        },
                    );
                    out.textures_delta.clear();
                    out
                };
                draw();
                let frame = draw();
                let first = visible_label(&frame, &tr::camera_iso());
                let last = painted_text(&frame)
                    .into_iter()
                    .find(|(name, ..)| name == "PERSP")
                    .map_or_else(
                        || visible_label(&frame, &tr::camera_listener()),
                        |(_, rect, _)| rect,
                    );
                let group = crate::ui_kit::tests::painted_frame_at(&frame, first.center()).union(
                    crate::ui_kit::tests::painted_frame_at(&frame, last.center()),
                );
                let mid = shell::CONTROL_WIDTH.midpoint(width - crate::app::STAGE_BANK_WIDTH);
                assert!(
                    (group.center().x - mid).abs() <= 0.51,
                    "{language:?} at {width}: {group:?} vs {mid}"
                );
            }
        });
    }
}
