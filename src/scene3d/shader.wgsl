// Object scene shader.
//
// Deliberately dumb: one matrix multiply and a passthrough. All shading —
// three-tone faces and aerial perspective — happens on the CPU in
// `scene3d::mesh`, because the scene is rebuilt every frame anyway and keeping
// the maths in Rust keeps every visual parameter reachable from a unit test.

struct Uniforms {
    view_projection: mat4x4<f32>,
    // HDR export only, relative to 203-nit diffuse white: x the stage paper,
    // y the object and z the trail ceiling (0 for SDR), w 1 to measure light by
    // luminance rather than by the strongest primary.
    levels: vec4<f32>,
    // x: the measure of the object colour at its lit face, which reaches the
    // ceiling at full emission.
    reference: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) @interpolate(flat) emission: f32,
};

@vertex
fn vertex_main(
    @location(0) position: vec3<f32>,
    @location(1) colour: vec4<f32>,
    @location(2) emission: f32,
) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = uniforms.view_projection * vec4<f32>(position, 1.0);
    out.colour = colour;
    out.emission = emission;
    return out;
}

// Preferred path: a plain Unorm target takes the theme's sRGB bytes unchanged.
@fragment
fn fragment_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.colour;
}

// Fallback for an sRGB-aware target, which encodes on write. Undo that first so
// the pixel still lands on the theme colour it was authored as.
@fragment
fn fragment_main_srgb(in: VertexOutput) -> @location(0) vec4<f32> {
    let lower = in.colour.rgb / 12.92;
    let higher = pow((in.colour.rgb + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    let linear = select(higher, lower, in.colour.rgb <= vec3<f32>(0.04045));
    return vec4<f32>(linear, in.colour.a);
}

// Linear light for the HDR export. Unlit surfaces sit at the stage paper. An
// emissive vertex rises from there toward its ceiling geometrically, so a level
// in decibels maps to stops; a multiplicative gain keeps the cube's three tones
// apart instead of washing them out. Nothing passes its ceiling: a colour
// lighter than the reference stops where its own measure reaches it.
@fragment
fn fragment_linear(in: VertexOutput) -> @location(0) vec4<f32> {
    let rgb = in.colour.rgb;
    let linear = select(pow((rgb + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), rgb / 12.92, rgb <= vec3<f32>(0.04045));
    let paper = uniforms.levels.x;
    // 0 is unlit, 1..2 is an object and 3..4 is a trail (scene.rs).
    let trail = in.emission >= 3.0;
    let emission = in.emission - select(1.0, 3.0, trail);
    let ceiling = select(uniforms.levels.y, uniforms.levels.z, trail);
    if ceiling <= 0.0 || in.emission == 0.0 {
        return vec4<f32>(linear * paper, in.colour.a);
    }
    let luminance = dot(linear, vec3<f32>(0.2126, 0.7152, 0.0722));
    let strongest = max(max(linear.r, linear.g), linear.b);
    let measure = select(strongest, luminance, uniforms.levels.w > 0.5);
    // The paper can be brighter than the selected ceiling. Limit both
    // endpoints so the colour never exceeds it or dims as the level rises.
    let top = ceiling / max(uniforms.reference.x, measure);
    let base = min(paper, top);
    let gain = base * pow(top / base, emission);
    return vec4<f32>(linear * gain, in.colour.a);
}
