//! Screenshots of the library pages without a GPU: egui's meshes are
//! rasterised on the CPU into PNGs, to look at the layout. Ignored; run with
//! `MACINDECODE_SCREEN_DIR=/some/dir cargo test screens -- --ignored`.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    reason = "a test rasteriser over pixel coordinates of a fixed-size window"
)]
use super::*;
use crate::app::{settings_window, shell};
use crate::library::catalog::{self, Row};
use crate::media::MediaCodec;
use crate::media::format::{Container, Format};
use crate::media::tags::Tags;
use crate::playlist::MediaId;
use std::collections::HashMap;

/// A small library: an album with versions, a compilation, loose files.
pub(super) fn sample_catalog() -> catalog::Catalog {
    let mut rows = Vec::new();
    let mut next = 1;
    let mut row = |path: &str,
                   title: &str,
                   artist: &str,
                   album: &str,
                   codec: MediaCodec,
                   track: u16,
                   seconds: u64| {
        next += 1;
        let mut format = Format::new(codec, Container::Mp4);
        format.duration_ms = Some(seconds * 1000);
        match codec {
            MediaCodec::Eac3 => {
                format.joc = true;
                format.objects = Some(15);
            }
            MediaCodec::Apac => format.layout = Some("7.1.4".into()),
            MediaCodec::Ac4 => format.layout = Some("5.1.4".into()),
        }
        rows.push(Row {
            media: MediaId(next),
            path: path.into(),
            root: None,
            unavailable: false,
            stamp: None,
            content_id: None,
            info: Arc::new(crate::library::MediaInfo {
                tags: Tags {
                    title: Some(title.into()),
                    artist: Some(artist.into()),
                    album: Some(album.into()),
                    year: Some(2023),
                    genre: Some("Electronic".into()),
                    track: Some(track),
                    ..Tags::default()
                },
                format: Some(format),
                cover: None,
            }),
        });
    };
    for (i, title) in [
        "長夜",
        "电波",
        "Winter Alice",
        "Kaleidoscope",
        "Night Drive",
    ]
    .iter()
    .enumerate()
    {
        let n = u16::try_from(i).unwrap() + 1;
        row(
            &format!("/m/白鲸电台/长夜电波/{i}.m4a"),
            title,
            "白鲸电台",
            "长夜电波",
            MediaCodec::Ac4,
            n,
            200 + 13 * u64::from(n),
        );
        if i < 2 {
            row(
                &format!("/m/白鲸电台/长夜电波/{i} atmos.m4a"),
                &format!("{title} (Dolby Atmos)"),
                "白鲸电台",
                "长夜电波",
                MediaCodec::Eac3,
                n,
                200 + 13 * u64::from(n),
            );
        }
    }
    for i in 0..6u16 {
        row(
            &format!("/m/合辑/eclipse/{i}.caf"),
            &format!("Track {i}"),
            &format!("Singer {i}"),
            "eclipse III",
            MediaCodec::Apac,
            i + 1,
            180,
        );
    }
    for album in [
        "Greatest Hits",
        "Live at the Hall",
        "Rebirth Story 5",
        "In Rainbows",
        "Ambient Works",
    ] {
        for i in 0..3u16 {
            row(
                &format!("/m/Artist {album}/{album}/{i}.m4a"),
                &format!("{album} {i}"),
                &format!("Artist {album}"),
                album,
                MediaCodec::Ac4,
                i + 1,
                240,
            );
        }
    }
    catalog::build(&rows, &[PathBuf::from("/m")])
}

