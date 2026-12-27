use super::*;
use crate::export::config::{self, AudioMode};
use serde_json::{Value, json};

fn example(root: &Path) -> Value {
    fs::write(root.join("音源.wav"), b"pending media probe").unwrap();
    json!({
        "version":1,
        "source":{"path":"音源.wav"},
        "output":{"path":"out.mp4"},
        "timeline":[{"at":"00:20.000","camera":{"view":"top","duration":3},
            "head":{"yaw":60,"duration":1},"binaural":{"follow":1.0,"duration":2}}]
    })
}
fn read(root: &Path, project: &Value) -> Result<Resolved, String> {
    let path = root.join("project.json");
    fs::write(&path, serde_json::to_vec(project).unwrap()).unwrap();
    resolve(&path)
}

#[test]
fn schema_matches_the_parser() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/export-project.schema.json");
    let schema = model::schema();
    if std::env::var_os("MACINDECODE_UPDATE_PROJECT_SCHEMA").is_some() {
        fs::write(
            &root,
            format!("{}\n", serde_json::to_string_pretty(&schema).unwrap()),
        )
        .unwrap();
    }
    let checked: Value = serde_json::from_slice(&fs::read(root).unwrap()).unwrap();
    assert_eq!(schema, checked, "regenerate with --project-schema");
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["definitions"]["FollowAction"]["properties"]["follow"]["maximum"],
        1.
    );
}

#[test]
fn shipped_examples_use_valid_cues_and_the_documented_clocks() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/examples");
    for name in ["Dead.json", "dual.json", "media-clip.json"] {
        let project = parse_file(&docs.join(name)).unwrap();
        validate::timeline(&project.timeline).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut doc: Value = serde_json::from_slice(&fs::read(docs.join(name)).unwrap()).unwrap();
        // Only the JOC example includes its media. Use placeholders to
        // check the two templates without requiring a particular album.
        if name == "dual.json" {
            continue;
        }
        for file in [&project.source.path]
            .into_iter()
            .chain(project.source.companion.as_ref())
        {
            fs::write(root.join(file), b"placeholder").unwrap();
        }
        let job = read(root, &doc).unwrap();
        let scene =
            scene::ScenePath::compile(&job, 48000, &crate::lyrics::Assets::default()).unwrap();
        let camera = camera::CameraPath::compile(&job, 48000, 48000 * 90, None, &scene).unwrap();
        let controls = timeline::Controls::compile(&job.video, 48000, &job.cues);
        let mid = if name == "Dead.json" {
            assert_eq!(job.video.audio_mode, AudioMode::Dual);
            let az = |sec: u64| camera.value(sec * 48_000).azimuth_degrees();
            assert!((az(0) - az(44)).abs() < 0.001);
            assert!((az(11) - 83.55).abs() < 0.001);
            45
        } else {
            assert_eq!(job.output.start.unwrap().0, 11_000);
            11
        };
        assert!((camera.value(mid * 48_000).entered() - 0.5).abs() < 1e-5);
        assert!((controls.facing(mid * 48_000)[0] - 30.).abs() < 1e-5);
        doc["source"]["lyrics"] = json!("pending.lrc");
        assert!(read(root, &doc).unwrap_err().contains("source.lyrics"));
    }
}

#[cfg(feature = "openjoc")]
#[test]
fn bundled_dual_track_example_opens_without_any_local_settings_or_artwork() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/examples");
    let tmp = tempfile::tempdir().unwrap();
    let mut doc: Value =
        serde_json::from_slice(&fs::read(docs.join("dual.json")).unwrap()).unwrap();
    for key in ["path", "lyrics"] {
        doc["source"][key] = json!(docs.join(doc["source"][key].as_str().unwrap()));
    }
    let job = read(tmp.path(), &doc).unwrap();
    let input = input::prepare(&job).unwrap();
    assert!(input.stage.has_lyrics());
    assert_eq!(input.full_length, Some(147_456));
    assert_eq!(input.timeline.frame_count(), 185);
    assert_eq!(job.video.audio_mode, AudioMode::Dual);
    assert_eq!(job.video.default_audio, config::AudioTrack::Binaural);
}

#[test]
fn explicit_inheritance_is_read_only_and_project_values_win() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let settings = root.join("settings.json");
    let json=br#"{"version":3,"preferences":{"video_export":{"hdr":true,"fps":30,"motion":"Static","peak":400}}}"#;
    fs::write(&settings, json).unwrap();
    let mut doc = example(root);
    let builtin = read(root, &doc).unwrap();
    assert_eq!(builtin.source.path, root.join("音源.wav"));
    assert_eq!(builtin.output.path, root.join("out.mp4"));
    assert_eq!(builtin.video.fps, 60);
    assert!(!builtin.video.hdr);
    doc["inherit"] = json!("settings.json");
    doc["video"] = json!({"fps":120,"hdr":false});
    let got = read(root, &doc).unwrap();
    assert_eq!(got.video.fps, 120);
    assert!(!got.video.hdr);
    assert_eq!(got.video.peak, 400);
    assert_eq!(got.video.motion, config::Motion::Static);
    assert_eq!(fs::read(settings).unwrap(), json);
}

#[test]
fn dense_adm_defaults_do_not_mask_inherited_or_explicit_scene_options() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut doc = example(root);
    let video = read(root, &doc).unwrap().video;
    assert!(!video.meters && !video.db && !video.plan && !video.lyrics.fade);
    fs::write(
        root.join("snapshot.json"),
        br#"{"version":3,"preferences":{"video_export":{
         "meters":true,"db":true,"plan":true,"lyrics":{"fade":true,"hide_objects":true}
    }}}"#,
    )
    .unwrap();
    doc["inherit"] = json!("snapshot.json");
    let video = read(root, &doc).unwrap().video;
    assert!(
        video.meters && video.plan && video.db && video.lyrics.fade && video.lyrics.hide_objects
    );
    doc["scene"] = json!({"fade_for_lyrics":false,"hide_objects":false,"meters":false});
    let video = read(root, &doc).unwrap().video;
    assert!(video.plan && video.db);
    assert!(!video.meters && !video.lyrics.fade && !video.lyrics.hide_objects);
}

#[test]
fn refuse_invalid_settings_or_ambiguous_events_before_rendering() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut doc = example(root);
    doc["video"] = json!({"fps":24});
    let bad = |doc: &Value, key: &str| {
        let error = read(root, doc).unwrap_err();
        assert!(error.contains(key), "{error}");
    };
    bad(&doc, "video.fps");
    doc["video"] = json!({"fps":30});
    doc["inherit"] = json!("typo.json");
    bad(&doc, "inherit");
    doc.as_object_mut().unwrap().remove("inherit");
    doc["timeline"][0]["camera"]["viev"] = json!("iso");
    bad(&doc, "viev");
    for (timeline, key) in [
        (
            json!([{"at":"00:20","head":{"yaw":40}},{"at":"00:20.0","head":{"yaw":80}}]),
            "head.yaw",
        ),
        (
            json!([{"at":"00:60","camera":{"view":"top"}}]),
            "timeline[0].at",
        ),
        (
            json!([{"at":"00:10","camera":{"easing":"linear"}}]),
            "target",
        ),
        (
            json!([{"at":"00:12","scene":{"room":true}},{"at":"00:11","scene":{"room":false}}]),
            "timeline[1].at",
        ),
        (
            json!([{"at":"00:00","binaural":{"follow":30}}]),
            "binaural.follow",
        ),
        (json!([{"at":"00:01","head":{"pitch":95}}]), "head.pitch"),
        (
            json!([{"at":"00:00","camera":{"motion":"orbit","period":0}}]),
            "camera.period",
        ),
    ] {
        doc["timeline"] = timeline;
        bad(&doc, key);
    }
    doc["timeline"] = json!([]);
    fs::write(root.join("out.mp4"), b"keep").unwrap();
    bad(&doc, "already exists");
    assert_eq!(fs::read(root.join("out.mp4")).unwrap(), b"keep");
}

