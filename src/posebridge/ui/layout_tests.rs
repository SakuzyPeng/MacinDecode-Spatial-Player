//! Headless layout checks: no native window, device access or screenshots.
use super::*;

pub(super) fn assert_text_fits(output: &egui::FullOutput) {
    for item in &output.shapes {
        if let egui::Shape::Text(text) = &item.shape {
            let bounds = text.visual_bounding_rect();
            assert!(
                !text.galley.elided && item.clip_rect.expand(1.).contains_rect(bounds),
                "clipped {} {bounds:?} in {:?}",
                text.galley.job.text,
                item.clip_rect
            );
        }
    }
}

/// The places the head page leaves to the sensor.
pub(super) fn console(ui: &mut egui::Ui) -> HeadConsole {
    let [_, _, _, sensor] = form::cells(ui);
    let (preview, rows) = form::beside(ui, 4, form::Beside::Left(232.));
    HeadConsole {
        sensor,
        rows,
        preview,
    }
}

fn text_rect(output: &egui::FullOutput, label: &str) -> Option<egui::Rect> {
    output.shapes.iter().find_map(|shape| {
        if let egui::Shape::Text(text) = &shape.shape
            && text.galley.job.text == label
        {
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            shape.clip_rect.contains(rect.center()).then_some(rect)
        } else {
            None
        }
    })
}

#[test]
fn prepared_stream_waits_for_its_apply_even_if_readback_was_already_drawn() {
    use crate::posebridge::{Input, configuration::Progress};
    let mut prefs = Preferences {
        device: Device {
            transport: Transport::Usb,
            id: "test-port".into(),
            input: Input::RegisterQuaternion,
            ..Device::default()
        },
        ..Preferences::default()
    };
    let mut panel = Panel {
        settings_device: Some((Transport::Usb, "test-port".into())),
        prepare_stream: true,
        prepare_request: Some(42),
        ..Panel::default()
    };
    let mut snapshot = pb::Controller::new().unwrap().snapshot();
    snapshot.descriptor.device = pb::DeviceObservation {
        valid: true,
        observed_unix_ms: Some(123),
        rate_register: Some(7),
        output_register: Some(0xa4),
        algorithm: Some(pb::AlgorithmMode::NineAxis),
        ..pb::DeviceObservation::default()
    };
    let mut view = View {
        request: 42,
        device: Some(prefs.device.clone()),
        snapshot: Some(snapshot),
        apply: Some(Progress {
            target: Settings::default(),
            verified: vec![],
            step: "Verifying",
            complete: false,
            error: None,
        }),
        ..View::default()
    };
    panel.sync_settings(&mut prefs, &view);
    assert_eq!(prefs.device.input, Input::RegisterQuaternion);
    view.apply.as_mut().unwrap().complete = true;
    panel.sync_settings(&mut prefs, &view);
    assert_eq!(prefs.device.input, Input::Automatic);
    prefs.device.input = Input::RegisterQuaternion;
    panel.prepare_stream = true;
    panel.prepare_request = None;
    panel.sync_settings(&mut prefs, &view);
    assert_eq!(prefs.device.input, Input::RegisterQuaternion);
}

#[test]
fn device_actions_and_sensor_controls_share_columns() {
    // The smallest window, and from the narrowest one with two halves up.
    for (width, height) in [
        (636., 1100.),
        (740., 1100.),
        (850., 900.),
        (896., 900.),
        (1120., 900.),
    ] {
        for lang in crate::i18n::Language::ALL {
            crate::i18n::with_language(lang, || check_device_tab(width, height));
        }
    }
}

fn check_device_tab(width: f32, height: f32) {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let service = Service::new();
    let mut prefs = Preferences {
        device: Device {
            transport: Transport::Usb,
            id: "test-port".into(),
            name: "Test sensor".into(),
            mounting: [-2, 1, 3],
            ..Default::default()
        },
        ..Default::default()
    };
    let mut panel = Panel {
        tab: Tab::Device,
        settings_device: Some((Transport::Usb, "test-port".into())),
        baseline: Some(Settings::default()),
        draft: Settings {
            six_axis: true,
            ..Settings::default()
        },
        ..Default::default()
    };
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        },
        |ui| {
            let console = console(ui);
            panel.draw_inline(
                ui,
                &mut prefs,
                &HeadSnapshot::default(),
                &service,
                Some(console),
            );
        },
    );
    output.textures_delta.clear();
    assert_text_fits(&output);
    let find = |label: String| text_rect(&output, &label).unwrap_or_else(|| panic!("{label}"));
    // Connecting and applying are the last button of their rows, so they
    // stand one under the other.
    let connect = find(tr::pb_connect());
    let apply = find(tr::pb_apply_changes());
    assert!((connect.center().x - apply.center().x).abs() < 1.);
    // The names of the left half start where the page's do, and those of the
    // right half where it does.
    let half = if form::paired(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(width, height),
    )) {
        (width / 2.).round()
    } else {
        0.
    };
    for (name, left) in [
        (tr::pb_connection(), 0.),
        (tr::pb_mounting(), half),
        (tr::pb_sample_rate(), 0.),
        (tr::pb_output_format(), half),
        (tr::pb_enhanced_data(), half),
        (
            tr::pb_smoothing_short(),
            if half > 0. { half } else { 232. },
        ),
    ] {
        let at = find(name.clone()).left();
        assert!((at - left - form::INSET).abs() < 1., "{name} at {at}");
    }
    assert_eq!(service.view().request, 0);
}
