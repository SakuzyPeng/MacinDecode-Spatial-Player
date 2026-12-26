use super::{composition::Composition, config::Config};
use crate::{
    scene3d::{
        gpu::{Highlights, SceneRenderer},
        mesh::MeshBuilder,
    },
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
    #[cfg(any(test, feature = "master-export"))]
    pub(super) fn headless() -> Result<Self, String> {
        let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
        setup
            .instance_descriptor
            .backend_options
            .dx12
            .shader_compiler = wgpu::Dx12Compiler::Fxc;
        let instance = wgpu::Instance::new(setup.instance_descriptor);
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: adapter.features()
                & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        Ok(Self {
            device,
            queue,
            adapter,
        })
    }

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

/// Meter tips `pack.wgsl` can light, one per meter slot.
const TIPS: usize = 24;
/// `MeterLights` in `pack.wgsl`: six rows of rects and levels, then a rect and
/// an emission per tip.
const LIGHTS: usize = 6 + 2 * TIPS;

/// How `fragment_linear` and `pack.wgsl` measure a colour's light: its
/// luminance, or its strongest primary.
pub(super) fn measure(colour: egui::Rgba, luminance: bool) -> f32 {
    if luminance {
        0.2126 * colour.r() + 0.7152 * colour.g() + 0.0722 * colour.b()
    } else {
        colour.r().max(colour.g()).max(colour.b())
    }
}

/// The scene and the overlay of one picture, ready for `pack.wgsl`: what the
/// export and the window's HDR preview share.
pub(super) struct Compositor {
    scene: SceneRenderer,
    mesh: MeshBuilder,
    ctx: egui::Context,
    ui: Renderer,
    overlay: wgpu::TextureView,
    meter_lights: wgpu::Buffer,
    size: [u32; 2],
}

impl Compositor {
    pub(super) fn new(gpu: &Gpu, samples: u32, size: [u32; 2]) -> Self {
        let device = &gpu.device;
        let scene = SceneRenderer::with_samples(device, wgpu::TextureFormat::Rgba16Float, samples);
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
        let meter_lights = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HDR light levels"),
            size: LIGHTS as u64 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            scene,
            mesh: MeshBuilder::default(),
            ctx,
            ui,
            overlay: Self::overlay(device, size),
            meter_lights,
            size,
        }
    }

    fn overlay(device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::TextureView {
        device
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
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    pub(super) fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if size != self.size {
            self.overlay = Self::overlay(device, size);
            self.size = size;
        }
    }

    /// Record the scene and the overlay of `picture` at this compositor's size.
    /// Returns the scene's resolved view and the overlay's own command buffers,
    /// which go ahead of `encoder`'s in the submission.
    #[allow(
        clippy::too_many_lines,
        clippy::cast_precision_loss,
        reason = "one recording of scene and overlay; dimensions are bounded by 4K"
    )]
    pub(super) fn record(
        &mut self,
        gpu: &Gpu,
        picture: &Composition,
        encoder: &mut wgpu::CommandEncoder,
    ) -> (wgpu::TextureView, Vec<wgpu::CommandBuffer>) {
        let size = self.size;
        let rect =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let stage = picture.stage_rect(rect);
        let callback = picture.geometry(rect, &mut self.mesh);
        let levels = picture
            .settings
            .hdr
            .then(|| picture.settings.levels.resolve(picture.settings.peak));
        let paper = levels.map_or(1.0, |l| l.stage);
        let color = egui::Rgba::from(theme::BACKGROUND);
        let clear = wgpu::Color {
            r: f64::from(color.r() * paper),
            g: f64::from(color.g() * paper),
            b: f64::from(color.b() * paper),
            a: 1.,
        };
        let highlights = levels.map_or_else(Highlights::default, |l| Highlights {
            paper: l.stage,
            objects: l.objects,
            trails: l.trails,
            luminance: f32::from(u8::from(l.luminance)),
            reference: measure(egui::Rgba::from(theme::ACCENT), l.luminance),
            padding: [0.; 3],
        });
        let scene = callback.record(
            &mut self.scene,
            &gpu.device,
            &gpu.queue,
            encoder,
            size,
            [stage.width(), stage.height()],
            clear,
            highlights,
        );
        let mut lights = [[0.0f32; 4]; LIGHTS];
        lights[3] = [stage.left(), stage.top(), stage.right(), stage.bottom()];
        if let Some(l) = levels {
            lights[4] = [l.stage, l.panel, l.peak, f32::from(u8::from(l.luminance))];
            lights[5] = [l.tips, 0., 0., 0.];
        } else {
            lights[4] = [1., 1., 0., 0.];
        }
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                time: Some(picture.seconds()),
                ..Default::default()
            },
            |ui| {
                let mut count = 0;
                let mut extent = egui::Rect::NOTHING;
                picture.overlay(ui.painter(), rect, |tip, emission, colour| {
                    if levels.is_some() && count < TIPS {
                        extent = extent.union(tip);
                        lights[6 + count] = [tip.left(), tip.top(), tip.right(), tip.bottom()];
                        lights[6 + TIPS + count] = [
                            emission,
                            f32::from(colour.r()) / 255.0,
                            f32::from(colour.g()) / 255.0,
                            f32::from(colour.b()) / 255.0,
                        ];
                        count += 1;
                    }
                });
                if count > 0 {
                    lights[0] = [extent.left(), extent.top(), extent.right(), extent.bottom()];
                    for (dst, colour) in lights[1..3].iter_mut().zip([theme::HOVER, theme::SURFACE])
                    {
                        *dst = colour.to_array().map(|byte| f32::from(byte) / 255.0);
                    }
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
            .update_buffers(&gpu.device, &gpu.queue, encoder, &jobs, &screen);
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
        (scene, cmds)
    }

    /// The inputs every `pack.wgsl` entry point reads, bindings 0, 1 and 4.
    pub(super) fn entries<'a>(
        &'a self,
        scene: &'a wgpu::TextureView,
    ) -> [wgpu::BindGroupEntry<'a>; 3] {
        [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&self.overlay),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: self.meter_lights.as_entire_binding(),
            },
        ]
    }
}

