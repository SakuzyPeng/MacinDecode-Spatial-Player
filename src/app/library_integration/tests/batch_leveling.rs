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
    for (i, label) in ["⋯", "Measure loudness", "SAF HRTF", "Start"]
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
