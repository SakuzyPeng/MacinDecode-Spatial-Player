use super::*;

#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn start_demo(app: &mut PlayerApp, context: &egui::Context) {
    activate_demo(app, context);
    until(app, context, |app| app.output.snapshot().is_playing());
}

#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn activate_demo(app: &mut PlayerApp, context: &egui::Context) {
    crate::theme::install(context);
    #[cfg(macinrender_output)]
    {
        let mut settings = app.output.settings().clone();
        settings.null_output = true;
        crate::backend::TEST_SOFA.clone_into(&mut settings.sofa);
        settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
        settings.head_source = crate::head_tracking::HeadSource::Off;
        app.output.install_settings(settings);
    }
    app.activate_demo(true);
}

#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn seek_demo(app: &mut PlayerApp, frame: u64) {
    app.output.pause();
    app.decoder.seek(frame).unwrap();
    app.playback_restore_pending = true;
}

#[test]
#[cfg(macinrender_output)]
fn rejected_endpoint_seek_keeps_presenting_the_current_epoch() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    start_demo(&mut app, &context);
    let epoch = app.decoder.playback_epoch();
    assert!(app.seek_for_endpoint_switch(u64::MAX).is_err());
    assert_eq!(app.decoder.playback_epoch(), epoch);
    assert!(!app.playback_restore_pending);
    let start = app.output.snapshot().playhead_frames();
    until(&mut app, &context, |a| {
        a.output.snapshot().playhead_frames() > start + 4096
    });
    assert!(app.output.snapshot().is_playing());

    app.seek_for_endpoint_switch(start).unwrap();
    assert_ne!(app.decoder.playback_epoch(), epoch);
    assert!(app.playback_restore_pending);
    until(&mut app, &context, |a| {
        a.output.snapshot().is_playing() && !a.playback_restore_pending
    });
}

#[test]
#[cfg(macinrender_output)]
fn endpoint_wait_reuses_an_untouched_queue_but_reseeks_an_interrupted_stream() {
    use crate::app::DeviceResume;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    activate_demo(&mut app, &context);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.sync_decoder(&context);
        if app.decoder.snapshot().phase() == DecodePhase::Ready {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let epoch = app.decoder.playback_epoch();
    app.wait_for_endpoint(0, None);
    assert_eq!(
        app.waiting_for_device.as_ref().unwrap().resume,
        DeviceResume::Queued
    );
    until(&mut app, &context, |a| {
        a.output.snapshot().playhead_frames() > 4096
    });
    assert_eq!(app.decoder.playback_epoch(), epoch);
    assert!(app.waiting_for_device.is_none());

    let presented = app.output.snapshot().playhead_frames();
    app.playback_intent = false;
    app.wait_for_endpoint(0, None);
    let waiting = app.waiting_for_device.as_ref().unwrap();
    assert_eq!(
        (waiting.resume, waiting.frame),
        (DeviceResume::Seek, presented)
    );
    until(&mut app, &context, |a| {
        a.decoder.playback_epoch() != epoch && a.output.snapshot().can_play()
    });
    assert_eq!(
        app.decoder.snapshot().metrics().unwrap().target_frame(),
        presented
    );
    assert!(!app.output.snapshot().is_playing());
}

#[test]
#[cfg(macinrender_output)]
fn waiting_for_an_endpoint_unlocks_the_layout_picker_and_keeps_the_rollback_settings() {
    use crate::backend::{SpatialBackendKind, SpeakerLayout};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    settle(&mut app, &context);
    start_demo(&mut app, &context);
    let previous = app.output.settings().clone();
    app.wait_for_endpoint(0, None);
    let mut candidate = previous.clone();
    candidate.mode = SpatialBackendKind::SystemSpatial;
    candidate.layout = if cfg!(target_os = "windows") {
        SpeakerLayout::EightOneFourFour
    } else {
        SpeakerLayout::NineOneSix
    };
    app.output.install_settings(candidate);
    app.pending_output_change = Some(previous.clone());
    app.shell.page = crate::app::shell::Page::Settings;
    app.settings_section = SettingsSection::Speakers;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let frame = ui_frame(&mut app, &context, 0.1, vec![]);
    click_widget(&mut app, &context, widget(&frame, "7.1.4"), 0.2);
    assert_eq!(app.output.settings().layout, SpeakerLayout::SevenOneFour);
    assert_eq!(app.pending_output_change.as_ref(), Some(&previous));
    until(&mut app, &context, |a| {
        a.output.snapshot().is_playing() && a.pending_output_change.is_none()
    });
    assert_eq!(
        app.output.settings().mode,
        SpatialBackendKind::SystemSpatial
    );
    assert!(app.waiting_for_device.is_none());
}

#[cfg(feature = "decode")]
fn widget(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    painted_text(output)
        .into_iter()
        .find(|(text, _, _)| text == label)
        .unwrap_or_else(|| panic!("missing widget {label}"))
        .1
        .center()
}

#[cfg(feature = "decode")]
#[test]
fn the_demo_tile_starts_the_demo_on_the_stage_and_back_returns_to_albums() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    context.enable_accesskit();
    settle(&mut app, &context);
    app.library.catalog = Arc::new(crate::library::catalog::Catalog::default());
    app.shell.page = crate::app::shell::Page::Albums;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    // An empty library shows the first steps; the demo filter shows the tile.
    let _ = click_widget(&mut app, &context, widget(&output, "Demo"), 0.2);
    let output = ui_frame(&mut app, &context, 0.3, vec![]);
    let _ = click_widget(&mut app, &context, widget(&output, "Built-in demo"), 0.4);
    assert!(app.demo);
    assert_eq!(app.shell.page, crate::app::shell::Page::Stage);
    let output = ui_frame(&mut app, &context, 0.5, vec![]);
    let _ = click_widget(&mut app, &context, named(&output, "Back to library"), 0.6);
    assert_eq!(app.shell.page, crate::app::shell::Page::Albums);
    assert!(app.demo, "leaving the stage does not stop playback");
}

