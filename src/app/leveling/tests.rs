use super::*;
use crate::backend::{BinauralRenderer, SpeakerLayout, SpeakerRenderer};
use crate::media::MediaSource;
use std::path::Path;

#[test]
fn one_gain_matches_the_target_and_respects_true_peak_and_silence() {
    for (lufs, peak_db, expected) in [
        (Some(-11.3), 0.8, -6.7),
        (Some(-19.6), -6.2, 1.6),
        (Some(-28.), -3., 2.),
        (Some(-42.), -25., 12.),
        (None, -90., 0.),
    ] {
        let m = Measurement {
            lufs,
            peak: 10.0_f64.powf(peak_db / 20.),
        };
        assert!((m.gain_db() - expected).abs() < 1e-6);
        assert!(20. * (m.peak * f64::from(m.gain())).log10() <= CEILING + 1e-5);
    }
    let silence = Measurement {
        lufs: None,
        peak: 0.,
    };
    assert_eq!(silence.gain().to_bits(), 1f32.to_bits());
    assert!(
        !Measurement {
            lufs: Some(-20.),
            peak: f64::NAN
        }
        .valid()
    );
}

fn profile(settings: &OutputSettings) -> Profile {
    Profile::new(settings, &OutputDeviceSelection::SystemDefault)
}

#[test]
fn keys_separate_outputs_and_only_follow_active_headphone_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("headphones.txt");
    std::fs::write(&path, "Preamp: -2 dB\n").unwrap();
    let mut s = OutputSettings {
        mode: SpatialBackendKind::SafBinaural,
        ..Default::default()
    };
    let key = |s: &OutputSettings| profile(s).key(&PlaybackSource::Demo).unwrap();
    let saf = key(&s);
    s.layout = SpeakerLayout::NineOneSix;
    s.room_levels.early.db = -10;
    assert_eq!(saf, key(&s));
    s.headphones.shared.profile = path.to_str().unwrap().into();
    let hp = key(&s);
    assert_ne!(saf, hp);
    s.headphones.shared.tuning.bass_db = 1.;
    assert_ne!(hp, key(&s));
    s.headphones.shared.tuning.bass_db = 0.;
    std::fs::write(&path, "Preamp: -10 dB\n").unwrap();
    assert_ne!(hp, key(&s));
    s.headphones.bypassed = true;
    assert_eq!(saf, key(&s));
    s.binaural_renderer = BinauralRenderer::Room;
    let room = key(&s);
    assert_ne!(saf, room);
    s.room_levels.early.db = 0;
    assert_ne!(room, key(&s));
    s.mode = SpatialBackendKind::SystemSpatial;
    let speakers = key(&s);
    s.layout = SpeakerLayout::SevenOneFour;
    assert_ne!(speakers, key(&s));
    let vbap = key(&s);
    s.speaker_renderer = SpeakerRenderer::TripleBalance;
    assert_ne!(vbap, key(&s));
    s.mode = SpatialBackendKind::WindowsSpatialAudio;
    assert_ne!(vbap, key(&s));
}

#[test]
fn cancellation_and_late_results_never_change_the_next_track() {
    let mut leveling = Leveling::default();
    let progress = Arc::new(Progress::default());
    let (send, result) = mpsc::channel();
    leveling.current = Some((
        profile(&OutputSettings::default()),
        State::Scanning(Scan {
            progress: progress.clone(),
            result,
        }),
    ));
    send.send(Ok(Report {
        measurement: Measurement {
            lufs: Some(-8.),
            peak: 0.8,
        },
        cached: false,
        warning: None,
    }))
    .unwrap();
    leveling.reset(2);
    assert!(progress.stop.load(Ordering::Relaxed));
    assert!(!leveling.poll());
    assert_eq!(leveling.gain.load(Ordering::Relaxed), 1f32.to_bits());
}

#[cfg(feature = "openjoc")]
fn control(path: &Path) -> PlaybackSource {
    let data = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/48000-6ch.ec3"),
    )
    .unwrap();
    std::fs::write(path, data.repeat(3)).unwrap();
    PlaybackSource::Media(MediaSource::new(path))
}

fn library(dir: &Path) -> crate::library::LibraryController {
    crate::library::LibraryController::new(
        crate::preferences::DataDirectory::at(dir.into()).unwrap(),
        crate::preferences::AppPreferences::default(),
        egui::Context::default(),
    )
}