#[test]
fn static_output_and_audio_are_validated_together() {
    let tmp = tempfile::tempdir().unwrap();
    let mut doc = example(tmp.path());
    doc["output"]["start"] = json!("00:10.501");
    doc["audio"] = json!({"mode":"dual"});
    assert!(read(tmp.path(), &doc).unwrap_err().contains("clip"));
    doc["audio"] = json!({"mode":"binaural","room":{"early_db":-4,"mute_late":true}});
    let got = read(tmp.path(), &doc).unwrap();
    assert_eq!(got.video.audio_mode, AudioMode::Binaural);
    assert_eq!(got.output.start.unwrap().0, 10501);
    assert!(got.audio.room_selected());
    assert_eq!(got.audio.room_levels.early.effective_db(), Some(-4));
    assert!(got.audio.room_levels.late.muted);
    doc["output"]["path"] = json!("out.mov");
    doc["audio"]["codec"] = json!("flac");
    assert!(read(tmp.path(), &doc).unwrap_err().contains("audio.codec"));
}

#[test]
fn adm_clip_does_not_require_a_companion_or_sidecar_search() {
    use macin_atmos::{MasterSpec, MasterWriter, ObjectSpec, PcmBlock, TrackId};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let spec = MasterSpec {
        objects: vec![ObjectSpec::new(TrackId(1), "vocals:direct")],
        ..Default::default()
    };
    let mut writer = MasterWriter::create(root.join("minimal.wav"), spec).unwrap();
    let pcm = vec![0.; 11 * 4800];
    writer
        .write_block(PcmBlock::F32Interleaved(&pcm), &[])
        .unwrap();
    writer.finish().unwrap();
    fs::write(root.join("minimal.lrc"), "[00:00.00]Unexpected").unwrap();
    let mut doc = json!({"version":1,"source":{"path":"minimal.wav"},
        "output":{"path":"clip.mp4","start":"00:00.025","end":"00:00.075"},
        "audio":{"mode":"video_only"}});
    let job = read(root, &doc).unwrap();
    let p = input::prepare(&job).unwrap();
    assert!(p.source.original().is_none());
    assert!(p.stage.assets.unwrap().lyrics.is_none());
    assert_eq!(p.full_length, None);
    assert_eq!(p.timeline.start, 1200);
    assert_eq!(p.timeline.end, 3600);
    assert_eq!(p.timeline.frame_count(), 3);
    fs::write(root.join("comments.lrc"), "[00:00.01]开始").unwrap();
    image::RgbImage::new(8, 8)
        .save(root.join("cover.png"))
        .unwrap();
    doc["source"]["lyrics"] = json!("comments.lrc");
    doc["source"]["cover"] = json!("cover.png");
    doc["audio"] = json!({"mode":"binaural","renderer":"room"});
    let job = read(root, &doc).unwrap();
    let p = input::prepare(&job).unwrap();
    let art = p.stage.assets.unwrap();
    assert!(art.lyrics.is_some());
    assert!(art.art.is_some());
    doc["source"]["lyrics"] = json!("comments.ttml");
    fs::write(
        root.join("comments.ttml"),
        r#"<tt><body>
        <p begin="10ms" end="80ms"><span begin="0s" dur="45ms">入场</span></p>
        </body></tt>"#,
    )
    .unwrap();
    let input = input::prepare(&read(root, &doc).unwrap()).unwrap();
    let assets = input.stage.assets.unwrap();
    let comments = assets.lyrics.as_ref().unwrap();
    assert_eq!(comments.at(25), Some(0));
    assert_eq!(comments.lines[0].spans[0].end, 55);
    fs::write(
        root.join("comments.ttml"),
        "<tt><body>\n<p begin=\"bogus\">oops</p></body></tt>",
    )
    .unwrap();
    let error = input::prepare(&read(root, &doc).unwrap()).err().unwrap();
    assert!(
        error.contains("source.lyrics") && error.contains("TTML at 2:1") && error.contains("begin"),
        "{error}"
    );
    doc["output"]["end"] = json!("00:01");
    assert!(
        input::prepare(&read(root, &doc).unwrap())
            .err()
            .unwrap()
            .contains("output.start/end")
    );
    doc["output"] = json!({"path":"whole.mp4"});
    doc["audio"] = json!({"mode":"dual"});
    assert!(read(root, &doc).unwrap_err().contains("source.companion"));
}

#[cfg(feature = "openjoc")]
#[test]
fn media_probe_reports_the_real_decoder_mode() {
    use crate::decoder::PlaybackSource;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (file, mode) in [
        ("tests/fixtures/openjoc/48000-2ch.ec3", "E-AC-3 channels"),
        ("tests/fixtures/openjoc/idx2.ec3", "JOC objects"),
        ("assets/audio/atmos-assist-source.m4a", "JOC compatibility"),
    ] {
        let media = crate::media::MediaSource::new(&root.join(file));
        let (metrics, frames) = crate::backend::offline::probe(
            &PlaybackSource::Media(media),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(metrics.sample_rate(), 48000);
        assert!(frames > 0);
        assert!(metrics.openjoc_mode().unwrap().starts_with(mode));
    }
}

fn path_for(events: Value) -> super::camera::CameraPath {
    let tmp = tempfile::tempdir().unwrap();
    let mut doc = example(tmp.path());
    doc["timeline"] = events;
    let job = read(tmp.path(), &doc).unwrap();
    let scene = scene::ScenePath::compile(&job, 48000, &crate::lyrics::Assets::default()).unwrap();
    super::camera::CameraPath::compile(&job, 48000, 48000 * 60, None, &scene).unwrap()
}

#[test]
fn orbit_uses_the_segment_clock_and_lens_keys_leave_its_phase_alone() {
    let path = path_for(json!([
        {"at":"00:00","camera":{"view":"back","height":3.,"motion":"static"}},
        {"at":"00:03","camera":{"motion":"orbit","period":8,"orbit_pitch":0}},
        {"at":"00:04","camera":{"height":2.,"target":[0.5,0.,0.],"duration":4,"easing":"linear"}},
        {"at":"00:06","scene":{"trails":true}}
    ]));
    for (time, angle) in [(11, 0.), (5, 90.), (7, 180.), (9, 270.), (3, 0.)] {
        let view = path.value(time * 48000);
        assert!((view.azimuth_degrees() - angle).abs() < 1e-4);
        if time == 7 {
            assert!((view.ortho_height() - 2.25).abs() < 1e-5);
            assert!((view.target()[0] - 0.375).abs() < 1e-5);
        }
    }
}
#[test]
fn camera_axes_can_change_at_separate_speeds_during_an_orbit() {
    let path = path_for(json!([
        {"at":"00:00","camera":{"view":"back","motion":"orbit","period":8,"orbit_pitch":0}},
        {"at":"00:01","camera":{"elevation":30,"duration":3,"easing":"linear"}},
        {"at":"00:04","camera":{"azimuth":220,"duration":4,"easing":"linear"}},
        {"at":"00:04","camera":{"elevation":0,"duration":2,"easing":"linear"}}
    ]));
    for (sec, az, el) in [
        (2, 90., 10.),
        (4, 180., 30.),
        (5, 190., 15.),
        (6, 200., 0.),
        (8, 220., 0.),
    ] {
        let view = path.value(48000 * sec);
        assert!((view.azimuth_degrees() - az).abs() < 0.001);
        assert!((view.elevation_degrees() - el).abs() < 0.001);
    }
}

#[test]
fn entering_a_moving_pov_does_not_change_arcs_at_the_rear_or_flip_near_the_pole() {
    let path = path_for(json!([
        {"at":"00:00","camera":{"view":"back"}},
        {"at":"00:01","camera":{"view":"listener","yaw":170,"motion":"orbit","period":36,
           "orbit_pitch":0,"duration":2,"easing":"linear"}},
        {"at":"00:04","camera":{"view":"side","azimuth":80,"elevation":85,"duration":2}},
        {"at":"00:06","camera":{"elevation":89,"duration":1,"easing":"linear"}}
    ]));
    // The moving target passes 180° halfway through this two-second flight.
    let middle = path.value(2 * 48000);
    assert!((middle.direction()[0] - 1.).abs() < 0.001);
    for frame in 120..360 {
        let a = path.value(frame * 400).direction();
        let b = path.value((frame + 1) * 400).direction();
        assert!(
            a.into_iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02),
            "frame {frame}"
        );
    }
    let viewport = eframe::egui::Rect::from_min_size(
        eframe::egui::Pos2::ZERO,
        eframe::egui::vec2(1920., 1080.),
    );
    let point = |frame: u64| path.value(frame * 400).project([0.6, 0., 0.], viewport);
    for frame in 720..840 {
        assert!(
            point(frame).distance(point(frame + 1)) < 1.,
            "frame {frame}"
        );
    }
}

