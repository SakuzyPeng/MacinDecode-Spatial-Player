//! The lyric layer shares MSAA, viewport and depth with the voxel scene.
use super::gpu::DEPTH_FORMAT;
use crate::lyrics::{
    TrackArtwork, fonts,
    layout::Frame,
    paint::{self, Vertex},
};
use eframe::{egui::epaint::text::Fonts, wgpu};
use std::sync::Arc;

pub(super) struct Renderer {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    fonts: Fonts,
    atlas: wgpu::Texture,
    art: Option<Arc<TrackArtwork>>,
    cover: wgpu::Texture,
    group: Option<wgpu::BindGroup>,
    vertices: Vec<Vertex>,
    buffer: wgpu::Buffer,
}
fn texture(device: &wgpu::Device, [width, height]: [u32; 2], levels: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("lyrics texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}
fn write(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    level: u32,
    [x, y]: [u32; 2],
    [width, height]: [u32; 2],
    bytes: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
fn vertex_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("lyrics quads"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Renderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, samples: u32) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lyrics"),
            source: wgpu::ShaderSource::Wgsl(include_str!("lyrics.wgsl").into()),
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x2, 5 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lyrics"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(if format.is_srgb() {
                    "linear_sdr"
                } else if format == wgpu::TextureFormat::Rgba16Float {
                    "linear"
                } else {
                    "srgb"
                }),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let filtering = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            // A wall seen from the side shrinks the cover in one direction.
            anisotropy_clamp: 4,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler: filtering,
            fonts: fonts::atlas(),
            atlas: texture(device, [1, 1], 1),
            art: None,
            cover: texture(device, [1, 1], 1),
            group: None,
            vertices: Vec::new(),
            buffer: vertex_buffer(device, 65536),
        }
    }
    pub fn prepare(
        &mut self,
        frame: &Frame,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport: [f32; 2],
    ) {
        paint::paint(frame, viewport, &mut self.fonts, &mut self.vertices);
        if let Some(delta) = self.fonts.font_image_delta() {
            let eframe::egui::ImageData::Color(img) = delta.image;
            let small = |v: usize| u32::try_from(v).expect("glyph atlas size");
            let size = img.size.map(small);
            if delta.pos.is_none() {
                self.atlas = texture(device, size, 1);
                self.group = None;
            }
            write(
                queue,
                &self.atlas,
                0,
                delta.pos.unwrap_or_default().map(small),
                size,
                bytemuck::cast_slice(img.pixels.as_slice()),
            );
        }
        let art = frame.assets.art.as_ref().filter(|_| {
            frame.cover.is_some() || frame.badge.is_some() || frame.fading_wall.is_some()
        });
        if let Some(pic) = art
            && self.art.as_ref().is_none_or(|a| !Arc::ptr_eq(a, pic))
        {
            let levels: Vec<_> = (0..).zip(pic.levels()).collect();
            let count = levels.last().map_or(1, |(level, _)| level + 1);
            self.cover = texture(device, pic.size, count);
            for (level, (size, rgba)) in levels {
                write(queue, &self.cover, level, [0, 0], size, rgba);
            }
            self.art = Some(pic.clone());
            self.group = None;
        }
        self.upload(device, queue);
    }

    #[cfg(test)]
    pub(super) fn prepare_test_glyphs(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        atlas: &[u8],
        vertices: Vec<Vertex>,
    ) {
        self.atlas = texture(device, size, 1);
        write(queue, &self.atlas, 0, [0, 0], size, atlas);
        self.group = None;
        self.vertices = vertices;
        self.upload(device, queue);
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.group.is_none() {
            let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("lyrics"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view(&self.atlas)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view(&self.cover)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
        }
        let bytes = bytemuck::cast_slice(&self.vertices);
        if !bytes.is_empty() {
            if bytes.len() as u64 > self.buffer.size() {
                self.buffer = vertex_buffer(device, bytes.len().next_power_of_two() as u64);
            }
            queue.write_buffer(&self.buffer, 0, bytes);
        }
    }
    pub fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.vertices.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, self.group.as_ref().unwrap(), &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(
            0..u32::try_from(self.vertices.len()).expect("visible glyphs"),
            0..1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headless_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))
        .ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::too_many_lines,
        reason = "small test texture dimensions fit in f32; self-contained offscreen GPU draw"
    )]
    fn render_quad(
        renderer: &mut Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_size: [u32; 2],
        quad_px: [f32; 4],
        atlas_bounds: [f32; 4],
        kind: f32,
    ) -> Vec<u8> {
        let [w, h] = target_size;
        let to_ndc = |x: f32, y: f32| [x / w as f32 * 2. - 1., 1. - y / h as f32 * 2., 0.5, 1.];
        let [x0, y0, x1, y1] = quad_px;
        let [u0, v0, u1, v1] = atlas_bounds;
        let corners = [
            (to_ndc(x0, y0), [u0, v0]),
            (to_ndc(x1, y0), [u1, v0]),
            (to_ndc(x1, y1), [u1, v1]),
            (to_ndc(x0, y1), [u0, v1]),
        ];
        let raw: Vec<f32> = [0, 1, 2, 2, 3, 0]
            .into_iter()
            .flat_map(|i| {
                let (clip, uv) = corners[i];
                [
                    clip[0],
                    clip[1],
                    clip[2],
                    clip[3],
                    uv[0],
                    uv[1],
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    kind,
                    1.0,
                    1.0,
                    0.0,
                    0.0,
                    0.0,
                    atlas_bounds[0],
                    atlas_bounds[1],
                    atlas_bounds[2],
                    atlas_bounds[3],
                ]
            })
            .collect();
        let bytes = bytemuck::cast_slice(&raw);
        assert_eq!(bytes.len(), 6 * std::mem::size_of::<Vertex>());
        queue.write_buffer(&renderer.buffer, 0, bytes);

        let colour = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lyrics test colour"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lyrics test depth"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let padded_bpr = (4 * w).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lyrics test readback"),
            size: u64::from(padded_bpr) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let colour_view = colour.create_view(&wgpu::TextureViewDescriptor::default());
            let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("lyrics test pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &colour_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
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
            pass.set_pipeline(&renderer.pipeline);
            pass.set_bind_group(0, renderer.group.as_ref().unwrap(), &[]);
            pass.set_vertex_buffer(0, renderer.buffer.slice(..));
            pass.draw(0..6, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &colour,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let mapped = slice.get_mapped_range().unwrap();
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for row in 0..h as usize {
            let start = row * padded_bpr as usize;
            pixels.extend_from_slice(&mapped[start..start + (w * 4) as usize]);
        }
        drop(mapped);
        readback.unmap();
        pixels
    }

    #[test]
    #[allow(
        clippy::cast_precision_loss,
        reason = "small test image averages fit in f32"
    )]
    fn minified_glyphs_stay_temporally_stable_without_neighbor_bleed() {
        let Some((device, queue)) = headless_device() else {
            return;
        };
        let mut renderer = Renderer::new(&device, wgpu::TextureFormat::Rgba8Unorm, 1);
        // Build a synthetic 128x64 glyph atlas:
        // - [4..52, 4..52]: 1-texel alternating horizontal stripes (high-frequency stroke test)
        // - [53..101, 4..52]: empty glyph surrounded by 1-texel padding
        // - [102..126, 4..52]: solid white neighbour right across the 1-texel padding
        let (aw, ah) = (128_u32, 64_u32);
        let mut atlas_bytes = vec![0_u8; (aw * ah * 4) as usize];
        for y in 4..52 {
            for x in 4..52 {
                let alpha = if y % 2 == 0 { 255 } else { 0 };
                let idx = ((y * aw + x) * 4) as usize;
                atlas_bytes[idx..idx + 4].copy_from_slice(&[255, 255, 255, alpha]);
            }
            for x in 102..126 {
                let idx = ((y * aw + x) * 4) as usize;
                atlas_bytes[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        renderer.atlas = texture(&device, [aw, ah], 1);
        write(&queue, &renderer.atlas, 0, [0, 0], [aw, ah], &atlas_bytes);
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        renderer.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lyrics test"),
            layout: &renderer.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view(&renderer.atlas)),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view(&renderer.cover)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&renderer.sampler),
                },
            ],
        }));

        // 1. High-frequency stripes minified 6x (48 texels -> 8 px) across 8 sub-pixel shifts.
        // Without anisotropic minification filtering this strobes violently between ~0 and ~1.
        let mut means = Vec::new();
        for step in 0..8 {
            let shift = step as f32 / 8.0;
            let pixels = render_quad(
                &mut renderer,
                &device,
                &queue,
                [64, 64],
                [16.0, 16.0 + shift, 24.0, 24.0 + shift],
                [4.0, 4.0, 52.0, 52.0],
                2.0,
            );
            let mut sum = 0.0_f32;
            let mut count = 0_u32;
            for y in 18..22 {
                for x in 18..22 {
                    sum += f32::from(pixels[(y * 64 + x) * 4]) / 255.0;
                    count += 1;
                }
            }
            means.push(sum / count as f32);
        }
        let lo = means.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = means.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            lo > 0.38 && hi < 0.62 && (hi - lo) < 0.08,
            "minified glyph shimmered across sub-pixel shifts: {means:?}"
        );

        // 2. Empty glyph adjacent to a solid neighbour across epaint's 1-texel padding
        // must show zero bleed even under 6x minification.
        let empty = render_quad(
            &mut renderer,
            &device,
            &queue,
            [64, 64],
            [16.0, 16.0, 24.0, 24.0],
            [53.0, 4.0, 101.0, 52.0],
            2.0,
        );
        let max_bleed = empty
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[0])
            .max()
            .unwrap_or(0);
        assert_eq!(max_bleed, 0, "neighbour glyph bled across 1-texel padding");
    }
}
