use super::*;
use eframe::wgpu;
use std::{process::Command, sync::atomic::Ordering};

mod hdr_preview;
mod original_audio;

const STILL: Timeline = Timeline {
    start: 0,
    end: 48_000,
    rate: 48_000,
    fps: 60,
};

fn gpu() -> Gpu {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup
        .instance_descriptor
        .backend_options
        .dx12
        .shader_compiler = wgpu::Dx12Compiler::Fxc;
    let instance = wgpu::Instance::new(setup.instance_descriptor);
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: adapter.features()
            & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        ..Default::default()
    }))
    .unwrap();
    Gpu {
        device,
        queue,
        adapter,
    }
}
/// Run numerical probes against the same WGSL functions as the export pipeline.
fn probe_pack_shader(body: &str, words: u32) -> Vec<u32> {
    let Gpu { device, queue, .. } = gpu();
    let source = format!(
        "{}\n@compute @workgroup_size(1) fn probe() {{ {body} }}",
        include_str!("pack.wgsl")
    );
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("export shader probe"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &shader,
        entry_point: Some("probe"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(words) * 4,
        mapped_at_creation: false,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 2,
            resource: buffer.as_entire_binding(),
        }],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &inputs, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::channel();
    wgpu::util::DownloadBuffer::read_buffer(&device, &queue, &buffer.slice(..), move |result| {
        tx.send(result.map(|bytes| bytemuck::cast_slice(&bytes).to_vec()))
            .unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap()
}

#[test]
#[ignore = "requires a compute GPU"]
fn hdr_meter_tip_recovers_coverage_over_a_rounded_track() {
    let samples = probe_pack_shader(
        r"
        let fill=vec3f(206,122,59)/255.0; let track=vec3f(241,233,220)/255.0;
        let panel=vec3f(255,254,250)/255.0;
        output[0]=u32(round(1000.0*meter_coverage(vec3f(229,184,149)/255.0,fill,track,panel)));
        output[1]=u32(round(1000.0*meter_coverage(track,fill,track,panel)));
        output[2]=u32(round(1000.0*meter_coverage(fill,fill,track,panel)));
        output[3]=u32(round(1000.0*meter_coverage(vec3f(51,42,31)/255.0,fill,track,panel)));
    ",
        4,
    );
    // Rasterized corner of a six-pixel-wide fill over a four-pixel-radius track.
    assert!(samples[0].abs_diff(530) <= 20, "{samples:?}");
    assert_eq!(&samples[1..], &[0, 1000, 0]);
}

#[test]
#[ignore = "requires a compute GPU"]
fn hdr_peak_fit_trades_saturation_for_peak_at_the_same_luminance() {
    let result = probe_pack_shader(
        r"
        let colours=array<vec3f,3>(vec3f(5.0,0.5,0.1),vec3f(3.0),vec3f(1.5,0.2,0.05));
        for(var i=0u;i<3u;i++) {
            let c=fit_peak(colours[i],2.0);
            output[2u*i]=u32(round(1000.0*max(c.r,max(c.g,c.b))));
            output[2u*i+1u]=u32(round(1000.0*dot(c,vec3f(0.2126,0.7152,0.0722))));
        }
        let off=fit_peak(vec3f(5.0,0.5,0.1),0.0);
        output[6]=u32(round(1000.0*off.r));
    ",
        7,
    );
    // Past Peak: the strongest primary lands on it and the luminance holds.
    assert_eq!(result[0], 2000, "{result:?}");
    assert!(result[1].abs_diff(1428) <= 1, "{result:?}");
    // A luminance past Peak clips to a grey at Peak.
    assert_eq!(&result[2..4], &[2000, 2000]);
    // Under Peak, and in SDR, nothing moves.
    assert_eq!(result[4], 1500);
    assert_eq!(result[6], 5000);
}

#[test]
#[ignore = "requires a compute GPU"]
fn dolby_analysis_separates_saturated_rgb_from_lms_and_preserves_neutrals() {
    let result = probe_pack_shader(
        r"
        let values=array<vec3f,4>(vec3f(203),vec3f(600,0,0),vec3f(0,600,0),vec3f(0,0,600));
        for(var i=0u;i<4u;i++) {
            let codes=analysis_codes(values[i]);
            output[2u*i]=codes.x;
            output[2u*i+1u]=codes.y;
        }
    ",
        8,
    );
    for (got, want) in result
        .iter()
        .zip([2378, 2378, 2492, 2851, 2729, 2851, 2840, 2851])
    {
        assert!(got.abs_diff(want) <= 1, "{result:?}");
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
    for (i, (prores, hdr)) in [(false, false), (false, true), (true, false), (true, true)]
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
            normalize: hdr && !prores,
            right: hdr && !prores,
            db: hdr && !prores,
            readout: crate::app::MeterReadout::Fast,
            ..Default::default()
        };
        let path = dir.join(match (prores, hdr) {
            (false, false) => "sdr.mp4",
            (false, true) => "dv84.mp4",
            (true, false) => "prores.mov",
            (true, true) => "prores-hlg.mov",
        });
        let t = Timeline {
            rate: 48_000,
            start: 48_000,
            end: 288_000,
            fps: 60,
        };
        let job = Request {
            full_length: None,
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
        let dovi = streams[0]["side_data_list"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["dv_profile"].is_number()));
        if hdr && !prores {
            let dovi = dovi.expect("Dolby Vision configuration");
            assert_eq!(dovi["dv_profile"], 8);
            assert_eq!(dovi["dv_bl_signal_compatibility_id"], 4);
        } else {
            assert!(dovi.is_none());
        }
        if job.settings.normalize {
            check_normalization(&path);
        }
        // A cancelled retry cannot replace the completed destination.
        let stop = Arc::new(AtomicBool::new(true));
        assert!(run(&job, &stop, |_| {}).is_err());
        assert!(stop.load(Ordering::Relaxed));
        assert!(path.is_file());
    }
}

#[test]
#[ignore = "requires a GPU, HEVC Main 10 encoding, and ffmpeg"]
fn normalized_export_recovers_from_audio_cache_failures() {
    let dir = tempfile::tempdir().unwrap();
    let read_only = dir.path().join("read-only");
    File::create(&read_only).unwrap();
    let mut job = Request {
        full_length: None,
        source: PlaybackSource::Demo,
        timeline: Timeline {
            rate: 48_000,
            fps: 30,
            start: 48_000,
            end: 96_000,
        },
        stage: Stage::default(),
        settings: Config {
            size: [256, 144],
            fps: 30,
            hdr: false,
            normalize: true,
            mp4_audio: config::Sound::Flac,
            ..Default::default()
        },
        audio: OutputSettings {
            sofa: crate::backend::TEST_SOFA.into(),
            binaural_renderer: crate::backend::BinauralRenderer::SafHrtf,
            ..Default::default()
        },
        output: dir.path().join("normalized.mp4"),
        replace: true,
        gpu: gpu(),
    };
    // One second overflows the write buffer. The shorter clip fails only on flush.
    for (fail_create, frames) in [(true, 48_000), (false, 48_000), (false, 28_800)] {
        job.timeline.end = job.timeline.start + frames;
        run_with_cache(
            &job,
            &Arc::new(false.into()),
            |_| {},
            |parent| {
                assert_eq!(parent, dir.path());
                if fail_create {
                    Err(std::io::ErrorKind::PermissionDenied.into())
                } else {
                    File::open(&read_only)
                }
            },
        )
        .unwrap();
        assert_eq!(check_normalization(&job.output) as u64, frames);
    }
}

#[test]
fn preview_seek_and_export_read_the_same_scene_and_meters() {
    use crate::backend::offline::{self, Event, Pictures};
    use std::{thread, time::Duration};
    let t = Timeline {
        rate: 48_000,
        fps: 60,
        start: 14400,
        end: 26400,
    };
    let preview = super::preview::Preview::new(PlaybackSource::Demo, t, None).unwrap();
    let mut expected = Vec::new();
    offline::walk(
        &PlaybackSource::Demo,
        t,
        None,
        Pictures::Scene,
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
                    expected[i]
                        .meters
                        .levels(crate::app::MeterReadout::Momentary)
                        .map(f32::to_bits),
                    pic.meters
                        .levels(crate::app::MeterReadout::Momentary)
                        .map(f32::to_bits)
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
    use crate::backend::offline::{self, Event, Pictures};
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
            Some(settings.into()),
            Pictures::Off,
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

#[test]
#[ignore = "requires a GPU, HEVC Main 10 encoding, and ffprobe"]
fn export_landscape_square_and_vertical_including_4k120() {
    let gpu = gpu();
    let temp = tempfile::tempdir().unwrap();
    // The default export is SDR. Exercise Dolby Vision explicitly at 4K120.
    let sdr = config::SIZES.into_iter().map(|size| (size, false));
    for (size, hdr) in sdr.chain([([3840, 2160], true)]) {
        let samples = if gpu.supports(8) { 8 } else { 4 };
        let job = Request {
            full_length: None,
            source: PlaybackSource::Demo,
            timeline: Timeline {
                rate: 48000,
                fps: 120,
                start: 0,
                end: 1200,
            },
            stage: Stage::default(),
            settings: Config {
                size,
                fps: 120,
                samples,
                hdr,
                audio_mode: config::AudioMode::VideoOnly,
                ..Default::default()
            },
            audio: OutputSettings::default(),
            output: temp.path().join("size.mp4"),
            replace: true,
            gpu: gpu.clone(),
        };
        run(&job, &Arc::new(false.into()), |_| {}).unwrap();
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&job.output)
            .output()
            .unwrap();
        let probe: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let streams = probe["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0]["width"], size[0]);
        assert_eq!(streams[0]["height"], size[1]);
        assert_eq!(streams[0]["nb_frames"], "3");
        assert_eq!(streams[0]["avg_frame_rate"], "120/1");
        if hdr {
            assert_eq!(streams[0]["color_transfer"], "arib-std-b67");
            assert_eq!(streams[0]["side_data_list"][0]["dv_level"], 10);
        } else {
            assert_eq!(streams[0]["color_transfer"], "bt709");
        }
    }
}

fn check_normalization(path: &Path) -> usize {
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-f", "f32le", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    let pcm: Vec<_> = decoded
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|s| f32::from_le_bytes(*s))
        .collect();
    let mut meter =
        ebur128::EbuR128::new(2, 48_000, ebur128::Mode::I | ebur128::Mode::TRUE_PEAK).unwrap();
    meter.add_frames_f32(&pcm).unwrap();
    let measured = meter.loudness_global().unwrap();
    let peak = meter.true_peak(0).unwrap().max(meter.true_peak(1).unwrap());
    assert!(
        (measured + 14.).abs() < 0.05 || (measured < -14. && (1. - peak).abs() < 0.005),
        "normalized output: {measured} LUFS, {peak} true peak"
    );
    pcm.len() / 2
}

#[test]
fn object_ids_only_appear_on_the_cube_faces() {
    use crate::app::MeterReadout;
    use crate::backend::offline::Picture;
    use crate::decoder::PlaybackKey;
    use crate::scene_view::{ObjectView, SceneViewMirror};
    use eframe::egui;
    let key = PlaybackKey::new(1, 0);
    let mirror = SceneViewMirror::new();
    mirror.write(
        key,
        [ObjectView {
            active: true,
            energy: crate::scene_view::ObjectEnergy {
                sum_squares: 120.0,
                frames: 480,
                peak: 0.5,
            },
            ..Default::default()
        }],
        0,
        48_000,
    );
    let mut frame = Picture {
        scene: mirror.read(key).unwrap(),
        ..Default::default()
    };
    frame
        .meters
        .advance(&frame.scene, key, 48_000, Instant::now());
    let stage = Stage::default();
    for (labels, db) in [(true, false), (true, true), (false, true)] {
        let settings = Config {
            labels,
            db,
            hud: false,
            meters: false,
            readout: MeterReadout::Momentary,
            ..Default::default()
        };
        let view = Composition {
            settings: &settings,
            stage: &stage,
            frame: &frame,
            timeline: STILL,
            index: 0,
        };
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960., 540.));
        ctx.begin_pass(egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        });
        view.overlay(
            &ctx.layer_painter(egui::LayerId::background()),
            rect,
            |_, _, _| {},
        );
        let mut output = ctx.end_pass();
        let text: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        if labels && db {
            assert_eq!(text, ["−", "6.7"]);
        } else {
            assert!(text.is_empty());
            assert!(
                !output
                    .shapes
                    .iter()
                    .any(|s| matches!(s.shape, egui::Shape::Rect(_)))
            );
        }
        output.textures_delta.clear();
    }
}

