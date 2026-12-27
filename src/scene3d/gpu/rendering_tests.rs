//! Offscreen GPU checks for scene compositing and depth occlusion.
use super::*;
use crate::scene3d::skin::{
    BodyType, Skin,
    tests::{png, sample_image},
};
use crate::scene3d::{
    camera::Camera,
    scene::{self, SceneInput, SceneObject},
};
use eframe::egui::{PaintCallbackInfo, Rect, pos2};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 192;

fn texture(device: &wgpu::Device, format: wgpu::TextureFormat, samples: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene_regression_target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | if samples == 1 {
                wgpu::TextureUsages::COPY_SRC
            } else {
                wgpu::TextureUsages::empty()
            },
        view_formats: &[],
    })
}

fn callback(rect: Rect, skin: Option<&crate::scene3d::skin::Skin>) -> SceneCallback {
    let camera = Camera::default();
    let mut mesh = MeshBuilder::default();
    let objects = [
        SceneObject {
            display_number: 1,
            position: [-0.4, 0.2, -0.3],
            active: true,
            gain: 1.0,
            ..Default::default()
        },
        SceneObject {
            display_number: 2,
            head_locked: true,
            position: [0.3, 0.6, 0.2],
            active: true,
            gain: 0.1,
            ..Default::default()
        },
    ];
    scene::build(
        &mut mesh,
        &camera,
        rect.size(),
        SceneInput {
            objects: &objects,
            skin,
            show_element_numbers: true,
            has_lfe: true,
            ..Default::default()
        },
    );
    scene_callback(rect, &camera, &mesh)
}

fn scene_callback(rect: Rect, camera: &Camera, mesh: &MeshBuilder) -> SceneCallback {
    let mut callback =
        SceneCallback::new(mesh, camera.view_projection(rect.width() / rect.height()));
    callback.rect = rect;
    callback
}

fn viewport(pass: &mut wgpu::RenderPass<'_>, info: &PaintCallbackInfo) {
    let view = info.viewport_in_pixels();
    #[allow(
        clippy::cast_precision_loss,
        reason = "the test viewport fits exactly in f32"
    )]
    pass.set_viewport(
        view.left_px as f32,
        view.top_px as f32,
        view.width_px as f32,
        view.height_px as f32,
        0.0,
        1.0,
    );
    let clip = info.clip_rect_in_pixels();
    pass.set_scissor_rect(
        u32::try_from(clip.left_px).unwrap(),
        u32::try_from(clip.top_px).unwrap(),
        u32::try_from(clip.width_px).unwrap(),
        u32::try_from(clip.height_px).unwrap(),
    );
}

fn render(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    callback: &SceneCallback,
    reference: bool,
) -> Vec<u8> {
    let mut resources = CallbackResources::default();
    resources.insert(SceneRenderer::new(device, format));
    let output = texture(device, format, 1);
    draw(device, queue, &mut resources, &output, callback, reference);
    readback(device, queue, &output)
}

/// Submit one frame. The caller owns the renderer and output so the timing
/// loop can reuse both and keep synchronous readback outside the measurement.
fn draw(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    resources: &mut CallbackResources,
    output: &wgpu::Texture,
    callback: &SceneCallback,
    reference: bool,
) {
    let rect = callback.rect;
    let screen = ScreenDescriptor {
        size_in_pixels: [WIDTH, HEIGHT],
        pixels_per_point: 1.5,
    };
    let info = PaintCallbackInfo {
        viewport: rect,
        clip_rect: rect.shrink(2.0),
        pixels_per_point: screen.pixels_per_point,
        screen_size_px: screen.size_in_pixels,
    };
    let output_view = output.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let background = wgpu::Color {
        r: 0.5,
        g: 0.3,
        b: 0.2,
        a: 1.0,
    };
    if reference {
        let renderer = resources.get_mut::<SceneRenderer>().unwrap();
        let stream = &mut renderer.streams[callback.slot as usize];
        stream.reserve(device, callback.vertices.len() as u64);
        queue.write_buffer(
            &stream.uniforms,
            0,
            bytemuck::cast_slice(&callback.view_projection),
        );
        queue.write_buffer(
            &stream.vertices,
            0,
            bytemuck::cast_slice(&callback.vertices),
        );
        let colour = texture(device, output.format(), MSAA_SAMPLES);
        let depth = texture(device, DEPTH_FORMAT, MSAA_SAMPLES);
        let colour_view = colour.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("legacy_full_window_msaa"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &colour_view,
                depth_slice: None,
                resolve_target: Some(&output_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(background),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        viewport(&mut pass, &info);
        let stream = &renderer.streams[callback.slot as usize];
        pass.set_bind_group(0, &stream.bind_group, &[]);
        pass.set_vertex_buffer(0, stream.vertices.slice(..));
        for (pipeline, range) in [
            (&renderer.solid, &callback.solid),
            (&renderer.line, &callback.line),
            (&renderer.decal, &callback.decal),
            (&renderer.transparent, &callback.transparent),
        ] {
            pass.set_pipeline(pipeline);
            pass.draw(range.clone(), 0..1);
        }
    } else {
        let commands = callback.prepare(device, queue, &screen, &mut encoder, resources);
        assert!(commands.is_empty());
        let target = resources.get::<SceneRenderer>().unwrap().targets[callback.slot as usize]
            .as_ref()
            .unwrap();
        assert!(
            u64::from(target.size[0]) * u64::from(target.size[1])
                < u64::from(WIDTH) * u64::from(HEIGHT)
        );
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("single_sample_composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &output_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(background),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        viewport(&mut pass, &info);
        callback.paint(info, &mut pass, resources);
    }
    queue.submit([encoder.finish()]);
}

fn readback(device: &wgpu::Device, queue: &wgpu::Queue, output: &wgpu::Texture) -> Vec<u8> {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene_regression_readback"),
        size: u64::from(WIDTH) * u64::from(HEIGHT) * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        output.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let (send, receive) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            send.send(result).unwrap();
        });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    receive.recv().unwrap().unwrap();
    let bytes = readback.slice(..).get_mapped_range().unwrap().to_vec();
    readback.unmap();
    bytes
}

fn device_and_queue() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .unwrap();
    eprintln!("GPU scene regression: {:?}", adapter.get_info());
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap()
}