/// Rasterise egui's triangles: nearest texel, premultiplied blending in
/// gamma space. Enough to judge a layout, not a renderer.
fn rasterise(
    primitives: &[egui::ClippedPrimitive],
    textures: &HashMap<egui::TextureId, egui::ColorImage>,
    size: [usize; 2],
    scale: f32,
) -> image::RgbaImage {
    let mut out = image::RgbaImage::from_pixel(
        u32::try_from(size[0]).unwrap(),
        u32::try_from(size[1]).unwrap(),
        image::Rgba([255, 255, 255, 255]),
    );
    for primitive in primitives {
        let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else {
            continue;
        };
        let texture = textures.get(&mesh.texture_id);
        let clip = primitive.clip_rect;
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|k| mesh.vertices[triangle[k] as usize]);
            let p = v.map(|v| v.pos * scale);
            let min = p[0]
                .min(p[1])
                .min(p[2])
                .max(clip.min * scale)
                .max(egui::Pos2::ZERO);
            let max = p[0].max(p[1]).max(p[2]).min(clip.max * scale);
            let area = (p[1] - p[0]).x * (p[2] - p[0]).y - (p[1] - p[0]).y * (p[2] - p[0]).x;
            if area.abs() < 1e-6 || min.x >= max.x || min.y >= max.y {
                continue;
            }
            let (x0, y0) = (min.x.floor() as u32, min.y.floor() as u32);
            let (x1, y1) = (
                (max.x.ceil() as u32).min(out.width()),
                (max.y.ceil() as u32).min(out.height()),
            );
            for y in y0..y1 {
                for x in x0..x1 {
                    let c = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((p[1] - c).x * (p[2] - c).y - (p[1] - c).y * (p[2] - c).x) / area;
                    let w1 = ((p[2] - c).x * (p[0] - c).y - (p[2] - c).y * (p[0] - c).x) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let mut colour = [0.0f32; 4];
                    for (k, w) in [w0, w1, w2].into_iter().enumerate() {
                        let c = v[k].color.to_array();
                        for i in 0..4 {
                            colour[i] += f32::from(c[i]) * w;
                        }
                    }
                    if let Some(texture) = texture {
                        let uv = v[0].uv.to_vec2() * w0
                            + v[1].uv.to_vec2() * w1
                            + v[2].uv.to_vec2() * w2;
                        let tx =
                            ((uv.x * texture.size[0] as f32) as usize).min(texture.size[0] - 1);
                        let ty =
                            ((uv.y * texture.size[1] as f32) as usize).min(texture.size[1] - 1);
                        let t = texture.pixels[ty * texture.size[0] + tx].to_array();
                        for i in 0..4 {
                            colour[i] *= f32::from(t[i]) / 255.0;
                        }
                    }
                    let dst = out.get_pixel_mut(x, y);
                    let alpha = colour[3] / 255.0;
                    for i in 0..3 {
                        dst.0[i] = (colour[i] + f32::from(dst.0[i]) * (1.0 - alpha))
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
    out
}

#[test]
#[ignore = "writes PNGs for a person to look at"]
fn screens() {
    let directory = std::env::var_os("MACINDECODE_SCREEN_DIR").map_or_else(
        || std::env::temp_dir().join("macindecode-screens"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&directory).unwrap();
    let data = tempfile::tempdir().unwrap();
    let (mut app, context) = open(data.path());
    crate::theme::install(&context);
    settle(&mut app, &context);
    let list = app.library.desired_browse.unwrap();
    for name in ["01 Night Drive.ac4", "03 Winter Alice.caf"] {
        std::fs::write(data.path().join(name), []).unwrap();
    }
    app.library.mutate(Mutation::Add(
        list,
        [
            "01 Night Drive.ac4",
            "02 Kaleidoscope.ec3",
            "03 Winter Alice.caf",
        ]
        .iter()
        .map(|name| data.path().join(name))
        .collect(),
    ));
    settle(&mut app, &context);
    let missing = app.library.browse.as_ref().unwrap().entries[1].clone();
    until(&mut app, &context, |app| app.library.file_missing(&missing));
    let mut catalog = sample_catalog();
    // Every version identified, a few favourites, one edited title.
    for (i, song) in catalog.songs.iter_mut().enumerate() {
        song.content_id = Some(format!("c1-{}", song.file.media.0));
        song.favourite = i % 3 == 0;
    }
    catalog.songs[0].edited = true;
    catalog.albums[0].favourite = true;
    catalog.artists[0].favourite = true;
    app.library.catalog = Arc::new(catalog);
    let first_album = app.library.catalog.albums[0].key.clone();
    // A few metered objects and one LFE for the stage's meter bank.
    let key = app.decoder.playback_key();
    let bin = crate::scene_view::loudness_bin_frames(48_000);
    let energy = |level: f64| crate::scene_view::ObjectEnergy {
        sum_squares: level * level * f64::from(bin),
        frames: bin,
        #[allow(clippy::cast_possible_truncation, reason = "a test level")]
        peak: level as f32,
    };
    let objects: Vec<_> = (0..8u32)
        .map(|i| crate::scene_view::ObjectView {
            element_id: u64::from(i) + 1,
            active: true,
            gain: 0.8,
            energy: energy(0.5 / f64::from(i + 1)),
            ..Default::default()
        })
        .collect();
    let lfe = crate::scene_view::LfeView {
        element_id: 99,
        active: true,
        gain: 1.0,
        energy: energy(0.3),
    };
    app.output
        .scene_view()
        .write_with_lfe(key, objects, Some(lfe), 0, 48_000);
    let mirror = app.output.scene_view().read(key);
    if let Some(frame) = &mirror {
        let start = std::time::Instant::now();
        for step in 0..4 {
            app.object_meters.advance(
                frame,
                key,
                48_000,
                start + std::time::Duration::from_secs(step),
            );
        }
    }
    let scale = 2.0;
    let size = egui::vec2(1180.0, 760.0);
    // The frames carry no time, so a dialog would stay mid fade-in.
    context.all_styles_mut(|style| style.animation_time = 0.0);
    let mut textures: HashMap<egui::TextureId, egui::ColorImage> = HashMap::new();
    let pages = [
        ("albums", shell::Page::Albums),
        ("album", shell::Page::Album(first_album)),
        ("songs", shell::Page::Songs),
        ("artists", shell::Page::Artists),
        ("playlists", shell::Page::Playlists),
        ("search", shell::Page::Search),
        ("favourites", shell::Page::Favourites),
        ("edit", shell::Page::Album(String::new())),
        ("stage", shell::Page::Stage),
        ("settings", shell::Page::Settings),
        ("settings-headphones", shell::Page::Settings),
        ("settings-head", shell::Page::Settings),
        ("settings-visual", shell::Page::Settings),
        ("settings-shortcuts", shell::Page::Settings),
        ("settings-library", shell::Page::Settings),
        ("settings-search", shell::Page::Settings),
        ("queue", shell::Page::Albums),
    ];
    for (name, page) in pages {
        app.shell.page = page;
        app.meter_bank_open = name == "stage";
        app.shell.queue_open = name == "queue";
        if name == "queue"
            && let Some(list) = app.library.browse.clone()
        {
            // Playing a catalog song, so the bar shows its bookmark.
            let mut entry = list.entries[0].clone();
            entry.media = app.library.catalog.songs[0].file.media;
            app.cursor = Some(crate::playlist::PlaybackCursor::new(list.summary.id, entry));
            app.library.playing = Some(list);
        }
        if name == "search" {
            app.shell.pages.set_query("night");
        }
        app.shell.pages.edit = None;
        app.settings_query.clear();
        app.settings_section = match name {
            "settings-headphones" => settings_window::SettingsSection::Headphones,
            "settings-head" => settings_window::SettingsSection::Head,
            "settings-visual" => settings_window::SettingsSection::Visual,
            "settings-shortcuts" => settings_window::SettingsSection::Shortcuts,
            "settings-library" => settings_window::SettingsSection::Library,
            _ => settings_window::SettingsSection::Output,
        };
        if name == "settings-search" {
            app.settings_query = "o".into();
        }
        if name == "edit" {
            app.shell.page = shell::Page::Album(app.library.catalog.albums[0].key.clone());
            app.shell.pages.edit = Some(crate::app::edit_dialog::EditDialog::song(
                &app.library.catalog,
                app.library.catalog.albums[0].songs[0],
            ));
        }
        let mut output = None;
        for _ in 0..3 {
            let mut full = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    focused: true,
                    viewports: std::iter::once((
                        egui::ViewportId::ROOT,
                        egui::ViewportInfo {
                            native_pixels_per_point: Some(scale),
                            ..Default::default()
                        },
                    ))
                    .collect(),
                    ..Default::default()
                },
                |ui| {
                    if app.shell.page == shell::Page::Stage {
                        app.draw_stage_column(ui, None);
                        let meter_pair = app.draw_meter_bank(ui, mirror.as_ref());
                        app.draw_scene(ui, None, meter_pair);
                    } else {
                        app.draw_rail(ui);
                        app.draw_playback_bar(ui, None);
                        app.draw_queue(ui);
                        app.draw_page(ui);
                    }
                },
            );
            for (id, deltas) in &full.textures_delta.set {
                for delta in deltas {
                    let egui::ImageData::Color(image) = &delta.image;
                    match delta.pos {
                        None => {
                            textures.insert(*id, (**image).clone());
                        }
                        Some([x0, y0]) => {
                            let target = textures.get_mut(id).unwrap();
                            for y in 0..image.size[1] {
                                for x in 0..image.size[0] {
                                    target.pixels[(y0 + y) * target.size[0] + x0 + x] =
                                        image.pixels[y * image.size[0] + x];
                                }
                            }
                        }
                    }
                }
            }
            full.textures_delta.clear();
            output = Some(full);
        }
        let full = output.unwrap();
        let primitives = context.tessellate(full.shapes, full.pixels_per_point);
        let image = rasterise(
            &primitives,
            &textures,
            [(size.x * scale) as usize, (size.y * scale) as usize],
            full.pixels_per_point,
        );
        image.save(directory.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn poster_grid_keeps_square_covers_and_fits_three_full_rows_at_desktop_size() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let rows: Vec<_> = (1..=23)
        .map(|i| Row {
            media: MediaId(i),
            path: format!("/m/Artist/Album {i}/song.m4a").into(),
            root: None,
            unavailable: false,
            stamp: None,
            content_id: None,
            info: Arc::new(crate::library::MediaInfo {
                tags: Tags {
                    artist: Some("Artist".into()),
                    album: Some(format!("Album {i}")),
                    year: Some(2025),
                    ..Default::default()
                },
                format: Some(Format::new(MediaCodec::Apac, Container::Mp4)),
                cover: None,
            }),
        })
        .collect();
    app.library.catalog = Arc::new(catalog::build(&rows, &[PathBuf::from("/m")]));
    assert_eq!(app.library.catalog.albums.len(), 23);
    app.shell.open(shell::Page::Albums);
    for (width, height, scale, queue, columns) in [
        (1512., 866., 2., false, 8),
        (1512., 866., 2., true, 6),
        (1180., 760., 1.5, false, 6),
        (920., 620., 1., false, 5),
    ] {
        app.shell.queue_open = queue;
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut frame = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
        frame.textures_delta.clear();
        let covers: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill == crate::theme::STAGE
                        && r.rect.width() > 100.
                        && (r.rect.width() - r.rect.height()).abs() < 0.01 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect();
        let first = covers[0];
        assert!((first.top() - shell::TOP_BAND).abs() < 0.05);
        let pitch = 4. * shell::CELL;
        let next = covers[columns];
        assert!((next.top() - first.top() - pitch).abs() < 0.05);
        let gap = covers[1].left() - first.right();
        assert!(gap >= 3. - 1. / scale);
        for (index, cover) in covers.iter().enumerate() {
            assert_eq!(cover.size(), first.size());
            assert!((cover.top() - first.top() - (index / columns) as f32 * pitch).abs() < 0.05);
            let right = if queue { width - 300. } else { width };
            assert!(cover.left() >= shell::RAIL_WIDTH && cover.right() <= right);
            if index % columns != 0 {
                let space = cover.left() - covers[index - 1].right();
                assert!((gap - space).abs() <= 1. / scale + egui::emath::GUI_ROUNDING);
            }
        }
        if columns == 8 {
            // The demo and 23 albums all fit above the transport, including the credits.
            assert_eq!(covers.len(), 24);
            assert!((first.bottom() - shell::TOP_BAND - 3. * shell::CELL).abs() < 0.05);
            let labels = painted_text(&frame);
            let years: Vec<_> = labels.iter().filter(|(s, ..)| s == "2025").collect();
            assert_eq!(years.len(), 23);
            for (_, bounds, clip) in years {
                assert!(
                    clip.contains_rect(*bounds) && bounds.bottom() < height - shell::BOTTOM_BAND
                );
            }
            let title = visible_label(&frame, "Album 1");
            let artist = visible_label(&frame, "Artist");
            let mid = first.bottom().midpoint(next.top() - 3.);
            assert!((title.union(artist).center().y - mid).abs() < 1.5);
        }
    }

    // In a shorter window the last row must still be reachable and the
    // credits must open the same album as the cover after scrolling.
    let album = app.library.catalog.albums.last().unwrap();
    let expected = shell::Page::Album(album.key.clone());
    let label = album.title.named().unwrap().to_owned();
    let _ = ui_frame(
        &mut app,
        &ctx,
        1.,
        vec![egui::Event::PointerMoved(egui::pos2(600., 320.))],
    );
    let _ = ui_frame(
        &mut app,
        &ctx,
        1.1,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -3000.),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let last = ui_frame(&mut app, &ctx, 1.5, vec![]);
    let target = visible_label(&last, &label);
    assert!(target.bottom() < 760. - shell::BOTTOM_BAND);
    click_widget(&mut app, &ctx, target.center(), 1.7);
    let _ = ui_frame(&mut app, &ctx, 2.2, vec![]);
    assert_eq!(app.shell.page, expected);
}

#[test]
fn playlist_footer_rules_join_and_the_settings_cell_centres_its_contents() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for (width, height, scale) in [(920., 620., 1.), (1180., 760., 1.5), (1512., 866., 2.)]
            {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, height),
                    )),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let mut frame = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
                frame.textures_delta.clear();
                let bottom = height - shell::BOTTOM_BAND;
                let split = bottom - (shell::BOTTOM_BAND - 1.) / 2.;
                assert!(
                    frame.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::LineSegment { points: [a,b], .. }
                            if (a.x - shell::RAIL_WIDTH).abs() < 0.1 && (b.x - width).abs() < 0.1
                                && (a.y - split + 0.5).abs() < 0.1 && (a.y - b.y).abs() < 0.1
                    )),
                    "missing continuous divider at {split}"
                );
                let buttons: Vec<_> = painted_text(&frame)
                    .into_iter()
                    .filter(|(text, _, _)| *text == tr::playlist_add_files())
                    .map(|(_, bounds, _)| bounds.center())
                    .collect();
                assert_eq!(buttons.len(), 1);
                let action = crate::ui_kit::tests::painted_frame_at(&frame, buttons[0]);
                assert!(
                    (action.center().y - split.midpoint(bottom)).abs() < 0.51,
                    "{action:?}"
                );
                let new = visible_label(&frame, &tr::playlist_new());
                let manage = visible_label(&frame, &tr::playlist_manage());
                assert!(new.right() < manage.left());
                for label in [new, manage] {
                    assert!(
                        (buttons[0].y - label.center().y).abs() <= 1.5,
                        "{buttons:?} {label:?}"
                    );
                }
                let settings = egui::Rect::from_min_max(
                    egui::pos2(0., bottom + 1.),
                    egui::pos2(shell::RAIL_WIDTH - 1., height),
                );
                let mut bounds = visible_label(&frame, &tr::nav_settings());
                for s in &frame.shapes {
                    if matches!(s.shape, egui::Shape::Path(_) | egui::Shape::Rect(_)) {
                        let r = s.shape.visual_bounding_rect();
                        if settings.contains_rect(r) && r.width() < 20. {
                            bounds = bounds.union(r);
                        }
                    }
                }
                assert!(
                    (bounds.center().y - settings.center().y).abs() <= 1.,
                    "{language:?} at {scale}x: {bounds:?} inside {settings:?}"
                );
            }
        });
    }
}