impl Progress {
    fn run(
        &self,
        source: &PlaybackSource,
        profile: &Profile,
        cache: &LoudnessCache,
    ) -> Result<Report, String> {
        let mut scheduler = Scheduler::default();
        let mut state = scheduler
            .submit(
                source.clone(),
                std::slice::from_ref(profile),
                Priority::Current,
                cache.clone(),
            )
            .pop()
            .unwrap();
        loop {
            scheduler.tick(false, 0, 0, cache);
            if let State::Scanning(scan) = &state {
                self.frames.store(
                    scan.progress.frames.load(Ordering::Relaxed),
                    Ordering::Relaxed,
                );
            }
            state.poll();
            match state {
                State::Ready(r) => return Ok(r),
                State::Failed(e) => return Err(e),
                State::Scanning(_) => {
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }
}

fn read_sidebar(
    leveling: &mut Leveling,
    path: &Path,
    profile: &Profile,
    cache: &LoudnessCache,
) -> String {
    let ctx = egui::Context::default();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let text = leveling
            .sidebar_summary(&ctx, path, profile.clone(), false, cache.clone())
            .hint;
        if text != tr::bitstream_loudness_checking() {
            return text;
        }
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn sidebar_reads_only_the_selected_track_and_output_without_starting_analysis() {
    let dir = tempfile::tempdir().unwrap();
    let owner = library(dir.path());
    let cache = owner.loudness_cache();
    let path = dir.path().join("selected.m4a");
    let other = dir.path().join("other.m4a");
    for file in [&path, &other] {
        std::fs::write(file, b"only used for file identity").unwrap();
    }
    let speakers = profile(&OutputSettings {
        mode: SpatialBackendKind::SystemSpatial,
        ..Default::default()
    });
    let headphones = profile(&OutputSettings {
        mode: SpatialBackendKind::SafBinaural,
        ..Default::default()
    });
    let key = speakers
        .key(&PlaybackSource::Media(MediaSource::new(&path)))
        .unwrap();
    cache
        .store(&key, r#"{"lufs":-21.4,"peak":0.5}"#.into())
        .unwrap();
    let mut leveling = Leveling::default();
    assert_eq!(
        read_sidebar(&mut leveling, &path, &speakers, &cache),
        "-21.4 LUFS · -6.0 dBTP"
    );
    assert_eq!(
        read_sidebar(&mut leveling, &path, &headphones, &cache),
        "Not measured"
    );
    // The existing lookup must translate immediately without checking the cache again.
    crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
        assert_eq!(
            leveling
                .sidebar_summary(
                    &egui::Context::default(),
                    &path,
                    headphones,
                    false,
                    cache.clone()
                )
                .label,
            "未测量"
        );
    });
    assert_eq!(
        read_sidebar(&mut leveling, &other, &speakers, &cache),
        "Not measured"
    );
    assert!(leveling.current.is_none() && leveling.upcoming.is_none());
    assert_eq!(leveling.gain.load(Ordering::Relaxed), 1f32.to_bits());
}

#[test]
fn reading_the_upcoming_measurement_never_applies_its_gain() {
    let dir = tempfile::tempdir().unwrap();
    let owner = library(dir.path());
    let ctx = egui::Context::default();
    let profile = profile(&OutputSettings::default());
    let (send, result) = mpsc::channel();
    let report = |lufs| Report {
        measurement: Measurement {
            lufs: Some(lufs),
            peak: 0.5,
        },
        cached: false,
        warning: None,
    };
    let path = Path::new("next.m4a");
    let mut leveling = Leveling {
        current: Some((profile.clone(), State::Ready(report(-18.)))),
        upcoming: Some((
            path.into(),
            State::Scanning(Scan {
                progress: Arc::default(),
                result,
            }),
        )),
        ..Default::default()
    };
    let mut read = |path, playing| {
        leveling.sidebar_summary(&ctx, path, profile.clone(), playing, owner.loudness_cache())
    };
    assert_eq!(read(path, false).label, "Measuring…");
    crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
        assert_eq!(read(path, false).label, "正在测量…");
    });
    send.send(Ok(report(-12.))).unwrap();
    let upcoming = read(path, false);
    assert_eq!(upcoming.label, "-12.0 LUFS");
    assert_eq!(upcoming.hint, "-12.0 LUFS · -6.0 dBTP");
    let current = read(Path::new("current.m4a"), true);
    assert_eq!(current.label, "-18.0 LUFS");
    assert_eq!(current.hint, "-18.0 LUFS · -6.0 dBTP");
    assert_eq!(leveling.gain.load(Ordering::Relaxed), 1f32.to_bits());
}

#[cfg(feature = "openjoc")]
#[test]
fn openjoc_measurements_ignore_the_old_unversioned_decoder_result() {
    let dir = tempfile::tempdir().unwrap();
    let owner = library(dir.path());
    let cache = owner.loudness_cache();
    let source = control(&dir.path().join("input.ec3"));
    let key = profile(&OutputSettings::default()).key(&source).unwrap();
    let old = key.strip_prefix(OPENJOC_KEY).unwrap();
    cache
        .store(old, r#"{"lufs":-19.5,"peak":0.5}"#.into())
        .unwrap();
    assert!(Measurement::lookup(&cache, old).unwrap().is_some());
    assert!(Measurement::lookup(&cache, &key).unwrap().is_none());
}

#[cfg(feature = "openjoc")]
#[test]
fn measured_profiles_survive_restart_and_replacing_media_misses_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tones.ec3");
    let mut owner = library(dir.path());
    let speakers = profile(&OutputSettings {
        mode: SpatialBackendKind::SystemSpatial,
        ..Default::default()
    });
    let headphones = profile(&OutputSettings {
        mode: SpatialBackendKind::SafBinaural,
        sofa: crate::backend::TEST_SOFA.into(),
        ..Default::default()
    });
    let source = control(&path);
    let measure = |profile: &Profile, cache: &LoudnessCache| {
        let scan = Progress::default();
        let r = scan.run(&source, profile, cache).unwrap();
        assert!(r.measurement.lufs.is_some() && r.measurement.peak > 0.);
        assert!(r.warning.is_none());
        assert_eq!(r.cached, scan.frames.load(Ordering::Relaxed) == 0);
        (r.cached, r.measurement.gain())
    };
    let a = measure(&speakers, &owner.loudness_cache());
    let b = measure(&headphones, &owner.loudness_cache());
    assert!(!a.0 && !b.0);
    owner.shutdown();
    drop(owner);
    let owner = library(dir.path());
    assert_eq!(measure(&headphones, &owner.loudness_cache()), (true, b.1));
    assert_eq!(measure(&speakers, &owner.loudness_cache()), (true, a.1));
    drop(source);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, bytes.repeat(2)).unwrap();
    let replacement = PlaybackSource::Media(MediaSource::new(&path));
    assert!(
        !Progress::default()
            .run(&replacement, &speakers, &owner.loudness_cache())
            .unwrap()
            .cached
    );
}