#[test]
fn camera_pans_by_the_short_arc_then_continues_from_the_interruption() {
    let path = path_for(json!([
        {"at":"00:00","camera":{"azimuth":350,"elevation":20}},
        {"at":"00:01","camera":{"azimuth":10,"duration":4,"motion":"pan","easing":"linear"}},
        {"at":"00:03","camera":{"view":"side","duration":2,"easing":"linear"}},
        {"at":"00:06","camera":{"view":"top","duration":0}}
    ]));
    for (time, angle) in [(1, 350.), (2, 355.), (3, 0.), (4, 45.), (5, 90.), (6, 0.)] {
        assert!((path.value(time * 48000).azimuth_degrees() - angle).abs() < 1e-4);
    }
    assert!((path.value(6 * 48000).elevation_degrees() - 89.).abs() < 1e-5);
}

#[test]
fn point_of_view_and_physical_head_can_face_opposite_directions() {
    let cues = json!([
        {"at":"00:00","camera":{"view":"back"},"head":{"yaw":60,"pitch":15,"roll":-10}},
        {"at":"00:10","camera":{"view":"listener","yaw":-60,"pitch":-12,"roll":15,"duration":2,"easing":"linear"}},
        {"at":"00:13","camera":{"fov":60,"duration":1}},
        {"at":"00:14","camera":{"view":"iso","duration":2,"easing":"linear"}}
    ]);
    let path = path_for(cues.clone());
    let controls = super::timeline::Controls::compile(
        &config::Config::default(),
        48000,
        &serde_json::from_value::<Vec<Cue>>(cues).unwrap(),
    );
    for (millis, t) in [
        (10000, 0.),
        (10500, 0.25),
        (11000, 0.5),
        (12000, 1.),
        (15000, 0.5),
        (16000, 0.),
    ] {
        let view = path.value(millis * 48);
        assert!((view.entered() - t).abs() < 1e-6);
        let [yaw, pitch, roll] = controls.head(millis * 48);
        assert!(
            (yaw - 60.).abs() < 1e-6 && (pitch - 15.).abs() < 1e-6 && (roll + 10.).abs() < 1e-6
        );
    }
    let inside = path.value(14 * 48000);
    assert!((inside.listener_field_degrees() - 60.).abs() < 1e-5);
    assert_eq!(
        inside.listener_pose().unwrap().map(f32::to_bits),
        [-60f32, -12., 15.].map(f32::to_bits)
    );
    assert!(!path.value(16 * 48000).is_listener());
}

#[test]
fn a_reversed_pov_transition_starts_where_the_previous_flight_reached() {
    let path = path_for(json!([
        {"at":"00:00","camera":{"view":"iso"}},
        {"at":"00:01","camera":{"view":"listener","yaw":45,"duration":4,"easing":"linear"}},
        {"at":"00:02","camera":{"view":"side","duration":2,"easing":"linear"}}
    ]));
    for (time, amount) in [(2, 0.25), (3, 0.125), (4, 0.)] {
        assert!((path.value(time * 48000).entered() - amount).abs() < 1e-6);
    }
    for (a, b) in path
        .value(95999)
        .view_projection(1.)
        .into_iter()
        .zip(path.value(96000).view_projection(1.))
    {
        assert!((a - b).abs() < 0.001);
    }
}

#[test]
fn explicit_posture_can_override_and_return_to_the_moving_room() {
    let tmp = tempfile::tempdir().unwrap();
    let mut doc = example(tmp.path());
    doc["scene"] = json!({"room":false});
    doc["timeline"] = json!([
        {"at":"00:01","scene":{"room":true,"duration":2}},
        {"at":"00:04","scene":{"posture":"standing","duration":1}},
        {"at":"00:06","scene":{"posture":"auto","duration":1}},
        {"at":"00:08","scene":{"posture":"seated","room":false,"duration":2}}
    ]);
    let job = read(tmp.path(), &doc).unwrap();
    let scene = scene::ScenePath::compile(&job, 48000, &crate::lyrics::Assets::default()).unwrap();
    let at = |ms: u64| scene.stages(48 * ms);
    assert!(at(0).sit < 0.001);
    assert!(at(2000).rise > 0. && at(2000).rise < 1.);
    assert!(at(3000).sit > 0.999);
    assert!(at(4500).sit > 0. && at(4500).sit < 1.);
    assert!(at(5000).sit < 0.001 && at(5000).seat < 0.001 && at(5000).rise > 0.999);
    assert!(at(7000).sit > 0.999);
    assert!(at(10000).sit > 0.999 && at(10000).rise < 0.001);
}

