use super::{composition::Composition, config::Config};
use crate::{
    scene3d::{gpu::SceneRenderer, mesh::MeshBuilder},
    theme,
};
use eframe::{
    egui,
    egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor},
    wgpu,
};
use std::{collections::VecDeque, sync::mpsc};
use wgpu::util::DeviceExt as _;

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::Adapter,
}
impl Gpu {
    pub fn supports(&self, n: u32) -> bool {
        [
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureFormat::Depth24Plus,
        ]
        .iter()
        .all(|f| {
            let flags = if self
                .device
                .features()
                .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
            {
                self.adapter.get_texture_format_features(*f)
            } else {
                f.guaranteed_format_features(self.device.features())
            };
            flags.flags.sample_count_supported(n)
        })
    }
}
struct Pending {
    buffer: wgpu::Buffer,
    ready: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    submission: wgpu::SubmissionIndex,
}
pub struct Frames {
    gpu: Gpu,
    scene: SceneRenderer,
    mesh: MeshBuilder,
    ctx: egui::Context,
    ui: Renderer,
    overlay: wgpu::TextureView,
    pack: wgpu::ComputePipeline,
    uniform: wgpu::Buffer,
    meter_lights: wgpu::Buffer,
    packed: wgpu::Buffer,
    inputs: Option<wgpu::BindGroup>,
    available: Vec<wgpu::Buffer>,
    pending: VecDeque<Pending>,
    size: [u32; 2],
    image_bytes: usize,
}
const fn pixel_layout(pixel_format: macindecode_video_export::PixelFormat) -> u32 {
    match pixel_format {
        macindecode_video_export::PixelFormat::P010 => 0,
        macindecode_video_export::PixelFormat::Yuv422P10 => 1,
        macindecode_video_export::PixelFormat::P210 => 2,
    }
}

