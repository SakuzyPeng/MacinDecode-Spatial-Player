//! The only file in `scene3d` that touches `wgpu`.
//!
//! Everything above it works in plain arrays so it stays unit testable in a
//! headless environment. MSAA and depth cover only the object scene, whose
//! resolved colour is composited into egui's single-sample render pass.

use std::ops::Range;

use eframe::egui_wgpu::{
    self, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor, wgpu,
};

use super::camera::Matrix4;
use super::mesh::{BodyFade, MeshBuilder, Vertex};

const MSAA_SAMPLES: u32 = 4;
pub(super) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

const INITIAL_VERTEX_CAPACITY: u64 = 4096;

/// Pipelines and buffers, stored in egui's cross-frame resource map.
pub struct SceneRenderer {
    lyrics: Option<super::lyrics_gpu::Renderer>,
    subtitles: Option<super::lyrics_gpu::Renderer>,
    solid: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    decal: wgpu::RenderPipeline,
    transparent: wgpu::RenderPipeline,
    faded_depth: wgpu::RenderPipeline,
    faded_colour: wgpu::RenderPipeline,
    /// What each slot is drawn from. A passage to or from the stage shows both
    /// in one frame, and every buffer is written before either is drawn.
    streams: [Stream; 2],
    composite: wgpu::RenderPipeline,
    scaled: wgpu::RenderPipeline,
    dissolve: wgpu::RenderPipeline,
    mix_body: wgpu::RenderPipeline,
    composite_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// For a picture drawn at another size than its own.
    smooth: wgpu::Sampler,
    target_format: wgpu::TextureFormat,
    samples: u32,
    targets: [Option<SceneTarget>; 2],
}

struct Stream {
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    vertex_capacity: u64,
}

impl Stream {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d_uniforms"),
            size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            bind_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene3d_uniforms_bind_group"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                }],
            }),
            uniforms,
            vertices: vertex_buffer(device, INITIAL_VERTEX_CAPACITY),
            vertex_capacity: INITIAL_VERTEX_CAPACITY,
        }
    }

    fn reserve(&mut self, device: &wgpu::Device, vertices: u64) {
        if vertices <= self.vertex_capacity {
            return;
        }
        let capacity = vertices.next_power_of_two();
        self.vertices = vertex_buffer(device, capacity);
        self.vertex_capacity = capacity;
    }
}

fn vertex_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene3d_vertices"),
        size: capacity * std::mem::size_of::<Vertex>() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The SDR export preview can repaint alongside the playback bar. Keep the
/// small square allocated separately so neither viewport resizes the other.
#[derive(Clone, Copy)]
enum TargetSlot {
    Scene,
    Thumbnail,
}

struct SceneTarget {
    size: [u32; 2],
    multisampled: wgpu::TextureView,
    depth: wgpu::TextureView,
    scene: Resolved,
    with_body: Option<Resolved>,
}

struct Resolved {
    view: wgpu::TextureView,
    composite: wgpu::BindGroup,
    scaled: wgpu::BindGroup,
}