#[test]
fn display_changes_preserve_independent_cue_progress_and_resume_midway() {
    use crate::lyrics::{Assets, LyricsDocument, TrackArtwork};
    use std::sync::Arc;
    let tmp = tempfile::tempdir().unwrap();
    let mut doc = example(tmp.path());
    doc["scene"] = json!({"lyrics":"subtitles","cover":"wall"});
    doc["timeline"] = json!([
        {"at":"00:01","scene":{"cover":"badge","duration":2,"easing":"linear"}},
        {"at":"00:02","scene":{"labels":false}},
        {"at":"00:03","scene":{"lyrics":"page","cover":"layout","duration":4,"easing":"linear"}},
        {"at":"00:05","scene":{"lyrics":"wall","duration":1,"easing":"linear"}},
        {"at":"00:07","scene":{"lyrics":"off","cover":"off","duration":0}}
    ]);
    let job = read(tmp.path(), &doc).unwrap();
    let assets = Assets {
        lyrics: LyricsDocument::parse(b"[00:00.00]one\n[00:03.00]two"),
        art: Some(Arc::new(TrackArtwork::new([1, 1], vec![255; 4]))),
        ..Default::default()
    };
    let path = scene::ScenePath::compile(&job, 48000, &assets).unwrap();
    let (_, p, cover) = path.display(2 * 48000);
    assert!((cover.wall - 0.5).abs() < 1e-6 && (cover.badge - 0.5).abs() < 1e-6);
    assert!(p.subtitle() > 0.999);
    let (_, p, cover) = path.display(5 * 48000);
    assert!((p.page - 0.5).abs() < 1e-5 && (p.full - 0.5).abs() < 1e-5);
    assert!((cover.layout - 0.5).abs() < 1e-5);
    let (_, p, cover) = path.display(6 * 48000);
    assert!(p.physical > 0.999 && p.page < 0.001);
    assert!((cover.layout - 0.75).abs() < 1e-6);
    let (_, p, art) = path.display(7 * 48000);
    assert!(p.shown < 0.001 && art.badge + art.wall + art.layout < 0.001);
    assert!((path.display(5 * 48000).1.page - 0.5).abs() < 1e-5);
}

#[test]
fn dual_text_tracks_place_lyrics_on_screen_and_commentary_at_bottom() {
    use crate::lyrics::{Assets, Effect, LyricsDocument, Mode};
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("song.lrc"), "[00:00.00]Lyric line\n").unwrap();
    fs::write(tmp.path().join("notes.ttml"), "<tt xmlns=\"http://www.w3.org/ns/ttml\"><body><div><p begin=\"0s\" end=\"5s\">Intro note</p></div></body></tt>").unwrap();

    // Dual tracks with unspecified scene.lyrics default the primary display to Screen.
    let mut doc = example(tmp.path());
    doc["source"]["lyrics"] = json!("song.lrc");
    doc["source"]["subtitles"] = json!("notes.ttml");
    doc["source"]["subtitles_offset_ms"] = json!(150);
    doc["scene"] = json!({"subtitles_effect":"type","effect":"cut"});
    doc["timeline"] = json!([
        {"at":"00:02","scene":{"subtitles":false,"duration":2,"easing":"linear"}},
        {"at":"00:05","scene":{"subtitles":true,"duration":1,"easing":"linear"}}
    ]);
    let job = read(tmp.path(), &doc).unwrap();
    let assets = Assets {
        lyrics: LyricsDocument::parse(b"[00:00.00]Lyric line"),
        ..Default::default()
    };
    let path = scene::ScenePath::compile(&job, 48000, &assets).unwrap();
    assert_eq!(path.display(0).0.mode, Mode::Screen);
    assert_eq!(path.subtitles_style().mode, Mode::Subtitles);
    assert_eq!(path.subtitles_style().effect, Effect::Type);
    assert_eq!(path.subtitles_offset(), 150);
    assert!((path.subtitles_shown(0) - 1.).abs() < 1e-6);
    assert!((path.subtitles_shown(3 * 48000) - 0.5).abs() < 1e-6);
    assert!(path.subtitles_shown(4 * 48000) < 1e-6);
    assert!((path.subtitles_shown(6 * 48000) - 1.).abs() < 1e-6);

    // Reject both sources fighting for the bottom subtitle slot.
    let mut conflict = example(tmp.path());
    conflict["source"]["lyrics"] = json!("song.lrc");
    conflict["source"]["subtitles"] = json!("notes.ttml");
    conflict["scene"] = json!({"lyrics":"subtitles","subtitles":true});
    let conflict_job = read(tmp.path(), &conflict).unwrap();
    let err = scene::ScenePath::compile(&conflict_job, 48000, &assets)
        .err()
        .unwrap();
    assert!(err.contains("scene.subtitles"), "{err}");

    // Turning scene.subtitles off before switching scene.lyrics to subtitles is allowed.
    let mut handoff = example(tmp.path());
    handoff["source"]["lyrics"] = json!("song.lrc");
    handoff["source"]["subtitles"] = json!("notes.ttml");
    handoff["scene"] = json!({"lyrics":"screen","subtitles":true});
    handoff["timeline"] = json!([
        {"at":"00:03","scene":{"lyrics":"subtitles","subtitles":false,"duration":1}}
    ]);
    let handoff_job = read(tmp.path(), &handoff).unwrap();
    assert!(scene::ScenePath::compile(&handoff_job, 48000, &assets).is_ok());

    // Requesting scene.subtitles without source.subtitles fails early.
    let mut missing = example(tmp.path());
    missing["scene"] = json!({"subtitles":true});
    assert!(
        read(tmp.path(), &missing)
            .unwrap_err()
            .contains("source.subtitles")
    );

    // Separate subtitles can also pair with a wall cover when there is no primary lyric.
    let mut wall_only = example(tmp.path());
    wall_only["source"]["subtitles"] = json!("notes.ttml");
    wall_only["scene"] = json!({"cover":"wall"});
    let wall_job = read(tmp.path(), &wall_only).unwrap();
    let art_only = Assets {
        art: Some(std::sync::Arc::new(crate::lyrics::TrackArtwork::new(
            [1, 1],
            vec![255; 4],
        ))),
        ..Default::default()
    };
    assert!(scene::ScenePath::compile(&wall_job, 48000, &art_only).is_ok());
}

#[test]
fn subtitle_slot_is_checked_after_all_actions_at_each_timestamp() {
    use crate::lyrics::{Assets, LyricsDocument, Mode};
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("song.lrc"), "[00:00]Song").unwrap();
    fs::write(tmp.path().join("notes.lrc"), "[00:00]Notes").unwrap();
    let assets = Assets {
        lyrics: LyricsDocument::parse(b"[00:00]Song"),
        ..Default::default()
    };
    let compile = |initial: &str, events: Value| {
        let mut doc = example(tmp.path());
        doc["source"]["lyrics"] = json!("song.lrc");
        doc["source"]["subtitles"] = json!("notes.lrc");
        doc["scene"] = json!({"lyrics":initial, "subtitles":true});
        doc["timeline"] = events;
        let job = read(tmp.path(), &doc).unwrap();
        scene::ScenePath::compile(&job, 48_000, &assets)
    };
    let main = json!({"at":"00:01","scene":{"lyrics":"subtitles","duration":2,"easing":"linear"}});
    let off = json!({"at":"00:01","scene":{"subtitles":false,"duration":1,"easing":"linear"}});
    let head = json!({"at":"00:01","head":{"yaw":30}});
    for events in [json!([main, head, off]), json!([off, head, main])] {
        let path = compile("screen", events).unwrap();
        assert_eq!(path.display(48_000).0.mode, Mode::Subtitles);
        assert!((path.display(72_000).1.subtitle() - 0.25).abs() < 1e-5);
        assert!((path.subtitles_shown(72_000) - 0.5).abs() < 1e-5);
    }
    let late = json!({"at":"00:01.001","scene":{"subtitles":false}});
    let error = compile("screen", json!([main, late])).err().unwrap();
    assert!(error.contains("timeline[0].scene"));
    assert!(
        compile(
            "subtitles",
            json!([{"at":"00:00","scene":{"subtitles":false}}])
        )
        .is_ok()
    );
    let wall = json!({"at":"00:01","scene":{"cover":"wall"}});
    let screen = json!({"at":"00:01","scene":{"lyrics":"screen"}});
    for events in [json!([wall, screen]), json!([screen, wall])] {
        let path = compile("off", events).unwrap();
        assert_eq!(path.display(96_000).0.mode, Mode::Screen);
    }
}