#[test]
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn demo_repeats_across_multiple_epochs_without_a_playlist_item() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    start_demo(&mut app, &context);
    assert_eq!(app.effective_playback_mode(), PlaybackMode::RepeatOne);
    let request = app.decoder.request_id();
    let duration = app
        .decoder
        .snapshot()
        .metrics()
        .unwrap()
        .duration_frames()
        .unwrap();
    for _ in 0..2 {
        seek_demo(&mut app, duration - 480);
        let epoch = app.decoder.playback_epoch();
        until(&mut app, &context, |app| {
            app.decoder.playback_epoch() > epoch && app.output.snapshot().is_playing()
        });
        assert_eq!(app.decoder.request_id(), request);
        assert_eq!(app.decoder.snapshot().metrics().unwrap().target_frame(), 0);
        assert!(app.demo && app.cursor.is_none());
    }
}

#[test]
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn demo_mode_widget_is_independent_and_play_once_can_replay() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    let list = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Mode(list, PlaybackMode::Shuffle));
    settle(&mut app, &context);
    start_demo(&mut app, &context);

    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    // Repeat one is pressed; pressing it again plays the demo once.
    let _ = click_widget(&mut app, &context, named(&output, "Repeat one"), 1.0);
    assert_eq!(app.effective_playback_mode(), PlaybackMode::Sequential);
    assert_eq!(
        app.library
            .summaries
            .iter()
            .find(|p| p.id == list)
            .unwrap()
            .mode,
        PlaybackMode::Shuffle
    );

    let duration = app
        .decoder
        .snapshot()
        .metrics()
        .unwrap()
        .duration_frames()
        .unwrap();
    seek_demo(&mut app, duration);
    let ended_epoch = app.decoder.playback_epoch();
    until(&mut app, &context, |app| {
        app.output.snapshot().phase() == crate::backend::OutputPhase::Ended && !app.playback_intent
    });
    assert_ne!(app.decoder.snapshot().phase(), DecodePhase::Failed);
    let output = ui_frame(&mut app, &context, 2.0, vec![]);
    let _ = click_widget(&mut app, &context, named(&output, "Play"), 2.2);
    until(&mut app, &context, |app| app.output.snapshot().is_playing());
    assert_eq!(app.decoder.playback_epoch(), ended_epoch + 1);
    assert_eq!(app.decoder.snapshot().metrics().unwrap().target_frame(), 0);

    let old_request = app.decoder.request_id();
    app.retry_playback();
    until(&mut app, &context, |app| app.output.snapshot().is_playing());
    assert!(app.decoder.request_id() > old_request);
    assert!(app.demo && app.cursor.is_none());
}

