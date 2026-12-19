use super::*;
use crate::{app::ActiveEngine, preferences::LevelingMode};

fn tracks(dir: &Path, count: usize) -> Vec<PathBuf> {
    let data = include_bytes!("../../../../tests/fixtures/openjoc/48000-6ch.ec3");
    (0..count)
        .map(|n| {
            let path = dir.join(format!("test-{n}.ec3"));
            std::fs::write(&path, data.repeat(3)).unwrap();
            path
        })
        .collect()
}

#[test]
fn two_outputs_on_another_list_do_not_change_playback_and_skip_cached_results() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    let mut files = tracks(dir.path(), 2);
    files.push(dir.path().join("missing.ec3"));
    app.library.mutate(Mutation::Add(id, files));
    app.library.mutate(Mutation::Create("Other".into()));
    settle(&mut app, &ctx);
    let browse = app.library.desired_browse;
    assert_ne!(browse, Some(id));
    let mut settings = app.output.settings().clone();
    settings.sofa = crate::backend::TEST_SOFA.into();
    app.output.install_settings(settings.clone());
    let request = app.decoder.request_id();
    for cached in [0, 4] {
        app.handle_playlist_action(Action::Measure(
            id,
            vec![ActiveEngine::Speakers, ActiveEngine::SafHrtf],
        ));
        until(&mut app, &ctx, |a| {
            !a.playlist_ui.measurements.status[&id].pending
        });
        let report = &app.playlist_ui.measurements.status[&id];
        assert_eq!(
            (report.total, report.completed, report.failed, report.cached),
            (6, 6, 2, cached),
            "{:?}",
            report.errors
        );
        let error = report
            .errors
            .iter()
            .find(|message| message.get().contains("missing.ec3 · Speakers / System · "))
            .expect("the missing track should report the speaker engine");
        let english = error.get();
        crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
            assert_eq!(
                error.get(),
                english.replace("Speakers / System", "扬声器 / 系统")
            );
        });
        assert_eq!(report.running, 0);
        assert_eq!(app.library.desired_browse, browse);
        assert!(app.library.playing.is_none() && app.cursor.is_none());
        assert_eq!(app.decoder.request_id(), request);
        assert_eq!(app.output.settings(), &settings);
        assert_eq!(app.preferences.volume_leveling, LevelingMode::Off);
        assert!(app.library.media_errors.is_empty());
    }
}

#[test]
fn cancellation_does_not_abort_shared_tracks_in_another_batch() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let a = app.library.desired_browse.unwrap();
    let paths = tracks(dir.path(), 2);
    app.library.mutate(Mutation::Add(a, paths.clone()));
    app.library.mutate(Mutation::Create("Other".into()));
    settle(&mut app, &ctx);
    let b = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(b, paths));
    settle(&mut app, &ctx);
    for list in [a, b] {
        app.measure_playlist(list, &[ActiveEngine::Speakers]);
    }
    until(&mut app, &ctx, |app| {
        app.playlist_ui.measurements.status[&a].running > 0
    });
    app.handle_playlist_action(Action::CancelMeasurement(a));
    until(&mut app, &ctx, |app| {
        !app.playlist_ui.measurements.status[&b].pending
    });
    let reports = &app.playlist_ui.measurements.status;
    assert!(reports[&a].cancelled && !reports[&a].pending);
    assert_eq!((reports[&b].completed, reports[&b].failed), (2, 0));
    app.measure_playlist(a, &[ActiveEngine::Speakers]);
    until(&mut app, &ctx, |app| {
        !app.playlist_ui.measurements.status[&a].pending
    });
    assert_eq!(app.playlist_ui.measurements.status[&a].cached, 2);
}

