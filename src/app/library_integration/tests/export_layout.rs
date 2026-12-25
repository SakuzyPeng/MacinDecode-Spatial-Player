use super::*;
use crate::export::config::{Config, Motion};
use std::collections::HashSet;

#[test]
fn scene_export_button_can_open_close_and_reopen_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.scene_renderer_ready = true;
    app.shell.enter_stage();
    app.activate_demo(true);
    until(&mut app, &ctx, |app| {
        app.decoder.snapshot().metrics().is_some()
    });

    let labels = [tr::scene_export(), tr::scene_export_short()];
    let click_export = |app: &mut PlayerApp, time: f64| {
        let frame = ui_frame(app, &ctx, time, vec![]);
        let (_, bounds, _) = painted_text(&frame)
            .into_iter()
            .find(|(text, rect, clip)| {
                labels.contains(text)
                    && rect.bottom() < shell::TOP_BAND
                    && clip.contains_rect(*rect)
            })
            .expect("visible export button");
        click_widget(app, &ctx, bounds.center(), time + 0.1);
    };
    for (time, open) in [(0.0, true), (0.3, false), (0.6, true)] {
        click_export(&mut app, time);
        assert_eq!(app.export_window.is_some(), open);
    }
    app.activate_demo(false);
    assert!(app.decoder.snapshot().metrics().is_none());
    click_export(&mut app, 0.9);
    assert!(app.export_window.is_none());
}

fn open_demo_export(path: &Path) -> PlayerApp {
    let (mut app, ctx) = open(path);
    settle(&mut app, &ctx);
    app.activate_demo(true);
    until(&mut app, &ctx, |app| {
        app.decoder.snapshot().metrics().is_some()
    });
    app.open_export();
    app
}

/// The sound of a video is binaural whatever the player's own output is, and
/// the picture shows what plays it.
#[test]
fn an_export_shows_the_virtual_speakers_of_its_own_sound() {
    use crate::backend::{BinauralRenderer, ObjectInput, SpatialBackendKind};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    app.activate_demo(true);
    until(&mut app, &ctx, |app| {
        app.decoder.snapshot().metrics().is_some()
    });
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.room_objects = ObjectInput::Speakers;
    for (mode, on_stage) in [
        (SpatialBackendKind::SafBinaural, true),
        (SpatialBackendKind::SystemSpatial, true),
        (SpatialBackendKind::SafBinaural, false),
    ] {
        settings.mode = mode;
        app.output.install_settings(settings.clone());
        app.preferences.speakers_on_stage = on_stage;
        app.export_window = None;
        app.open_export();
        let window = app.export_window.as_ref().unwrap();
        assert_eq!(window.shows_speakers(), on_stage, "{mode:?}");
    }
}

#[cfg(feature = "openjoc")]
#[test]
fn opening_on_discrete_channels_keeps_the_export_choice_for_later_objects() {
    use crate::backend::{BinauralRenderer, ObjectInput, SpatialBackendKind};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/48000-6ch.ec3");
    let list = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(list, vec![path]));
    settle(&mut app, &ctx);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    let mut settings = app.output.settings().clone();
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.null_output = true;
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.room_objects = ObjectInput::Speakers;
    settings.room = crate::backend::TEST_ROOM.into();
    app.output.install_settings(settings);
    app.play_browsed_entry(entry);
    app.playback_intent = false;
    until(&mut app, &ctx, |app| app.discrete_bed().is_some());
    assert!(!app.speakers_on_stage());
    app.open_export();
    assert!(app.export_window.as_ref().unwrap().shows_speakers());
}

fn settings_ui(
    app: &mut PlayerApp,
) -> impl FnMut(&mut Config, Option<&str>) -> HashSet<String> + '_ {
    let window = app.export_window.as_mut().unwrap();
    let camera = app.camera;
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut time = 0.;
    let mut frame = move |config: &mut Config, events| {
        time += 0.05;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1170., 1800.),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            window.settings_panel(ui, config, |_| true, camera);
        });
        output.textures_delta.clear();
        painted_text(&output)
    };
    move |config, label| {
        let labels = frame(config, vec![]);
        let Some(label) = label else {
            return labels.into_iter().map(|item| item.0).collect();
        };
        let pos = labels
            .into_iter()
            .find(|(text, rect, clip)| {
                (text == label || text.starts_with(&format!("{label}\n")))
                    && clip.contains(rect.center())
            })
            .unwrap_or_else(|| panic!("missing visible option {label}"))
            .1
            .center();
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(config, vec![egui::Event::PointerMoved(pos), press(true)]);
        frame(config, vec![press(false)])
            .into_iter()
            .map(|item| item.0)
            .collect()
    }
}

