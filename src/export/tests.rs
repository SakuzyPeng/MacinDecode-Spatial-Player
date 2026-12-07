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