fn full_meter_bank(
    source: Option<&crate::decoder::DecodedSceneBlock>,
) -> crate::backend::offline::Picture {
    use crate::backend::offline::Picture;
    use crate::decoder::PlaybackKey;
    use crate::scene_view::{LfeView, MAX_VIEW_OBJECTS, ObjectEnergy, ObjectView, SceneViewMirror};
    let mirror = SceneViewMirror::new();
    let key = PlaybackKey::new(1, 0);
    let signal = ObjectEnergy {
        frames: 480,
        sum_squares: 120.,
        peak: 1.0,
    };
    mirror.write_with_lfes(
        key,
        (0..MAX_VIEW_OBJECTS).map(|i| ObjectView {
            element_id: source.map_or(i as u64 + 1, |b| b.objects()[i].element_id()),
            channel_label: source.and_then(|b| b.objects()[i].channel_label),
            active: true,
            gain: 1.0,
            energy: signal,
            ..Default::default()
        }),
        [
            LfeView {
                element_id: source.map_or(100, |b| b.lfes()[0].element_id()),
                active: true,
                ..Default::default()
            },
            LfeView {
                element_id: source.map_or(101, |b| b.lfes()[1].element_id()),
                active: true,
                ..Default::default()
            },
        ],
        0,
        48000,
    );
    let mut frame = Picture {
        scene: mirror.read(key).unwrap(),
        lfe_channel_labels: source.map_or([None; 2], |b| {
            crate::decoder::SceneSignature::from_block(b).lfe_channel_labels
        }),
        ..Default::default()
    };
    frame
        .meters
        .advance(&frame.scene, key, 48000, Instant::now());
    frame
}

