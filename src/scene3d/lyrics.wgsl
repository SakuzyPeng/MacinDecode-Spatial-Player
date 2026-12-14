// The atlas is coverage, not colour. Artwork is sampled in sRGB coordinates
// and composited in linear light in the floating point export target.
@group(0) @binding(0) var glyphs: texture_2d<f32>;
@group(0) @binding(1) var cover: texture_2d<f32>;
@group(0) @binding(2) var filtering: sampler;
struct Out {
    @builtin(position) p:vec4f,
    @location(0) uv:vec2f,
    @location(1) tint:vec4f,
    @location(2) @interpolate(flat) material:vec4f,
    @location(3) pattern:vec2f,
}
@vertex fn vertex(@location(0) p:vec4f,@location(1) uv:vec2f,@location(2) tint:vec4f,@location(3) material:vec4f,@location(4) pattern:vec2f)->Out{
    return Out(p,uv,tint,material,pattern);
}
fn pixel(in:Out)->vec4f{
    // The album wall and the caption card share this pass. A zoomed
    // wall must stop at the camera viewport, even beyond its front edge.
    if in.material.w>0. && in.p.y>=in.material.w { discard; }
    let kind=in.material.x;
    var ink=in.tint;
    if kind==3.0 {
        ink*=textureSampleLevel(cover,filtering,in.uv,0.);
    } else if kind!=0.0 {
        let pos=vec2u(floor(in.uv));
        if kind==1.0 {
            ink.a*=textureLoad(glyphs,pos,0).a;
        }else{
            ink.a*=textureSampleLevel(glyphs,filtering,in.uv/vec2f(textureDimensions(glyphs)),0.).a;
        }
        // Integer hash is stable across adapters, seek and export order.
        let grid=vec2u(floor(max(in.pattern,vec2f(0.0))));
        var h=grid.x*374761393u+grid.y*668265263u;
        h=(h^(h>>13u))*1274126177u;
        let rank=f32((h^(h>>16u))&65535u)/65536.;
        let edge=in.material.z;
        if select(rank>=edge,rank< -1.-edge,edge<0.) {ink.a=0.;}
    }
    return ink;
}
@fragment fn srgb(in:Out)->@location(0) vec4f{return pixel(in);}
fn decoded(in:Out)->vec4f{
    let ink=pixel(in);
    let c=ink.rgb;
    let rgb=select(pow((c+0.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(0.04045));
    return vec4f(rgb,ink.a);
}
@fragment fn linear_sdr(in:Out)->@location(0) vec4f{return decoded(in);}
@fragment fn linear(in:Out)->@location(0) vec4f{
    let ink=decoded(in);
    return vec4f(ink.rgb*in.material.y,ink.a);
}