impl SceneRenderer {
    /// Build the pipelines once and park them where the paint callback can find
    /// them. Returns `false` when eframe is not running on the wgpu backend, in
    /// which case the scene simply does not draw.
    pub fn install(render_state: &RenderState) -> bool {
        render_state
            .renderer
            .write()
            .callback_resources
            .insert(Self::new(&render_state.device, render_state.target_format));
        true
    }

    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        Self::with_samples(device, target_format, MSAA_SAMPLES)
    }

    pub(crate) fn with_samples(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        samples: u32,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene3d_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene3d_uniforms_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene3d_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let build = |label, pass| {
            build_pipeline(
                device,
                &layout,
                &module,
                target_format,
                label,
                pass,
                samples,
            )
        };

        let composite_layout = composite_bind_group_layout(device);
        let composite = |over| composite_pipeline(device, &composite_layout, target_format, over);
        let filtering = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("scene3d_composite_sampler"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };
        Self {
            lyrics: None,
            subtitles: None,
            solid: build("scene3d_solid", ScenePass::Solid),
            line: build("scene3d_line", ScenePass::Line),
            decal: build("scene3d_decal", ScenePass::Decal),
            transparent: build("scene3d_transparent", ScenePass::Transparent),
            faded_depth: build("scene3d_faded_depth", ScenePass::FadedDepth),
            faded_colour: build("scene3d_faded_colour", ScenePass::FadedColour),
            streams: std::array::from_fn(|_| Stream::new(device, &bind_group_layout)),
            composite: composite(Over::Window),
            scaled: composite(Over::WindowScaled),
            dissolve: composite(Over::Picture),
            mix_body: composite(Over::Body(samples)),
            sampler: filtering(wgpu::FilterMode::Nearest),
            smooth: filtering(wgpu::FilterMode::Linear),
            composite_layout,
            target_format,
            targets: [None, None],
            samples,
        }
    }

    /// Select the nearest surface per MSAA sample so details and their
    /// backing blend only once, both for wall panels and for cube markings.
    fn draw_faded(&self, pass: &mut wgpu::RenderPass<'_>, range: &Range<u32>) {
        if !range.is_empty() {
            for pipeline in [&self.faded_depth, &self.faded_colour] {
                pass.set_pipeline(pipeline);
                pass.draw(range.clone(), 0..1);
            }
        }
    }

    fn resize_target(
        &mut self,
        device: &wgpu::Device,
        size: [u32; 2],
        slot: TargetSlot,
        fading: bool,
    ) {
        let target = &mut self.targets[slot as usize];
        let texture = |label, format, sample_count, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let resolved = || {
            let view = texture(
                "scene3d_resolved",
                self.target_format,
                1,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let bind = |sampler| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("scene3d_composite"),
                    layout: &self.composite_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                    ],
                })
            };
            Resolved {
                composite: bind(&self.sampler),
                scaled: bind(&self.smooth),
                view,
            }
        };
        if let Some(target) = target.as_mut().filter(|t| t.size == size) {
            if fading {
                target.with_body.get_or_insert_with(resolved);
            } else {
                target.with_body = None;
            }
            return;
        }
        *target = Some(SceneTarget {
            size,
            multisampled: texture(
                "scene3d_msaa",
                self.target_format,
                self.samples,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT_ATTACHMENT,
            ),
            depth: texture(
                "scene3d_depth",
                DEPTH_FORMAT,
                self.samples,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT_ATTACHMENT,
            ),
            scene: resolved(),
            with_body: fading.then(resolved),
        });
    }
}

fn composite_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scene3d_composite_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// What a resolved scene is drawn over, and how.
#[derive(Clone, Copy)]
enum Over {
    /// egui's own picture, by the scene's alpha.
    Window,
    /// The same, at another size than the scene's own.
    WindowScaled,
    /// The other slot's scene, by the blend constant. Both are opaque there.
    Picture,
    /// The same view without the listener's body, in its own MSAA target.
    Body(u32),
}

