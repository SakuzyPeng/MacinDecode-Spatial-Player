//! Render the actual preview callback and surrounding UI without a native window.
use super::{Composition, Config, Gpu, Stage, full_meter_bank, gpu};
use crate::export::monitor::{PreviewRenderer, preview_samples};
use eframe::{
    egui::{self, Color32, Rect, pos2, vec2},
    egui_wgpu::{
        Renderer, ScreenDescriptor,
        hdr::{HDR_FORMAT, HdrState, HdrTarget},
    },
    wgpu,
};

const SIZE: wgpu::Extent3d = wgpu::Extent3d {
    width: 640,
    height: 512,
    depth_or_array_layers: 1,
};

fn render_red(
    gpu: &Gpu,
    renderer: &mut Renderer,
    ctx: &egui::Context,
    mut out: egui::FullOutput,
) -> Vec<f32> {
    let (device, queue) = (&gpu.device, &gpu.queue);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("HDR preview test"),
        size: SIZE,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let screen = ScreenDescriptor {
        size_in_pixels: [SIZE.width, SIZE.height],
        pixels_per_point: out.pixels_per_point,
    };
    for (id, deltas) in &out.textures_delta.set {
        for delta in deltas {
            renderer.update_texture(device, queue, *id, delta);
        }
    }
    let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let cmds = renderer.update_buffers(device, queue, &mut encoder, &jobs, &screen);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.create_view(&wgpu::TextureViewDescriptor::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render_to(&mut pass, &jobs, &screen, HDR_FORMAT);
    }
    let row_bytes = SIZE.width * 8;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row_bytes * SIZE.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                bytes_per_row: Some(row_bytes),
                ..Default::default()
            },
        },
        SIZE,
    );
    queue.submit(cmds.into_iter().chain([encoder.finish()]));
    for id in &out.textures_delta.free {
        renderer.free_texture(id);
    }
    out.textures_delta.clear();
    let (tx, rx) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    readback
        .slice(..)
        .get_mapped_range()
        .unwrap()
        .as_chunks::<8>()
        .0
        .iter()
        .map(|p| half::f16::from_le_bytes([p[0], p[1]]).to_f32())
        .collect()
}

#[test]
#[ignore = "requires a GPU with float render targets"]
fn hdr_preview_scales_ui_and_limits_highlights_across_resizes_and_sdr_switch() {
    let gpu = gpu();
    let mut renderer = Renderer::new(
        &gpu.device,
        wgpu::TextureFormat::Bgra8Unorm,
        eframe::egui_wgpu::RendererOptions::default(),
    );
    renderer.prepare_format(&gpu.device, HDR_FORMAT);
    let mut preview = PreviewRenderer::default();
    let ctx = egui::Context::default();
    let frame = full_meter_bank(None);
    let stage = Stage::default();
    let tint = Color32::from_rgba_unmultiplied(180, 90, 30, 128);
    for (white, headroom, size, hdr) in [
        (1., 4., vec2(608., 342.), true),
        (1., 1., vec2(608., 342.), true),
        (3., 2., vec2(251., 447.), true),
        // The final SDR frame still paints into the extended surface.
        (3., 2., vec2(251., 447.), false),
    ] {
        let settings = Config {
            hdr,
            samples: 8,
            peak: 1000,
            ..Default::default()
        };
        let picture = Composition {
            settings: &settings,
            stage: &stage,
            frame: &frame,
            seconds: 0.,
            source_seconds: 0.,
            duration: 1.,
        };
        let target = HdrTarget {
            format: HDR_FORMAT,
            sdr_white: white,
            headroom,
        };
        let samples = preview_samples(settings.samples, |n| n == 4 && gpu.supports(n));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 512.))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let painter = ui.painter();
            let rect = Rect::from_min_size(pos2(8., 48.), size);
            preview.paint(
                painter,
                rect,
                &picture,
                &gpu,
                HdrState::Active(target),
                samples,
            );
            // Draw after the callback, exercising egui's pipeline restore too.
            let swatch = |x, color| {
                painter.rect_filled(Rect::from_min_size(pos2(x, 8.), vec2(32., 24.)), 0., color)
            };
            swatch(0., Color32::WHITE);
            swatch(0., Color32::from_white_alpha(128));
            swatch(32., tint);
            swatch(64., Color32::from_rgb_additive(255, 0, 0));
        });
        renderer.set_output_scale(white);
        let red = render_red(&gpu, &mut renderer, &ctx, out);
        let width = SIZE.width as usize;
        for (x, expected) in [(16, 1.), (48, egui::Rgba::from(tint).r()), (80, 1.)] {
            let value = red[16 * width + x] / white;
            assert!(
                (value - expected).abs() < 0.002,
                "x={x}, white={white}, got {value}, expected {expected}"
            );
        }
        let peak = red[48 * width..].iter().copied().fold(0.0_f32, f32::max) / white;
        if hdr && headroom > 1. {
            assert!(
                peak > 1.1 && peak <= headroom + 0.005,
                "peak={peak}, {target:?}"
            );
        } else {
            assert!((peak - 1.).abs() < 0.005, "peak={peak}, {target:?}");
        }
    }
}

