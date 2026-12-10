//! The room renderer through the player's own contract, on the timer-driven
//! null output. The room is the synthetic package `MacinRender` tests with:
//! small, 48 kHz, and binding its own HRIR.
use super::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

mod field_levels;

fn fixture(name: &str) -> String {
    let path: PathBuf = [
        env!("MACINRENDER_CORE_SOURCE"),
        "tests/fixtures/room",
        name,
        "room.json",
    ]
    .iter()
    .collect();
    assert!(path.is_file(), "{} is missing", path.display());
    path.to_str().unwrap().to_owned()
}

fn room(metres_per_unit: Option<f64>) -> RendererSettings {
    RendererSettings {
        endpoint_geometry: None,
        binaural: true,
        speaker_renderer: SpeakerRenderer::SafVbap,
        layout: "4+7+0".into(),
        sofa: String::new(),
        split_lfe: false,
        room: Some(RoomSettings {
            manifest: fixture("synthetic"),
            hrir: String::new(),
            early_db: Some(0),
            late_db: Some(0),
            source_levels_json: None,
            quality: RoomQuality::Light,
            metres_per_unit,
            screens: None,
        }),
    }
}

#[test]
fn a_room_session_plays_the_player_s_objects_and_lfe() {
    for (quality, scale) in [
        (RoomQuality::Light, None),
        (RoomQuality::Realtime, Some(1.5)),
    ] {
        let mut renderer = room(scale);
        renderer.room.as_mut().unwrap().quality = quality;
        probe_player_renderer(&renderer, 48_000).unwrap();
    }
    // The room renders at its package's rate and resamples nothing.
    let error = probe_player_renderer(&room(None), 44_100).unwrap_err();
    assert!(!error.is_empty());
}

#[test]
fn the_builtin_balanced_room_plays_in_light_with_its_default_sofa() {
    let mut renderer = room(None);
    renderer.room.as_mut().unwrap().manifest.clear();
    probe_player_renderer(&renderer, 48_000).unwrap();
    let settings = renderer.room.as_mut().unwrap();
    settings.early_db = None;
    settings.late_db = None;
    probe_player_renderer(&renderer, 48_000).unwrap();
}

#[test]
fn a_tuned_96khz_room_uses_its_original_hrir_directory() {
    let mut renderer = room(None);
    let settings = renderer.room.as_mut().unwrap();
    settings.manifest = fixture("synthetic-96k");
    settings.early_db = Some(-3);
    settings.late_db = Some(4);
    probe_player_renderer(&renderer, 96_000).unwrap();
}

fn object_frame(start: i64, duration: u32) -> Frame<'static> {
    const OBJECT: ObjectState = ObjectState {
        active: true,
        gain: 1.0,
        position: Some([0.0, 1.0, 0.0]),
        head_locked: false,
        screen_reference: None,
    };
    Frame {
        epoch: 1,
        generation: 1,
        start,
        duration,
        complete: true,
        planes: &[Plane {
            element: 1,
            samples: &[],
        }],
        initial: &[(1, OBJECT)],
        updates: &[],
    }
}

#[test]
fn a_paused_room_accepts_a_request_and_keeps_its_scale() {
    let mut session = Session::new(&Config {
        renderer: room(None),
        output: OutputKind::Null,
        device_id: String::new(),
        input_rate: 48_000,
    })
    .unwrap();
    session.reset(1, 0).unwrap();
    session.configure(1, 1, &[1], None).unwrap();
    let control = session.control();
    let settings = room(None).room.unwrap();
    let package = RoomPackage::load(&settings.manifest).unwrap();
    let revision = control.request_room(&settings, &package).unwrap();
    let status = control.try_room_status().unwrap().unwrap();
    assert_eq!(status.requested_revision, revision, "{status:?}");
    assert_ne!(status.applied_revision, revision, "{status:?}");

    let settings = room(Some(1.5)).room.unwrap();
    assert!(control.request_room(&settings, &package).is_err());
    let mut settings = room(None).room.unwrap();
    settings.quality = RoomQuality::Realtime;
    assert!(control.request_room(&settings, &package).is_err());
}