#[test]
fn playlist_action_centres_follow_the_drawn_dividers_at_every_column_breakpoint() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let list = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        list,
        (0..10)
            .map(|n| dir.path().join(format!("item-{n}.ac4")))
            .collect(),
    ));
    settle(&mut app, &ctx);
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for (width, scale, docked) in [
                (920., 1., false),
                (1093., 1.25, false),
                (1094., 1.5, false),
                (1180., 2., false),
                (1246., 1., false),
                (1405., 1.5, false),
                (1406., 1., false),
                (1512., 2., false),
                (1513., 1.25, false),
                (1920., 2., false),
                (920., 1., true),
                (1512., 2., true),
            ] {
                app.shell.queue_open = docked;
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 870.),
                    )),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let mut frame = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
                frame.textures_delta.clear();
                let labels = [
                    tr::playlist_add_files(),
                    tr::playlist_move_up(),
                    tr::playlist_move_down(),
                    tr::playlist_remove(),
                    "⋯".into(),
                ];
                let buttons = labels.map(|name| {
                    let label = visible_label(&frame, &name);
                    let rect = crate::ui_kit::tests::painted_frame_at(&frame, label.center());
                    let complete = frame.shapes.iter().any(|s| {
                        let egui::Shape::Text(t) = &s.shape else {
                            return false;
                        };
                        t.galley.text() == name
                            && !t.galley.elided
                            && rect.contains_rect(t.visual_bounding_rect())
                    });
                    assert!(
                        complete,
                        "{language:?} {width} {scale} {name} {rect:?} {label:?}"
                    );
                    rect
                });
                assert!(
                    buttons
                        .windows(2)
                        .all(|pair| pair[0].right() < pair[1].left())
                );
                for button in [buttons[0], buttons[3]] {
                    let x = button.center().x;
                    assert!(
                        frame.shapes.iter().any(|s| {
                            let egui::Shape::LineSegment { points: [a, b], .. } = &s.shape else {
                                return false;
                            };
                            (a.x - x).abs() < 0.01
                                && (b.x - x).abs() < 0.01
                                && a.y < 100.
                                && b.y > button.top() - 12.
                        }),
                        "no column bisects {button:?} at {width} {scale}x, queue={docked}"
                    );
                }
                if (width - 1512.).abs() < 0.01 && !docked {
                    // The artist boundary is also the transport's left edge.
                    assert!((buttons[3].center().x - 633.).abs() < 0.01);
                }
            }
        });
    }
}

