// Draws the HDR preview `pack.wgsl`'s `monitor` entry computed at the callback
// viewport's own size, into the window's extended-range surface.
@group(0) @binding(0) var shown: texture_2d<f32>;
@group(0) @binding(1) var shown_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    // A fullscreen triangle over the callback viewport; texture Y starts at top.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOutput;
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fragment_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(shown, shown_sampler, in.uv).rgb, 1.0);
}