const POSITION: [f32; 3] = [0.5, 0.5, 0.0];

fn full_scale_object() -> crate::backend::offline::Picture {
    labelled_object(None, crate::decoder::ContentHeadTracking::Unspecified)
}

fn labelled_object(
    channel_label: Option<&'static str>,
    tracking: crate::decoder::ContentHeadTracking,
) -> crate::backend::offline::Picture {
    use crate::{
        backend::offline::Picture,
        decoder::PlaybackKey,
        scene_view::{ObjectEnergy, ObjectView, SceneViewMirror},
    };
    let mirror = SceneViewMirror::new();
    let key = PlaybackKey::new(1, 0);
    let object = ObjectView {
        channel_label,
        tracking,
        active: true,
        gain: 1.,
        position: POSITION,
        energy: ObjectEnergy {
            frames: 480,
            sum_squares: 480.,
            peak: 1.,
        },
        ..Default::default()
    };
    mirror.write(key, [object], 0, 48000);
    let mut frame = Picture {
        scene: mirror.read(key).unwrap(),
        ..Default::default()
    };
    frame
        .meters
        .advance(&frame.scene, key, 48000, std::time::Instant::now());
    frame
}

#[test]
#[ignore = "requires a GPU with float render targets"]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the projected object is inside the fixed 640 by 512 target"
)]
fn rotating_hdr_labels_follow_the_cube_across_the_lamp_detail_threshold() {
    use crate::{
        decoder::ContentHeadTracking::{HeadRelative, SceneRelative},
        export::config::{Motion, REFERENCE_WHITE_NITS, Rolloff},
        scene3d::{params, scene::object_world_position},
    };
    let gpu = gpu();
    let mut renderer = Renderer::new(
        &gpu.device,
        wgpu::TextureFormat::Bgra8Unorm,
        eframe::egui_wgpu::RendererOptions::default(),
    );
    renderer.prepare_format(&gpu.device, HDR_FORMAT);
    let mut preview = PreviewRenderer::default();
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 512.));
    let surface = HdrState::Active(HdrTarget {
        format: HDR_FORMAT,
        sdr_white: 1.,
        headroom: 5.,
    });
    let mut sample = |frame: &crate::backend::offline::Picture, yaw, nits, rolloff| {
        let mut settings = Config {
            hdr: true,
            peak: 1000,
            meters: false,
            hud: false,
            trails: false,
            motion: Motion::Static,
            labels: true,
            ..Default::default()
        };
        settings.levels.objects = nits;
        settings.levels.rolloff = rolloff;
        let mut stage = Stage::default();
        stage.camera = stage.camera.with_angles(yaw, 0.);
        let picture = Composition {
            settings: &settings,
            stage: &stage,
            frame,
            seconds: 0.,
            source_seconds: 0.,
            duration: 1.,
        };
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                preview.paint(ui.painter(), rect, &picture, &gpu, surface, Some(4));
            },
        );
        let red = render_red(&gpu, &mut renderer, &ctx, out);
        // Sample the interior, including glyphs and unlit cells but excluding
        // the silhouette, whose coverage changes as the camera turns.
        let p = stage.camera.project(object_world_position(POSITION), rect);
        std::array::from_fn::<_, 144, _>(|i| {
            let x = p.x as usize + i % 12 - 6;
            let y = p.y as usize + i / 12 - 6;
            red[y * SIZE.width as usize + x] * REFERENCE_WHITE_NITS
        })
    };
    let letters = labelled_object(Some("Ltf"), SceneRelative);
    let number = labelled_object(None, HeadRelative);
    // At one projected point per cell the unlit cells stop being emitted.
    let pitch = params::OBJECT_EDGE * params::CHANNEL_LABEL_FACE_FILL / 17.;
    let boundary = (params::DEFAULT_ORTHO_HEIGHT / (540. * pitch))
        .acos()
        .to_degrees();
    for rolloff in [Rolloff::Hue, Rolloff::Luminance] {
        let before = sample(&letters, boundary - 0.001, 320, rolloff);
        let after = sample(&letters, boundary + 0.001, 320, rolloff);
        let change = before
            .iter()
            .zip(after)
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / 144.;
        eprintln!("{rolloff:?}: mean absolute red change at {boundary}° = {change} nit");
        assert!(change < 4., "lamp grid flashed by {change} nit");
        for (object, yaw) in [(&letters, 0.), (&letters, 45.), (&number, 0.)] {
            let low = sample(object, yaw, 80, rolloff);
            let high = sample(object, yaw, 320, rolloff);
            for (a, b) in low.into_iter().zip(high) {
                assert!((4. * a - b).abs() < 2., "{rolloff:?} at {yaw}°: {a} -> {b}");
            }
        }
    }
}