#[test]
fn file_rows_and_headers_line_up_with_navigation_cells() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        (0..16)
            .map(|i| dir.path().join(format!("track-{i}.ac4")))
            .collect(),
    ));
    settle(&mut app, &ctx);
    app.library.catalog = Arc::new(sample_catalog());
    for page in [
        shell::Page::Songs,
        // One album strip followed by a header and five real track rows.
        shell::Page::Artist("白鲸电台".into()),
        shell::Page::Playlists,
    ] {
        app.shell.open(page);
        let frame = ui_frame(&mut app, &ctx, 0., vec![]);
        let rules = frame
            .shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::LineSegment { points: [a, b], .. } = &s.shape else {
                    return None;
                };
                (b.x - a.x > 70. && (a.y - b.y).abs() < 0.01).then_some((a.x, b.x, a.y))
            })
            .collect::<Vec<_>>();
        for n in [2., 3., 4., 5., 6.] {
            let y = shell::TOP_BAND + n * shell::CELL - 0.5;
            assert!(
                rules
                    .iter()
                    .any(|&(x, _, line)| x < 1. && (line - y).abs() < 0.1)
            );
            assert!(
                rules.iter().any(|&(x, right, line)| x >= shell::RAIL_WIDTH
                    && right - x > 300.
                    && (line - y).abs() < 0.2),
                "{:?} has no matching rule at {y}: {rules:?}",
                app.shell.page
            );
        }
    }
}

