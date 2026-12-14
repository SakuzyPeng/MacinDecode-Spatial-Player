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
    app.activate_demo(true);
    until(&mut app, &ctx, |app| {
        app.decoder.snapshot().metrics().is_some()
    });

    let click_export = |app: &mut PlayerApp, time: f64| {
        let frame = ui_frame(app, &ctx, time, vec![]);
        let (_, bounds, _) = painted_text(&frame)
            .into_iter()
            .find(|(text, rect, clip)| text == "Export Video…" && clip.contains(rect.center()))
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
            .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))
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

    click(&mut config, "Dolby Vision 8.4 · HLG");
    assert!(config.hdr && !config.prores);
    click(&mut config, "1000 nit");
    assert_eq!(config.peak, 1000);
    check_saved(&config);
    click(&mut config, "MOV · ProRes 422");
    assert!(config.prores && config.hdr);
    click(&mut config, "SDR · Rec.709");
    assert!(!config.hdr);
    click(&mut config, "400 nit");
    assert_eq!(config.peak, 1000);
    click(&mut config, "HDR · HLG");
    click(&mut config, "400 nit");
    assert!(config.hdr && config.prores);
    assert_eq!(config.peak, 400);
    check_saved(&config);
    click(&mut config, "MP4 · HEVC Main 10");
    assert!(config.hdr && !config.prores);
}

#[test]
fn export_controls_fit_beside_the_preview_at_supported_window_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open_demo_export(dir.path());
    let window = app.export_window.as_mut().unwrap();
    for (width, height, density, motion) in [
        (900., 620., 2., Motion::Sway),
        (1170., 780., 1., Motion::Orbit),
        (750., 517., 2., Motion::Pan),
        (900., 620., 1., Motion::Static),
    ] {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut config = Config {
            motion,
            ..Config::default()
        };
        let mut seen = HashSet::new();
        for pass in 0..16 {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                time: Some(f64::from(pass) * 0.1),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            if pass > 2 {
                raw.events = vec![
                    egui::Event::PointerMoved(egui::pos2(width - 100., height / 2.)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., -150.),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                    },
                ];
            }
            let mut preview_right = 0.;
            let mut output = ctx.run_ui(raw, |ui| {
                crate::app::export_window::footer_panel().show(ui, |_| {});
                window.settings_panel(ui, &mut config, |_| true, app.camera);
                preview_right = ui.available_rect_before_wrap().right();
            });
            if pass > 0 {
                for (label, bounds, clip) in painted_text(&output) {
                    if clip.y_range().contains(bounds.center().y) {
                        let left = preview_right.max(clip.left());
                        assert!(
                            bounds.left() >= left - 1. && bounds.right() <= clip.right() + 1.,
                            "{label:?} occupies {bounds:?}, sidebar visible from {left} to {} at {width} × {height}",
                            clip.right()
                        );
                        seen.insert(label);
                    }
                }
            }
            output.textures_delta.clear();
        }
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
            "VIDEO FORMAT, COLOR & ENCODER",
            "Browse…",
        ] {
            assert!(seen.contains(label), "could not scroll to {label}");
        }
    }
}