#[test]
fn parked_file_tracks_library_edits_during_demo() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    let list = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(list, vec![dir.path().join("file.ac4")]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(entry);
    settle(&mut app, &context);
    app.checkpoint.frame = 480_000;
    app.checkpoint.sample_rate = 48_000;
    app.activate_demo(true);
    app.playback_intent = false;
    app.library
        .mutate(Mutation::Create("Browse during demo".into()));
    settle(&mut app, &context);
    let other = app.library.desired_browse.unwrap();
    app.switch_playlist(list);
    app.switch_playlist(other);
    settle(&mut app, &context);
    assert_eq!(app.library.desired_playing, Some(list));
    app.library.mutate(Mutation::Delete(list));
    settle(&mut app, &context);
    app.flush_persistence();
    assert_eq!(app.checkpoint.cursor.as_ref().unwrap().playlist, None);
    assert_eq!(app.checkpoint.frame, 480_000);
    app.shell.enter_stage();
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let frame = ui_frame(&mut app, &context, 0.1, vec![]);
    let stop = painted_text(&frame)
        .into_iter()
        .find(|(text, _, _)| text == "Stop demo")
        .unwrap()
        .1
        .center();
    click_widget(&mut app, &context, stop, 0.3);
    assert!(!app.demo && !app.playback_intent);
    assert_eq!(app.cursor.as_ref().unwrap().entry.id, entry);
    assert_eq!(app.cursor.as_ref().unwrap().playlist, None);
    assert_eq!(app.resume.as_ref().unwrap().frame, 480_000);
    assert_eq!(app.library.desired_browse, Some(other));
}

#[test]
fn demo_explicit_file_play_replaces_demo() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    let list = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(list, vec![dir.path().join("file.ac4")]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.activate_demo(true);
    app.play_browsed_entry(entry);
    assert!(
        matches!(app.playback_source(), Some(PlaybackSource::Media(_))),
        "explicit file playback still resolves to Demo (demo={})",
        app.demo
    );
}

#[test]
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn demo_pause_widget_pauses_without_a_library_item() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    crate::theme::install(&context);
    context.enable_accesskit();
    settle(&mut app, &context);
    start_demo(&mut app, &context);
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let output = ui_frame(&mut app, &context, 0.1, vec![]);
    let _ = click_widget(&mut app, &context, named(&output, "Pause"), 1.0);
    assert!(
        !app.playback_intent,
        "clicking the visible pause button left playback running"
    );
    until(&mut app, &context, |app| {
        app.output.snapshot().phase() == crate::backend::OutputPhase::Paused
    });
    let paused_at = app.output.snapshot().playhead_frames();
    let output = ui_frame(&mut app, &context, 1.5, vec![]);
    let _ = click_widget(&mut app, &context, named(&output, "Play"), 1.7);
    until(&mut app, &context, |app| app.output.snapshot().is_playing());
    assert!(app.output.snapshot().playhead_frames() >= paused_at);
}

#[test]
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn playback_bar_thumbnail_follows_the_output_even_when_the_mirror_holds_a_frame() {
    use crate::backend::OutputPhase;

    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    start_demo(&mut app, &ctx);
    app.scene_renderer_ready = true;
    app.demo_playback_mode = PlaybackMode::Sequential;
    until(&mut app, &ctx, |app| {
        app.output
            .scene_view()
            .read(app.decoder.playback_key())
            .is_some()
    });

    let callbacks = |app: &mut PlayerApp| {
        let frame = app.output.scene_view().read(app.decoder.playback_key());
        assert!(
            frame.is_some(),
            "the last presented frame is still available"
        );
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.draw_playback_bar(ui, frame.as_ref());
        });
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter(|s| matches!(s.shape, egui::Shape::Callback(_)))
            .count()
    };
    assert_eq!(callbacks(&mut app), 1);
    app.playback_intent = false;
    app.output.pause();
    until(&mut app, &ctx, |app| {
        app.output.snapshot().phase() == OutputPhase::Paused
    });
    assert_eq!(callbacks(&mut app), 0);

    let duration = app
        .decoder
        .snapshot()
        .metrics()
        .unwrap()
        .duration_frames()
        .unwrap();
    app.playback_intent = true;
    seek_demo(&mut app, duration - 12_000);
    until(&mut app, &ctx, |app| {
        app.output.snapshot().phase() == OutputPhase::Ended
    });
    assert!(app.demo);
    assert_eq!(callbacks(&mut app), 0);
}