#[test]
fn exported_right_bank_fits_all_channels_and_draws_live_meter_markers() {
    use crate::scene_view::MAX_VIEW_OBJECTS;
    use eframe::egui::{self, Shape};
    let frame = full_meter_bank(None);
    let stage = Stage::default();
    let settings = Config {
        right: true,
        meters: true,
        labels: false,
        hud: false,
        readout: crate::app::MeterReadout::Momentary,
        ..Default::default()
    };
    let view = Composition {
        settings: &settings,
        stage: &stage,
        frame: &frame,
        timeline: STILL,
        index: 0,
    };
    for size in [egui::vec2(960., 540.), egui::vec2(540., 960.)] {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        ctx.begin_pass(egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        });
        view.overlay(
            &ctx.layer_painter(egui::LayerId::background()),
            rect,
            |_, _, _| {},
        );
        let mut out = ctx.end_pass();
        let mut labels = Vec::new();
        let mut ticks = 0;
        let mut peaks = 0;
        let mut clips = 0;
        for shape in &out.shapes {
            match &shape.shape {
                Shape::Text(t) => {
                    assert!(
                        shape
                            .clip_rect
                            .expand(1.)
                            .contains_rect(t.visual_bounding_rect()),
                        "{}",
                        t.galley.job.text
                    );
                    labels.push(t.galley.job.text.as_str());
                }
                Shape::LineSegment { stroke, .. } if stroke.color == crate::theme::MUTED => {
                    ticks += 1;
                }
                Shape::LineSegment { stroke, .. } if stroke.color == crate::theme::INK => {
                    peaks += 1;
                }
                Shape::Rect(r) if r.fill == crate::theme::WARNING => clips += 1,
                _ => {}
            }
        }
        assert!(labels.starts_with(&[
            "METER BANK",
            "LUFS-M",
            crate::app::meter_paint::LEGEND,
            "L1",
            "−",
            "∞",
            "L2",
            "−",
            "∞",
            "1"
        ]));
        assert_eq!(
            (ticks, peaks, clips),
            (MAX_VIEW_OBJECTS + 2, MAX_VIEW_OBJECTS, MAX_VIEW_OBJECTS)
        );
        assert!(labels.contains(&"22"));
        out.textures_delta.clear();
    }
}