#[test]
fn right_tip_stops_at_the_clip_marker() {
    let settings = Config {
        right: true,
        hdr: true,
        ..Default::default()
    };
    let picture = Composition {
        frame: &full_scale_object(),
        stage: &Stage::default(),
        settings: &settings,
        seconds: 0.,
        source_seconds: 0.,
        duration: 1.,
    };
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 540.));
    let mut tip = Rect::NOTHING;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        },
        |ui| {
            picture.overlay(ui.painter(), rect, |r, _, _| tip = r);
        },
    );
    let marker = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == crate::theme::WARNING => Some(r.rect),
            _ => None,
        })
        .unwrap();
    assert!(tip.width() > 0. && (tip.right() - marker.left()).abs() < 0.01);
    out.textures_delta.clear();
}

/// Red in reference nits at the object's lit face and its meter tip. Red is
/// the strongest primary in both fill colours, and in a full white highlight.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the sample points are inside the fixed 640 by 512 target"
)]
fn highlight_red(gpu: &Gpu, settings: &Config, headroom: f32) -> (f32, f32) {
    use crate::export::config::REFERENCE_WHITE_NITS;
    let mut renderer = Renderer::new(
        &gpu.device,
        wgpu::TextureFormat::Bgra8Unorm,
        eframe::egui_wgpu::RendererOptions::default(),
    );
    renderer.prepare_format(&gpu.device, HDR_FORMAT);
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 512.));
    let mut stage = Stage::default();
    stage.camera = stage.camera.with_angles(0., 89.);
    let picture = Composition {
        settings,
        stage: &stage,
        frame: &full_scale_object(),
        seconds: 0.,
        source_seconds: 0.,
        duration: 1.,
    };
    let object = stage.camera.project(
        crate::scene3d::scene::object_world_position(POSITION),
        picture.stage_rect(rect),
    );
    let mut tip = None;
    let target = HdrTarget {
        format: HDR_FORMAT,
        sdr_white: 1.,
        headroom,
    };
    let mut preview = PreviewRenderer::default();
    let out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        },
        |ui| {
            // Locate the tip with the same text metrics as the compositor. The
            // opaque preview blit covers these measuring shapes.
            picture.overlay(ui.painter(), rect, |r, _, _| tip = Some(r.center()));
            preview.paint(
                ui.painter(),
                rect,
                &picture,
                gpu,
                HdrState::Active(target),
                Some(4),
            );
        },
    );
    let red = render_red(gpu, &mut renderer, &ctx, out);
    let sample = |p: egui::Pos2| {
        red[p.y as usize * SIZE.width as usize + p.x as usize] * REFERENCE_WHITE_NITS
    };
    (sample(object), sample(tip.unwrap()))
}