#[test]
fn demo_stop_preserves_saved_file_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    let list = app.library.desired_browse.unwrap();
    app.library
        .mutate(Mutation::Add(list, vec![dir.path().join("file.ac4")]));
    settle(&mut app, &context);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(entry);
    app.checkpoint.frame = 480_000;
    app.checkpoint.sample_rate = 48_000;
    app.activate_demo(true);
    assert_eq!(
        app.checkpoint.cursor.as_ref().map(|c| c.entry.id),
        Some(entry)
    );
    assert_eq!(app.checkpoint.frame, 480_000);
    app.activate_demo(false);
    assert!(!app.playback_intent);
    assert_eq!(app.resume.as_ref().unwrap().frame, 480_000);
    app.flush_persistence();
    app.library.shutdown();
    drop(app);
    let (mut restored, context) = open(dir.path());
    settle(&mut restored, &context);
    assert_eq!(
        restored.cursor.as_ref().map(|c| c.entry.id),
        Some(entry),
        "stopping the demo erased the saved file cursor"
    );
    assert_eq!(restored.checkpoint.frame, 480_000);
}

#[cfg(macinrender_output)]
#[test]
fn a_saved_room_restores_and_plays_the_builtin_balanced_room_in_light() {
    use crate::backend::{BinauralRenderer, RoomQuality, SpatialBackendKind};

    let directory = tempfile::tempdir().unwrap();
    let saved = serde_json::json!({"version": 2, "preferences": {"output": {
        "mode": "SafBinaural",
        "binaural_renderer": "room",
        "room_scale": "fixed",
        "room_metres_per_unit": 2.5
    }}});
    std::fs::write(directory.path().join("settings.json"), saved.to_string()).unwrap();
    let (mut app, context) = open(directory.path());
    settle(&mut app, &context);
    let settings = app.output.settings();
    assert_eq!(settings.mode, SpatialBackendKind::SafBinaural);
    assert_eq!(settings.binaural_renderer, BinauralRenderer::Room);
    assert_eq!(settings.room_quality, RoomQuality::Light);
    assert!(settings.room.is_empty() && settings.room_hrir.is_empty());
    assert_eq!(settings.room_fixed_scale(), Some(2.5));
    activate_demo(&mut app, &context);
    // Preparing the full built-in SADIE HRIR and room can exceed the normal
    // UI deadline on a shared runner with an unoptimized renderer.
    until_with_timeout(&mut app, &context, Duration::from_secs(120), |app| {
        let status = app.output.snapshot();
        assert!(status.error().is_none(), "{status:?}");
        status.is_playing()
    });
    let room = app.output.initial_room().unwrap();
    assert_eq!(room.id, "reference-7x6x3.2-v1-audition-48000");
    assert!(app.room_view().is_some());
}

#[cfg(macinrender_output)]
#[test]
fn a_missing_room_hrir_can_be_reset_during_saf_playback() {
    use crate::backend::BinauralRenderer;

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.room = Path::new(env!("MACINRENDER_CORE_SOURCE"))
        .join("tests/fixtures/room/synthetic/room.json")
        .to_str()
        .unwrap()
        .into();
    settings.room_hrir = dir.path().join("missing.sofa").to_str().unwrap().into();
    app.output.install_settings(settings);
    start_demo(&mut app, &context);
    until(&mut app, &context, |a| {
        a.output.snapshot().playhead_frames() > 0
    });
    let mut room = app.output.settings().clone();
    room.binaural_renderer = BinauralRenderer::Room;
    app.change_output_settings(room, &context);
    until(&mut app, &context, |a| a.audio_settings_error.is_some());

    app.shell.page = crate::app::shell::Page::Settings;
    app.settings_section = SettingsSection::Room;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let page = ui_frame(&mut app, &context, 0.1, vec![]);
    let _ = click_widget(&mut app, &context, widget(&page, "Room default"), 0.6);
    assert!(app.output.settings().room_hrir.is_empty());
    assert_eq!(
        app.output.settings().binaural_renderer,
        BinauralRenderer::SafHrtf
    );
    assert!(app.output.snapshot().is_playing());

    let mut room = app.output.settings().clone();
    room.binaural_renderer = BinauralRenderer::Room;
    app.change_output_settings(room, &context);
    until(&mut app, &context, |a| {
        a.output.settings().room_selected() && a.output.snapshot().is_playing()
    });
}