#[test]
fn channel_meter_labels_match_source_order_in_both_export_layouts() {
    use eframe::egui;
    let block = crate::apac::FixedLayout::TwentyTwoTwo
        .layout()
        .scene_block(48_000, 0, &[0.; 24])
        .unwrap();
    let frame = full_meter_bank(Some(&block));
    let stage = Stage::default();
    for right in [true, false] {
        let settings = Config {
            right,
            meters: true,
            hud: false,
            labels: false,
            ..Default::default()
        };
        let view = Composition {
            frame: &frame,
            settings: &settings,
            stage: &stage,
            timeline: STILL,
            index: 0,
        };
        for size in [egui::vec2(960., 540.), egui::vec2(540., 960.)] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            });
            view.overlay(
                &ctx.layer_painter(egui::LayerId::background()),
                rect,
                |_, _, _| {},
            );
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
            let mut expected: Vec<_> = block
                .objects()
                .iter()
                .map(|o| o.channel_label.unwrap())
                .collect();
            if right {
                expected.splice(0..0, ["LFE2", "LFE3"]);
            } else {
                expected.extend(["LFE2", "LFE3"]);
            }
            let labels: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(t) = &shape.shape else {
                        return None;
                    };
                    let name = t.galley.job.text.as_str();
                    expected
                        .contains(&name)
                        .then_some((name, t.visual_bounding_rect()))
                })
                .collect();
            assert!(labels.iter().map(|(name, _)| *name).eq(expected));
            if right {
                let left = view.stage_rect(rect).right();
                assert!(labels.iter().all(|(_, bounds)| bounds.left() >= left));
            } else {
                assert!(
                    labels
                        .windows(2)
                        .all(|pair| pair[0].1.right() <= pair[1].1.left())
                );
                assert!(labels.last().unwrap().1.right() <= rect.right());
            }
        }
    }
}

