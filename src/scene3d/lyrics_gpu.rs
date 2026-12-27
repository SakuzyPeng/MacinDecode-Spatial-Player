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
        let art = frame
            .assets
            .art
            .as_ref()
            .filter(|_| frame.cover.is_some() || frame.badge.is_some());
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