#[test]
#[ignore = "requires a GPU adapter; compares real offscreen MSAA and compositing"]
fn composite_preserves_scene_colours_occlusion_and_antialiasing() {
    let (device, queue) = device_and_queue();
    let skins = [BodyType::Steve, BodyType::Alex].map(|model| {
        let mut image = sample_image(model, false);
        for y in 8..16 {
            for x in 40..48 {
                image.put_pixel(x, y, image::Rgba([240, 30, 70, 128]));
            }
        }
        Skin::decode(&png(&image)).unwrap()
    });
    for skin in [None, Some(&skins[0]), Some(&skins[1])] {
        for format in [
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        ] {
            for rect in [
                Rect::from_min_max(pos2(12.25, 8.4), pos2(148.8, 121.9)),
                Rect::from_min_max(pos2(-12.0, -5.0), pos2(125.0, 115.0)),
                Rect::from_min_max(pos2(60.0, 40.0), pos2(185.0, 145.0)),
            ] {
                let callback = callback(rect, skin);
                let before = render(&device, &queue, format, &callback, true);
                let after = render(&device, &queue, format, &callback, false);
                let maximum = before
                    .iter()
                    .zip(&after)
                    .map(|(&a, &b)| a.abs_diff(b))
                    .max()
                    .unwrap();
                // An extra 8-bit resolve can round a channel by one level. Larger
                // changes indicate a colour-space, alpha, viewport, or depth error.
                assert!(
                    maximum <= 2,
                    "{format:?}, {rect:?}: maximum channel error {maximum}"
                );
                assert!(
                    after
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| pixel.as_slice() != &after[..4]),
                    "scene must contain visible geometry"
                );
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU adapter to check the room switch against the depth buffer"]
fn room_switch_keeps_footprints_visible_and_opens_the_dashed_edges_smoothly() {
    use crate::scene3d::{camera::Preset, room::RoomView, switch::InRoom};

    let (device, queue) = device_and_queue();
    let geometry =
        crate::room_package::RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST).unwrap();
    let room = RoomView::new(&geometry, Some(1.0));
    let rect = Rect::from_min_max(pos2(12.0, 10.0), pos2(150.0, 120.0));
    let build = |camera: &Camera, progress, objects: &[SceneObject<'_>]| {
        let mut mesh = MeshBuilder::default();
        scene::build(
            &mut mesh,
            camera,
            rect.size(),
            SceneInput {
                objects,
                room: Some(InRoom {
                    view: &room,
                    progress,
                }),
                ..Default::default()
            },
        );
        mesh
    };
    let capture = |camera: &Camera, mesh: &MeshBuilder| {
        let callback = scene_callback(rect, camera, mesh);
        render(
            &device,
            &queue,
            wgpu::TextureFormat::Rgba8Unorm,
            &callback,
            false,
        )
    };
    let changed_pixels = |a: &[u8], b: &[u8]| {
        a.as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .filter(|(a, b)| (0..3).any(|channel| a[channel].abs_diff(b[channel]) > 10))
            .count()
    };

    let camera = Camera::default();
    let object = SceneObject {
        position: [0.45, 0.32, 0.38],
        active: true,
        gain: 1.0,
        presence: 1.0,
        ..Default::default()
    };
    for progress in [0.31, 0.32] {
        let room_decals = build(&camera, progress, &[]).decal.len();
        let mut mesh = build(&camera, progress, &[object]);
        let with_mark = capture(&camera, &mesh);
        mesh.decal.truncate(room_decals);
        let visible = changed_pixels(&with_mark, &capture(&camera, &mesh));
        assert!(
            visible >= 4,
            "only {visible} footprint pixels visible at {progress}"
        );
    }

    // From directly behind, the old solid wire and the finished dashes
    // would have exactly equal depth. Adjacent frames must agree across
    // the handover, allowing a few MSAA samples to cross a pixel boundary.
    let mut back = Camera::default();
    back.apply_preset(Preset::Back, rect.width() / rect.height());
    back.advance(2.0);
    let before = capture(&back, &build(&back, 0.6999, &[]));
    let after = capture(&back, &build(&back, 0.7, &[]));
    let changed = changed_pixels(&before, &after);
    assert!(
        changed <= 10,
        "{changed} pixels jumped as the box finished opening its dashes"
    );
}

#[test]
#[ignore = "requires a GPU to sample the room cutaway across a grazing angle"]
fn room_surfaces_leave_the_view_without_a_step_during_orbit() {
    use crate::scene3d::{room::RoomView, switch::InRoom};
    let (device, queue) = device_and_queue();
    let geometry =
        crate::room_package::RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST).unwrap();
    let room = RoomView::new(&geometry, Some(1.5));
    let rect = Rect::from_min_max(pos2(4., 4.), pos2(164., 124.));
    let capture = |camera: Camera, alpha: Option<u8>| {
        let mut mesh = MeshBuilder::default();
        scene::build(
            &mut mesh,
            &camera,
            rect.size(),
            SceneInput {
                room: Some(InRoom::settled(&room)),
                ..Default::default()
            },
        );
        if let Some(alpha) = alpha {
            for vertex in &mut mesh.faded {
                vertex.colour[3] = alpha;
            }
        }
        render(
            &device,
            &queue,
            wgpu::TextureFormat::Rgba8Unorm,
            &scene_callback(rect, &camera, &mesh),
            false,
        )
    };
    let mut camera = Camera::default();
    for _ in 0..2 {
        for (yaw, pitch, dx, dy) in [
            (0., 15., 0.001, 0.),
            (90., 15., 0.001, 0.),
            (35., 0., 0., 0.001),
        ] {
            let before = capture(camera.with_angles(yaw - dx, pitch - dy), None);
            let after = capture(camera.with_angles(yaw + dx, pitch + dy), None);
            let changed = before
                .as_chunks::<4>()
                .0
                .iter()
                .zip(after.as_chunks::<4>().0)
                .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 10))
                .count();
            eprintln!(
                "{:?} at {yaw}° / {pitch}°: {changed} pixels changed",
                camera.projection_mode()
            );
            assert!(
                changed <= 24,
                "room cutaway changed {changed} pixels on a subpixel turn"
            );
        }
        // At this angle only the front wall is in the transition. Compare
        // its actual pixels with the same geometry forced clear and opaque.
        let mid = camera.with_angles(82.5, 20.);
        let clear = capture(mid, Some(0));
        let opaque = capture(mid, Some(255));
        let actual = capture(mid, None);
        let mut samples = 0.;
        let mut coverage = 0.;
        for ((a, b), c) in clear.into_iter().zip(opaque).zip(actual) {
            if a.abs_diff(b) > 40 {
                samples += 1.;
                coverage += f32::from(a.abs_diff(c)) / f32::from(a.abs_diff(b));
            }
        }
        assert!(samples > 100.);
        let mean = coverage / samples;
        assert!((0.42..0.51).contains(&mean), "mid-fade opacity {mean}");
        camera.toggle_projection();
    }
}