#[cfg(macinrender_output)]
#[test]
fn room_field_controls_apply_and_reset_on_the_running_demo() {
    use crate::backend::{BinauralRenderer, RoomLevels};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, context) = open(dir.path());
    context.enable_accesskit();
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.room = Path::new(env!("MACINRENDER_CORE_SOURCE"))
        .join("tests/fixtures/room/synthetic/room.json")
        .to_str()
        .unwrap()
        .into();
    app.output.install_settings(settings);
    start_demo(&mut app, &context);
    until(&mut app, &context, |a| {
        a.output.snapshot().playhead_frames() > 0
    });
    let epoch = app.decoder.playback_epoch();
    app.shell.page = crate::app::shell::Page::Settings;
    app.settings_section = SettingsSection::Room;
    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let first = ui_frame(&mut app, &context, 0.2, vec![]);
    let (_, title, _) = painted_text(&first)
        .into_iter()
        .find(|(name, ..)| name == "Room package")
        .unwrap();
    let pointer = title.center();
    let page_clip = egui::Rect::from_min_max(
        egui::pos2(
            crate::app::settings_window::SIDEBAR_WIDTH,
            crate::app::shell::TOP_BAND,
        ),
        app.shell.settings_size.to_pos2(),
    );
    let mut time = 0.3;
    let mut press = |app: &mut PlayerApp, label: &str| {
        for _ in 0..10 {
            let page = ui_frame(app, &context, time, vec![]);
            time += 0.15;
            let text = painted_text(&page);
            let visible = text
                .iter()
                .find(|(name, rect, clip)| name == label && clip.contains(rect.center()))
                .map(|(_, rect, _)| rect.center());
            let position = visible.or_else(|| {
                let nodes = &page.platform_output.accesskit_update.as_ref()?.nodes;
                let (_, node) = nodes.iter().find(|(_, node)| node.label() == Some(label))?;
                let b = node.bounds()?;
                #[allow(clippy::cast_possible_truncation)]
                let pos = egui::pos2(
                    f64::midpoint(b.x0, b.x1) as f32,
                    f64::midpoint(b.y0, b.y1) as f32,
                );
                page_clip.contains(pos).then_some(pos)
            });
            if let Some(pos) = position {
                let _ = click_widget(app, &context, pos, time);
                time += 0.15;
                return;
            }
            let scroll = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -65.),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            };
            let _ = ui_frame(
                app,
                &context,
                time,
                vec![egui::Event::PointerMoved(pointer), scroll],
            );
            time += 0.2;
        }
        panic!("Room control is unreachable: {label}");
    };
    press(&mut app, "Early field");
    press(&mut app, "Late field");
    assert_eq!(app.output.settings().room_levels, RoomLevels::default());
    press(&mut app, "Apply levels");
    assert!(app.output.room_switch_pending());
    until(&mut app, &context, |a| !a.output.settings_pending());
    let applied = app.output.settings().room_levels.clone();
    assert!(
        applied.early.muted && applied.late.muted,
        "{:?}",
        app.audio_settings_error
    );
    press(&mut app, "Reset levels");
    until(&mut app, &context, |a| !a.output.settings_pending());
    assert_eq!(app.output.settings().room_levels, RoomLevels::default());
    assert_eq!(app.decoder.playback_epoch(), epoch);
    assert!(app.output.snapshot().is_playing());
}

