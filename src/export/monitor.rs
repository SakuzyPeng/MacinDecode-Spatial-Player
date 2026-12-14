//! The Export Video window's HDR preview.
//!
//! When the window's surface is extended range (`egui_wgpu::hdr`), the preview
//! is not drawn by egui: the export's own compositor renders the picture at the
//! preview's pixel size, `pack.wgsl`'s `monitor` entry turns it into the light
//! the HLG file shows, fitted to the display's current headroom, and a paint
//! callback copies that into the window. One wgpu path serves Apple EDR and
//! Windows scRGB alike; only `HdrTarget` differs between them.
use super::{
    composition::{Composition, Stage},
    config::Config,
    render::{Compositor, Gpu, measure, pack_shader},
};
use crate::{scene3d::mesh::MeshBuilder, theme};
use eframe::{
    egui,
    egui_wgpu::{
        self, CallbackResources, CallbackTrait,
        hdr::{HdrState, HdrTarget},
    },
    wgpu,
};

/// A saved 8× setting can outlive the GPU that supported it. Only the preview
/// may use fewer samples. The file encoder still requires the selected count.
pub fn preview_samples(requested: u32, supports: impl Fn(u32) -> bool) -> Option<u32> {
    [8, 4].into_iter().find(|&n| n <= requested && supports(n))
}

/// Headroom needed to show the enabled elements at full scale. A fixed bound
/// for the composition keeps the preview curve steady as the audio changes.
/// The display badge and the monitor shader use this same peak.
pub fn preview_peak(c: &Config, stage: &Stage) -> f32 {
    let l = c.levels.resolve(c.peak);
    let style = stage.lyric_style(c);
    let lyrics = if style.mode == crate::lyrics::Mode::Off || !stage.has_lyrics() {
        1.
    } else {
        l.lyric_lights().1.max(1.)
    };
    if style.mode == crate::lyrics::Mode::Page {
        return lyrics;
    }
    let primary = |colour: egui::Color32| {
        let rgb = egui::Rgba::from(colour);
        measure(rgb, false) / measure(rgb, l.luminance)
    };
    let accent = primary(theme::ACCENT);
    let mut peak = lyrics;
    if !style.hides_objects() {
        peak = peak.max(l.objects * accent);
        if c.trails {
            peak = peak.max(l.trails * accent);
        }
    }
    if c.meters {
        // The bottom fill changes colour at full scale. The right bank's
        // clip marker sits beside the accent-coloured tip.
        let tip = if c.right {
            accent
        } else {
            accent.max(primary(theme::WARNING))
        };
        peak = peak.max(l.tips * tip);
    }
    // Unlit paper never exceeds SDR white. fit_peak caps all primaries.
    peak.min(l.peak).max(1.0)
}

#[derive(Default)]
pub struct PreviewRenderer {
    mesh: MeshBuilder,
    monitor: Option<Monitor>,
}

impl PreviewRenderer {
    pub fn paint(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        picture: &Composition,
        gpu: &Gpu,
        surface: HdrState,
        samples: Option<u32>,
    ) {
        // The surface can stay extended for one frame after HDR is turned off.
        // Never submit an SDR callback to that render pass.
        if let HdrState::Active(target) = surface {
            let size = pixel_size(rect, painter.pixels_per_point());
            if let Some(samples) = samples
                && self.monitor.as_ref().is_none_or(|m| m.samples != samples)
            {
                self.monitor = Some(Monitor::new(gpu.clone(), samples, target.format, size));
            }
            if let Some(monitor) = &mut self.monitor {
                painter.add(monitor.show(picture, size, target, rect));
                return;
            }
        } else {
            self.monitor = None;
            let callback = picture.geometry(rect, &mut self.mesh);
            if !callback.is_empty() {
                painter.add(callback.into_shape(picture.stage_rect(rect)));
            }
        }
        picture.overlay(painter, rect, |_, _, _| {});
    }
}

struct Monitor {
    gpu: Gpu,
    compositor: Compositor,
    samples: u32,
    pipeline: wgpu::ComputePipeline,
    settings: wgpu::Buffer,
    display: wgpu::Buffer,
    shown: wgpu::TextureView,
    size: [u32; 2],
    sampler: wgpu::Sampler,
    blit: wgpu::RenderPipeline,
}