#[test]
#[ignore = "requires a GPU adapter to sample the rendered LFE face"]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "projected sample centres are checked against the readback image"
)]
fn square_lamp_letters_remain_distinct_at_two_viewing_scales() {
    let (device, queue) = device_and_queue();
    let rect = Rect::from_min_max(pos2(4., 4.), pos2(164., 124.));
    let cabinet = scene::LfeCabinet::for_slot(0, 1, None).unwrap();
    // Look at the exterior face so the listener cannot occlude the test pattern.
    for (height, yaw, pitch) in [(0.64, 180., 0.), (1.55, 148., 14.)] {
        let camera = Camera::from_state(
            serde_json::from_value(serde_json::json!({
                "azimuth_degrees": yaw, "elevation_degrees": pitch, "ortho_height": height,
                "target": cabinet.centre, "projection_mode": "Orthographic"
            }))
            .unwrap(),
        );
        let capture = |show| {
            let mut mesh = MeshBuilder::default();
            scene::build(
                &mut mesh,
                &camera,
                rect.size(),
                SceneInput {
                    has_lfe: true,
                    lfe_count: 1,
                    lfe_channel_labels: [Some("LFE"), None],
                    show_element_numbers: show,
                    ..Default::default()
                },
            );
            render(
                &device,
                &queue,
                wgpu::TextureFormat::Rgba8Unorm,
                &scene_callback(rect, &camera, &mesh),
                false,
            )
        };
        let blank = capture(false);
        let labelled = capture(true);
        // Seventeen columns including the two spaces. Compare every lamp
        // against the same unlabelled cabinet, including the unlit counters.
        let step = cabinet.size[0].min(cabinet.size[1]) / 17.
            * crate::scene3d::params::CHANNEL_LABEL_FACE_FILL;
        for (glyph, rows) in [
            [16, 16, 16, 16, 16, 16, 31],
            [31, 16, 16, 30, 16, 16, 16],
            [31, 16, 16, 30, 16, 16, 31],
        ]
        .into_iter()
        .enumerate()
        {
            for (row, bits) in (0_u8..7).zip(rows) {
                for col in 0_u8..5 {
                    let x = f32::from(u8::try_from(glyph).unwrap() * 6 + col) - 8.;
                    let [cx, cy, cz] = cabinet.centre;
                    let pos = camera.project(
                        [
                            cx - step * x,
                            cy + step * (3. - f32::from(row)),
                            cz - cabinet.size[2] / 2.
                                - crate::scene3d::params::OBJECT_LABEL_SURFACE_OFFSET,
                        ],
                        rect,
                    );
                    let (px, py) = ((pos.x * 1.5) as u32, (pos.y * 1.5) as u32);
                    assert!(px < WIDTH && py < HEIGHT);
                    let i = ((py * WIDTH + px) * 4) as usize;
                    let contrast = blank[i].saturating_sub(labelled[i]);
                    let lit = bits & (16 >> col) != 0;
                    assert_eq!(
                        contrast > 50,
                        lit,
                        "height={height}, glyph={glyph}, row={row}, col={col}, contrast={contrast}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU to read back the listener's fade over a near source"]
fn fading_the_body_preserves_clothing_and_reveals_the_source_behind_it() {
    use crate::scene3d::camera::Preset;

    let (device, queue) = device_and_queue();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut resources = CallbackResources::default();
    resources.insert(SceneRenderer::new(&device, format));
    let output = texture(&device, format, 1);
    let rect = Rect::from_min_max(pos2(4., 10.), pos2(164., 100.));
    let mut camera = Camera::default();
    camera.apply_preset(Preset::Listener, rect.aspect_ratio());
    camera.advance(1.);
    // The base layer is opaque, with a nearly transparent sleeve over it.
    let image = image::RgbaImage::from_pixel(64, 64, image::Rgba([20, 240, 20, 16]));
    let skin = Skin::decode(&png(&image)).unwrap();
    let cube = SceneObject {
        position: [-0.145, -0.345, 0.125],
        active: true,
        gain: 1.,
        loudness: 1.,
        presence: 1.,
        ..Default::default()
    };
    for skin in [None, Some(&skin)] {
        for yaw in [100.1, 110., 119.9] {
            camera.look([yaw, -60., 0.]);
            let mut mesh = MeshBuilder::default();
            scene::build(
                &mut mesh,
                &camera,
                rect.size(),
                SceneInput {
                    skin,
                    objects: &[cube],
                    hide_floor_marks: true,
                    ..Default::default()
                },
            );
            let mut capture = |mesh: &MeshBuilder| {
                let cb = scene_callback(rect, &camera, mesh);
                draw(&device, &queue, &mut resources, &output, &cb, false);
                readback(&device, &queue, &output)
            };
            assert!(!mesh.faded.is_empty());
            assert_eq!(!mesh.transparent.is_empty(), skin.is_some());
            let mixed = capture(&mesh);
            let fade = mesh.body_fade.take().unwrap();
            let full = capture(&mesh);
            mesh.solid.drain(..fade.solid_vertices);
            mesh.transparent.clear();
            let bare = capture(&mesh);
            // The near cube is itself translucent. At the end of the turn
            // the arm covers it, so the two views genuinely differ there.
            if yaw > 119. {
                mesh.faded.clear();
                let empty = capture(&mesh);
                let covered = bare
                    .iter()
                    .zip(empty)
                    .zip(&full)
                    .filter(|((b, e), f)| b.abs_diff(*e) > 40 && b.abs_diff(**f) > 40)
                    .count();
                assert!(covered > 100, "only {covered} covered colour channels");
            }
            assert!(bare.iter().zip(&full).any(|(a, b)| a.abs_diff(*b) > 80));
            for ((a, b), c) in bare.into_iter().zip(full).zip(mixed) {
                let expected = (1. - fade.opacity) * f32::from(a) + fade.opacity * f32::from(b);
                assert!(
                    (expected - f32::from(c)).abs() <= 3.,
                    "yaw {yaw}: {a} -> {b}, got {c}"
                );
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU for the depth-tested embedded display"]
fn rotating_past_the_embedded_caption_edge_does_not_pop_a_cube() {
    use crate::lyrics::{
        Assets, LyricsDocument, Mode, Style,
        layout::{Frame, Pose},
    };
    use crate::scene3d::screen;
    let (device, queue) = device_and_queue();
    let rect = Rect::from_min_max(pos2(0., 0.), pos2(168., 124.));
    let data = std::sync::Arc::new(Assets {
        lyrics: LyricsDocument::parse(b"[00:00]A"),
        ..Default::default()
    });
    let capture = |yaw, label, active, fade| {
        let style = Style {
            mode: Mode::Screen,
            fade,
            ..Default::default()
        };
        let mut layer = Frame::new(
            data.clone(),
            style,
            Pose::of(style),
            1000,
            0,
            rect.aspect_ratio(),
        );
        let (camera, board) = screen::place(
            Camera::default().with_angles(yaw, 0.),
            None,
            Some(&mut layer),
            0,
        );
        let object = SceneObject {
            position: [0.5, 0.55, 0.],
            active,
            gain: 1.,
            presence: 1.,
            display_number: 8,
            channel_label: label,
            ..Default::default()
        };
        let mut mesh = MeshBuilder::default();
        scene::build(
            &mut mesh,
            &camera,
            rect.size(),
            SceneInput {
                board,
                objects: &[object],
                show_element_numbers: true,
                hide_floor_marks: true,
                ..Default::default()
            },
        );
        let callback = scene_callback(rect, &camera, &mesh).with_lyrics(Some(layer));
        render(
            &device,
            &queue,
            wgpu::TextureFormat::Rgba8Unorm,
            &callback,
            false,
        )
    };
    // The old centre test toggled the entire cube where its projection
    // crossed x = 0.003 on the glass. Camera travel here is subpixel.
    let yaw = 55.556_618;
    for label in [None, Some("Ltf")] {
        let before = capture(yaw - 0.001, label, true, true);
        let after = capture(yaw + 0.001, label, true, true);
        let changed = before
            .as_chunks::<4>()
            .0
            .iter()
            .zip(after.as_chunks::<4>().0)
            .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 20))
            .count();
        eprintln!("{label:?} at {yaw}°: {changed} pixels jumped");
        assert!(
            changed <= 6,
            "{label:?}: {changed} pixels jumped on a subpixel turn"
        );

        // Fully inside the reading area the entire object, including its
        // marks, should be a single 48/255 blend against the display.
        let empty = capture(0., label, false, true);
        let opaque = capture(0., label, true, false);
        let faded = capture(0., label, true, true);
        assert!(opaque.iter().zip(&empty).any(|(a, b)| a.abs_diff(*b) > 20));
        for ((a, b), c) in empty.into_iter().zip(opaque).zip(faded) {
            let expected = (u16::from(a) * 207 + u16::from(b) * 48 + 127) / 255;
            assert!(
                expected.abs_diff(u16::from(c)) <= 3,
                "{label:?}: {a} -> {b}, got {c}"
            );
        }
    }
}

#[test]
#[ignore = "requires a GPU for the lyric texture and compositing pipeline"]
fn lyrics_render_timed_text_onto_the_scene() {
    use crate::lyrics::{
        Assets, LyricsDocument, Mode, Style,
        layout::{Frame, Pose},
    };
    let (device, queue) = device_and_queue();
    let rect = Rect::from_min_max(pos2(0., 0.), pos2(168., 124.));
    let data = std::sync::Arc::new(Assets {
        lyrics: LyricsDocument::parse("[00:00]新[00:01]世界[00:02]\n[00:00]Hello".as_bytes()),
        ..Assets::default()
    });
    for (mode, outside) in [
        (Mode::Subtitles, false),
        (Mode::Page, false),
        (Mode::Screen, false),
        (Mode::Wall, false),
        (Mode::Screen, true),
        (Mode::Wall, true),
    ] {
        let style = Style {
            mode,
            outside,
            ..Style::default()
        };
        let image = |ms, hovered| {
            let mut layer = Frame::new(
                data.clone(),
                style,
                Pose::of(style),
                ms,
                0,
                rect.aspect_ratio(),
            );
            layer.hovered = hovered;
            let (camera, board) =
                crate::scene3d::screen::place(Camera::default(), None, Some(&mut layer), 0);
            let mut mesh = MeshBuilder::default();
            if mode != Mode::Page {
                let viewport = layer.scene_rect(rect);
                scene::build(
                    &mut mesh,
                    &camera,
                    viewport.size(),
                    SceneInput {
                        board,
                        ..Default::default()
                    },
                );
            }
            let mut callback =
                scene_callback(layer.scene_rect(rect), &camera, &mesh).with_lyrics(Some(layer));
            callback.rect = rect;
            render(
                &device,
                &queue,
                wgpu::TextureFormat::Rgba8Unorm,
                &callback,
                false,
            )
        };
        let before = image(510, None);
        let after = image(1650, None);
        assert_ne!(before, after);
        assert_ne!(before, image(510, Some(0)), "{mode:?}, floating={outside}");
        assert_eq!(before, image(510, None));
    }
}

#[test]
#[ignore = "requires a GPU to sample the smaller copies of a cover"]
fn a_fine_drawing_on_the_front_wall_blends_instead_of_breaking_up() {
    use crate::lyrics::{
        Assets, Mode, Style, TrackArtwork,
        layout::{Frame, Pose},
    };
    let (device, queue) = device_and_queue();
    let rect = Rect::from_min_max(pos2(0., 0.), pos2(168., 124.));
    // Black and white lines one texel wide, many to a pixel on the wall.
    let lines = (0..512 * 512)
        .flat_map(|i| [[0, 0, 0, 255], [255; 4]][i % 2])
        .collect();
    let data = std::sync::Arc::new(Assets {
        art: Some(std::sync::Arc::new(TrackArtwork::new([512; 2], lines))),
        ..Assets::default()
    });
    let style = Style {
        mode: Mode::Subtitles,
        wall_cover: true,
        ..Style::default()
    };
    let mut layer = Frame::new(data, style, Pose::of(style), 0, 0, rect.aspect_ratio());
    let camera = Camera::default().with_angles(0., 12.);
    let (camera, board) = crate::scene3d::screen::place(camera, None, Some(&mut layer), 0);
    let viewport = layer.scene_rect(rect);
    let mut mesh = MeshBuilder::default();
    scene::build(
        &mut mesh,
        &camera,
        viewport.size(),
        SceneInput {
            board,
            ..Default::default()
        },
    );
    let (cover, plane) = (layer.cover.unwrap(), layer.cover_plane());
    let mut callback = scene_callback(viewport, &camera, &mesh).with_lyrics(Some(layer));
    callback.rect = rect;
    let image = render(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        &callback,
        false,
    );
    let pixel = |uv| {
        let [x, y, _, w] = plane.map(cover.lerp_inside(uv));
        let (x, y) = (f32::midpoint(1., x / w), f32::midpoint(1., -y / w));
        rect.lerp_inside(eframe::egui::vec2(x, y)) * 1.5
    };
    // The listener's head hides the lower part from behind.
    let area = Rect::from_two_pos(
        pixel(eframe::egui::vec2(0.1, 0.1)),
        pixel(eframe::egui::vec2(0.9, 0.35)),
    );
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "pixels of the small target"
    )]
    let [left, top, right, bottom] =
        [area.left(), area.top(), area.right(), area.bottom()].map(|v| v as usize);
    assert!(right > left + 20 && bottom > top + 8, "{area:?}");
    let levels = (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (y * WIDTH as usize + x) * 4))
        .map(|i| image[i]);
    let (low, high) = levels.fold((u8::MAX, 0), |(low, high), level| {
        (low.min(level), high.max(level))
    });
    // As much black as white in every pixel makes one even grey.
    assert!(low >= 112 && high <= 144, "{low}..{high}");
}

fn wall_line(rect: Rect, line: &str) -> SceneCallback {
    use crate::lyrics::{
        Assets, LyricsDocument, Mode, Style,
        layout::{Frame, Pose},
    };
    let style = Style {
        mode: Mode::Screen,
        ..Style::default()
    };
    let data = std::sync::Arc::new(Assets {
        lyrics: LyricsDocument::parse(format!("[00:00]{line}").as_bytes()),
        ..Assets::default()
    });
    let mut layer = Frame::new(data, style, Pose::of(style), 2_000, 0, rect.aspect_ratio());
    let camera = Camera::default().with_angles(0., 0.);
    let (camera, board) = crate::scene3d::screen::place(camera, None, Some(&mut layer), 0);
    let mut mesh = MeshBuilder::default();
    scene::build(
        &mut mesh,
        &camera,
        rect.size(),
        SceneInput {
            board,
            ..Default::default()
        },
    );
    scene_callback(rect, &camera, &mesh).with_lyrics(Some(layer))
}

/// Measure the same smooth glyph at eight subpixel offsets in one draw.
/// Its 48 one-texel stripes should average to half coverage. The empty
/// glyph beside it has solid ink just beyond the atlas's one-texel gap.
#[test]
#[ignore = "requires a GPU adapter to measure minified glyphs"]
#[allow(clippy::cast_precision_loss, reason = "small test texture coordinates")]
fn minified_glyphs_stay_temporally_stable_without_neighbor_bleed() {
    use crate::lyrics::paint::Vertex;
    use crate::scene3d::lyrics_gpu::Renderer;

    let (device, queue) = device_and_queue();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut scene = SceneRenderer::new(&device, format);
    scene.resize_target(&device, [WIDTH, HEIGHT], TargetSlot::Scene, false);
    let target = scene.targets[TargetSlot::Scene as usize].as_ref().unwrap();
    let mut renderer = Renderer::new(&device, format, MSAA_SAMPLES);

    let mut atlas = vec![0; 128 * 64 * 4];
    for y in 4..52 {
        for x in 4..126 {
            if (x < 52 && y % 2 == 0) || x >= 102 {
                atlas[(y * 128 + x) * 4 + 3] = 255;
            }
        }
    }
    let mut vertices = Vec::new();
    let mut quad = |x: f32, y: f32, width: f32, left: f32| {
        let letter = [left, 4., left + 48., 52.];
        for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [1., 1.], [0., 1.], [0., 0.]] {
            let clip = [
                2. * (x + width * u) / WIDTH as f32 - 1.,
                1. - 2. * (y + 8. * v) / HEIGHT as f32,
                0.5,
                1.,
            ];
            vertices.push(Vertex::test_glyph(
                clip,
                [left + 48. * u, 4. + 48. * v],
                letter,
            ));
        }
    };
    for phase in 0..8_u8 {
        let shift = f32::from(phase) / 8.;
        let y = 8. + f32::from(phase) * 20.;
        quad(8., y + shift, 8., 4.);
        quad(32., y + shift, 48., 4.);
        quad(96. + shift, y, 8., 53.);
    }
    renderer.prepare_test_glyphs(&device, &queue, [128, 64], &atlas, vertices);
    let output = texture(&device, format, 1);
    let view = output.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.paint(&mut target.begin(&mut encoder, &view, wgpu::Color::BLACK));
    queue.submit([encoder.finish()]);
    let pixels = readback(&device, &queue, &output);
    let red = |x: usize, y: usize| pixels[(y * WIDTH as usize + x) * 4];
    for left in [8, 32] {
        let means = std::array::from_fn::<_, 8, _>(|phase| {
            let top = 10 + phase * 20;
            let mut sum = 0.;
            for y in top..top + 4 {
                for x in left + 2..left + 6 {
                    sum += f32::from(red(x, y));
                }
            }
            sum / (16. * 255.)
        });
        let low = means.into_iter().fold(f32::INFINITY, f32::min);
        let high = means.into_iter().fold(f32::NEG_INFINITY, f32::max);
        eprintln!("Smooth glyph coverage at x={left}: {means:?}");
        assert!(low > 0.38 && high < 0.62 && high - low < 0.08, "{means:?}");
    }
    for y in 0..HEIGHT as usize {
        for x in 94..108 {
            assert_eq!(red(x, y), 0, "neighbour bled into empty glyph at {x}, {y}");
        }
    }
}

/// At this scale each pixel covers more than three dots. A one-dot stroke
/// must survive wherever earlier lines left space for it in the atlas.
#[test]
#[ignore = "requires a GPU adapter to compare glyph coverage after a seek"]
fn small_wall_glyphs_are_independent_of_atlas_history() {
    let (device, queue) = device_and_queue();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let rect = Rect::from_min_max(pos2(0., 0.), pos2(150., 124.));
    let output = texture(&device, format, 1);
    let line = wall_line(rect, &"| ".repeat(48));
    let mut blank = wall_line(rect, "|");
    blank.lyrics.as_mut().unwrap().rows.clear();
    let paper = render(&device, &queue, format, &blank, false);
    let direct = render(&device, &queue, format, &line, false);
    assert!(direct.iter().zip(&paper).any(|(a, b)| a.abs_diff(*b) > 3));
    for previous in ["(a", "T", "问"] {
        let mut resources = CallbackResources::default();
        resources.insert(SceneRenderer::new(&device, format));
        draw(
            &device,
            &queue,
            &mut resources,
            &output,
            &wall_line(rect, previous),
            false,
        );
        draw(&device, &queue, &mut resources, &output, &line, false);
        let played = readback(&device, &queue, &output);
        assert!(
            played.iter().zip(&direct).all(|(a, b)| a.abs_diff(*b) <= 1),
            "{previous}"
        );
    }
}

/// The dots of the pixel face hardly ever fill whole pixels on a wall. Equal
/// strokes still have to come out equal, or the letters break up.
#[test]
#[ignore = "requires a GPU adapter to draw letters on a wall"]
fn equal_strokes_on_the_front_wall_get_the_same_ink() {
    use crate::lyrics::{fonts, paint};
    let (device, queue) = device_and_queue();
    // The letters are large enough for a dot to be more than a pixel, and then
    // so small that it is less.
    for (count, width, slack) in [(13, 168., 0.04), (13, 149., 0.04), (30, 140., 0.25)] {
        // None reaches into the place of another.
        let line = format!("l{}", " l".repeat(count - 1));
        let rect = Rect::from_min_max(pos2(0., 0.), pos2(width, 124.));
        // One picture of the wall with its letters, and one without.
        let mut callback = wall_line(rect, &line);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let with = render(&device, &queue, format, &callback, false);
        let layer = callback.lyrics.as_mut().unwrap();
        let mut quads = Vec::new();
        paint::paint(layer, [width * 1.5, 186.], &mut fonts::atlas(), &mut quads);
        layer.rows.clear();
        let without = render(&device, &queue, format, &callback, false);
        // The ink that each letter has got, around where it stands.
        let strokes: Vec<f32> = quads
            .chunks(6)
            .filter(|quad| quad[0].is_dotted())
            .map(|quad| {
                let mut area = Rect::NOTHING;
                for [x, y, _, w] in quad.iter().map(|vertex| vertex.clip) {
                    area.extend_with(pos2((1. + x / w) * width * 0.75, (1. - y / w) * 93.));
                }
                let mut ink = 0.;
                for y in 0..186_u16 {
                    for x in 0..252_u16 {
                        if area.contains(pos2(f32::from(x) + 0.5, f32::from(y) + 0.5)) {
                            let at = (usize::from(y) * WIDTH as usize + usize::from(x)) * 4;
                            ink += f32::from(with[at].saturating_sub(without[at]));
                        }
                    }
                }
                ink
            })
            .collect();
        assert_eq!(strokes.len(), count);
        let total: f32 = strokes.iter().sum();
        for ink in &strokes {
            let share = ink / total * f32::from(u8::try_from(count).unwrap());
            assert!(
                (share - 1.).abs() < slack,
                "{count} in {width}: {strokes:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires a GPU adapter for alternating SDR preview and thumbnail draws"]
fn playback_bar_thumbnail_shows_levels_without_replacing_the_preview_target() {
    use crate::scene3d::thumbnail;
    let (device, queue) = device_and_queue();
    let preview = callback(Rect::from_min_max(pos2(4., 4.), pos2(155., 115.)), None);
    let thumb = |loudness| {
        let camera = thumbnail::camera();
        let mut mesh = MeshBuilder::default();
        let rect = Rect::from_min_size(pos2(10., 10.), eframe::egui::Vec2::splat(thumbnail::SIDE));
        let object = SceneObject {
            active: true,
            gain: 1.,
            presence: 1.,
            position: [0.7, 0., -0.6],
            loudness,
            ..Default::default()
        };
        scene::build(
            &mut mesh,
            &camera,
            rect.size(),
            thumbnail::input(&[object], &[], crate::head_tracking::Quaternion::default()),
        );
        scene_callback(rect, &camera, &mesh).for_thumbnail()
    };
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        let mut resources = CallbackResources::default();
        resources.insert(SceneRenderer::new(&device, format));
        let output = texture(&device, format, 1);
        let mut paint = |frame: &SceneCallback| {
            draw(&device, &queue, &mut resources, &output, frame, false);
            let target = resources.get::<SceneRenderer>().unwrap().targets[frame.slot as usize]
                .as_ref()
                .unwrap()
                .scene
                .view
                .clone();
            (target, readback(&device, &queue, &output))
        };
        let (large, original) = paint(&preview);
        let (small, quiet) = paint(&thumb(0.01));
        let (next_large, next_image) = paint(&preview);
        let (next_small, loud) = paint(&thumb(1.));
        assert_eq!(large, next_large);
        assert_eq!(small, next_small);
        assert_ne!(large, small);
        assert!(original == next_image, "the preview changed");
        assert!(quiet != loud, "SDR thumbnail lost the level cue");
    }
}

/// What a passage between two pages draws over: each scene with the place that
/// it is shown in, as egui would call them, by their points.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test pixels are small and positive"
)]
fn passage_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    resources: &mut CallbackResources,
    format: wgpu::TextureFormat,
    scenes: &[(&SceneCallback, Rect)],
) -> impl Fn(f32, f32) -> [u8; 3] + use<> {
    let screen = ScreenDescriptor {
        size_in_pixels: [WIDTH, HEIGHT],
        pixels_per_point: 1.5,
    };
    let output = texture(device, format, 1);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    for (scene, _) in scenes {
        scene.prepare(device, queue, &screen, &mut encoder, resources);
    }
    let view = output.create_view(&wgpu::TextureViewDescriptor::default());
    let mut pass = encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("passage"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear_colour(PAPER, format)),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        })
        .forget_lifetime();
    for (scene, at) in scenes {
        let info = PaintCallbackInfo {
            viewport: *at,
            clip_rect: *at,
            pixels_per_point: screen.pixels_per_point,
            screen_size_px: screen.size_in_pixels,
        };
        viewport(&mut pass, &info);
        scene.paint(info, &mut pass, resources);
    }
    drop(pass);
    queue.submit([encoder.finish()]);
    let pixels = readback(device, queue, &output);
    move |x: f32, y: f32| {
        let at = ((y * 1.5) as u32 * WIDTH + (x * 1.5) as u32) as usize * 4;
        [0, 1, 2].map(|i| pixels[at + i])
    }
}