#[test]
#[ignore = "requires a GPU with float render targets"]
fn hdr_ceilings_hold_below_paper_and_beside_clip_markers() {
    use crate::export::config::{Motion, Rolloff};
    let gpu = gpu();
    let mut settings = Config {
        hdr: true,
        labels: false,
        motion: Motion::Static,
        ..Default::default()
    };
    settings.levels.rolloff = Rolloff::Hue;
    settings.levels.stage = 203;
    for (right, cap) in [(false, 80_u16), (true, 120), (true, 320)] {
        settings.right = right;
        settings.levels.objects = cap.into();
        settings.levels.tips = cap.into();
        let (object, tip) = highlight_red(&gpu, &settings, 5.);
        for nits in [object, tip] {
            assert!(
                (nits - f32::from(cap)).abs() < 1.,
                "right={right}, cap={cap}, object={object}, tip={tip}"
            );
        }
    }
}

#[test]
#[ignore = "requires a GPU with float render targets"]
fn hdr_preview_shows_full_brightness_as_soon_as_the_highlights_fit() {
    use crate::export::config::{Motion, REFERENCE_WHITE_NITS};
    let gpu = gpu();
    let settings = Config {
        hdr: true,
        labels: false,
        motion: Motion::Static,
        ..Default::default()
    };
    for headroom in [1., 2., 3., 4.2, 5.] {
        let (object, _) = highlight_red(&gpu, &settings, headroom);
        let expected = (headroom * REFERENCE_WHITE_NITS).min(600.);
        assert!(
            (object - expected).abs() < 1.,
            "{headroom}× showed {object} instead of {expected}"
        );
    }
}

#[test]
#[ignore = "requires a GPU with float render targets"]
fn hdr_lyrics_and_album_use_independent_white_and_peak() {
    use crate::export::config::{REFERENCE_WHITE_NITS, Rolloff};
    use crate::lyrics::{Assets, LyricsDocument, Mode, Style, TrackArtwork};
    use std::sync::Arc;
    let gpu = gpu();
    let mut renderer = Renderer::new(
        &gpu.device,
        wgpu::TextureFormat::Bgra8Unorm,
        eframe::egui_wgpu::RendererOptions::default(),
    );
    renderer.prepare_format(&gpu.device, HDR_FORMAT);
    let ctx = egui::Context::default();
    let mut preview = PreviewRenderer::default();
    let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 512.));
    let stage = Stage {
        assets: Some(Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]TEST[00:01]ABCD[00:02]"),
            art: Some(Arc::new(TrackArtwork {
                size: [2, 2],
                rgba: vec![255; 16],
            })),
            ..Default::default()
        })),
        ..Default::default()
    };
    let mut c = Config {
        hdr: true,
        peak: 400,
        lyrics: Style {
            mode: Mode::Page,
            lift: crate::lyrics::Lift::Off,
            ..Default::default()
        },
        ..Default::default()
    };
    c.levels.rolloff = Rolloff::Hue;
    for (cover, text, hot) in [(100_u16, 160_u16, 320_u16), (203, 80, 1000)] {
        c.levels.artwork = cover.into();
        c.levels.lyrics = text.into();
        c.levels.sung = hot.into();
        let picture = Composition {
            settings: &c,
            stage: &stage,
            frame: &crate::backend::offline::Picture::default(),
            seconds: 0.,
            source_seconds: 1.,
            duration: 2.,
        };
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                preview.paint(
                    ui.painter(),
                    rect,
                    &picture,
                    &gpu,
                    HdrState::Active(HdrTarget {
                        format: HDR_FORMAT,
                        sdr_white: 1.,
                        headroom: 5.,
                    }),
                    Some(4),
                );
            },
        );
        let red = render_red(&gpu, &mut renderer, &ctx, out);
        let nits = |x: usize, y: usize| red[y * 640 + x] * REFERENCE_WHITE_NITS;
        assert!((nits(108, 208) - f32::from(cover)).abs() < 1.);
        let mut peak = 0_f32;
        let mut remaining = 0_f32;
        let mut unsung_ink = f32::INFINITY;
        for y in 186..259 {
            for x in 216..480 {
                peak = peak.max(nits(x, y));
                if x >= 320 {
                    remaining = remaining.max(nits(x, y));
                    unsung_ink = unsung_ink.min(nits(x, y));
                }
            }
        }
        assert!((peak - f32::from(hot.min(400))).abs() < 1.5, "{peak} nits");
        assert!(
            (remaining - f32::from(text) * 0.94).abs() < 2.,
            "{remaining} nits"
        );
        assert!(
            unsung_ink < f32::from(text) * 0.07,
            "the remaining text must be dark on paper"
        );
    }
}
