use super::*;
use crate::app::head_puck::Command;
use crate::backend::SpatialBackendKind;
use crate::head_tracking::{HeadSource, HeadStatus};

fn configure(
    app: &mut PlayerApp,
    context: &egui::Context,
    mode: SpatialBackendKind,
    source: HeadSource,
) {
    let mut settings = app.output.settings().clone();
    settings.mode = mode;
    settings.null_output = true;
    settings.head_source = source;
    app.change_output_settings(settings, context);
}

#[test]
fn stage_device_head_and_loudness_menus_align_and_apply_the_selected_values() {
    use crate::backend::OutputDeviceSelection;
    use crate::preferences::LevelingMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    ctx.enable_accesskit();
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.shell.enter_stage();
    configure(
        &mut app,
        &ctx,
        SpatialBackendKind::SafBinaural,
        HeadSource::Manual,
    );
    app.preferences.volume_leveling = LevelingMode::Wait;
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let positions = [
        tr::device_system_default(),
        HeadSource::Manual.tag(),
        tr::leveling_wait(),
    ]
    .map(|label| {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label && !t.galley.elided => {
                    Some(t.pos.x)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    });
    assert!(positions.iter().all(|x| (x - positions[0]).abs() < 0.1));
    let head = visible_label(&frame, &HeadSource::Manual.tag()).center();
    click_widget(&mut app, &ctx, head, 0.3);
    let menu = ui_frame(&mut app, &ctx, 0.4, vec![]);
    // Until the tracker publishes its first manual pose the status cell can
    // also say "Fixed orientation". Click the menu control by its accessible name.
    let fixed = named(&menu, &HeadSource::Off.name());
    click_widget(&mut app, &ctx, fixed, 0.5);
    assert_eq!(app.output.settings().head_source, HeadSource::Off);
    assert_eq!(app.preferences.volume_leveling, LevelingMode::Wait);

    let mut settings = app.output.settings().clone();
    settings.stereo_device = OutputDeviceSelection::EndpointId("missing".into());
    app.output.install_settings(settings);
    let _ = ui_frame(&mut app, &ctx, 0.7, vec![]);
    click_widget(
        &mut app,
        &ctx,
        visible_label(&frame, &tr::device_system_default()).center(),
        0.8,
    );
    let menu = ui_frame(&mut app, &ctx, 0.9, vec![]);
    let default = named(&menu, &tr::device_system_default());
    click_widget(&mut app, &ctx, default, 1.1);
    assert_eq!(
        app.output.settings().stereo_device,
        OutputDeviceSelection::SystemDefault
    );
    assert_eq!(app.output.settings().head_source, HeadSource::Off);
}

#[test]
fn system_spatial_keeps_stage_device_and_orientation_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    app.shell.enter_stage();
    configure(
        &mut app,
        &ctx,
        SpatialBackendKind::SystemSpatial,
        HeadSource::Manual,
    );
    let _ = ui_frame(&mut app, &ctx, 0., vec![]);
    let frame = ui_frame(&mut app, &ctx, 0.1, vec![]);
    for (time, label) in [
        (0.4, tr::device_system_default()),
        (0.9, HeadSource::Manual.tag()),
    ] {
        click_widget(&mut app, &ctx, visible_label(&frame, &label).center(), time);
        assert!(!egui::Popup::is_any_open(&ctx));
    }
}

#[test]
fn scene_recenter_button_follows_the_resolved_output_mode() {
    for mode in SpatialBackendKind::ALL {
        if mode.supported() {
            check_scene_recenter(mode);
        }
    }
}

fn check_scene_recenter(mode: SpatialBackendKind) {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    app.scene_renderer_ready = true;
    app.shell.enter_stage();
    let center = |frame: &egui::FullOutput, label: &str| {
        painted_text(frame)
            .into_iter()
            .find(|(text, rect, clip)| text == label && clip.contains(rect.center()))
            .map(|(_, rect, _)| rect.center())
    };
    configure(&mut app, &context, mode, HeadSource::Manual);
    let initial = ui_frame(&mut app, &context, 0.0, vec![]);
    if mode.resolved() == SpatialBackendKind::SystemSpatial {
        assert!(center(&initial, "Recenter").is_none(), "{mode:?}");
        return;
    }

    app.apply_head_command(Command::Turn([45., 0., 0.]), &context);
    until(&mut app, &context, |a| {
        a.output.head_snapshot().pose.euler()[0] > 44.
    });
    let frame = ui_frame(&mut app, &context, 0.1, vec![]);
    let button =
        center(&frame, "Recenter").unwrap_or_else(|| panic!("missing Recenter in {mode:?}"));
    let counter = ["Head locked", "Head"].map(|name| center(&frame, name));
    assert!(button.x > counter.into_iter().flatten().next().unwrap().x);
    assert!(button.y < shell::TOP_BAND);
    click_widget(&mut app, &context, button, 0.2);
    until(&mut app, &context, |a| {
        a.output.head_snapshot().pose.euler()[0].abs() < 0.01
    });
    assert!(
        app.preferences
            .manual_head
            .iter()
            .all(|a| a.abs() < f32::EPSILON)
    );
}