fn composite_pipeline(
    device: &wgpu::Device,
    bind_group_layout: &wgpu::BindGroupLayout,
    target_format: wgpu::TextureFormat,
    over: Over,
) -> wgpu::RenderPipeline {
    let samples = if let Over::Body(samples) = over {
        Some(samples)
    } else {
        None
    };
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("scene3d_composite_shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("composite.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scene3d_composite_pipeline_layout"),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    });
    // The final egui composite is source-over. Between two whole views
    // interpolate premultiplied RGB and alpha by exactly the same amount.
    let blend = if matches!(over, Over::Picture | Over::Body(_)) {
        let mix = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        wgpu::BlendState {
            color: mix,
            alpha: mix,
        }
    } else {
        wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("scene3d_composite_pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vertex_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: samples.map(|_| wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: samples.unwrap_or(1),
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(if matches!(over, Over::WindowScaled) {
                "fragment_scaled"
            } else {
                "fragment_main"
            }),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScenePass {
    Solid,
    Line,
    Decal,
    Transparent,
    FadedDepth,
    FadedColour,
}

/// All passes use the same projection, vertex layout and MSAA sample count.
fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    target_format: wgpu::TextureFormat,
    label: &str,
    pass: ScenePass,
    samples: u32,
) -> wgpu::RenderPipeline {
    // Camera-facing lines can have either winding. The faded stream
    // includes line digits, so its depth pass also handles the back faces.
    let cull = match pass {
        ScenePass::Solid | ScenePass::Transparent => Some(wgpu::Face::Back),
        ScenePass::Line | ScenePass::Decal | ScenePass::FadedDepth | ScenePass::FadedColour => None,
    };
    let blend = matches!(pass, ScenePass::Transparent | ScenePass::FadedColour);
    let bias = if pass == ScenePass::Decal {
        // Coplanar floor marks need slope bias at grazing angles.
        wgpu::DepthBiasState {
            constant: -2,
            slope_scale: -1.0,
            clamp: 0.0,
        }
    } else {
        wgpu::DepthBiasState::default()
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32],
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: cull,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(!blend),
            depth_compare: Some(if pass == ScenePass::FadedColour {
                wgpu::CompareFunction::Equal
            } else {
                wgpu::CompareFunction::Less
            }),
            stencil: wgpu::StencilState::default(),
            bias,
        }),
        multisample: wgpu::MultisampleState {
            count: samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(if target_format == wgpu::TextureFormat::Rgba16Float {
                "fragment_linear"
            } else if target_format.is_srgb() {
                "fragment_main_srgb"
            } else {
                "fragment_main"
            }),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: if pass == ScenePass::FadedDepth {
                    wgpu::ColorWrites::empty()
                } else {
                    wgpu::ColorWrites::ALL
                },
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// One frame's geometry, handed to egui as a paint callback.
pub struct SceneCallback {
    slot: TargetSlot,
    /// How much of the picture under it this one covers, from its own ground.
    dissolve: Option<(f32, eframe::egui::Color32)>,
    body_fade: Option<BodyFade>,
    lyrics: Option<crate::lyrics::layout::Frame>,
    subtitles: Option<crate::lyrics::layout::Frame>,
    rect: eframe::egui::Rect,
    view_projection: Matrix4,
    vertices: Vec<Vertex>,
    solid: Range<u32>,
    line: Range<u32>,
    decal: Range<u32>,
    transparent: Range<u32>,
    faded_room: Range<u32>,
    faded_objects: Range<u32>,
}

/// `fragment_linear`'s light levels, relative to 203-nit diffuse white. The
/// default is the SDR picture: paper at 1 and no highlights.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Highlights {
    pub paper: f32,
    pub objects: f32,
    pub trails: f32,
    /// `1.0` to measure light by luminance, `0.0` by the strongest primary.
    pub luminance: f32,
    /// The object colour's measure, linear, at the lit face.
    pub reference: f32,
    pub padding: [f32; 3],
}
impl Default for Highlights {
    fn default() -> Self {
        Self {
            paper: 1.0,
            objects: 0.0,
            trails: 0.0,
            luminance: 0.0,
            reference: 1.0,
            padding: [0.0; 3],
        }
    }
}

impl SceneCallback {
    /// Flatten the streams into one buffer, remembering where each starts.
    ///
    /// The ranges are computed here rather than in `prepare` because `paint`
    /// only gets `&self`, and they are just the stream lengths anyway.
    #[must_use]
    pub fn new(mesh: &MeshBuilder, view_projection: Matrix4) -> Self {
        let solid = to_range(0, mesh.solid.len());
        let line = to_range(solid.end, mesh.line.len());
        let decal = to_range(line.end, mesh.decal.len());
        let transparent = to_range(decal.end, mesh.transparent.len() * 6);
        let faded_room = to_range(transparent.end, mesh.faded_room_len);
        let faded_objects = to_range(faded_room.end, mesh.faded.len() - mesh.faded_room_len);

        let mut vertices = Vec::with_capacity(faded_objects.end as usize);
        vertices.extend_from_slice(&mesh.solid);
        vertices.extend_from_slice(&mesh.line);
        vertices.extend_from_slice(&mesh.decal);
        vertices.extend(mesh.transparent.iter().flatten().copied());
        vertices.extend_from_slice(&mesh.faded);

        Self {
            slot: TargetSlot::Scene,
            dissolve: None,
            body_fade: mesh.body_fade,
            lyrics: None,
            subtitles: None,
            rect: eframe::egui::Rect::NOTHING,
            view_projection,
            vertices,
            solid,
            line,
            decal,
            transparent,
            faded_room,
            faded_objects,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty() && self.lyrics.is_none() && self.subtitles.is_none()
    }
    pub fn with_lyrics(mut self, frame: Option<crate::lyrics::layout::Frame>) -> Self {
        self.lyrics = frame;
        self
    }
    pub fn with_subtitles(mut self, frame: Option<crate::lyrics::layout::Frame>) -> Self {
        self.subtitles = frame;
        self
    }

    #[must_use]
    pub fn for_thumbnail(mut self) -> Self {
        self.slot = TargetSlot::Thumbnail;
        self
    }

    /// Draw this scene on `ground` over what is there, `amount` of the way.
    #[must_use]
    pub fn dissolving(mut self, amount: f32, ground: eframe::egui::Color32) -> Self {
        self.dissolve = Some((amount.clamp(0., 1.), ground));
        self
    }

    /// Wrap into an egui paint callback covering `rect`.
    pub fn into_shape(mut self, rect: eframe::egui::Rect) -> eframe::egui::Shape {
        self.rect = rect;
        eframe::egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(rect, self))
    }
}

fn target_size(rect: eframe::egui::Rect, screen: &ScreenDescriptor, limit: u32) -> [u32; 2] {
    // Match egui's rounding/clipping of the callback viewport, including
    // fractional display scaling, so the composite maps one texel per pixel.
    let viewport = eframe::egui::epaint::ViewportInPixels::from_points(
        &rect,
        screen.pixels_per_point,
        screen.size_in_pixels,
    );
    [viewport.width_px, viewport.height_px].map(|pixels| {
        u32::try_from(pixels.max(1))
            .expect("positive viewport dimension")
            .min(limit)
    })
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "the scene is bounded well below u32 vertices; see MAX_VIEW_OBJECTS"
)]
fn to_range(start: u32, len: usize) -> Range<u32> {
    start..start + len as u32
}

impl SceneCallback {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record(
        &self,
        renderer: &mut SceneRenderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        viewport: [f32; 2],
        clear: wgpu::Color,
        highlights: Highlights,
    ) -> wgpu::TextureView {
        let stream = &mut renderer.streams[self.slot as usize];
        stream.reserve(device, self.vertices.len() as u64);
        queue.write_buffer(&stream.uniforms, 64, bytemuck::bytes_of(&highlights));
        queue.write_buffer(
            &stream.uniforms,
            0,
            bytemuck::cast_slice(&self.view_projection),
        );
        if !self.vertices.is_empty() {
            queue.write_buffer(&stream.vertices, 0, bytemuck::cast_slice(&self.vertices));
        }
        renderer.resize_target(device, size, self.slot, self.body_fade.is_some());
        if let Some(frame) = &self.lyrics {
            renderer
                .lyrics
                .get_or_insert_with(|| {
                    super::lyrics_gpu::Renderer::new(
                        device,
                        renderer.target_format,
                        renderer.samples,
                    )
                })
                .prepare(frame, device, queue, viewport);
        }
        if let Some(frame) = &self.subtitles {
            renderer
                .subtitles
                .get_or_insert_with(|| {
                    super::lyrics_gpu::Renderer::new(
                        device,
                        renderer.target_format,
                        renderer.samples,
                    )
                })
                .prepare(frame, device, queue, viewport);
        }
        let target = renderer.targets[self.slot as usize]
            .as_ref()
            .expect("scene target was prepared");
        // Only during a partial fade, resolve the view with the listener
        // present. Reuse the MSAA and depth attachments for the unobstructed
        // view, so a fading cube can be in front of or behind the body.
        if let Some(body) = &target.with_body {
            let mut pass = target.begin(encoder, &body.view, clear);
            self.draw_scene(renderer, &mut pass, viewport, None);
        }
        let mut pass = target.begin(encoder, &target.scene.view, clear);
        self.draw_scene(renderer, &mut pass, viewport, self.body_fade);
        if let (Some(fade), Some(body)) = (self.body_fade, &target.with_body) {
            let weight = f64::from(fade.opacity);
            // The resolved view includes the area reserved for meters.
            #[allow(clippy::cast_precision_loss, reason = "texture sizes fit in f32")]
            let [width, height] = size.map(|pixels| pixels as f32);
            pass.set_viewport(0., 0., width, height, 0., 1.);
            pass.set_pipeline(&renderer.mix_body);
            pass.set_bind_group(0, &body.composite, &[]);
            pass.set_blend_constant(wgpu::Color {
                r: weight,
                g: weight,
                b: weight,
                a: weight,
            });
            pass.draw(0..3, 0..1);
        }
        target.scene.view.clone()
    }

    fn draw_scene(
        &self,
        renderer: &SceneRenderer,
        pass: &mut wgpu::RenderPass<'_>,
        viewport: [f32; 2],
        omit_body: Option<BodyFade>,
    ) {
        let mut uv_top: f32 = 0.;
        let mut uv_bottom: f32 = 1.;
        for frame in self.lyrics.iter().chain(self.subtitles.iter()) {
            uv_top = uv_top.max(frame.scene_uv.top());
            uv_bottom = uv_bottom.min(frame.scene_uv.bottom());
        }
        let top = uv_top * viewport[1];
        let height = (uv_bottom * viewport[1] - top).max(0.);
        let scene_viewport = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_viewport(0., top, viewport[0], height, 0., 1.);
        };
        scene_viewport(pass);
        let stream = &renderer.streams[self.slot as usize];
        pass.set_bind_group(0, &stream.bind_group, &[]);
        pass.set_vertex_buffer(0, stream.vertices.slice(..));
        let mut solid = self.solid.clone();
        if let Some(body) = omit_body {
            solid.start = u32::try_from(body.solid_vertices).expect("bounded listener mesh");
        }
        for (pipeline, range) in [
            (&renderer.solid, &solid),
            (&renderer.line, &self.line),
            (&renderer.decal, &self.decal),
        ] {
            if !range.is_empty() {
                pass.set_pipeline(pipeline);
                pass.draw(range.clone(), 0..1);
            }
        }
        // The wall and its panels fade as one surface behind the embedded
        // display. Its foreground objects need their own depth selection.
        renderer.draw_faded(pass, &self.faded_room);
        let physical = self
            .lyrics
            .as_ref()
            .is_some_and(|f| f.pose.inset() > 0.99 || f.album_plane.is_some());
        if physical && let Some(layer) = &renderer.lyrics {
            pass.set_viewport(0., 0., viewport[0], viewport[1], 0., 1.);
            layer.paint(pass);
            scene_viewport(pass);
        }
        let clothing = omit_body.is_none() && !self.transparent.is_empty();
        if !self.faded_objects.is_empty() || clothing {
            pass.set_bind_group(0, &stream.bind_group, &[]);
            pass.set_vertex_buffer(0, stream.vertices.slice(..));
        }
        renderer.draw_faded(pass, &self.faded_objects);
        if clothing {
            pass.set_pipeline(&renderer.transparent);
            pass.draw(self.transparent.clone(), 0..1);
        }
        if !physical
            && self.lyrics.is_some()
            && let Some(layer) = &renderer.lyrics
        {
            pass.set_viewport(0., 0., viewport[0], viewport[1], 0., 1.);
            layer.paint(pass);
        }
        if self.subtitles.is_some()
            && let Some(layer) = &renderer.subtitles
        {
            pass.set_viewport(0., 0., viewport[0], viewport[1], 0., 1.);
            layer.paint(pass);
        }
    }
}

