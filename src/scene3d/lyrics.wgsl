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
    @location(4) @interpolate(flat) letter:vec4f,
}
@vertex fn vertex(@location(0) p:vec4f,@location(1) uv:vec2f,@location(2) tint:vec4f,@location(3) material:vec4f,@location(4) pattern:vec2f,@location(5) letter:vec4f)->Out{
    // Interpolate glyphs in their own coordinates. The derivatives
    // and the coverage must be the same wherever the atlas stored a letter.
    let local = select(uv, uv - letter.xy, material.x == 1. || material.x == 2.);
    return Out(p,local,tint,material,pattern,letter);
}
/// The dots of the pixel face. On a flat display each fills whole pixels and is
/// taken as it is. On a wall none does: there every pixel gets as much ink as
/// the dots cover of it, or strokes would be uneven and the thin ones break.
/// Beyond the letter's own part of the atlas others begin.
fn dots(uv:vec2f,dx:vec2f,dy:vec2f,letter:vec4f)->f32{
    let origin = vec2i(letter.xy);
    let extent = letter.zw - letter.xy;
    let size=vec2f(1.)/max(abs(vec2f(dx.x,dy.y)),vec2f(0.0001));
    let turned=max(abs(dx.y),abs(dy.x));
    if turned<0.0005 && all(abs(size-round(size))<vec2f(0.01)) && all(size>vec2f(0.5)) {
        if any(uv < vec2f(0.)) || any(uv >= extent) { return 0.; }
        return textureLoad(glyphs, origin + vec2i(uv), 0).a;
    }
    // Sum every dot touched by the pixel. Clipping first bounds the loops
    // by the glyph itself, even at a grazing angle or a very small scale.
    let box=max(abs(dx)+abs(dy),vec2f(0.0001));
    let low=clamp(uv-0.5*box,vec2f(0.),extent);
    let high=clamp(uv+0.5*box,vec2f(0.),extent);
    let first=vec2i(floor(low));
    let end=vec2i(ceil(high));
    var ink=0.;
    for(var y=first.y; y<end.y; y++){
        let height=min(high.y,f32(y+1))-max(low.y,f32(y));
        for(var x=first.x; x<end.x; x++){
            let width=min(high.x,f32(x+1))-max(low.x,f32(x));
            ink+=textureLoad(glyphs,origin+vec2i(x,y),0).a*width*height;
        }
    }
    return ink/(box.x*box.y);
}
// A smooth glyph has a transparent border. Keep the bilinear footprint
// inside its own texels and account for the missing ink at the edges.
fn glyph_tap(p:vec2f, letter:vec4f, texel:vec2f)->f32{
    let extent = letter.zw - letter.xy;
    let weight = clamp(min(p, extent-p)+vec2f(0.5), vec2f(0.), vec2f(1.));
    let centre = clamp(p, vec2f(0.5), extent-vec2f(0.5));
    let uv = (letter.xy + centre) * texel;
    return textureSampleLevel(glyphs,filtering,uv,0.).a * weight.x * weight.y;
}
fn smooth_glyph(uv:vec2f, dx:vec2f, dy:vec2f, letter:vec4f)->f32{
    let texel = vec2f(1.) / vec2f(textureDimensions(glyphs));
    // On a tilted wall one axis can shrink much more than the other.
    // Sample each independently, with a single tap at ordinary sizes.
    let count = clamp(ceil(vec2f(length(dx),length(dy))*0.65),vec2f(1.),vec2f(6.));
    let n = vec2i(count);
    if all(n == vec2i(1)) { return glyph_tap(uv,letter,texel); }
    let step = vec2f(1.) / count;
    var sum = 0.;
    for(var y=0; y<n.y; y++){
        let oy = (f32(y)+0.5)*step.y-0.5;
        for(var x=0; x<n.x; x++){
            let ox = (f32(x)+0.5)*step.x-0.5;
            sum += glyph_tap(uv+dx*ox+dy*oy,letter,texel);
        }
    }
    return sum * step.x * step.y;
}
fn pixel(in:Out)->vec4f{
    // Derivatives have to come before any pixel goes a way of its own.
    let dx=dpdx(in.uv);
    let dy=dpdy(in.uv);
    // The album wall and the caption card share this pass. A zoomed
    // wall must stop at the camera viewport, even beyond its front edge.
    if in.material.w>0. && in.p.y>=in.material.w { discard; }
    let kind=in.material.x;
    var ink=in.tint;
    if kind==3.0 {
        // A display shows the cover far smaller than the file: take the copy
        // of the size it is drawn at.
        ink*=textureSampleGrad(cover,filtering,in.uv,dx,dy);
    } else if kind<0.0 {
        // Architectural slate / paper niche backing: subtle top cove wash,
        // perspective-uniform recess shadow around all four edges, and an
        // inner hairline reveal. Output stays bounded in sRGB [0, 1] before
        // HDR paper scaling.
        let aspect=max(in.pattern.x,0.2);
        let niche=clamp(in.pattern.y,0.0,1.0);
        let dark=in.material.z>0.5;
        let sx=select(1.0,aspect,aspect>1.0);
        let sy=select(1.0/aspect,1.0,aspect>1.0);
        let left=in.uv.x*sx;
        let right=(1.0-in.uv.x)*sx;
        let top=in.uv.y*sy;
        let bottom=(1.0-in.uv.y)*sy;
        let edge=0.045;
        let sh_top=pow(clamp(1.0-top/(edge*1.15),0.0,1.0),2.2);
        let sh_bot=pow(clamp(1.0-bottom/(edge*0.72),0.0,1.0),2.2)*0.60;
        let sh_side=pow(clamp(1.0-min(left,right)/(edge*0.85),0.0,1.0),2.2)*0.72;
        let recess=clamp(max(max(sh_top,sh_bot),sh_side),0.0,1.0)*niche;
        let y=clamp(in.uv.y,0.0,1.0);
        var rgb=ink.rgb;
        if dark {
            let wash=(1.0-smoothstep(0.0,0.42,y))*0.024*niche;
            let falloff=smoothstep(0.62,1.0,y)*0.020*niche;
            rgb=rgb+vec3f(wash,wash*0.92,wash*0.80)-vec3f(falloff);
            rgb=mix(rgb,rgb*vec3f(0.52,0.50,0.48),recess*0.52);
        } else {
            let top_wash=(1.0-smoothstep(0.0,0.11,y))*0.015*niche;
            let bot_wash=smoothstep(0.86,1.0,y)*0.010*niche;
            let tone=vec3f(0.75,0.88,1.05);
            rgb=rgb-tone*(top_wash+bot_wash);
            rgb=mix(rgb,vec3f(0.76,0.71,0.64),recess*0.36);
        }
        let min_d=min(min(left,right),min(top,bottom));
        let hairline=(1.0-smoothstep(0.0,0.0055,min_d))*niche;
        let rim_col=select(vec3f(0.45,0.39,0.32),vec3f(0.58,0.52,0.46),dark);
        let rim_mix=select(0.28,0.16,dark);
        ink=vec4f(clamp(mix(rgb,rim_col,hairline*rim_mix),vec3f(0.0),vec3f(1.0)),ink.a);
    } else if kind!=0.0 {
        if kind==1.0 {
            ink.a*=dots(in.uv,dx,dy,in.letter);
        }else{
            ink.a*=smooth_glyph(in.uv,dx,dy,in.letter);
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