impl Frames {
    pub fn new(
        gpu: Gpu,
        c: &Config,
        pixel_format: macindecode_video_export::PixelFormat,
    ) -> Result<Self, String> {
        if !gpu.supports(c.samples) {
            return Err(format!(
                "GPU does not support {}× MSAA at the export format",
                c.samples
            ));
        }
        let [width, height] = c.size;
        let layout = pixel_layout(pixel_format);
        let image_bytes = width as usize * height as usize * if layout == 0 { 3 } else { 4 };
        let bytes = image_bytes as u64
            + 12 * u64::from(width.div_ceil(32)) * u64::from(height.div_ceil(16));
        let device = &gpu.device;
        if bytes > device.limits().max_storage_buffer_binding_size {
            return Err("Selected size exceeds GPU storage buffer limit".into());
        }
        let scene =
            SceneRenderer::with_samples(device, wgpu::TextureFormat::Rgba16Float, c.samples);
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let ui = Renderer::new(
            device,
            wgpu::TextureFormat::Rgba8Unorm,
            RendererOptions {
                dithering: false,
                ..Default::default()
            },
        );
        let overlay = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("export overlay"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("video color conversion"),
            source: wgpu::ShaderSource::Wgsl(include_str!("pack.wgsl").into()),
        });
        let pack = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("video pack"),
            layout: None,
            module: &shader,
            entry_point: Some("pack"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("video format"),
            contents: bytemuck::cast_slice(&[width, height, u32::from(c.hdr), layout]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let meter_lights = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HDR meter peaks"),
            size: 50 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let packed = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("encoded pixels and L1"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let available = (0..3)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("video readback"),
                    size: bytes,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })
            .collect();
        Ok(Self {
            gpu,
            scene,
            mesh: MeshBuilder::default(),
            ctx,
            ui,
            overlay,
            pack,
            uniform,
            meter_lights,
            packed,
            inputs: None,
            available,
            pending: VecDeque::new(),
            size: c.size,
            image_bytes,
        })
    }
    #[allow(
        clippy::too_many_lines,
        clippy::cast_precision_loss,
        reason = "a single GPU submission records scene, overlay, conversion and readback; dimensions are bounded by 4K"
    )]
    pub fn send(
        &mut self,
        picture: &Composition,
        mut emit: impl FnMut(&[u8], [u16; 3]) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.available.is_empty() {
            self.receive(&mut emit)?;
        }
        let size = self.size;
        let rect =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let stage = picture.stage_rect(rect);
        let callback = picture.geometry(rect, &mut self.mesh);
        let gpu = &self.gpu;
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let color = egui::Rgba::from(theme::BACKGROUND);
        let clear = wgpu::Color {
            r: f64::from(color.r()),
            g: f64::from(color.g()),
            b: f64::from(color.b()),
            a: 1.,
        };
        let headroom = if picture.settings.hdr {
            picture.settings.peak as f32 / 203. - 1.
        } else {
            0.
        };
        let scene = callback.record(
            &mut self.scene,
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            size,
            [stage.width(), stage.height()],
            clear,
            headroom,
        );
        let mut lights = [[0.0f32; 4]; 50];
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                time: Some(picture.seconds),
                ..Default::default()
            },
            |ui| {
                let mut count = 0;
                let mut extent = egui::Rect::NOTHING;
                picture.overlay(ui.painter(), rect, |tip, strength, colour| {
                    if headroom > 0. {
                        extent = extent.union(tip);
                        lights[2 + count] = [tip.left(), tip.top(), tip.right(), tip.bottom()];
                        lights[26 + count] = [
                            headroom * strength,
                            f32::from(colour.r()) / 255.0,
                            f32::from(colour.g()) / 255.0,
                            f32::from(colour.b()) / 255.0,
                        ];
                        count += 1;
                    }
                });
                if count > 0 {
                    lights[0] = [extent.left(), extent.top(), extent.right(), extent.bottom()];
                    // Both meter banks draw every fill over a HOVER track; the
                    // shader reads a tip's coverage from where it lies between the two.
                    let track = theme::HOVER;
                    lights[1] = [
                        f32::from(track.r()) / 255.0,
                        f32::from(track.g()) / 255.0,
                        f32::from(track.b()) / 255.0,
                        1.0,
                    ];
                }
            },
        );
        gpu.queue
            .write_buffer(&self.meter_lights, 0, bytemuck::cast_slice(&lights));
        let jobs = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: out.pixels_per_point,
        };
        for (id, diff) in &out.textures_delta.set {
            for delta in diff {
                self.ui.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let cmds = self
            .ui
            .update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("video overlay"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.overlay,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.ui.render(&mut pass, &jobs, &screen);
        }
        for id in &out.textures_delta.free {
            self.ui.free_texture(id);
        }
        out.textures_delta.clear();
        let inputs = self.inputs.get_or_insert_with(|| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("video inputs"),
                layout: &self.pack.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&scene),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.overlay),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.packed.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: self.meter_lights.as_entire_binding(),
                    },
                ],
            })
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pack);
            pass.set_bind_group(0, &*inputs, &[]);
            pass.dispatch_workgroups(size[0].div_ceil(32), size[1].div_ceil(16), 1);
        }
        let buffer = self.available.pop().unwrap();
        encoder.copy_buffer_to_buffer(&self.packed, 0, &buffer, 0, self.packed.size());
        let submission = gpu.queue.submit(cmds.into_iter().chain([encoder.finish()]));
        let (tx, ready) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.pending.push_back(Pending {
            buffer,
            ready,
            submission,
        });
        Ok(())
    }
    fn receive(
        &mut self,
        emit: &mut impl FnMut(&[u8], [u16; 3]) -> Result<(), String>,
    ) -> Result<(), String> {
        let slot = self.pending.pop_front().ok_or("Empty GPU readback queue")?;
        self.gpu
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(slot.submission),
                timeout: None,
            })
            .map_err(|e| e.to_string())?;
        slot.ready
            .recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        {
            let data = slot
                .buffer
                .slice(..)
                .get_mapped_range()
                .map_err(|e| e.to_string())?;
            let (image, stats) = data.split_at(self.image_bytes);
            let mut lo = 4095;
            let mut hi = 0;
            let mut sum = 0u64;
            for tile in bytemuck::cast_slice::<u8, u32>(stats).as_chunks::<3>().0 {
                lo = lo.min(tile[0]);
                hi = hi.max(tile[1]);
                sum += u64::from(tile[2]);
            }
            let pixels = u64::from(self.size[0]) * u64::from(self.size[1]);
            emit(
                image,
                [
                    u16::try_from(lo).map_err(|_| "Invalid GPU L1 minimum")?,
                    u16::try_from(hi).map_err(|_| "Invalid GPU L1 maximum")?,
                    u16::try_from((sum + pixels / 2) / pixels)
                        .map_err(|_| "Invalid GPU L1 mean")?,
                ],
            )?;
        }
        slot.buffer.unmap();
        self.available.push(slot.buffer);
        Ok(())
    }
    pub fn finish(
        &mut self,
        mut emit: impl FnMut(&[u8], [u16; 3]) -> Result<(), String>,
    ) -> Result<(), String> {
        while !self.pending.is_empty() {
            self.receive(&mut emit)?;
        }
        Ok(())
    }
}