pub(super) fn pack_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("video color conversion"),
        source: wgpu::ShaderSource::Wgsl(include_str!("pack.wgsl").into()),
    })
}

pub struct Frames {
    gpu: Gpu,
    compositor: Compositor,
    pack: wgpu::ComputePipeline,
    uniform: wgpu::Buffer,
    packed: wgpu::Buffer,
    inputs: Option<wgpu::BindGroup>,
    available: Vec<wgpu::Buffer>,
    pending: VecDeque<Pending>,
}
#[derive(Clone, Copy)]
pub(super) enum FrameOutput {
    Pixels(macindecode_video_export::PixelFormat),
    ShotStatistics,
    #[cfg(feature = "master-export")]
    Rgba8,
}

impl FrameOutput {
    /// Compute entry point, packing code and readback size for one pass.
    fn layout(self, [width, height]: [u32; 2]) -> (&'static str, u32, u64) {
        use macindecode_video_export::PixelFormat;
        let area = u64::from(width) * u64::from(height);
        match self {
            Self::Pixels(PixelFormat::P010) => ("pack", 0, area * 3),
            Self::Pixels(PixelFormat::Yuv422P10) => ("pack", 1, area * 4),
            Self::Pixels(PixelFormat::P210) => ("pack", 2, area * 4),
            Self::ShotStatistics => (
                "analyze",
                0,
                24 * u64::from(width.div_ceil(32)) * u64::from(height.div_ceil(16)),
            ),
            #[cfg(feature = "master-export")]
            Self::Rgba8 => ("rgba8", 0, area * 4),
        }
    }
}

impl Frames {
    pub(super) fn new(gpu: Gpu, c: &Config, output: FrameOutput) -> Result<Self, String> {
        if !gpu.supports(c.samples) {
            return Err(format!(
                "GPU does not support {}× MSAA at the export format",
                c.samples
            ));
        }
        let [width, height] = c.size;
        let (entry, layout, bytes) = output.layout(c.size);
        let device = &gpu.device;
        if bytes > device.limits().max_storage_buffer_binding_size {
            return Err("Selected size exceeds GPU storage buffer limit".into());
        }
        let compositor = Compositor::new(&gpu, c.samples, c.size);
        let pack = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("video pack"),
            layout: None,
            module: &pack_shader(device),
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("video format"),
            contents: bytemuck::cast_slice(&[width, height, u32::from(c.hdr), layout]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let packed = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("export compute output"),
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
            compositor,
            pack,
            uniform,
            packed,
            inputs: None,
            available,
            pending: VecDeque::new(),
        })
    }
    pub fn send(
        &mut self,
        picture: &Composition,
        mut emit: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.available.is_empty() {
            self.receive(&mut emit)?;
        }
        let size = self.compositor.size;
        let gpu = &self.gpu;
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let (scene, cmds) = self.compositor.record(gpu, picture, &mut encoder);
        // The size never changes, so neither does the scene's resolved view.
        let inputs = self.inputs.get_or_insert_with(|| {
            let [scene, overlay, meters] = self.compositor.entries(&scene);
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("video inputs"),
                layout: &self.pack.get_bind_group_layout(0),
                entries: &[
                    scene,
                    overlay,
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.packed.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.uniform.as_entire_binding(),
                    },
                    meters,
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
        emit: &mut impl FnMut(&[u8]) -> Result<(), String>,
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
            emit(&data)?;
        }
        slot.buffer.unmap();
        self.available.push(slot.buffer);
        Ok(())
    }
    pub fn finish(
        &mut self,
        mut emit: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        while !self.pending.is_empty() {
            self.receive(&mut emit)?;
        }
        Ok(())
    }
}