#[cfg(macinrender_output)]
#[test]
fn room_is_selectable_and_uses_the_builtin_without_a_picker() {
    let disabled = |frame: &egui::FullOutput, label: &str| {
        frame
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .unwrap_or_else(|| panic!("missing control {label}"))
            .1
            .is_disabled()
    };
    let directory = tempfile::tempdir().unwrap();
    let (mut app, context) = open(directory.path());
    context.enable_accesskit();
    crate::theme::install(&context);
    settle(&mut app, &context);
    let mut settings = app.output.settings().clone();
    settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
    app.output.install_settings(settings);
    app.settings_section = SettingsSection::Room;
    app.shell.page = crate::app::shell::Page::Settings;

    let _ = ui_frame(&mut app, &context, 0.0, vec![]);
    let page = ui_frame(&mut app, &context, 0.1, vec![]);
    assert!(!disabled(&page, "Switch to Room Renderer"));
    let _ = click_widget(
        &mut app,
        &context,
        widget(&page, "Switch to Room Renderer"),
        0.5,
    );
    let page = ui_frame(&mut app, &context, 0.7, vec![]);
    assert!(app.room_picker.is_none());
    assert!(app.output.settings().room_selected());
    assert!(app.output.settings().room.is_empty());
    assert!(app.room_view().is_some());
    assert!(
        painted_text(&page)
            .iter()
            .any(|(text, _, _)| text == "Built-in SADIE II D1")
    );

    app.settings_section = SettingsSection::Visual;
    let _ = ui_frame(&mut app, &context, 1.1, vec![]);
    let visual = ui_frame(&mut app, &context, 1.3, vec![]);
    assert!(!disabled(&visual, "Draw the modelled room"));
}

#[cfg(macinrender_output)]
#[test]
fn demo_preflight_and_metadata_compatibility_use_the_selected_renderer() {
    use crate::backend::{SpatialBackendKind, SpeakerLayout, SpeakerRenderer};
    use crate::decoder::demo::{score, stage};

    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.mode = SpatialBackendKind::SystemSpatial;
    settings.speaker_renderer = SpeakerRenderer::TripleBalance;
    settings.layout = SpeakerLayout::TwentyTwoTwo;
    assert!(
        settings
            .demo_incompatibility()
            .unwrap()
            .contains("head-locked")
    );
    settings.layout = SpeakerLayout::SevenOneFour;
    app.output.install_settings(settings.clone());
    app.activate_demo(true);
    let request = app.decoder.request_id();
    for _ in 0..3 {
        app.tick(&ctx, true);
        assert!(
            app.status
                .text
                .get()
                .contains("object 4 at frame 0 has z=-0.35")
        );
        assert_eq!(app.decoder.request_id(), request);
        assert!(app.decoder.snapshot().metrics().is_none());
    }

    app.shell.page = crate::app::shell::Page::Settings;
    app.settings_section = SettingsSection::Speakers;
    let _ = ui_frame(&mut app, &ctx, 0.0, vec![]);
    let page = ui_frame(&mut app, &ctx, 0.1, vec![]);
    let control = widget(&page, "Metadata compatibility");
    click_widget(&mut app, &ctx, control, 0.3);
    assert!(app.output.settings().triple_balance_metadata_compatibility);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() > 4800
    });
    assert_eq!(
        app.output.settings().speaker_renderer,
        SpeakerRenderer::TripleBalance
    );
    let reference = score::PHASES
        .iter()
        .find(|p| p.name() == "reference")
        .unwrap();
    let sample = u64::try_from(stage::frame_of(u64::from(reference.span().0), 48_000)).unwrap();
    seek_demo(&mut app, sample);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() > sample + 48_000
    });
    let position = app.output.snapshot().playhead_frames();
    settings.triple_balance_metadata_compatibility = false;
    app.change_output_settings(settings.clone(), &ctx);
    app.tick(&ctx, true);
    assert!(app.demo && app.status.text.get().contains("Demo incompatible"));
    settings.triple_balance_metadata_compatibility = true;
    app.change_output_settings(settings, &ctx);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() > position + 1024
    });
}

#[cfg(macinrender_output)]
#[test]
fn switching_room_rates_rebuilds_at_the_presented_source_position() {
    use crate::backend::BinauralRenderer;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.room = crate::backend::TEST_ROOM.into();
    app.output.install_settings(settings);
    start_demo(&mut app, &ctx);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().playhead_frames() > 4096
    });
    let before = app.output.snapshot().playhead_frames();
    let epoch = app.decoder.playback_epoch();
    let mut next = app.output.settings().clone();
    next.room = Path::new(env!("MACINRENDER_CORE_SOURCE"))
        .join("tests/fixtures/room/synthetic-96k/room.json")
        .to_str()
        .unwrap()
        .into();
    app.room_geometry = Some((
        next.room.clone(),
        crate::room_package::RoomGeometry::read(Path::new(&next.room)),
    ));
    app.change_output_settings(next, &ctx);
    until(&mut app, &ctx, |a| {
        assert!(
            a.audio_settings_error.is_none(),
            "{:?}",
            a.audio_settings_error
        );
        a.output
            .initial_room()
            .is_some_and(|r| r.sample_rate == 96_000)
            && a.output.snapshot().is_playing()
            && a.output.snapshot().playhead_frames() > before
    });
    assert!(app.decoder.playback_epoch() > epoch);
    assert_eq!(
        app.decoder.snapshot().metrics().unwrap().sample_rate(),
        48_000
    );
}