#[test]
fn entering_the_lyrics_page_cancels_the_unconfirmed_camera_edit() {
    use crate::lyrics::Mode;
    let dir = tempfile::tempdir().unwrap();
    let mut app = open_demo_export(dir.path());
    let mut controls = settings_ui(&mut app);
    let mut config = Config {
        motion: Motion::Pan,
        ..Config::default()
    };
    let endpoints = config.pan;
    for button in ["Edit start", "Edit end"] {
        controls(&mut config, Some(button));
        assert!(controls(&mut config, None).contains("Use this angle"));
        config.lyrics.mode = Mode::Page;
        assert!(!controls(&mut config, None).contains("CAMERA & MOTION"));
        config.lyrics.mode = Mode::Off;
        let labels = controls(&mut config, None);
        assert!(!labels.contains("Use this angle"));
        assert!(labels.contains(button));
        assert_eq!(config.pan, endpoints);
    }
}

#[test]
fn export_formats_and_hdr_peaks_are_selectable_and_survive_reload() {
    use crate::preferences::{AppPreferences, PreferencesStore};

    let dir = tempfile::tempdir().unwrap();
    let mut app = open_demo_export(dir.path());
    let mut controls = settings_ui(&mut app);
    let mut click = |config: &mut Config, label: &str| controls(config, Some(label));
    let mut config = Config::default();
    assert!(!config.prores && !config.hdr);

    let settings = tempfile::tempdir().unwrap();
    let (mut store, _, _) = PreferencesStore::load(settings.path(), AppPreferences::default());
    let mut check_saved = |config: &Config| {
        store
            .save(&AppPreferences {
                video_export: config.clone(),
                ..AppPreferences::default()
            })
            .unwrap();
        let (_, loaded, warning) =
            PreferencesStore::load(settings.path(), AppPreferences::default());
        assert!(warning.is_none(), "{warning:?}");
        assert_eq!(&loaded.video_export, config);
    };

    click(&mut config, "Color & HDR");
    click(&mut config, "Dolby Vision 8.4 · HLG");
    assert!(config.hdr && !config.prores);
    click(&mut config, "1000 nit");
    assert_eq!(config.peak, 1000);
    check_saved(&config);
    click(&mut config, "Output");
    click(&mut config, "MOV · ProRes 422");
    assert!(config.prores && config.hdr);
    click(&mut config, "Color & HDR");
    let sdr = click(&mut config, "SDR · Rec.709");
    assert!(!config.hdr);
    assert!(!sdr.contains("400 nit") && !sdr.contains("Stage paper"));
    assert_eq!(config.peak, 1000);
    click(&mut config, "HDR · HLG");
    click(&mut config, "400 nit");
    assert!(config.hdr && config.prores);
    assert_eq!(config.peak, 400);
    check_saved(&config);
    click(&mut config, "Output");
    click(&mut config, "MP4 · HEVC Main 10");
    assert!(config.hdr && !config.prores);
}