#[test]
fn non_default_version_has_its_own_badge() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let catalog = sample_catalog();
    let song = catalog
        .songs
        .iter()
        .find(|s| s.siblings.len() == 2)
        .unwrap();
    let v = &catalog.songs[song.siblings.start + 1];
    assert_eq!(v.format.codec, MediaCodec::Eac3);
    app.cursor = Some(PlaybackCursor::new(
        PlaylistId(2),
        Entry {
            id: EntryId(50),
            media: v.file.media,
            source: SelectedSource::from_path(v.file.path.clone()).unwrap(),
            info: None,
            error: None,
        },
    ));
    app.shell.page = shell::Page::Album(catalog.albums[song.album].key.clone());
    app.library.catalog = Arc::new(catalog);
    let _ = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let output = ui_frame(&mut app, &ctx, 0.2, vec![]);
    let labels = painted_text(&output);
    assert!(labels.iter().any(|(s, ..)| s == "E-AC-3 JOC"));
    assert!(labels.iter().any(|(s, ..)| s == "AC-4"));
    assert!(labels.iter().any(|(s, ..)| s == "0 atmos.m4a"));
    assert!(!labels.iter().any(|(s, ..)| s.contains(" +1")));
}

#[test]
fn list_view_contains_the_demo_if_filtered_for_demo() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    app.library.catalog = Arc::new(sample_catalog());
    app.shell.page = shell::Page::Albums;
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    for (time, label) in [(0.1, "Demo"), (0.6, "List")] {
        let frame = ui_frame(&mut app, &ctx, time, vec![]);
        let pos = painted_text(&frame)
            .into_iter()
            .find(|(s, ..)| s == label)
            .unwrap()
            .1
            .center();
        let _ = click_widget(&mut app, &ctx, pos, time + 0.1);
    }
    let output = ui_frame(&mut app, &ctx, 1.0, vec![]);
    let labels: Vec<_> = painted_text(&output).into_iter().map(|(s, ..)| s).collect();
    assert!(
        labels
            .iter()
            .any(|s| s == "Built-in demo" || s == "Live synthesis"),
        "labels {labels:?}"
    );
}