pub(in crate::export) fn demo_program(events: Value) -> Program {
    let tmp = tempfile::tempdir().unwrap();
    let mut doc = example(tmp.path());
    doc["timeline"] = events;
    let job = read(tmp.path(), &doc).unwrap();
    let assets = crate::lyrics::Assets {
        lyrics: crate::lyrics::LyricsDocument::parse(b"[00:00]one\n[00:01]two"),
        ..Default::default()
    };
    let scene = scene::ScenePath::compile(&job, 48000, &assets).unwrap();
    let camera = camera::CameraPath::compile(&job, 48000, 144_000, None, &scene).unwrap();
    Program {
        camera,
        controls: timeline::Controls::compile(&job.video, 48000, &job.cues),
        scene,
        binaural_splices: Vec::new(),
        binaural_total_frames: 144_000,
    }
}

pub(in crate::export) fn demo_dual_program(events: Value) -> Program {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("song.lrc"), "[00:00]Song lyric\n").unwrap();
    fs::write(tmp.path().join("notes.lrc"), "[00:00]Commentary line\n").unwrap();
    let mut doc = example(tmp.path());
    doc["source"]["lyrics"] = json!("song.lrc");
    doc["source"]["subtitles"] = json!("notes.lrc");
    doc["scene"] = json!({"lyrics":"screen","subtitles":true,"cover":"off"});
    doc["timeline"] = events;
    let job = read(tmp.path(), &doc).unwrap();
    let assets = crate::lyrics::Assets {
        lyrics: crate::lyrics::LyricsDocument::parse(b"[00:00]Song lyric"),
        ..Default::default()
    };
    let scene = scene::ScenePath::compile(&job, 48000, &assets).unwrap();
    let camera = camera::CameraPath::compile(&job, 48000, 192_000, None, &scene).unwrap();
    Program {
        camera,
        controls: timeline::Controls::compile(&job.video, 48000, &job.cues),
        scene,
        binaural_splices: Vec::new(),
        binaural_total_frames: 192_000,
    }
}

fn hear(program: &Program, start: u64, fps: u32) -> Vec<f32> {
    use crate::backend::offline::{self, Binaural, Event, Pictures, Timeline};
    let settings = OutputSettings {
        sofa: crate::backend::TEST_SOFA.into(),
        ..Default::default()
    };
    let mut pcm = Vec::new();
    offline::walk(
        &crate::decoder::PlaybackSource::Demo,
        Timeline {
            start,
            end: 28800,
            rate: 48000,
            fps,
        },
        Some(Binaural {
            settings: &settings,
            facing: Some(&|sample| program.facing(sample)),
        }),
        Pictures::Off,
        &std::sync::atomic::AtomicBool::new(false),
        |event| {
            if let Event::Stereo(block) = event {
                pcm.extend_from_slice(block);
            }
            Ok(())
        },
    )
    .unwrap();
    pcm
}

#[test]
fn only_physical_head_and_follow_affect_the_audio_even_across_clips_and_pages() {
    let mut events = json!([
        {"at":"00:00","head":{"yaw":60,"pitch":-14,"roll":10}},
        {"at":"00:00.050","binaural":{"follow":1.0,"duration":0.30,"easing":"linear"}},
        {"at":"00:00.450","binaural":{"follow":0.0,"duration":0.10,"easing":"linear"}}
    ]);
    let base = demo_program(events.clone());
    let whole = hear(&base, 0, 30);
    events[0]["camera"] = json!({"view":"listener","yaw":-90,"pitch":34,"roll":15});
    events[1]["scene"] = json!({"lyrics":"page","room":false});
    events[2]["camera"] = json!({"view":"top","duration":0.1});
    let altered = demo_program(events);
    let clip = hear(&altered, 9600, 120);
    let neutral = hear(&demo_program(json!([])), 9600, 60);
    assert_eq!(clip.len(), (28800 - 9600) * 2);
    assert!(
        clip.iter()
            .zip(&whole[19200..])
            .all(|(a, b)| (a - b).abs() < 1e-6)
    );
    assert!(clip.iter().zip(neutral).any(|(a, b)| (a - b).abs() > 1e-5));
    let target = altered.facing(9600);
    for (a, b) in target.into_iter().zip([30., -7., 5.]) {
        assert!((a - b).abs() < 1e-5);
    }
    assert_eq!(altered.facing(26400).map(f32::to_bits), [0; 3]);
}

#[test]
#[ignore = "requires a compute GPU, HEVC Main 10 encoding and ffmpeg"]
fn normalized_project_cache_and_rescan_follow_the_same_head_track() {
    use crate::backend::offline::Timeline;
    use crate::export::{Gpu, Request, run_with_cache};
    use std::{
        process::Command,
        sync::{Arc, atomic::AtomicBool},
    };
    let temp = tempfile::tempdir().unwrap();
    let program = demo_program(json!([
        {"at":"00:00","head":{"yaw":60},"binaural":{"follow":0.25}},
        {"at":"00:00.500","camera":{"view":"listener","yaw":-45},"binaural":{"follow":1.,"duration":0.75}}
    ]));
    let mut job = Request {
        full_length: None,
        source: crate::decoder::PlaybackSource::Demo.into(),
        timeline: Timeline {
            start: 24000,
            end: 72000,
            rate: 48000,
            fps: 30,
        },
        stage: super::super::Stage {
            program: Some(Arc::new(program)),
            ..Default::default()
        },
        settings: Config {
            size: [256, 144],
            fps: 30,
            hdr: true,
            normalize: true,
            mp4_audio: config::Sound::Flac,
            ..Default::default()
        },
        audio: OutputSettings {
            sofa: crate::backend::TEST_SOFA.into(),
            ..Default::default()
        },
        output: temp.path().join("cache.mp4"),
        replace: false,
        gpu: Gpu::headless().unwrap(),
    };
    let read = |job: &Request| {
        let output = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&job.output)
            .args(["-map", "0:a:0", "-f", "f32le", "-"])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), 48000 * 2 * 4);
        output.stdout
    };
    let stop = Arc::new(AtomicBool::new(false));
    let f = |n| job.facing(n);
    let b = job.binaural(&job.audio, &f);
    assert!((b.facing.unwrap()(0)[0] - 15.).abs() < 1e-6);
    assert!((b.facing.unwrap()(60000)[0] - 60.).abs() < 1e-6);
    run_with_cache(&job, &stop, |_| {}, |dir| tempfile::tempfile_in(dir)).unwrap();
    let a = read(&job);
    job.output = temp.path().join("rescan.mp4");
    run_with_cache(
        &job,
        &stop,
        |_| {},
        |_| Err(std::io::ErrorKind::PermissionDenied.into()),
    )
    .unwrap();
    let b = read(&job);
    let floats = |data: &[u8]| {
        data.as_chunks::<4>()
            .0
            .iter()
            .map(|s| f32::from_le_bytes(*s))
            .collect::<Vec<_>>()
    };
    let max = floats(&a)
        .into_iter()
        .zip(floats(&b))
        .map(|(x, y)| (x - y).abs())
        .fold(0f32, f32::max);
    assert!(max < 1e-6, "cache and rescan differ by {max}");
}