#[test]
fn export_controls_fit_beside_the_preview_at_supported_window_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open_demo_export(dir.path());
    for (width, height, density, motion) in [
        (900., 620., 2., Motion::Sway),
        (1170., 780., 1., Motion::Orbit),
        (750., 517., 2., Motion::Pan),
        (900., 620., 1., Motion::Static),
    ] {
        app.export_window = None;
        app.open_export();
        let window = app.export_window.as_mut().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut config = Config {
            motion,
            ..Config::default()
        };
        let mut seen = HashSet::new();
        let mut time = 0.;
        let draw = |events| {
            time += 0.25;
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                time: Some(time),
                events,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut preview_right = 0.;
            let mut output = ctx.run_ui(raw, |ui| {
                crate::app::export_window::footer_panel().show(ui, |_| {});
                window.settings_panel(ui, &mut config, |_| true, app.camera);
                preview_right = ui.available_rect_before_wrap().right();
            });
            output.textures_delta.clear();
            let mut visible = Vec::new();
            for (label, bounds, clip) in painted_text(&output) {
                if clip.y_range().contains(bounds.center().y) {
                    let left = preview_right.max(clip.left());
                    assert!(
                        bounds.left() >= left - 1. && bounds.right() <= clip.right() + 1.,
                        "{label:?} occupies {bounds:?}, sidebar visible from {left} to {} at {width} × {height}",
                        clip.right()
                    );
                    seen.insert(label.clone());
                    visible.push((label, bounds.center()));
                }
            }
            visible
        };
        visit_export_tabs(width, height, draw);
        let motion_label = match motion {
            Motion::Sway => "Pitch ±°",
            Motion::Orbit => "Pitch wave °",
            Motion::Pan => "Edit end",
            Motion::Static => "Drag the preview to set the view.",
        };
        for label in [
            motion_label,
            "CAMERA & MOTION",
            "Object IDs",
            "AUDIO TRACK",
            "VIDEO FORMAT",
            "HDR ELEMENT LEVELS",
            "Meter tips",
            "QUICK EXPORT PRESETS",
            "Browse…",
        ] {
            assert!(
                seen.contains(label),
                "could not reach {label} at {width} × {height}: {seen:?}"
            );
        }
    }
}

fn visit_export_tabs(
    width: f32,
    height: f32,
    mut draw: impl FnMut(Vec<egui::Event>) -> Vec<(String, egui::Pos2)>,
) {
    let wheel = |delta| {
        vec![
            egui::Event::PointerMoved(egui::pos2(width - 100., height / 2.)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., delta),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            },
        ]
    };
    let mut visible = draw(vec![]);
    for target in [
        "Scene",
        "Color & HDR",
        "Dolby Vision 8.4 · HLG",
        "Output",
        "Advanced encoder",
    ] {
        if target == "Advanced encoder" {
            for _ in 0..6 {
                visible = draw(wheel(-150.));
            }
        }
        let pos = visible
            .iter()
            .find(|(label, _)| label.starts_with(target))
            .unwrap_or_else(|| panic!("Cannot reach {target} at {width} × {height}: {visible:?}"))
            .1;
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        visible = draw(vec![]);
        if !matches!(target, "Color & HDR" | "Output") {
            for _ in 0..9 {
                visible = draw(wheel(-150.));
            }
        }
        for tab in ["Scene", "Color & HDR", "Output"] {
            assert!(visible.iter().any(|(label, p)| label == tab && p.y < 45.));
        }
    }
}

#[test]
fn export_presets_update_format_and_codec_without_resetting_composition() {
    use crate::export::config::Sound;
    let dir = tempfile::tempdir().unwrap();
    let mut app = open_demo_export(dir.path());
    let mut controls = settings_ui(&mut app);
    let mut c = Config {
        fps: 30,
        motion: Motion::Orbit,
        meters: false,
        lyric_offset: 320,
        ..Config::default()
    };
    let output = controls(&mut c, Some("Output"));
    assert!(!output.contains("Browse…"));
    controls(&mut c, Some("FLAC 24"));
    controls(&mut c, Some("MOV · ProRes 422"));
    assert_eq!(c.mov_audio, Sound::Alac);
    assert_eq!(c.mp4_audio, Sound::Flac);
    for (name, size, peak, mov, codec) in [
        ("Vertical 9:16", [1080, 1920], None, false, Sound::Aac),
        (
            "4K60 Dolby Vision",
            [3840, 2160],
            Some(600),
            false,
            Sound::Alac,
        ),
        (
            "ProRes 422 Master",
            [3840, 2160],
            Some(1000),
            true,
            Sound::Alac,
        ),
        ("Web 1080p60 SDR", [1920, 1080], None, false, Sound::Aac),
    ] {
        controls(&mut c, Some(name));
        assert_eq!(
            (c.size, c.fps, c.hdr.then_some(c.peak), c.prores),
            (size, 60, peak, mov),
            "{name}"
        );
        assert_eq!(if mov { c.mov_audio } else { c.mp4_audio }, codec);
        assert_eq!(
            (c.motion, c.meters, c.lyric_offset),
            (Motion::Orbit, false, 320)
        );
    }
}