#[test]
fn queue_leaves_playlist_status_album_versions_and_song_columns_visible() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(
        id,
        vec![dir.path().join("playlist-title.ac4")],
    ));
    settle(&mut app, &ctx);
    let list = app.library.browse.clone().unwrap();
    until(&mut app, &ctx, |a| a.library.file_missing(&list.entries[0]));
    app.library.playing = Some(list);
    app.shell.queue_open = true;
    let catalog = sample_catalog();
    let album = catalog.albums.iter().find(|a| a.codecs.len() > 1).unwrap();
    let album_page = shell::Page::Album(album.key.clone());
    app.library.catalog = Arc::new(catalog);
    for width in [920., 1024., 1160., 1180., 1400., 920.] {
        for (page, required) in [
            (
                shell::Page::Playlists,
                vec!["playlist-title", "File not found", "Locate file…"],
            ),
            (album_page.clone(), vec!["All", "AC-4", "E-AC-3"]),
            (
                shell::Page::Songs,
                vec!["Codec", "Objects / channels", "Duration"],
            ),
        ] {
            app.shell.page = page;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 620.),
                    )),
                    ..Default::default()
                },
                |ui| draw_window(&mut app, ui),
            );
            output.textures_delta.clear();
            let labels = painted_text(&output);
            let (_, open, clip) = labels
                .iter()
                .find(|(s, ..)| s == &tr::shell_queue_open_list())
                .unwrap();
            assert!(clip.contains_rect(*open));
            assert_eq!(clip.top() > 0., width < 1160.);
            for label in required {
                // Check the actual glyphs on the page, not the copy of the
                // same song title in the queue or an ellipsis.
                let visible = output.shapes.iter().any(|shape| {
                    let egui::Shape::Text(t) = &shape.shape else {
                        return false;
                    };
                    let r = t.visual_bounding_rect();
                    t.galley.job.text == label
                        && !t.galley.elided
                        && shape.clip_rect.expand(0.5).contains_rect(r)
                        && !clip.intersects(r)
                });
                assert!(
                    visible,
                    "{width} {:?}: {label} clipped, {labels:?}",
                    app.shell.page
                );
            }
        }
    }
}

#[test]
fn library_album_tooltip_keeps_the_full_text_with_and_without_search_highlights() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let mut catalog = sample_catalog();
    let album = "Night Signals Original Soundtrack Anniversary Box Disc 2";
    catalog.albums[0].title = catalog::Name::Named(album.into());
    app.library.catalog = Arc::new(catalog);
    app.shell.pages.set_query("signals");
    for (page, time) in [(shell::Page::Songs, 0.), (shell::Page::Search, 5.)] {
        app.shell.open(page);
        ui_frame(&mut app, &ctx, time, vec![]);
        let rows = ui_frame(&mut app, &ctx, time + 0.1, vec![]);
        let pos = rows
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text() == album
                        && t.galley.elided
                        && t.visual_bounding_rect().center().y > 100. =>
                {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("album cell");
        ui_frame(
            &mut app,
            &ctx,
            time + 0.2,
            vec![egui::Event::PointerMoved(pos)],
        );
        ui_frame(&mut app, &ctx, time + 1., vec![]);
        let hovered = ui_frame(&mut app, &ctx, time + 2., vec![]);
        assert!(
            hovered.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == album && !t.galley.elided
            )),
            "{:?}",
            app.shell.page
        );
    }
}

#[test]
fn songs_align_with_transport_and_keep_playback_actions_when_compact() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.library.catalog = Arc::new(sample_catalog());
    app.shell.open(shell::Page::Songs);
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for (w, scale) in [
                (920., 1.),
                (960., 2.),
                (961., 1.25),
                (1024., 1.5),
                (1181., 1.5),
                (1280., 1.),
                (1440., 2.),
            ] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(w, 760.),
                    )),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let mut frame = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
                frame.textures_delta.clear();
                for name in [
                    tr::library_shuffle_play(),
                    tr::library_play_all(),
                    tr::library_column_layout(),
                    tr::library_column_duration(),
                ] {
                    assert!(frame.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text==name && !t.galley.elided && s.clip_rect.expand(1.).contains_rect(t.visual_bounding_rect()))),"{name} {w}");
                }
                let axis = |y: f32| {
                    frame
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            egui::Shape::LineSegment { points: [a, b], .. }
                                if (a.x - b.x).abs() < 0.01 && a.y < y && b.y > y =>
                            {
                                Some(a.x)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                };
                let bottom = axis(677.);
                let headers = axis(75.);
                let right = *bottom
                    .iter()
                    .filter(|x| **x > shell::RAIL_WIDTH + 1.)
                    .max_by(|a, b| a.total_cmp(b))
                    .unwrap();
                assert!(
                    headers.contains(&right),
                    "layout edge at {w}: {right} {headers:?}"
                );
                if w > 1100. {
                    let mid = w.midpoint(shell::RAIL_WIDTH);
                    for x in [mid - 165., mid + 165.] {
                        assert!(
                            bottom.contains(&x) && headers.contains(&x),
                            "{w} {bottom:?} {headers:?}"
                        );
                    }
                }
            }
        });
    }
}

