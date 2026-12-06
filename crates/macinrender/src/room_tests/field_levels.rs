use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

#[repr(C)]
#[derive(Default)]
struct PullResult {
    size: u32,
    flags: u32,
    epoch: u64,
    first_frame: u64,
    media_frames: u32,
    requested_frames: u32,
}

unsafe extern "C" {
    fn adm_scene_stream_begin_epoch(stream: *mut c_void, epoch: u64, target: i64) -> i32;
    fn adm_scene_stream_pull(
        stream: *mut c_void,
        stereo: *mut f32,
        frames: u32,
        result: *mut PullResult,
    ) -> i32;
}

// Pull PCM directly from the same native stream the player's output would consume.
fn impulse(renderer: &RendererSettings) -> Vec<f32> {
    let shared = Shared::create_stream(renderer, 48_000).unwrap();
    let stream = shared.stream;
    let mut session = Session {
        inner: Arc::new(shared),
        speaker_renderer: SpeakerRenderer::SafVbap,
        silent_bed: Vec::new(),
    };
    // SAFETY: the session owns this unattached stream for the duration of the test.
    assert_eq!(unsafe { adm_scene_stream_begin_epoch(stream, 1, 0) }, 0);
    session.configure(1, 1, &[1], None).unwrap();
    let mut samples = [0.; 512];
    samples[0] = 0.1;
    let planes = [Plane {
        element: 1,
        samples: &samples,
    }];
    assert!(
        session
            .submit(&Frame {
                planes: &planes,
                ..object_frame(0, 512)
            })
            .unwrap()
    );
    session.end(1, 512).unwrap();
    let mut pcm = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut buffer = [0.; 512];
        let mut pull = PullResult {
            size: size::<PullResult>(),
            ..Default::default()
        };
        // SAFETY: buffer holds 256 stereo frames and pull has the header's POD layout.
        assert_eq!(
            unsafe { adm_scene_stream_pull(stream, buffer.as_mut_ptr(), 256, &raw mut pull) },
            0
        );
        assert_eq!(pull.flags & 8, 0, "native room stream failed");
        pcm.extend_from_slice(&buffer[..2 * pull.media_frames as usize]);
        if pull.flags & 4 != 0 {
            return pcm;
        }
        assert!(Instant::now() < deadline, "room tail did not drain");
        if pull.media_frames == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn field_asset(root: &Path, name: &str, taps: usize, arrival: usize) -> Value {
    let mut bytes = vec![0; 2 * 6 * taps * 4];
    for row in bytes.chunks_exact_mut(taps * 4) {
        row[arrival * 4..arrival * 4 + 4].copy_from_slice(&0.125f32.to_le_bytes());
    }
    fs::write(root.join(name), &bytes).unwrap();
    json!({"file":name, "dtype":"<f4", "shape":[2, 6, taps],
           "bytes":bytes.len(), "sha256":format!("{:x}", Sha256::digest(&bytes))})
}

fn one_bounce_room(kind: &str) -> tempfile::TempDir {
    let source = PathBuf::from(fixture("synthetic"));
    let root = source.parent().unwrap();
    let dir = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), dir.path().join(entry.file_name())).unwrap();
    }
    let template = if kind == "hybrid-shoebox-v1" {
        source
    } else {
        root.join("../variant-manifests/zoned-room.json")
    };
    let mut doc: Value = serde_json::from_slice(&fs::read(template).unwrap()).unwrap();
    doc["kind"] = json!(kind);
    doc["reflection_order"] = json!(1);
    if kind == "hybrid-shoebox-spatial-v1" {
        doc["field_anchors_metres"] = json!([[2., 3., 1.2], [5., 3., 1.2]]);
        doc["late_predelay_seconds"] = json!(0.01);
        doc["assets"]["late"] = field_asset(dir.path(), "world.f32", 1792, 1400);
        doc["assets"]["early_scatter"] = field_asset(dir.path(), "scatter.f32", 32, 20);
    }
    fs::write(
        dir.path().join("room.json"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    dir
}

#[test]
fn room_field_levels_independently_trim_and_mute_the_rendered_impulse() {
    for kind in [
        "hybrid-shoebox-v1",
        "hybrid-shoebox-v2",
        "hybrid-shoebox-spatial-v1",
    ] {
        let dir = one_bounce_room(kind);
        let manifest = dir.path().join("room.json");
        let original = fs::read(&manifest).unwrap();
        for quality in [RoomQuality::Light, RoomQuality::Realtime] {
            let render = |early_db, late_db| {
                let mut renderer = room(Some(1.5));
                let settings = renderer.room.as_mut().unwrap();
                settings.manifest = manifest.to_str().unwrap().into();
                settings.quality = quality;
                settings.early_db = early_db;
                settings.late_db = late_db;
                impulse(&renderer)
            };
            let dry = render(None, None);
            let early = render(Some(0), None);
            let late = render(None, Some(0));
            let base = render(Some(0), Some(0));
            let adjusted = render(Some(-6), Some(3));
            let mut peaks = [0f32; 3];
            let at = |pcm: &[f32], i: usize| pcm.get(i).copied().unwrap_or(0.);
            let length = [
                dry.len(),
                early.len(),
                late.len(),
                base.len(),
                adjusted.len(),
            ]
            .into_iter()
            .max()
            .unwrap();
            for i in 0..length {
                let d = at(&dry, i);
                let e = at(&early, i) - d;
                let l = at(&late, i) - d;
                for (peak, v) in peaks.iter_mut().zip([d, e, l]) {
                    *peak = peak.max(v.abs());
                }
                assert!(
                    (at(&base, i) - (d + e + l)).abs() < 1e-6,
                    "{kind} {quality:?} base sample {i}"
                );
                let expected = d + 10f32.powf(-6. / 20.) * e + 10f32.powf(3. / 20.) * l;
                assert!(
                    (at(&adjusted, i) - expected).abs() < 1e-6,
                    "{kind} {quality:?} adjusted sample {i}"
                );
            }
            assert!(
                peaks.iter().all(|v| *v > 1e-6),
                "{kind} {quality:?}: {peaks:?}"
            );
        }
        assert_eq!(fs::read(manifest).unwrap(), original);
        if kind == "hybrid-shoebox-spatial-v1" {
            fs::write(dir.path().join("scatter.f32"), vec![0; 2 * 6 * 32 * 4]).unwrap();
            let mut settings = room(None).room.unwrap();
            settings.manifest = dir.path().join("room.json").to_str().unwrap().into();
            settings.early_db = None;
            assert!(
                RoomPackage::load_for(&settings).is_err(),
                "muting must still authenticate the original field"
            );
        }
    }
}
