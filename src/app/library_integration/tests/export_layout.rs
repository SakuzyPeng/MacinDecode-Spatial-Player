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

#[test]
fn unavailable_export_formats_stay_off_and_show_a_hint_on_hover() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open_demo_export(dir.path());
    let window = app.export_window.as_mut().unwrap();
    let mut config = Config::default();
    assert!(!config.prores && !config.hdr);
    config.prores = true;
    config.hdr = true;
    config.validate();
    assert!(!config.prores && !config.hdr);

    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut time = 0.;
    let mut frame = |events| {
        time += 1.;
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
            window.settings_panel(ui, &mut config, |_| true, app.camera);
        });
        output.textures_delta.clear();
        painted_text(&output)
    };
    let idle = frame(vec![]);
    for label in ["MOV · ProRes 422", "Dolby Vision 8.4 · HLG"] {
        let (_, rect, _) = idle.iter().find(|(text, ..)| text == label).unwrap();
        frame(vec![egui::Event::PointerMoved(rect.center())]);
        frame(vec![]); // Let egui measure the tooltip before it paints it.
        assert!(
            frame(vec![]).iter().any(|(s, ..)| s == "Coming soon"),
            "{label}"
        );
    }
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
                egui::Panel::bottom("export-actions")
                    .exact_size(102.)
                    .show(ui, |_| {});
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