#[test]
#[ignore = "requires MACINDECODE_AC4_TEST_MEDIA and optional MACINDECODE_LEVEL_TEST_SETTINGS"]
fn local_whole_track_level_and_cached_replay() {
    let path = std::env::var_os("MACINDECODE_AC4_TEST_MEDIA").unwrap();
    let source = PlaybackSource::Media(MediaSource::new(Path::new(&path)));
    let dir = tempfile::tempdir().unwrap();
    let owner = library(dir.path());
    let settings = std::env::var_os("MACINDECODE_LEVEL_TEST_SETTINGS")
        .map_or_else(OutputSettings::default, |file| {
            serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
        });
    let profile = profile(&settings);
    let start = std::time::Instant::now();
    let report = Progress::default()
        .run(&source, &profile, &owner.loudness_cache())
        .unwrap();
    assert!(!report.cached);
    println!("Full scan in {:?}", start.elapsed());
    let m = report.measurement;
    if std::env::var_os("MACINDECODE_LEVEL_COMPARE_STRICT").is_some() {
        let start = std::time::Instant::now();
        let (lufs, peak) = offline::measure_with(
            crate::decoder::DecoderController::new(),
            &source,
            &profile.settings,
            &profile.device,
            &AtomicBool::new(false),
            &AtomicU64::new(0),
        )
        .unwrap();
        let reference = Measurement {
            lufs: Some(lufs),
            peak,
        };
        println!(
            "Strict scan in {:?}, deltas {:?} LU, {:.6} dBTP, {:.6} dB gain",
            start.elapsed(),
            m.lufs.unwrap() - lufs,
            20. * (m.peak / peak).log10(),
            m.gain_db() - reference.gain_db()
        );
        assert!((m.lufs.unwrap() - lufs).abs() <= 0.05);
        assert!((20. * (m.peak / peak).log10()).abs() <= 0.05);
        assert!((m.gain_db() - reference.gain_db()).abs() <= 0.05);
    }
    if let Some(path) = source.path() {
        assert_eq!(
            read_sidebar(
                &mut Leveling::default(),
                path,
                &profile,
                &owner.loudness_cache()
            ),
            m.summary()
        );
    }
    println!(
        "Measured {:?} LUFS, {:.3} dBTP, gain {:+.3} dB",
        m.lufs,
        20. * m.peak.log10(),
        m.gain_db()
    );
    let repeat = Progress::default()
        .run(&source, &profile, &owner.loudness_cache())
        .unwrap();
    assert!(repeat.cached);
    assert_eq!(m.gain().to_bits(), repeat.measurement.gain().to_bits());
}