fn square_path(events: Value, mode: &str, projection: &str) -> camera::CameraPath {
    let tmp = tempfile::tempdir().unwrap();
    let mut doc = example(tmp.path());
    doc["timeline"] = events;
    doc["video"] = json!({"size":[1080, 1080]});
    doc["scene"] = json!({
        "room": false, "meters": false, "auto_fit": mode, "projection": projection
    });
    let job = read(tmp.path(), &doc).unwrap();
    let scene = scene::ScenePath::compile(&job, 48_000, &crate::lyrics::Assets::default()).unwrap();
    camera::CameraPath::compile(&job, 48_000, 4 * 48_000, None, &scene).unwrap()
}

#[test]
fn global_fit_covers_the_tightest_shot_and_preserves_relative_zoom() {
    use eframe::egui::{Rect, pos2};
    let viewport = Rect::from_min_max(pos2(-1., -1.), pos2(1., 1.));
    for projection in ["orthographic", "perspective"] {
        let path = square_path(
            json!([
                {"at":"00:00","camera":{"view":"back","height":3.0}},
                {"at":"00:01","camera":{"height":1.5,"duration":2,"easing":"linear"}}
            ]),
            "global",
            projection,
        );
        let tight = path.value(3 * 48_000);
        let edge = tight.project([1., 0., 1.], viewport).x;
        assert!((edge - 1. / 1.05).abs() < 1e-5, "{projection}: {edge}");
        for (time, ratio) in [(0, 2.), (2, 1.5)] {
            let height = path.value(time * 48_000).ortho_height();
            assert!((height / tight.ortho_height() - ratio).abs() < 1e-5);
        }
    }
}

#[test]
fn simultaneous_camera_keys_keep_the_zoom_transition_in_either_order() {
    let initial = json!({"at":"00:00","camera":{"view":"back","height":3.9}});
    let angle = json!({"at":"00:01","camera":{"azimuth":45,"duration":0}});
    for key in [json!({"height":2.1}), json!({"fit":true})] {
        let mut zoom = json!({"at":"00:01","camera":key});
        zoom["camera"]["duration"] = json!(1.5);
        zoom["camera"]["easing"] = json!("linear");
        let build = |events| square_path(events, "per_cue", "orthographic");
        let a = build(json!([initial, zoom, angle]));
        let b = build(json!([initial, angle, zoom]));
        let end = a.value(120_000).ortho_height();
        assert!(end < 3.8);
        for path in [a, b] {
            let midway = path.value(72_000);
            assert!((midway.azimuth_degrees() - 45.).abs() < 1e-4);
            assert!((midway.ortho_height() - (3.9 + (end - 3.9) / 3.)).abs() < 1e-5);
            assert!((path.value(120_000).ortho_height() - end).abs() < 1e-5);
        }
    }
}

#[test]
fn per_cue_fitting_preserves_height_timing_during_a_pov_switch() {
    let path = square_path(
        json!([
            {"at":"00:00","camera":{"view":"back","height":3.0}},
            {"at":"00:01","camera":{"view":"listener","height":2.0,"duration":2,"easing":"linear"}}
        ]),
        "per_cue",
        "orthographic",
    );
    assert!((path.value(96_000).ortho_height() - 2.5).abs() < 1e-5);
}

#[test]
fn per_cue_auto_fit_adapts_to_elevation_room_and_subtitles() {
    let temp = tempfile::tempdir().unwrap();
    let media = temp.path().join("track.wav");
    fs::write(&media, b"").unwrap();
    let subs = temp.path().join("commentary.lrc");
    fs::write(&subs, "[00:00]Commentary line\n").unwrap();

    let make = |size: [u32; 2], with_subs: bool| {
        let mut proj = json!({
            "version": 1,
            "source": { "path": "track.wav" },
            "output": { "path": "out.mp4" },
            "video": { "size": size, "fps": 60 },
            "scene": {
                "projection": "perspective",
                "room": true,
                "auto_fit": "per_cue",
                "fit_margin": 1.05
            },
            "timeline": [
                { "at": "00:00", "camera": { "view": "back", "elevation": 18 } },
                { "at": "00:05", "camera": { "view": "iso", "elevation": 46, "duration": 1.0 } },
                { "at": "00:10", "scene": { "room": false, "duration": 0.5 } }
            ]
        });
        if with_subs {
            proj["source"]["subtitles"] = json!("commentary.lrc");
            proj["scene"]["subtitles"] = json!(true);
        }
        let resolved = read(temp.path(), &proj).unwrap();
        let geometry =
            crate::room_package::RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST)
                .unwrap();
        let room = crate::scene3d::room::RoomView::new(&geometry, None);
        let assets = crate::lyrics::Assets::default();
        let scene = scene::ScenePath::compile(&resolved, 48_000, &assets).unwrap();
        let cam = camera::CameraPath::compile(&resolved, 48_000, 15 * 48_000, Some(&room), &scene)
            .unwrap();
        (cam, scene)
    };

    let (wide, _) = make([1920, 1080], false);
    let h_back = wide.value(48_000).ortho_height();
    let h_high = wide.value(7 * 48_000).ortho_height();
    let h_noroom = wide.value(12 * 48_000).ortho_height();

    // High elevation projects taller than low back view and must widen independently.
    assert!(
        h_high > h_back + 0.25,
        "high={h_high} should widen vs back={h_back}"
    );
    // Toggling the room changes the visible bounds from the shoebox room to the
    // ordinary coordinate box, so per_cue re-solves a distinct height automatically.
    assert!(
        (h_noroom - h_high).abs() > 0.10,
        "no-room={h_noroom} should adapt vs high-room={h_high}"
    );

    // On a width-limited portrait canvas, reserving the bottom subtitle band widens the
    // 3D viewport's aspect ratio, so per_cue zooms in to keep the horizontal fill tight.
    let (portrait_plain, scene_plain) = make([1080, 1920], false);
    let (portrait_subs, scene_subs) = make([1080, 1920], true);
    let stage_aspect = 1080.0 / 1920.0;
    assert!(
        scene_subs.scene_aspect(48_000, stage_aspect)
            > scene_plain.scene_aspect(48_000, stage_aspect) + 0.05
    );
    assert!(
        portrait_subs.value(48_000).ortho_height() + 0.15
            < portrait_plain.value(48_000).ortho_height(),
        "portrait with subtitles should adapt to wider 3D viewport: {} vs {}",
        portrait_subs.value(48_000).ortho_height(),
        portrait_plain.value(48_000).ortho_height()
    );
}

