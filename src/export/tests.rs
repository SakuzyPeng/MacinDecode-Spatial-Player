use super::*;
use eframe::wgpu;
use std::{process::Command, sync::atomic::Ordering};

fn gpu() -> Gpu {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .unwrap();
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    Gpu {
        device,
        queue,
        adapter,
    }
}
#[test]
#[ignore = "requires a GPU, a Main 10 encoder and ffprobe"]
fn export_demo_and_real_media() {
    let gpu = gpu();
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("MACINDECODE_EXPORT_TEST_DIR")
        .map_or_else(|| temp.path().to_owned(), Into::into);
    let media = std::env::var_os("MACINDECODE_AC4_TEST_MEDIA");
    for (i, (prores, hdr)) in [(false, false), (false, true), (true, false)]
        .into_iter()
        .enumerate()
    {
        let source = if i == 0 {
            media.as_ref().map_or(PlaybackSource::Demo, |p| {
                PlaybackSource::Media(crate::media::MediaSource::new(Path::new(p)))
            })
        } else {
            PlaybackSource::Demo
        };
        let settings = Config {
            prores,
            hdr,
            mp4_audio: config::Sound::Flac,
            ..Default::default()
        };
        let path = dir.join(if prores {
            "prores.mov"
        } else if hdr {
            "dv84.mp4"
        } else {
            "sdr.mp4"
        });
        let t = Timeline {
            rate: 48_000,
            start: 48_000,
            end: 288_000,
            fps: 60,
        };
        let job = Request {
            source,
            timeline: t,
            stage: Stage {
                title: "Scene · 对象视图".into(),
                ..Default::default()
            },
            settings,
            audio: OutputSettings {
                sofa: crate::backend::TEST_SOFA.into(),
                binaural_renderer: crate::backend::BinauralRenderer::SafHrtf,
                ..Default::default()
            },
            replace: true,
            output: path.clone(),
            gpu: gpu.clone(),
        };
        run(&job, &Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&path)
            .output()
            .unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let streams = doc["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0]["nb_frames"], "300");
        assert_eq!(streams[0]["width"], 1920);
        assert_eq!(
            streams[0]["pix_fmt"],
            if prores { "yuv422p10le" } else { "yuv420p10le" }
        );
        assert_eq!(
            streams[0]["color_transfer"],
            if hdr { "arib-std-b67" } else { "bt709" }
        );
        assert_eq!(streams[1]["duration"], "5.000000");
        if hdr {
            assert_eq!(
                streams[0]["side_data_list"][0]["dv_bl_signal_compatibility_id"],
                4
            );
        }
        // A cancelled retry cannot replace the completed destination.
        let stop = Arc::new(AtomicBool::new(true));
        assert!(run(&job, &stop, |_| {}).is_err());
        assert!(stop.load(Ordering::Relaxed));
        assert!(path.is_file());
    }
}

#[test]
fn preview_seek_and_export_read_the_same_scene_and_meters() {
    use crate::backend::offline::{self, Event};
    use std::{thread, time::Duration};
    let t = Timeline {
        rate: 48_000,
        fps: 60,
        start: 14400,
        end: 26400,
    };
    let preview = super::preview::Preview::new(PlaybackSource::Demo, t).unwrap();
    let mut expected = Vec::new();
    offline::walk(
        &PlaybackSource::Demo,
        t,
        None,
        true,
        &false.into(),
        |event| {
            if let Event::Picture(_, p) = event {
                expected.push(p.clone());
            }
            Ok(())
        },
    )
    .unwrap();
    for i in [8usize, 2, 12] {
        preview.seek(i as u64);
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some((frame, pic)) = preview.picture()
                && frame == i as u64
            {
                assert_eq!(expected[i].scene.objects(), pic.scene.objects());
                assert_eq!(expected[i].scene.trail(0), pic.scene.trail(0));
                assert_eq!(
                    expected[i].momentary.map(f32::to_bits),
                    pic.momentary.map(f32::to_bits)
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "preview seek: {:?}",
                preview.error()
            );
            thread::sleep(Duration::from_millis(3));
        }
    }
}

#[test]
fn two_point_camera_crosses_the_seam_on_the_short_arc() {
    use crate::scene3d::camera::{Camera, angle_delta};
    let c = Config {
        motion: config::Motion::Pan,
        pan: [[175., 0.], [-175., 30.]],
        ..Default::default()
    };
    let base = Camera::default();
    let middle = c.camera(base, 0.5, 1.);
    assert!(angle_delta(middle.azimuth_degrees(), 180.).abs() < 0.001);
    assert!((middle.elevation_degrees() - 15.).abs() < 0.001);
    let end = c.camera(base, 1., 1.);
    assert!(angle_delta(end.azimuth_degrees(), -175.).abs() < 0.001);
}

#[test]
fn selected_headphone_compensation_changes_offline_samples() {
    use crate::backend::offline::{self, Event};
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("export-headphones.txt");
    std::fs::write(
        &file,
        "Preamp: -6 dB\nFilter 1: ON PK Fc 1000 Hz Gain 0 dB Q 1\n",
    )
    .unwrap();
    let mut settings = OutputSettings {
        sofa: crate::backend::TEST_SOFA.into(),
        binaural_renderer: crate::backend::BinauralRenderer::SafHrtf,
        ..Default::default()
    };
    settings.headphones.shared.profile = file.to_string_lossy().into_owned();
    let time = Timeline {
        rate: 48000,
        fps: 30,
        start: 24000,
        end: 48000,
    };
    let energy = |settings: &OutputSettings| {
        let mut sum = 0.;
        offline::walk(
            &PlaybackSource::Demo,
            time,
            Some(settings),
            false,
            &false.into(),
            |event| {
                if let Event::Stereo(pcm) = event {
                    sum += pcm.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
                }
                Ok(())
            },
        )
        .unwrap();
        sum
    };
    settings.headphones.bypassed = true;
    let raw = energy(&settings);
    settings.headphones.bypassed = false;
    let eq = energy(&settings);
    assert!(raw > 0. && ((eq / raw).log10() * 10. + 6.).abs() < 0.05);
}