#[test]
fn fast_keys_can_read_legacy_results_without_overwriting_them() {
    let dir = tempfile::tempdir().unwrap();
    let owner = library(dir.path());
    let cache = owner.loudness_cache();
    let path = dir.path().join("example.ac4");
    std::fs::write(&path, [0xac, 0x40, 0, 1, 0]).unwrap();
    let key = profile(&OutputSettings::default())
        .key(&PlaybackSource::Media(MediaSource::new(&path)))
        .unwrap();
    let original = key.strip_prefix(FAST_AC4).unwrap();
    cache
        .store(original, r#"{"lufs":-21.4,"peak":0.5}"#.into())
        .unwrap();
    assert_eq!(
        Measurement::lookup(&cache, &key).unwrap().unwrap().lufs,
        Some(-21.4)
    );
    cache
        .store(&key, r#"{"lufs":-21.401,"peak":0.5}"#.into())
        .unwrap();
    assert_eq!(
        Measurement::lookup(&cache, &key).unwrap().unwrap().lufs,
        Some(-21.401)
    );
    assert_eq!(
        Measurement::lookup(&cache, original).unwrap().unwrap().lufs,
        Some(-21.4)
    );
}

#[cfg(feature = "openjoc")]
#[test]
fn shared_decode_matches_individual_scans_and_isolates_bad_outputs() {
    use crate::decoder::DecoderController;
    let dir = tempfile::tempdir().unwrap();
    let source = control(&dir.path().join("input.ec3"));
    let stop = AtomicBool::new(false);
    let profiles = [
        profile(&OutputSettings::default()),
        profile(&OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            sofa: crate::backend::TEST_SOFA.into(),
            ..Default::default()
        }),
        profile(&OutputSettings {
            mode: SpatialBackendKind::SafBinaural,
            sofa: dir
                .path()
                .join("missing.sofa")
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        }),
    ];
    let targets = profiles.each_ref().map(|p| offline::MeasureTarget {
        settings: &p.settings,
        device: &p.device,
        stop: &stop,
    });
    let frames = AtomicU64::default();
    let results = offline::measure_many(
        DecoderController::for_loudness(),
        &source,
        &targets,
        &frames,
        &stop,
    )
    .unwrap();
    assert_eq!(results.len(), 3);
    assert!(results[2].is_err());
    for (target, result) in targets.iter().zip(&results).take(2) {
        let reference = offline::measure_with(
            DecoderController::for_loudness(),
            &source,
            target.settings,
            target.device,
            &stop,
            &AtomicU64::default(),
        )
        .unwrap();
        assert_eq!(reference, *result.as_ref().unwrap());
    }
    assert!(frames.load(Ordering::Relaxed) > 0);
}

#[test]
#[ignore = "requires MACINDECODE_LEVEL_BATCH_MEDIA, a platform path list"]
fn local_parallel_and_serial_whole_track_scans_agree() {
    let paths = std::env::var_os("MACINDECODE_LEVEL_BATCH_MEDIA").unwrap();
    let inputs: Vec<_> = std::env::split_paths(&paths).collect();
    assert!((2..=4).contains(&inputs.len()));
    let settings = std::env::var_os("MACINDECODE_LEVEL_TEST_SETTINGS")
        .map_or_else(OutputSettings::default, |file| {
            serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
        });
    let profile = profile(&settings);
    let run = |width| {
        let dir = tempfile::tempdir().unwrap();
        let owner = library(dir.path());
        let cache = owner.loudness_cache();
        let mut queue = Scheduler::default();
        let start = std::time::Instant::now();
        let mut results = Vec::new();
        let mut parallel = 0;
        for group in inputs.chunks(width) {
            let mut states: Vec<_> = group
                .iter()
                .flat_map(|path| {
                    queue.submit(
                        PlaybackSource::Media(MediaSource::new(path)),
                        std::slice::from_ref(&profile),
                        Priority::Manual,
                        cache.clone(),
                    )
                })
                .collect();
            loop {
                queue.tick(false, 0, 0, &cache);
                for state in &mut states {
                    state.poll();
                }
                parallel = parallel.max(states.iter().filter(|s| matches!(s, State::Scanning(scan) if scan.progress.running.load(Ordering::Relaxed))).count());
                if states.iter().all(|s| !matches!(s, State::Scanning(_))) {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            for state in states {
                match state {
                    State::Ready(r) => {
                        assert!(!r.cached && r.warning.is_none());
                        results.push((r.measurement.lufs, r.measurement.peak));
                    }
                    State::Failed(e) => panic!("{e}"),
                    State::Scanning(_) => unreachable!(),
                }
            }
        }
        println!(
            "{} files, up to {parallel} simultaneous renders in {:?}",
            inputs.len(),
            start.elapsed()
        );
        results
    };
    assert_eq!(run(1), run(4));
}

impl Leveling {
    pub(in crate::app) fn automatic_complete_for_test(&self) -> bool {
        self.automatic.as_ref().is_some_and(|p| p.order.is_empty()) && self.upcoming.is_none()
    }
}

#[test]
fn loudness_tables_show_only_integrated_loudness_and_keep_the_complete_reading() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut app = PlayerApp::from_storage(
        &ctx,
        None,
        false,
        crate::preferences::DataDirectory::at(dir.path().into()).unwrap(),
    );
    app.preferences.volume_leveling = LevelingMode::Wait;
    app.leveling.current = Some((
        profile(app.output.settings()),
        State::Ready(Report {
            measurement: Measurement {
                lufs: Some(-26.2),
                peak: 10f64.powf(-12.4 / 20.),
            },
            cached: true,
            warning: None,
        }),
    ));
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            for stage in [true, false] {
                app.shell.page = if stage {
                    crate::app::shell::Page::Stage
                } else {
                    crate::app::shell::Page::Albums
                };
                let reading = app.loudness_cell(&ctx);
                assert_eq!(reading.label, "-26.2 LUFS");
                assert!(reading.hint.contains("-12.4 dBTP"));
                assert!(reading.hint.contains(&tr::leveling_saved()));
                let mut frame = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(920., 620.),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        if stage {
                            app.draw_stage_column(ui, None);
                        } else {
                            app.draw_rail(ui);
                            app.draw_playback_bar(ui, None);
                        }
                    },
                );
                frame.textures_delta.clear();
                for expected in [tr::shell_loudness(), reading.label] {
                    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                        if t.galley.job.text == expected && !t.galley.elided && s.clip_rect.contains_rect(t.visual_bounding_rect()))),
                        "missing {expected}, stage={stage}");
                }
            }
            // Settings has enough room to show the readings in separate cells.
            app.shell.page = crate::app::shell::Page::Settings;
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(820., 640.),
                    )),
                    ..Default::default()
                },
                |ui| app.draw_settings_page(ui),
            );
            frame.textures_delta.clear();
            let [level, saved, peak, gain] = [
                "-26.2 LUFS".to_owned(),
                tr::leveling_saved(),
                "-12.4 dBTP".to_owned(),
                "+8.2 dB".to_owned(),
            ]
            .map(|expected| {
                frame
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t)
                            if t.galley.job.text == expected
                                && !t.galley.elided
                                && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
                        {
                            Some(egui::pos2(t.pos.x, t.visual_bounding_rect().center().y))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {expected}"))
            });
            assert!(saved.x < level.x && level.x < peak.x && peak.x < gain.x);
            assert!(
                (level.y - peak.y).abs() <= 1. && (peak.y - gain.y).abs() <= 1.,
                "{level:?} {peak:?} {gain:?}"
            );
        });
    }
}

#[test]
fn the_playback_bar_names_the_leveling_mode_in_its_output_table() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut app = PlayerApp::from_storage(
        &ctx,
        None,
        false,
        crate::preferences::DataDirectory::at(dir.path().into()).unwrap(),
    );
    let size = egui::vec2(1180., 760.);
    for mode in [LevelingMode::Off, LevelingMode::Wait, LevelingMode::Fast] {
        app.preferences.volume_leveling = mode;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| app.draw_playback_bar(ui, None),
        );
        output.textures_delta.clear();
        let label = mode_label(mode);
        let bounds = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"));
        // The lower row of the table at the bar's right end.
        assert!(bounds.left() > size.x - 380. && bounds.top() > size.y - 47.);
    }
}