#[test]
fn a_temporary_hold_preserves_the_saved_source_and_manual_pose() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    configure(
        &mut app,
        &context,
        SpatialBackendKind::SafBinaural,
        HeadSource::Manual,
    );
    let angles = [45.0, 20.0, -10.0];
    app.apply_head_command(Command::Turn(angles), &context);
    until(&mut app, &context, |app| {
        (app.output.head_snapshot().pose.euler()[0] - angles[0]).abs() < 0.01
    });
    app.apply_head_command(Command::Hold, &context);
    until(&mut app, &context, |app| {
        app.output.head_snapshot().status == HeadStatus::Held
    });
    app.flush_persistence();
    app.library.shutdown();
    drop(app);

    let (mut reopened, context) = open(directory.path());
    settle(&mut reopened, &context);
    assert_eq!(reopened.output.settings().head_source, HeadSource::Manual);
    assert!(
        reopened
            .preferences
            .manual_head
            .into_iter()
            .zip(angles)
            .all(|(actual, expected)| (actual - expected).abs() < f32::EPSILON)
    );
    until(&mut reopened, &context, |app| {
        let head = app.output.head_snapshot();
        head.status == HeadStatus::Manual && (head.pose.euler()[0] - angles[0]).abs() < 0.01
    });
}

#[test]
fn osc_reopens_the_saved_port_without_reusing_the_reference_or_losing_manual_angles() {
    use std::net::{Ipv4Addr, UdpSocket};

    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    configure(
        &mut app,
        &context,
        SpatialBackendKind::SafBinaural,
        HeadSource::Manual,
    );
    app.apply_head_command(Command::Turn([15., 0., 0.]), &context);
    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let target = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap();
    let mut settings = app.output.settings().clone();
    settings.head_source = HeadSource::Osc;
    settings.osc.port = target.port();
    settings.osc.smoothing_ms = 0;
    settings.osc.max_age_ms = 500;
    assert!(!app.output.settings().needs_rebuild(&settings));
    app.change_output_settings(settings, &context);
    let send = |app: &mut PlayerApp, context: &egui::Context| {
        until(app, context, |app| {
            app.output.head_snapshot().status == HeadStatus::OscWaiting
        });
        let mut packet = [0u8; 28];
        packet[..16].copy_from_slice(b"/ypr\0\0\0\0,fff\0\0\0\0");
        packet[16..20].copy_from_slice(&30.0_f32.to_be_bytes());
        sender.send_to(&packet, target).unwrap();
        until(app, context, |app| {
            let head = app.output.head_snapshot();
            head.status == HeadStatus::OscActive && (head.pose.euler()[0] - 30.).abs() < 0.001
        });
    };
    send(&mut app, &context);
    app.apply_head_command(Command::Recenter, &context);
    until(&mut app, &context, |app| {
        app.output.head_snapshot().pose.euler()[0].abs() < 0.001
    });
    app.flush_persistence();
    app.library.shutdown();
    drop(app);

    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    assert_eq!(app.output.settings().head_source, HeadSource::Osc);
    assert_eq!(app.output.settings().osc.port, target.port());
    assert!((app.preferences.manual_head[0] - 15.).abs() < 0.001);
    send(&mut app, &context);
    app.apply_head_command(Command::Source(HeadSource::Manual), &context);
    until(&mut app, &context, |app| {
        app.output.head_snapshot().status == HeadStatus::Manual
    });
    UdpSocket::bind(target).unwrap();
}

#[cfg(posebridge_input)]
#[test]
fn holding_keeps_posebridge_sampling_and_releases_without_reconnecting() {
    use crate::posebridge::service::{Command as SensorCommand, Phase};

    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    configure(
        &mut app,
        &context,
        SpatialBackendKind::SafBinaural,
        HeadSource::PoseBridge,
    );
    app.output
        .posebridge()
        .send(SensorCommand::Simulate { rate: 100 })
        .unwrap();
    until(&mut app, &context, |app| {
        app.output.head_snapshot().status == HeadStatus::BridgeActive
    });
    app.apply_head_command(Command::Hold, &context);
    until(&mut app, &context, |app| {
        app.output.head_snapshot().status == HeadStatus::Held
    });
    let held = app.output.head_snapshot().pose;
    let sample = app
        .output
        .posebridge()
        .sample
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    let request = app.output.posebridge().view().request;
    until(&mut app, &context, |app| {
        app.output
            .posebridge()
            .sample
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|next| next.sequence > sample.sequence + 5)
    });
    assert_eq!(app.output.settings().head_source, HeadSource::PoseBridge);
    assert_eq!(app.output.head_snapshot().pose, held);
    assert_eq!(app.output.posebridge().view().phase, Phase::Tracking);
    app.apply_head_command(Command::Hold, &context);
    until(&mut app, &context, |app| {
        let snapshot = app.output.head_snapshot();
        snapshot.status == HeadStatus::BridgeActive && snapshot.pose != held
    });
    let resumed = app
        .output
        .posebridge()
        .sample
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    assert_eq!(resumed.instance, sample.instance);
    assert_eq!(resumed.session, sample.session);
    assert_eq!(resumed.reference, sample.reference);
    assert_eq!(app.output.posebridge().view().request, request);
}