impl SceneTarget {
    fn begin<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        resolve: &wgpu::TextureView,
        clear: wgpu::Color,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene3d_offscreen_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.multisampled,
                depth_slice: None,
                resolve_target: Some(resolve),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        })
    }
}

impl CallbackTrait for SceneCallback {
    #[allow(
        clippy::cast_precision_loss,
        reason = "physical viewport dimensions fit exactly in f32"
    )]
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = resources.get_mut::<SceneRenderer>() {
            let size = target_size(
                self.rect,
                screen_descriptor,
                device.limits().max_texture_dimension_2d,
            );
            let clear = self
                .dissolve
                .map_or(wgpu::Color::TRANSPARENT, |(_, ground)| {
                    clear_colour(ground, renderer.target_format)
                });
            self.record(
                renderer,
                device,
                queue,
                encoder,
                size,
                [size[0] as f32, size[1] as f32],
                clear,
                Highlights::default(),
            );
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: eframe::egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(renderer) = resources.get::<SceneRenderer>() else {
            return;
        };
        if let Some(target) = &renderer.targets[self.slot as usize] {
            // A passage between two pages shows the whole view in a rectangle
            // of another size than the one it was recorded for.
            let viewport = info.viewport_in_pixels();
            let size = [viewport.width_px, viewport.height_px].map(i64::from);
            let (over, picture) = if size == target.size.map(i64::from) {
                (&renderer.composite, &target.scene.composite)
            } else {
                (&renderer.scaled, &target.scene.scaled)
            };
            if let Some((amount, _)) = self.dissolve {
                let [r, g, b, a] = [f64::from(amount); 4];
                render_pass.set_pipeline(&renderer.dissolve);
                render_pass.set_blend_constant(wgpu::Color { r, g, b, a });
            } else {
                render_pass.set_pipeline(over);
            }
            render_pass.set_bind_group(0, picture, &[]);
            render_pass.draw(0..3, 0..1);
        }
    }
}