#[test]
fn a_running_room_applies_the_requested_revision() {
    let mut session = Session::new(&Config {
        renderer: room(None),
        output: OutputKind::Null,
        device_id: String::new(),
        input_rate: 48_000,
    })
    .unwrap();
    session.reset(1, 0).unwrap();
    session.configure(1, 1, &[1], None).unwrap();
    let control = session.control();
    let settings = room(None).room.unwrap();
    let package = RoomPackage::load(&settings.manifest).unwrap();
    let revision = control.request_room(&settings, &package).unwrap();
    control.play(true).unwrap();

    let mut start = 0;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = control.try_room_status().unwrap().unwrap();
        if status.applied_revision == revision {
            break;
        }
        assert_ne!(status.state, RoomState::Failed, "{status:?}");
        assert!(Instant::now() < deadline, "{status:?}");
        if session.submit(&object_frame(start, 4_800)).unwrap() {
            start += 4_800;
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("room.json");
    let manifest = manifest.to_str().unwrap();
    let missing = RoomPackage::load(manifest).err().unwrap();
    assert!(missing.contains(manifest), "{missing}");
    assert_ne!(control.status().unwrap().phase, Phase::Failed);
}

#[test]
fn a_saf_session_renders_no_room() {
    let mut saf = room(None);
    saf.room = None;
    let session = Session::new(&Config {
        renderer: saf,
        output: OutputKind::Null,
        device_id: String::new(),
        input_rate: 48_000,
    })
    .unwrap();
    assert_eq!(session.control().try_room_status().unwrap(), None);
    assert_eq!(session.control().room_source(1).unwrap(), None);
}

#[test]
fn room_screen_mapping_moves_only_the_referenced_source() {
    let mut renderer = room(Some(1.0));
    renderer.room.as_mut().unwrap().screens = Some(serde_json::json!({
        "schema": "mradm.screen-config",
        "version": 1,
        "reproduction": {
            "coordinates": "polar", "centre": [0.0, 0.0, 1.0], "width": 90.0, "aspect_ratio": 1.78,
        },
    }).to_string());
    let mut session = Session::new(&Config {
        renderer,
        output: OutputKind::Null,
        device_id: String::new(),
        input_rate: 48_000,
    })
    .unwrap();
    session.reset(1, 0).unwrap();
    session.configure(1, 1, &[1, 2], None).unwrap();
    let control = session.control();
    control.play(true).unwrap();

    let (right, front) = 29.0_f32.to_radians().sin_cos();
    let initial = [true, false].map(|referenced| {
        (
            if referenced { 1 } else { 2 },
            ObjectState {
                active: true,
                gain: 1.0,
                position: Some([right, front, 0.0]),
                screen_reference: Some(referenced),
                ..Default::default()
            },
        )
    });
    let samples = [0.01; 1024];
    let planes = [1, 2].map(|element| Plane {
        element,
        samples: &samples,
    });
    let frame = Frame {
        initial: &initial,
        planes: &planes,
        ..object_frame(0, 1024)
    };
    assert!(session.submit(&frame).unwrap());
    session.end(1, 1024).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let phase = control.status().unwrap().phase;
        if phase == Phase::Ended {
            break;
        }
        assert_ne!(phase, Phase::Failed, "{}", control.failure_message());
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let [mapped, fixed] = [1, 2].map(|element| {
        let source = control
            .room_source(element)
            .unwrap()
            .expect("a placed source");
        (-source.direction[1])
            .atan2(source.direction[0])
            .to_degrees()
    });
    // Neither element 3 nor a session without a room has a place.
    assert_eq!(control.room_source(3).unwrap(), None);
    assert!((mapped - 45.0).abs() < 1e-4, "{mapped}");
    assert!((fixed - 29.0).abs() < 1e-4, "{fixed}");
}

#[test]
fn both_binaural_defaults_pass_the_same_sadie_sofa_and_respect_overrides() {
    use sha2::{Digest, Sha256};

    let builtin = BuiltinSofa::shared();
    let expected = builtin.path().unwrap();
    let mut sofa_file = std::fs::File::open(expected.to_str().unwrap()).unwrap();
    let mut digest = Sha256::new();
    std::io::copy(&mut sofa_file, &mut digest).unwrap();
    assert_eq!(
        format!("{:x}", digest.finalize()),
        "9af7cb19531e52fb7ae8ec92621e6ab62b1d5fe584b3742be36699a0ddb0ccd4"
    );
    let mut saf = room(None);
    let mut room = saf.room.take().unwrap();
    room.manifest.clear();
    let package = RoomPackage::load("").unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&package.manifest_json()).unwrap();
    assert_eq!(manifest["id"], "reference-7x6x3.2-v1-audition-48000");

    let saf_binding = |settings: &RendererSettings| {
        settings
            .with_raw(&builtin, |raw| {
                // SAFETY: with_raw keeps its C strings alive through the callback.
                unsafe { CStr::from_ptr(raw.sofa) }.to_owned()
            })
            .unwrap()
    };
    let room_binding = |settings: &RoomSettings| {
        package
            .with_config(settings, &builtin, None, |raw| {
                // SAFETY: a non-null HRIR lives through the with_config callback.
                (!raw.hrir.is_null()).then(|| unsafe { CStr::from_ptr(raw.hrir) }.to_owned())
            })
            .unwrap()
    };
    assert_eq!(saf_binding(&saf), expected);
    assert_eq!(room_binding(&room).as_ref(), Some(&expected));
    saf.sofa = "my-head.sofa".into();
    room.hrir = "personal/hrir.json".into();
    assert_eq!(saf_binding(&saf).as_bytes(), b"my-head.sofa");
    assert_eq!(
        room_binding(&room).unwrap().as_bytes(),
        b"personal/hrir.json"
    );
    room.manifest = fixture("synthetic");
    room.hrir.clear();
    assert_eq!(room_binding(&room), None);
}