const PAPER: eframe::egui::Color32 = eframe::egui::Color32::from_rgb(248, 243, 234);

/// Boxes of these sizes round the origin, and nothing else.
fn boxes(at: Rect, camera: &Camera, sizes: &[([f32; 3], eframe::egui::Color32)]) -> SceneCallback {
    use crate::scene3d::mesh::{Rgb, ViewContext};
    let view = ViewContext {
        direction: camera.direction(),
        degeneracy: 0.,
        world_units_per_point: 0.01,
        eye: None,
        ink: Rgb::from_color32(eframe::egui::Color32::BLACK),
        stage: Rgb::from_color32(PAPER),
    };
    let mut mesh = MeshBuilder::default();
    for (size, colour) in sizes {
        mesh.add_box([0.; 3], *size, Rgb::from_color32(*colour), &view);
    }
    scene_callback(at, camera, &mesh)
}

/// On its way to the stage the scene is shown smaller than it is drawn. Its
/// lines get fainter there, and do not break up into dashes.
#[test]
#[ignore = "requires a GPU adapter to scale a scene"]
fn a_thin_line_stays_whole_in_a_smaller_picture_of_its_scene() {
    use eframe::egui::Color32;
    let (device, queue) = device_and_queue();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let own = Rect::from_min_max(pos2(4., 4.), pos2(154., 104.));
    // The camera's angles make it slant across the rows of the picture.
    let camera = Camera::default().with_angles(35., 25.);
    let line = boxes(own, &camera, &[([1.6, 0.012, 0.012], Color32::BLACK)]);
    for scale in [1., 0.62, 0.41, 0.3] {
        let mut resources = CallbackResources::default();
        resources.insert(SceneRenderer::new(&device, format));
        let at = Rect::from_center_size(own.center(), own.size() * scale);
        let shown = passage_frame(&device, &queue, &mut resources, format, &[(&line, at)]);
        // How dark each column of pixels is, all over the line's length.
        let mut columns = Vec::new();
        for i in -16..=16_i16 {
            let x = own.center().x + f32::from(i) / 1.5 * scale;
            let mut dark = 0.;
            for j in 0..150_u8 {
                let y = 4. + (f32::from(j) + 0.5) / 1.5;
                dark += f32::from(PAPER.g().saturating_sub(shown(x, y)[1]));
            }
            columns.push(dark);
        }
        let mean = columns.iter().sum::<f32>() / 33.;
        let faintest = columns.iter().copied().fold(f32::MAX, f32::min);
        assert!(mean > 20., "{scale}: {mean}");
        assert!(faintest > 0.55 * mean, "{scale}: {columns:?}");
    }
}