impl Monitor {
    fn new(gpu: Gpu, msaa: u32, format: wgpu::TextureFormat, size: [u32; 2]) -> Self {
        let device = &gpu.device;
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("HDR preview"),
            layout: None,
            module: &pack_shader(device),
            entry_point: Some("monitor"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let uniform = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let settings = uniform("HDR preview format", 16);
        let display = uniform("HDR preview display", 16);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("HDR preview blit"),
            source: wgpu::ShaderSource::Wgsl(include_str!("monitor.wgsl").into()),
        });
        let blit = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("HDR preview blit"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            // eframe's default `multisampling` leaves egui's pass single-sampled
            // and without depth; see `main.rs`.
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("HDR preview"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            compositor: Compositor::new(&gpu, msaa, size),
            shown: Self::shown(device, size),
            samples: msaa,
            pipeline,
            settings,
            display,
            size,
            sampler,
            blit,
            gpu,
        }
    }

    fn shown(device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::TextureView {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("HDR preview"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Render `picture` at `size` pixels for `target` and return the shape that
    /// draws it over `rect`. The GPU work is submitted here, ahead of the
    /// window's own pass that the shape is painted in.
    fn show(
        &mut self,
        picture: &Composition,
        size: [u32; 2],
        target: HdrTarget,
        rect: egui::Rect,
    ) -> egui::Shape {
        let gpu = &self.gpu;
        let device = &gpu.device;
        self.compositor.resize(device, size);
        if size != self.size {
            self.shown = Self::shown(device, size);
            self.size = size;
        }
        gpu.queue.write_buffer(
            &self.settings,
            0,
            bytemuck::cast_slice(&[size[0], size[1], u32::from(picture.settings.hdr), 0]),
        );
        gpu.queue.write_buffer(
            &self.display,
            0,
            bytemuck::cast_slice(&[
                target.sdr_white,
                target.headroom,
                preview_peak(picture.settings, picture.stage),
                0.0,
            ]),
        );
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("HDR preview"),
        });
        let (scene, cmds) = self.compositor.record(gpu, picture, &mut encoder);
        let [scene, overlay, meters] = self.compositor.entries(&scene);
        let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HDR preview inputs"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                scene,
                overlay,
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.settings.as_entire_binding(),
                },
                meters,
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.shown),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: self.display.as_entire_binding(),
                },
            ],
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &inputs, &[]);
            pass.dispatch_workgroups(size[0].div_ceil(8), size[1].div_ceil(8), 1);
        }
        gpu.queue.submit(cmds.into_iter().chain([encoder.finish()]));
        let shown = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HDR preview blit"),
            layout: &self.blit.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.shown),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(
            rect,
            Blit {
                pipeline: self.blit.clone(),
                shown,
            },
        ))
    }
}

/// The preview's pixels for a `rect` in points, as egui rounds a callback's
/// viewport.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a preview rect is on screen, so its pixel edges are small and positive"
)]
fn pixel_size(rect: egui::Rect, pixels_per_point: f32) -> [u32; 2] {
    let edge = |points: f32| (points * pixels_per_point).round();
    [
        (edge(rect.max.x) - edge(rect.min.x)).max(1.0) as u32,
        (edge(rect.max.y) - edge(rect.min.y)).max(1.0) as u32,
    ]
}

struct Blit {
    pipeline: wgpu::RenderPipeline,
    shown: wgpu::BindGroup,
}

impl CallbackTrait for Blit {
    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        _resources: &CallbackResources,
    ) {
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, &self.shown, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, Stage, preview_peak, preview_samples};
    use crate::export::config::{Levels, REFERENCE_WHITE_NITS, Rolloff};

    #[test]
    fn preview_peak_counts_only_enabled_emitters_and_their_fill_colours() {
        let stage = Stage::default();
        let mut c = Config {
            hdr: true,
            peak: 1000,
            meters: false,
            trails: false,
            levels: Levels {
                objects: 80,
                trails: 500,
                tips: 320,
                rolloff: Rolloff::Hue,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!((preview_peak(&c, &stage) - 1.).abs() < f32::EPSILON);
        c.trails = true;
        assert!((preview_peak(&c, &stage) * REFERENCE_WHITE_NITS - 500.).abs() < 0.001);
        c.trails = false;
        c.meters = true;
        assert!((preview_peak(&c, &stage) * REFERENCE_WHITE_NITS - 320.).abs() < 0.001);
        c.levels.rolloff = Rolloff::Luminance;
        let bottom = preview_peak(&c, &stage);
        c.right = true;
        assert!(bottom > preview_peak(&c, &stage));
        c.peak = 400;
        assert!((preview_peak(&c, &stage) * REFERENCE_WHITE_NITS - 400.).abs() < 0.001);
    }

    #[test]
    fn preview_uses_the_best_supported_sample_count_up_to_the_request() {
        assert_eq!(preview_samples(8, |_| true), Some(8));
        assert_eq!(preview_samples(8, |n| n == 4), Some(4));
        assert_eq!(preview_samples(4, |_| true), Some(4));
        assert_eq!(preview_samples(8, |_| false), None);
    }
}