fn album_fixture(lyrics: Option<crate::lyrics::LyricsDocument>) -> Arc<crate::lyrics::Assets> {
    use crate::lyrics::{Assets, TrackArtwork};
    Arc::new(Assets {
        title: "Night window".into(),
        artist: "Demo".into(),
        lyrics,
        art: Some(Arc::new(TrackArtwork {
            size: [8, 8],
            rgba: [22, 230, 51, 255].repeat(64),
        })),
        ..Default::default()
    })
}

#[test]
fn a_full_page_suspends_the_binaural_camera_only_while_it_is_shown() {
    use crate::lyrics::{Mode, Style};
    use crate::scene3d::camera::Preset;
    let mut stage = Stage::default();
    let mut settings = Config {
        lyrics: Style {
            mode: Mode::Page,
            cover: true,
            ..Default::default()
        },
        motion: config::Motion::Orbit,
        ..Default::default()
    };
    stage.camera.apply_preset(Preset::Listener, 1.);
    stage.camera.advance(1.);
    // No artwork or lyrics: the requested Page falls back to the scene.
    assert!(stage.listener_visible(&settings));
    stage.assets = Some(album_fixture(None));
    assert!(!stage.listener_visible(&settings));
    settings.lyrics.cover = false;
    stage.assets = Some(album_fixture(crate::lyrics::LyricsDocument::parse(
        b"[00:00]line",
    )));
    assert!(!stage.listener_visible(&settings));
    settings.lyrics.mode = Mode::Wall;
    assert!(stage.listener_visible(&settings));
    stage.camera.apply_preset(Preset::Iso, 1.);
    assert!(!stage.listener_visible(&settings));
}