/// A passage to or from the stage draws the stage's scene smaller than it was
/// recorded and the thumbnail's over it, both in one frame.
#[test]
#[ignore = "requires a GPU adapter to draw two scenes in one frame"]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test pixels are small and positive"
)]
fn two_scenes_dissolve_in_one_frame_and_one_of_them_is_scaled() {
    use eframe::egui::Color32;
    let (device, queue) = device_and_queue();
    let [red, green] = [[200, 40, 30], [30, 160, 60]].map(|c| Color32::from_rgb(c[0], c[1], c[2]));
    // A square of one colour over the middle of a view, and nothing else.
    let front = Camera::default().with_angles(0., 0.);
    let square = |colour, at| boxes(at, &front, &[([1.2; 3], colour)]);
    let own = Rect::from_min_max(pos2(4., 4.), pos2(154., 104.));
    let half = Rect::from_center_size(own.center(), own.size() / 2.);
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        let mut resources = CallbackResources::default();
        resources.insert(SceneRenderer::new(&device, format));
        let mut frame = |scenes: &[(&SceneCallback, Rect)]| {
            passage_frame(&device, &queue, &mut resources, format, scenes)
        };
        let near =
            |a: [u8; 3], b: [u8; 3], by: u8| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by);
        let paper = [PAPER.r(), PAPER.g(), PAPER.b()];
        let (cx, cy) = (own.center().x, own.center().y);
        let large = square(red, own);
        let small = |amount| {
            square(green, half)
                .for_thumbnail()
                .dissolving(amount, PAPER)
        };
        let alone = frame(&[(&large, own)]);
        // Half as large in half the rectangle, with the same colours.
        let scaled = frame(&[(&large, half)]);
        let (mut inside, mut outside) = (0, 0);
        for i in -30..=30_i16 {
            let d = f32::from(i);
            let (one, two) = (alone(cx + 2. * d, cy), scaled(cx + d, cy));
            if near(one, alone(cx + 2. * d - 3., cy), 2)
                && near(one, alone(cx + 2. * d + 3., cy), 2)
            {
                assert!(near(one, two, 3), "{format:?} at {d}: {one:?} {two:?}");
                *(if near(one, paper, 2) {
                    &mut outside
                } else {
                    &mut inside
                }) += 1;
            }
        }
        assert!(inside > 8 && outside > 8, "{inside} {outside}");
        // Neither scene is drawn from the other's buffers, and the second
        // covers the first by the amount asked for, its ground included.
        let whole = frame(&[(&large, half), (&small(1.), half)]);
        let none = frame(&[(&large, half), (&small(0.), half)]);
        let middle = frame(&[(&large, half), (&small(0.5), half)]);
        assert!(
            whole(cx, cy)[1] > whole(cx, cy)[0] + 60,
            "{:?}",
            whole(cx, cy)
        );
        assert!(near(whole(cx - 35., cy), paper, 2));
        for (x, y) in [(cx, cy), (cx - 35., cy), (cx + 5., cy - 5.)] {
            assert!(near(none(x, y), scaled(x, y), 1));
            let [a, b] = [scaled(x, y), whole(x, y)];
            let expected = [0, 1, 2].map(|i| {
                let [a, b] = [a[i], b[i]].map(|v| f32::from(v) / 255.);
                // Blending is linear in light where the target is.
                let half = if format.is_srgb() {
                    let [a, b] = [a, b].map(|v| ((v + 0.055) / 1.055).powf(2.4));
                    1.055 * f32::midpoint(a, b).powf(1. / 2.4) - 0.055
                } else {
                    f32::midpoint(a, b)
                };
                (half * 255.).round() as u8
            });
            let actual = middle(x, y);
            assert!(near(actual, expected, 3), "{actual:?} for {expected:?}");
        }
    }
}