/// Its readings are in the diagnostics. Only a stage without sound says so.
#[test]
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn a_track_that_simply_plays_has_nothing_to_say() {
    use crate::backend::OutputPhase;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    start_demo(&mut app, &ctx);
    let quiet = |app: &PlayerApp| {
        app.status.kind == StatusKind::Quiet
            && app.stage_message().map(|m| m.text)
                == app.output.snapshot().is_preview().then(tr::preview_silent)
    };
    let from = app.output.snapshot().playhead_frames();
    until(&mut app, &ctx, |a| {
        // A machine that falls behind has something to say.
        let output = a.output.snapshot();
        assert!(output.is_buffering() || quiet(a), "{}", a.status.text.get());
        output.playhead_frames() > from + 24_000
    });
    app.output.pause();
    app.playback_intent = false;
    until(&mut app, &ctx, |a| {
        a.output.snapshot().phase() == OutputPhase::Paused
    });
    assert!(quiet(&app));
}

#[test]
#[cfg(all(feature = "decode", not(spatial_output)))]
fn silent_preview_survives_decoder_updates_and_seek_notices() {
    use crate::backend::OutputPhase;
    use crate::decoder::{DecodeContainer, DecoderSnapshot};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    start_demo(&mut app, &ctx);
    app.playback_intent = false;
    app.output.pause();
    for phase in [OutputPhase::Paused, OutputPhase::Ready] {
        if phase == OutputPhase::Ready {
            app.seek_to_frame(240_000, 48_000);
        }
        until(&mut app, &ctx, |a| a.output.snapshot().phase() == phase);
        let revision = app.decoder.revision();
        until(&mut app, &ctx, |a| a.decoder.revision() > revision);
        assert_eq!(app.output.snapshot().phase(), phase);
        assert_eq!(app.stage_message().unwrap().text, tr::preview_silent());
        assert!(app.notice_since.is_none());
    }

    let mut metrics = app.decoder.snapshot().metrics().unwrap().clone();
    metrics.container = DecodeContainer::RawAc4;
    metrics.seekable_from_frame = None;
    for error in [None, Some("index read error")] {
        metrics.indexing = error.is_none();
        metrics.index_error = error.map(str::to_owned);
        let decoder = DecoderSnapshot::progress(DecodePhase::Ready, None, metrics.clone());
        app.status = crate::app::output_status_line(app.output.snapshot(), &decoder);
        app.notice_since = None;
        app.time_notice(&ctx);
        assert_eq!(app.stage_message().unwrap().text, tr::preview_silent());
        app.notice_since = Instant::now().checked_sub(NOTICE_DELAY);
        let message = app.stage_message().unwrap();
        assert!(message.text.contains(&tr::preview_silent()));
        assert!(
            message
                .text
                .contains(&error.map_or_else(tr::seek_indexing, tr::seek_unavailable))
        );
        assert!(!message.warning);
    }
}

#[test]
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn an_empty_seek_index_explains_why_the_timeline_is_disabled() {
    use crate::decoder::{DecodeContainer, DecoderSnapshot};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    start_demo(&mut app, &ctx);
    let mut metrics = app.decoder.snapshot().metrics().unwrap().clone();
    metrics.container = DecodeContainer::RawAc4;
    metrics.seekable_from_frame = None;
    assert!(metrics.can_seek_to(metrics.duration_frames().unwrap()));
    assert!(!metrics.has_seek_target());
    for phase in [DecodePhase::Ready, DecodePhase::EndOfStream] {
        let decoder = DecoderSnapshot::progress(phase, None, metrics.clone());
        let line = decoder_status_line(&decoder);
        assert_eq!(line.kind, StatusKind::Notice);
        assert_eq!(line.text.get(), tr::seek_no_point());
    }

    // APAC can seek before its background checkpoints are complete.
    metrics.container = DecodeContainer::ApacCaf;
    metrics.indexing = true;
    metrics.seekable_from_frame = Some(0);
    assert!(metrics.has_seek_target());
    let decoder = DecoderSnapshot::progress(DecodePhase::Ready, None, metrics);
    assert_eq!(decoder_status_line(&decoder).kind, StatusKind::Quiet);
}