#[test]
#[ignore = "requires a GPU, HEVC Main 10, ProRes, ffmpeg and ffprobe"]
fn lyric_exports_share_cover_and_clock_across_formats() {
    use crate::lyrics::{LyricsDocument, Mode, Style};
    let gpu = gpu();
    let temp = tempfile::tempdir().unwrap();
    let song = album_fixture(LyricsDocument::parse(
        "[00:00]before\n[00:01]遠い[00:02]街の灯り[00:03]\n[00:01]♪ 远方的灯火".as_bytes(),
    ));
    let album = album_fixture(None);
    for (mode, fps, size, hdr, prores, on_display, assets) in [
        (
            Mode::Subtitles,
            30,
            [1080, 1920],
            false,
            false,
            false,
            &song,
        ),
        (Mode::Screen, 60, [1920, 1080], true, true, false, &song),
        (Mode::Subtitles, 30, [1920, 1080], true, false, true, &song),
        (Mode::Screen, 60, [1920, 1080], false, true, true, &song),
        (Mode::Wall, 60, [1080, 1080], false, true, false, &song),
        (Mode::Page, 120, [3840, 2160], true, false, false, &song),
        (Mode::Subtitles, 30, [1920, 1080], true, false, true, &album),
        (Mode::Screen, 60, [1920, 1080], false, true, true, &album),
    ] {
        let style = Style {
            mode,
            outside: mode == Mode::Wall,
            hide_objects: on_display,
            dark_screen: !on_display,
            wall_cover: on_display,
            screen_cover: on_display,
            ..Default::default()
        };
        let job = Request {
            full_length: None,
            source: PlaybackSource::Demo,
            timeline: Timeline {
                start: 72_000,
                end: 76_800,
                rate: 48000,
                fps,
            },
            stage: Stage {
                assets: Some(assets.clone()),
                ..Default::default()
            },
            settings: Config {
                lyrics: style,
                cover_badge: !on_display,
                size,
                fps,
                hdr,
                prores,
                audio_mode: config::AudioMode::VideoOnly,
                ..Default::default()
            },
            audio: OutputSettings::default(),
            output: temp
                .path()
                .join(if prores { "lyrics.mov" } else { "lyrics.mp4" }),
            replace: true,
            gpu: gpu.clone(),
        };
        run(&job, &Arc::new(false.into()), |_| {}).unwrap();
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&job.output)
            .output()
            .unwrap();
        let summary: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let stream = &summary["streams"][0];
        assert_eq!(stream["nb_frames"], (fps / 10).to_string());
        assert_eq!(
            stream["color_transfer"],
            if hdr { "arib-std-b67" } else { "bt709" }
        );
        assert_eq!(stream["width"], size[0]);
        assert_eq!(stream["height"], size[1]);
        if hdr && !prores {
            assert!(
                stream["side_data_list"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|side| side["dv_profile"] == 8
                        && side["dv_bl_signal_compatibility_id"] == 4)
            );
        }
        check_exported_art(&job.output, mode);
    }
}

fn check_exported_art(path: &Path, mode: crate::lyrics::Mode) {
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=480:-2",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        decoded.status.success(),
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    let green = decoded
        .stdout
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|[r, g, b]| *g > r.saturating_add(40) && *g > b.saturating_add(40))
        .count();
    assert!(
        green > 60,
        "{mode:?}: cover missing after encode, green pixels {green}"
    );
}