#[test]
fn songs_filter_versions_and_reverse_the_title_order() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.library.catalog = Arc::new(sample_catalog());
    app.shell.open(shell::Page::Songs);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let mut time = 0.2;
    for name in ["E-AC-3", "Title", "Title ▲"] {
        let frame = ui_frame(&mut app, &ctx, time, vec![]);
        let pos = visible_label(&frame, name).center();
        click_widget(&mut app, &ctx, pos, time + 0.1);
        let frame = ui_frame(&mut app, &ctx, time + 0.25, vec![]);
        assert!(
            !painted_text(&frame)
                .iter()
                .any(|(text, ..)| text == "Winter Alice")
        );
        assert_eq!(
            painted_text(&frame)
                .iter()
                .filter(|(s, ..)| s == "E-AC-3 JOC")
                .count(),
            2
        );
        if name != "E-AC-3" {
            assert_eq!(
                visible_label(&frame, "电波 (Dolby Atmos)").top()
                    < visible_label(&frame, "長夜 (Dolby Atmos)").top(),
                name == "Title"
            );
        }
        time += 0.5;
    }
}

#[test]
fn artist_album_strip_selects_just_the_guests_tracks_on_a_compilation() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.library.catalog = Arc::new(sample_catalog());
    app.shell.open(shell::Page::Artists);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let guest = visible_label(&frame, "Singer 1").center();
    click_widget(&mut app, &ctx, guest, 0.2);
    let after = ui_frame(&mut app, &ctx, 0.5, vec![]);
    let strip = visible_label(&after, "eclipse III");
    assert!(strip.bottom() < shell::TOP_BAND + 2. * shell::CELL);
    click_widget(&mut app, &ctx, strip.center(), 0.6);
    let selected = ui_frame(&mut app, &ctx, 0.9, vec![]);
    let songs = painted_text(&selected)
        .into_iter()
        .filter(|(s, ..)| s.starts_with("Track "))
        .map(|(s, ..)| s)
        .collect::<Vec<_>>();
    assert_eq!(songs, ["Track 1"]);
    assert!(!painted_text(&selected).iter().any(|(s, ..)| s == "Album"));
    let all = visible_label(&selected, &tr::library_all_works()).center();
    click_widget(&mut app, &ctx, all, 1.);
    visible_label(&ui_frame(&mut app, &ctx, 1.3, vec![]), "Album");
}

#[test]
fn search_matches_the_actual_version_and_respects_its_codec_filter() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.shell.open(shell::Page::Search);
    app.library.catalog = Arc::new(sample_catalog());
    // A previously playing AC-4 edition must not leak into JOC results.
    let song = app
        .library
        .catalog
        .songs
        .iter()
        .find(|s| s.siblings.len() > 1)
        .unwrap();
    let version = song;
    assert_eq!(version.format.codec, MediaCodec::Ac4);
    app.cursor = Some(PlaybackCursor::new(
        PlaylistId(2),
        Entry {
            id: EntryId(50),
            media: version.file.media,
            source: SelectedSource::from_path(version.file.path.clone()).unwrap(),
            info: None,
            error: None,
        },
    ));
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let results = ui_frame(&mut app, &ctx, 0.1, vec![egui::Event::Text("JOC".into())]);
    assert_eq!(
        painted_text(&results)
            .iter()
            .filter(|(s, ..)| s == "E-AC-3 JOC")
            .count(),
        2
    );
    assert!(results.shapes.iter().any(|s| {
        let egui::Shape::Text(t) = &s.shape else {
            return false;
        };
        t.galley.job.sections.iter().any(|part| {
            let range = &part.byte_range;
            part.format.background == crate::theme::ACCENT_SOFT
                && &t.galley.job.text[range.start.0..range.end.0] == "JOC"
        })
    }));
    let format = visible_label(&results, &tr::library_all_codecs());
    click_widget(&mut app, &ctx, format.center(), 0.3);
    let choices = ui_frame(&mut app, &ctx, 0.5, vec![]);
    click_widget(
        &mut app,
        &ctx,
        visible_label(&choices, "AC-4").center(),
        0.6,
    );
    let empty = ui_frame(&mut app, &ctx, 0.8, vec![]);
    visible_label(&empty, &tr::library_clear_search());
    assert!(
        !painted_text(&empty)
            .iter()
            .any(|(s, ..)| s.contains("E-AC-3 JOC"))
    );
    click_widget(
        &mut app,
        &ctx,
        visible_label(&empty, &tr::library_clear_search()).center(),
        0.9,
    );
    let cleared = ui_frame(&mut app, &ctx, 1.1, vec![]);
    visible_label(&cleared, &tr::library_all_codecs());
    visible_label(&cleared, &tr::library_search_empty());
}

#[test]
fn matched_album_opens_in_artist_browser_and_back_preserves_search() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.library.catalog = Arc::new(sample_catalog());
    app.shell.open(shell::Page::Search);
    app.shell.pages.set_query("白鲸电台");
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let results = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let album = visible_label(&results, "长夜电波");
    assert!(album.top() < shell::TOP_BAND + shell::CELL * 2.);
    click_widget(&mut app, &ctx, album.center(), 0.2);
    assert_eq!(app.shell.page, shell::Page::Artist("白鲸电台".into()));
    let details = ui_frame(&mut app, &ctx, 0.4, vec![]);
    visible_label(&details, "Winter Alice");
    app.shell.go_back();
    assert_eq!(app.shell.page, shell::Page::Search);
    visible_label(&ui_frame(&mut app, &ctx, 0.6, vec![]), "长夜电波");
}