#[test]
#[cfg(all(feature = "decode", any(macinrender_output, not(spatial_output))))]
fn transport_shortcuts_and_buttons_step_five_seconds_on_the_source_clock() {
    use crate::backend::OutputPhase;
    use egui::{Event, Key, Modifiers};
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    ctx.enable_accesskit();
    settle(&mut app, &ctx);
    start_demo(&mut app, &ctx);

    let press = |app: &mut PlayerApp, key| {
        let events = [true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: events.into(),
                ..Default::default()
            },
            |ui| {
                app.transport_shortcuts(ui.ctx());
            },
        );
        output.textures_delta.clear();
    };
    press(&mut app, Key::Space);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().phase() == OutputPhase::Paused
    });
    let at = app.output.snapshot().playhead_frames();
    let metrics = app.decoder.snapshot().metrics().unwrap();
    let step = u64::from(metrics.sample_rate()) * 5;
    let end = metrics.duration_frames().unwrap();
    let target = |a: &PlayerApp| a.decoder.snapshot().metrics().unwrap().target_frame();

    press(&mut app, Key::L);
    press(&mut app, Key::L);
    assert_eq!(target(&app), at + 2 * step);
    press(&mut app, Key::J);
    assert_eq!(target(&app), at + step);
    until(&mut app, &ctx, |a| {
        let output = a.output.snapshot();
        // After a seek a device waits as Paused, the scene preview as Ready.
        let waiting = if output.is_preview() {
            OutputPhase::Ready
        } else {
            OutputPhase::Paused
        };
        output.phase() == waiting && output.playhead_frames() == at + step
    });
    let _ = ui_frame(&mut app, &ctx, 1., vec![]);
    let output = ui_frame(&mut app, &ctx, 1.1, vec![]);
    click_widget(
        &mut app,
        &ctx,
        named(&output, &tr::transport_backward()),
        1.2,
    );
    assert_eq!(target(&app), at);
    press(&mut app, Key::J);
    assert_eq!(target(&app), 0);
    let epoch = app.decoder.playback_epoch();
    press(&mut app, Key::J);
    assert_eq!(epoch, app.decoder.playback_epoch());
    seek_demo(&mut app, end - 1);
    press(&mut app, Key::L);
    assert_eq!(target(&app), end);
    assert!(!app.playback_intent);
    press(&mut app, Key::J);
    press(&mut app, Key::K);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().is_playing() && !a.playback_restore_pending
    });
    assert_eq!(target(&app), end - step);
}

#[cfg(macinrender_output)]
#[test]
fn remote_commands_are_idempotent_and_seeking_preserves_a_paused_session() {
    use crate::backend::OutputPhase;
    use macindecode_media_controls::Command;
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    assert!(app.system_playback(false).is_none());
    start_demo(&mut app, &ctx);
    let state = app.system_playback(false).unwrap();
    assert!(state.playing && !state.previous && !state.next);
    assert_eq!(state.seek_from, Some(Duration::ZERO));
    app.run_transport(Command::Pause);
    app.run_transport(Command::Pause);
    assert!(!app.playback_intent);
    until(&mut app, &ctx, |a| {
        a.output.snapshot().phase() == OutputPhase::Paused
    });
    assert!(app.system_playback(false).is_none());
    assert!(!app.system_playback(true).unwrap().playing);
    let position = Duration::from_millis(12_345);
    app.run_transport(Command::Seek(position));
    assert_eq!(app.system_playback(true).unwrap().position, position);
    until(&mut app, &ctx, |a| {
        !a.playback_restore_pending && a.output.snapshot().phase() == OutputPhase::Paused
    });
    let paused = app.system_playback(true).unwrap();
    assert_eq!(paused.position, position);
    assert!(!paused.playing);
    app.run_transport(Command::Play);
    app.run_transport(Command::Play);
    assert!(app.playback_intent);
    until(&mut app, &ctx, |a| a.output.snapshot().is_playing());
    app.activate_demo(false);
    assert!(app.system_playback(true).is_none());
}