/// The playback bar's thumbnail: a full object budget drawn at 60 points,
/// timed for the mesh build and the render, and saved for a look when
/// `MACINDECODE_SCREEN_DIR` is set.
#[test]
#[ignore = "requires a GPU adapter to render the playback bar thumbnail"]
#[allow(
    clippy::cast_precision_loss,
    reason = "slot indexes are below the object budget"
)]
fn the_playback_bar_thumbnail_draws_a_full_scene_cheaply() {
    use crate::scene3d::thumbnail;
    let (device, queue) = device_and_queue();
    let objects: Vec<SceneObject> = (0..crate::scene_view::MAX_VIEW_OBJECTS)
        .map(|slot| {
            let angle = slot as f32 * 0.6;
            SceneObject {
                display_number: slot as u64 + 1,
                element_id: slot as u64 + 1,
                position: [
                    angle.sin() * 0.8,
                    angle.cos() * 0.8,
                    (slot % 3) as f32 * 0.4 - 0.2,
                ],
                active: true,
                gain: 0.8,
                loudness: 0.5 / (slot as f32 + 1.0),
                presence: 1.0,
                ..Default::default()
            }
        })
        .collect();
    let camera = thumbnail::camera();
    let rect = Rect::from_min_size(
        pos2(10.0, 10.0),
        eframe::egui::vec2(thumbnail::SIDE, thumbnail::SIDE),
    );
    let mut mesh = MeshBuilder::default();
    let started = std::time::Instant::now();
    let rounds = 200;
    for _ in 0..rounds {
        scene::build(
            &mut mesh,
            &camera,
            rect.size(),
            thumbnail::input(
                &objects,
                &[0.5],
                crate::head_tracking::Quaternion::default(),
            ),
        );
    }
    let build = started.elapsed() / rounds;
    let callback = scene_callback(rect, &camera, &mesh).for_thumbnail();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut resources = CallbackResources::default();
    resources.insert(SceneRenderer::new(&device, format));
    let output = texture(&device, format, 1);
    draw(&device, &queue, &mut resources, &output, &callback, false);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..rounds {
        draw(&device, &queue, &mut resources, &output, &callback, false);
    }
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let per_frame = started.elapsed() / rounds;
    eprintln!(
        "thumbnail: mesh build {build:?}, warm render {per_frame:?} per frame over {rounds} submissions"
    );
    let image = readback(&device, &queue, &output);
    if let Ok(dir) = std::env::var("MACINDECODE_SCREEN_DIR") {
        let rgba = image::RgbaImage::from_raw(WIDTH, HEIGHT, image.clone()).unwrap();
        rgba.save(std::path::Path::new(&dir).join("thumbnail-gpu.png"))
            .unwrap();
    }
    // The 60 pt square at (10,10) covers [15,105) on both axes at 1.5x.
    let pixel = |x: u32, y: u32| {
        let i = ((y * WIDTH + x) * 4) as usize;
        [image[i], image[i + 1], image[i + 2]]
    };
    let clear = pixel(WIDTH - 1, HEIGHT - 1);
    let mut painted = false;
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            if pixel(x, y) != clear {
                assert!((15..105).contains(&x) && (15..105).contains(&y));
                painted = true;
            }
        }
    }
    assert!(painted);
}