#[test]
fn saved_tabs_stay_centred_and_switch_albums_and_artists_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let mut catalog = sample_catalog();
    catalog.songs[0].favourite = true;
    catalog.albums[0].favourite = true;
    catalog.artists[0].favourite = true;
    app.library.catalog = Arc::new(catalog);
    app.shell.open(shell::Page::Favourites);
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let mut time = 0.1;
    for (tab, expected) in [
        ("Albums 1", "List"),
        ("List", "Codecs"),
        ("Artists 1", "All releases"),
        ("Songs 1", "Shuffle play"),
        ("Albums 1", "Codecs"),
    ] {
        let frame = ui_frame(&mut app, &ctx, time, vec![]);
        let centre = visible_label(&frame, "Albums 1").center().x;
        assert!((centre - 632.).abs() < 2., "{centre}");
        click_widget(
            &mut app,
            &ctx,
            visible_label(&frame, tab).center(),
            time + 0.1,
        );
        let after = ui_frame(&mut app, &ctx, time + 0.3, vec![]);
        visible_label(&after, expected);
        assert_eq!(app.shell.page, shell::Page::Favourites);
        time += 0.5;
    }
}

#[test]
fn library_pages_share_layout_and_transport_at_all_supported_widths() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(id, vec![dir.path().join("test-row.ac4")]));
    settle(&mut app, &ctx);
    let mut catalog = sample_catalog();
    catalog.songs[0].favourite = true;
    catalog.artists[0].favourite = true;
    catalog.albums[0].favourite = true;
    app.library.catalog = Arc::new(catalog);
    app.shell.pages.set_query("白鲸电台");
    for lang in crate::i18n::Language::ALL {
        crate::i18n::with_language(lang, || {
            for (width, height, scale) in [
                (920., 620., 1.),
                (960., 680., 1.25),
                (1024., 680., 1.5),
                (1181., 760., 2.),
                (1280., 730., 1.),
                (1440., 730., 2.),
            ] {
                for page in [
                    shell::Page::Songs,
                    shell::Page::Artists,
                    shell::Page::Playlists,
                    shell::Page::Search,
                    shell::Page::Favourites,
                ] {
                    app.shell.open(page.clone());
                    let size =
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
                    let mut input = egui::RawInput {
                        screen_rect: Some(size),
                        ..Default::default()
                    };
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let mut frame = ctx.run_ui(input, |ui| draw_window(&mut app, ui));
                    frame.textures_delta.clear();
                    let bottom = height - shell::BOTTOM_BAND;
                    let coords =
                        crate::app::library_grid::Tracks::new(size.with_min_x(shell::RAIL_WIDTH));
                    for x in [coords.version, coords.layout, coords.duration] {
                        assert!(frame.shapes.iter().any(|s|matches!(&s.shape,
                            egui::Shape::LineSegment{points:[a,b],..} if (a.x-x).abs()<0.1 && (a.x-b.x).abs()<0.1 && a.y<bottom-72. && b.y>bottom-76.)),
                            "{lang:?} {page:?} missing table edge {x} at {width}");
                    }
                    for s in &frame.shapes {
                        let egui::Shape::Text(t) = &s.shape else {
                            continue;
                        };
                        let r = t.visual_bounding_rect();
                        if r.left() < shell::RAIL_WIDTH || !r.is_positive() {
                            continue;
                        }
                        let label = &t.galley.job.text;
                        if (r.center().y < shell::TOP_BAND || r.top() >= bottom)
                            && s.clip_rect.contains(r.center())
                        {
                            assert!(
                                !t.galley.elided && s.clip_rect.expand(1.).contains_rect(r),
                                "{lang:?} {width} {page:?} {label} {r:?} in {:?}",
                                s.clip_rect
                            );
                        }
                    }
                }
            }
        });
    }
}

#[test]
fn album_codec_filter_changes_the_actual_files_and_leaves_other_pages_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let catalog = sample_catalog();
    let album = catalog.albums.iter().find(|a| a.codecs.len() > 1).unwrap();
    app.shell.open(shell::Page::Album(album.key.clone()));
    app.library.catalog = Arc::new(catalog);
    ui_frame(&mut app, &ctx, 0., vec![]);
    let first = ui_frame(&mut app, &ctx, 0.1, vec![]);
    click_widget(
        &mut app,
        &ctx,
        visible_label(&first, "E-AC-3").center(),
        0.2,
    );
    let filtered = ui_frame(&mut app, &ctx, 0.4, vec![]);
    let names = painted_text(&filtered)
        .into_iter()
        .filter_map(|(s, ..)| s.contains(".m4a").then_some(s))
        .collect::<Vec<_>>();
    assert_eq!(names, ["0 atmos.m4a", "1 atmos.m4a"]);
    app.shell.open(shell::Page::Songs);
    let all = ui_frame(&mut app, &ctx, 0.8, vec![]);
    visible_label(&all, "AC-4");
}