#[test]
fn auto_fit_accepts_booleans_and_modes_and_rejects_conflicting_fit_flags() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("track.wav"), b"").unwrap();
    for mode in [
        json!(false),
        json!(true),
        json!("off"),
        json!("global"),
        json!("per_cue"),
    ] {
        let proj = json!({
            "version": 1,
            "source": { "path": "track.wav" },
            "output": { "path": "out.mp4" },
            "scene": { "auto_fit": mode, "fit_margin": 1.08 }
        });
        assert!(read(temp.path(), &proj).is_ok(), "mode {mode} failed");
    }
    let bad_margin = json!({
        "version": 1,
        "source": { "path": "track.wav" },
        "output": { "path": "out.mp4" },
        "scene": { "fit_margin": 2.0 }
    });
    assert!(read(temp.path(), &bad_margin).is_err());

    let conflict = json!({
        "version": 1,
        "source": { "path": "track.wav" },
        "output": { "path": "out.mp4" },
        "timeline": [{ "at": "00:00", "camera": { "view": "back", "height": 1.8, "fit": true } }]
    });
    assert!(read(temp.path(), &conflict).is_err());

    let pov_fit = json!({
        "version": 1,
        "source": { "path": "track.wav" },
        "output": { "path": "out.mp4" },
        "timeline": [{ "at": "00:00", "camera": { "view": "listener", "fit": true } }]
    });
    assert!(read(temp.path(), &pov_fit).is_err());
}

#[test]
fn binaural_splices_validate_settings_and_project_warnings_catch_common_pitfalls() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("track.wav"), b"").unwrap();
    fs::write(temp.path().join("companion.m4a"), b"").unwrap();
    fs::write(temp.path().join("intro.wav"), b"").unwrap();

    // Splices cannot be attached to video_only exports.
    let bad_mode = json!({
        "version": 1,
        "source": { "path": "track.wav" },
        "output": { "path": "out.mp4" },
        "audio": {
            "mode": "video_only",
            "binaural_splices": [{ "path": "intro.wav" }]
        }
    });
    assert!(read(temp.path(), &bad_mode).is_err());

    // Valid splice + dual FLAC with original first + exterior follow triggers both warnings.
    let risky = json!({
        "version": 1,
        "source": { "path": "track.wav", "companion": "companion.m4a" },
        "output": { "path": "out.mp4" },
        "audio": {
            "mode": "dual",
            "first": "original",
            "default": "binaural",
            "codec": "flac",
            "binaural_splices": [{ "path": "intro.wav", "at": "00:00", "gain_db": -1.5, "fade_ms": 8.0 }]
        },
        "timeline": [
            { "at": "00:00", "camera": { "view": "back" }, "binaural": { "follow": 1.0 } }
        ]
    });
    let resolved = read(temp.path(), &risky).unwrap();
    assert_eq!(resolved.binaural_splices.len(), 1);
    let assets = crate::lyrics::Assets::default();
    let scene = scene::ScenePath::compile(&resolved, 48_000, &assets).unwrap();
    let camera = camera::CameraPath::compile(&resolved, 48_000, 4 * 48_000, None, &scene).unwrap();
    let program = Program {
        camera,
        scene,
        controls: timeline::Controls::compile(&resolved.video, 48_000, &resolved.cues),
        binaural_splices: Vec::new(),
        binaural_total_frames: 4 * 48_000,
    };
    let warns = warnings(&resolved, &program, 48_000, 4 * 48_000);
    assert_eq!(warns.len(), 2, "expected both warnings, got {warns:?}");
    assert!(warns[0].contains("0:a:0"));
    assert!(warns[1].contains("exterior"));

    // Clean configuration (binaural first, follow only in POV) emits zero warnings.
    let clean = json!({
        "version": 1,
        "source": { "path": "track.wav", "companion": "companion.m4a" },
        "output": { "path": "out.mp4" },
        "audio": {
            "mode": "dual",
            "first": "binaural",
            "default": "binaural",
            "codec": "flac"
        },
        "timeline": [
            { "at": "00:00", "camera": { "view": "back" }, "binaural": { "follow": 0.0 } },
            { "at": "00:02", "camera": { "view": "listener", "yaw": 20 }, "binaural": { "follow": 1.0 } }
        ]
    });
    let resolved = read(temp.path(), &clean).unwrap();
    let scene = scene::ScenePath::compile(&resolved, 48_000, &assets).unwrap();
    let camera = camera::CameraPath::compile(&resolved, 48_000, 4 * 48_000, None, &scene).unwrap();
    let program = Program {
        camera,
        scene,
        controls: timeline::Controls::compile(&resolved.video, 48_000, &resolved.cues),
        binaural_splices: Vec::new(),
        binaural_total_frames: 4 * 48_000,
    };
    assert!(warnings(&resolved, &program, 48_000, 4 * 48_000).is_empty());
}

#[test]
fn snapshots_include_off_grid_cuts_and_stay_inside_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let times = [1000, 1001, 1999].map(model::Time);
    for (rate, fps) in [(48_000, 60), (44_100, 120)] {
        let frames = 2 * u64::from(rate);
        let (targets, timeline) = snapshot_targets(&times, rate, fps, frames, dir.path()).unwrap();
        assert_eq!(targets[0].0, u64::from(fps));
        let cut = times[1].sample(rate);
        let frame = targets[1].0;
        assert_eq!(frame, u64::from(fps) + 1);
        assert!(timeline.sample(frame - 1) < cut && timeline.sample(frame) >= cut);
        assert_eq!(targets[2].0, 2 * u64::from(fps) - 1);
        assert_eq!(timeline.end, timeline.sample(targets[2].0) + 1);
        assert!(timeline.end <= frames);
        assert!(snapshot_targets(&[model::Time(2000)], rate, fps, frames, dir.path()).is_err());
    }
}

#[test]
fn snapshot_batch_protects_existing_files_even_if_created_after_preflight() {
    let dir = tempfile::tempdir().unwrap();
    let times = [model::Time(0), model::Time(500)];
    let plan = || snapshot_targets(&times, 48_000, 60, 48_000, dir.path());
    let (targets, _) = plan().unwrap();
    let dest = &targets[1].1;
    let original = b"existing artwork";
    fs::write(dest, original).unwrap();
    let error = plan().err().unwrap();
    assert!(error.contains("already exists") && error.contains("snapshot_01_"));
    assert!(!targets[0].1.exists());
    assert!(super::super::save_snapshot(dest, [1, 1], &[0; 4]).is_err());
    assert_eq!(fs::read(dest).unwrap(), original);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn snapshot_cli_parses_timestamps_and_renders_png_frames_without_encoder() {
    use std::ffi::OsString;
    let parsed = parse_snapshot_args(&[
        OsString::from("proj.json"),
        OsString::from("--at"),
        OsString::from("00:00.500, 00:01"),
        OsString::from("--out-dir"),
        OsString::from("snaps"),
    ])
    .unwrap();
    assert_eq!(parsed.times, vec![model::Time(500), model::Time(1000)]);

    let out_dir = tempfile::tempdir().unwrap();
    let (targets, timeline) =
        snapshot_targets(&parsed.times, 48_000, 30, 96_000, out_dir.path()).unwrap();
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].0, 15);
    assert_eq!(targets[1].0, 30);
    assert!(timeline.end <= 48_001);

    let Ok(gpu) = super::super::Gpu::headless() else {
        return;
    };
    let request = super::super::Request {
        source: crate::decoder::PlaybackSource::Demo.into(),
        timeline,
        full_length: None,
        stage: super::super::Stage::default(),
        settings: crate::export::config::Config {
            size: [320, 180],
            fps: 30,
            samples: 4,
            hdr: true,
            ..Default::default()
        },
        audio: crate::backend::OutputSettings::default(),
        output: out_dir.path().join("unused.mp4"),
        replace: false,
        gpu,
    };
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let written = super::super::snapshots(&request, &targets, &stop).unwrap();
    assert_eq!(written.len(), 2);
    for path in written {
        let img = image::open(&path).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (320, 180));
        // Confirm real rendered paper/scene pixels rather than an empty black buffer.
        assert!(img.pixels().any(|p| p[0] > 180 && p[1] > 180 && p[2] > 180));
    }
}