/// An opaque ground for a target of this format. A gamma framebuffer takes
/// the colour's bytes as they are.
fn clear_colour(colour: eframe::egui::Color32, format: wgpu::TextureFormat) -> wgpu::Color {
    let linear = format.is_srgb() || format == wgpu::TextureFormat::Rgba16Float;
    let [r, g, b, _] = if linear {
        eframe::egui::Rgba::from(colour).to_array()
    } else {
        colour.to_normalized_gamma_f32()
    }
    .map(f64::from);
    wgpu::Color { r, g, b, a: 1. }
}

#[cfg(test)]
mod rendering_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene3d::mesh::{Layer, Rgb, ViewContext};

    fn view() -> ViewContext {
        ViewContext {
            direction: [0.577, 0.577, 0.577],
            degeneracy: 0.0,
            world_units_per_point: 0.01,
            eye: None,
            ink: Rgb::from_color32(eframe::egui::Color32::from_rgb(51, 42, 31)),
            stage: Rgb::from_color32(eframe::egui::Color32::from_rgb(248, 243, 234)),
        }
    }

    #[test]
    fn scene_targets_follow_the_physical_viewport_and_clip_to_the_screen() {
        use eframe::egui::{Rect, pos2};
        let screen = ScreenDescriptor {
            size_in_pixels: [1920, 1080],
            pixels_per_point: 1.5,
        };
        assert_eq!(
            target_size(
                Rect::from_min_max(pos2(100.25, 200.25), pos2(500.75, 400.75)),
                &screen,
                8192
            ),
            [601, 301]
        );
        assert_eq!(
            target_size(
                Rect::from_min_max(pos2(1200.0, 700.0), pos2(1300.0, 750.0)),
                &screen,
                8192
            ),
            [120, 30]
        );
        assert_eq!(target_size(Rect::ZERO, &screen, 8192), [1, 1]);
        assert_eq!(
            target_size(
                Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 500.0)),
                &screen,
                1024
            ),
            [1024, 750]
        );
    }

    #[test]
    fn the_three_streams_are_concatenated_into_disjoint_draw_ranges() {
        let mut mesh = MeshBuilder::default();
        let context = view();
        mesh.add_box(
            [0.0; 3],
            [0.1; 3],
            Rgb::from_color32(eframe::egui::Color32::from_rgb(206, 122, 59)),
            &context,
        );
        mesh.add_line(
            Layer::Line,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            Rgb::from_color32(eframe::egui::Color32::from_rgb(154, 139, 118)),
            1.0,
            &context,
        );
        mesh.add_floor_mark(
            0.0,
            0.0,
            0.1,
            -1.0,
            Rgb::from_color32(eframe::egui::Color32::from_rgb(154, 139, 118)),
            &context,
        );

        let callback = SceneCallback::new(&mesh, [0.0; 16]);
        assert_eq!(callback.solid, 0..36);
        assert_eq!(callback.line, 36..42);
        assert_eq!(callback.decal, 42..48);
        assert_eq!(callback.vertices.len(), 48);
    }

    #[test]
    fn an_empty_scene_produces_no_draws() {
        let callback = SceneCallback::new(&MeshBuilder::default(), [0.0; 16]);
        assert!(callback.is_empty());
        assert!(callback.solid.is_empty() && callback.line.is_empty() && callback.decal.is_empty());
    }
}