#[test]
fn manage_playlists_can_select_multiple_routes_and_start_with_leveling_off() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, tracks(dir.path(), 1)));
    let mut settings = app.output.settings().clone();
    settings.sofa = crate::backend::TEST_SOFA.into();
    settings.mode = crate::backend::SpatialBackendKind::SystemSpatial;
    app.output.install_settings(settings);
    settle(&mut app, &ctx);
    for (i, label) in ["Manage playlists", "Measure loudness", "SAF HRTF", "Start"]
        .iter()
        .enumerate()
    {
        let time = f64::from(u32::try_from(i).unwrap());
        ui_frame(&mut app, &ctx, time, vec![]);
        let text = painted_text(&ui_frame(&mut app, &ctx, time + 0.1, vec![]));
        let (_, bounds, clip) = text
            .iter()
            .find(|(s, ..)| s == label)
            .unwrap_or_else(|| panic!("no {label} in {text:?}"));
        assert!(clip.expand(1.).contains_rect(*bounds), "{label} clipped");
        click_widget(&mut app, &ctx, bounds.center(), time + 0.2);
    }
    assert_eq!(app.playlist_ui.measurements.status[&id].total, 2);
    until(&mut app, &ctx, |a| {
        !a.playlist_ui.measurements.status[&id].pending
    });
    assert_eq!(app.playlist_ui.measurements.status[&id].failed, 0);
    assert_eq!(app.preferences.volume_leveling, LevelingMode::Off);
}

#[test]
fn automatic_scans_cover_the_playing_list_including_tracks_before_the_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    let files = tracks(dir.path(), 3);
    let data = std::fs::read(&files[1]).unwrap();
    std::fs::write(&files[1], data.repeat(15)).unwrap();
    app.library.mutate(Mutation::Add(id, files));
    settle(&mut app, &ctx);
    let list = app.library.browse.as_ref().unwrap().clone();
    let mut settings = app.output.settings().clone();
    settings.mode = crate::backend::SpatialBackendKind::SystemSpatial;
    settings.null_output = true;
    app.output.install_settings(settings);
    app.preferences.volume_leveling = LevelingMode::Wait;
    app.play_browsed_entry(list.entries[1].id);
    until(&mut app, &ctx, |app| app.output.snapshot().is_playing());
    let request = app.decoder.request_id();
    let underruns = app.output.snapshot().underruns();
    until(&mut app, &ctx, |app| {
        app.leveling.automatic_complete_for_test()
    });
    assert_eq!(app.decoder.request_id(), request);
    assert_eq!(app.output.snapshot().underruns(), underruns);
    app.measure_playlist(id, &[ActiveEngine::Speakers]);
    until(&mut app, &ctx, |app| {
        !app.playlist_ui.measurements.status[&id].pending
    });
    assert_eq!(app.playlist_ui.measurements.status[&id].cached, 3);
}

#[test]
#[ignore = "requires MACINDECODE_LEVEL_BATCH_MEDIA with at least three tracks"]
fn local_batches_keep_null_output_playing_without_underruns() {
    let paths: Vec<_> =
        std::env::split_paths(&std::env::var_os("MACINDECODE_LEVEL_BATCH_MEDIA").unwrap())
            .collect();
    assert!(paths.len() >= 3);
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    settle(&mut app, &ctx);
    let id = app.library.desired_browse.unwrap();
    app.library.mutate(Mutation::Add(id, paths));
    settle(&mut app, &ctx);
    let mut settings = app.output.settings().clone();
    settings.mode = crate::backend::SpatialBackendKind::SystemSpatial;
    settings.null_output = true;
    app.output.install_settings(settings);
    let entry = app.library.browse.as_ref().unwrap().entries[0].id;
    app.play_browsed_entry(entry);
    until(&mut app, &ctx, |app| {
        app.output.snapshot().playhead_frames() > 12_000
    });
    let request = app.decoder.request_id();
    let underruns = app.output.snapshot().underruns();
    app.measure_playlist(id, &[ActiveEngine::Speakers, ActiveEngine::Room]);
    let start = Instant::now();
    let mut max_parallel = 0;
    while app.playlist_ui.measurements.status[&id].pending {
        app.tick(&ctx, false);
        max_parallel = max_parallel.max(app.playlist_ui.measurements.status[&id].running);
        assert_eq!(app.decoder.request_id(), request);
        assert!(start.elapsed() < Duration::from_secs(120));
        std::thread::sleep(Duration::from_millis(10));
    }
    let report = &app.playlist_ui.measurements.status[&id];
    println!(
        "{} measurements in {:?}, {max_parallel} concurrent Room tracks, {} new underruns",
        report.completed,
        start.elapsed(),
        app.output.snapshot().underruns().saturating_sub(underruns)
    );
    assert_eq!(max_parallel, 1);
    assert!(app.output.snapshot().is_playing());
    assert_eq!(app.output.snapshot().underruns(), underruns);
    assert_eq!(report.failed, 0, "{:?}", report.errors);
}
