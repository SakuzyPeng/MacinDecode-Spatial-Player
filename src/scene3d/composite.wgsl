@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;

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
    // Both passes use the same format: sRGB decoding/encoding is symmetric.
    // Resolving against transparent black gives premultiplied alpha at MSAA edges.
    return textureSample(scene, scene_sampler, in.uv);
}

// The mean of what falls on each pixel of a picture that is shown smaller than
// it was drawn. Lines thinner than a pixel stay whole.
@fragment
fn fragment_scaled(in: VertexOutput) -> @location(0) vec4<f32> {
    let across = dpdx(in.uv);
    let down = dpdy(in.uv);
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < 16u; i++) {
        let at = vec2<f32>(f32(i & 3u), f32(i >> 2u)) / 4.0 - 0.375;
        sum += textureSampleLevel(scene, scene_sampler, in.uv + at.x * across + at.y * down, 0.0);
    }
    return sum / 16.0;
}