#[test]
fn audio_alternate_group_defaults_to_true_and_shipped_dual_examples_put_binaural_first() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/examples");
    for name in ["dual.json", "Dead.json"] {
        let project = parse_file(&docs.join(name)).unwrap();
        assert_eq!(
            project.audio.as_ref().and_then(|a| a.first),
            Some(model::Track::Binaural),
            "{name} should put binaural first"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("track.ec3");
    fs::write(&media, b"placeholder").unwrap();
    let doc = json!({
        "version": 1,
        "source": { "path": "track.ec3" },
        "output": { "path": "out.mp4" },
        "audio": { "mode": "dual", "first": "binaural", "default": "binaural" }
    });
    let resolved = read(dir.path(), &doc).unwrap();
    assert!(resolved.video.alternate_group);
    let mut ungrouped = doc;
    ungrouped["audio"]["alternate_group"] = json!(false);
    let resolved = read(dir.path(), &ungrouped).unwrap();
    assert!(!resolved.video.alternate_group);
}

#[cfg(feature = "openjoc")]
fn write_stereo_pcm16_wav(path: &Path, rate: u32, frames: u32) {
    let data_bytes = frames * 4;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for _ in 0..frames {
        wav.extend_from_slice(&4000_i16.to_le_bytes());
        wav.extend_from_slice(&(-4000_i16).to_le_bytes());
    }
    fs::write(path, wav).unwrap();
}

#[cfg(feature = "openjoc")]
#[test]
fn remux_ignores_missing_visual_assets_but_keeps_head_motion_and_audio_checks() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("job.json");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/seek-history.ec3");
    let mut doc = json!({
        "version": 1,
        "source": { "path": source, "cover": "gone.png", "lyrics":"missing.ttml", "subtitles":"missing.lrc" },
        "output": { "path": "output.mp4" },
        "audio": { "mode": "binaural" },
        "scene": { "cover":"wall", "subtitles":true, "lyrics":"screen" },
        "timeline": [{"at":"00:01","head":{"yaw":60},"binaural":{"follow":0.5}}]
    });
    let purpose = Purpose::Remux {
        override_output: false,
    };
    fs::write(&file, serde_json::to_vec(&doc).unwrap()).unwrap();
    for mode in [Purpose::Render, Purpose::Snapshot] {
        assert!(
            resolve_for(&file, mode)
                .unwrap_err()
                .contains("source.cover")
        );
    }
    let job = resolve_for(&file, purpose).unwrap();
    let audio = input::prepare_audio(&job).unwrap();
    assert_eq!(audio.full_length, Some(147_456));
    assert!((audio.program.facing(48_000)[0] - 30.).abs() < 1e-5);
    doc["audio"]["binaural_splices"] = json!([{"path":"missing.wav"}]);
    fs::write(&file, serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(
        resolve_for(&file, purpose)
            .unwrap_err()
            .contains("binaural_splices")
    );
}

#[cfg(feature = "openjoc")]
#[test]
fn remux_audio_cli_parses_args_and_replaces_audio_without_gpu() {
    use std::ffi::OsString;
    let parsed = parse_remux_audio_args(&[
        OsString::from("proj.json"),
        OsString::from("--video"),
        OsString::from("base.mov"),
        OsString::from("--output"),
        OsString::from("remuxed.mov"),
    ])
    .unwrap();
    assert_eq!(parsed.project, Path::new("proj.json"));
    assert_eq!(parsed.video, Path::new("base.mov"));
    assert_eq!(parsed.output.as_deref(), Some(Path::new("remuxed.mov")));
    assert!(parse_remux_audio_args(&[OsString::from("proj.json")]).is_err());

    let dir = tempfile::tempdir().unwrap();
    let base_mov = dir.path().join("base.mov");
    let samples = 96_u64 * 1536;
    let mut writer = macindecode_video_export::Writer::open(
        &base_mov,
        &macindecode_video_export::Config {
            width: 256,
            height: 144,
            fps: 30,
            bitrate: 2_000_000,
            prores: true,
            hdr: false,
            faststart: false,
            audio: macindecode_video_export::Audio::Alac,
            audio_rate: 48_000,
            software: false,
            ffmpeg: "ffmpeg".into(),
        },
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .unwrap();
    let frame = vec![64u8; 256 * 144 * 4];
    for i in 0..samples.div_ceil(1600) {
        writer.video(&frame, [0; 3]).unwrap();
        let n = (samples - i * 1600).min(1600) as usize;
        writer.audio(&vec![0.02; n * 2]).unwrap();
    }
    writer.finish().unwrap();

    // Prepare a real stereo splice WAV and a dual-track MOV project with alternate_group=false.
    let splice_wav = dir.path().join("intro.wav");
    write_stereo_pcm16_wav(&splice_wav, 48_000, 48_000);
    let ec3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openjoc/seek-history.ec3");
    let project_path = dir.path().join("remux.json");
    let out_mov = dir.path().join("remuxed.mov");
    let project_doc = json!({
        "version": 1,
        "source": { "path": ec3, "lyrics": "missing.ttml", "subtitles": "missing.lrc", "cover": "missing.png" },
        "output": { "path": "base.mov" },
        "video": { "size": [1920, 1080], "fps": 30, "hdr": false },
        "audio": {
            "mode": "dual",
            "first": "binaural",
            "default": "binaural",
            "alternate_group": false,
            "codec": "alac",
            "renderer": "saf_hrtf",
            "sofa": crate::backend::TEST_SOFA,
            "binaural_splices": [{ "path": "intro.wav", "at": "00:00", "fade_ms": 5.0 }]
        }
    });
    fs::write(
        &project_path,
        serde_json::to_vec_pretty(&project_doc).unwrap(),
    )
    .unwrap();

    // Mismatched container extension is rejected before doing any work.
    assert!(
        run_remux_audio(&[
            project_path.as_os_str().to_os_string(),
            OsString::from("--video"),
            base_mov.as_os_str().to_os_string(),
            OsString::from("--output"),
            dir.path().join("wrong.mp4").as_os_str().to_os_string(),
        ])
        .is_err()
    );

    // End-to-end audio replacement succeeds without opening a GPU or video encoder.
    run_remux_audio(&[
        project_path.as_os_str().to_os_string(),
        OsString::from("--video"),
        base_mov.as_os_str().to_os_string(),
        OsString::from("--output"),
        out_mov.as_os_str().to_os_string(),
    ])
    .unwrap();
    let bytes = fs::read(&out_mov).unwrap();
    let pos_bin = bytes.windows(8).position(|w| w == b"Binaural").unwrap();
    let pos_orig = bytes.windows(8).position(|w| w == b"Original").unwrap();
    assert!(pos_bin < pos_orig);
    let dec3 = bytes.windows(4).position(|w| w == b"dec3").unwrap();
    assert_eq!(&bytes[dec3 + 10..dec3 + 12], &[1, 16]);
}
