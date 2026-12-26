// Each invocation owns four columns by two rows, so even the two planar 4:2:2
// chroma planes can be packed in aligned words without write races.
// packing: 0 = P010LE (4:2:0 semi-planar), 1 = YUV422P10LE (4:2:2 planar),
//          2 = P210LE (4:2:2 semi-planar).
struct Settings { width:u32, height:u32, hdr:u32, packing:u32 };
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var ui: texture_2d<f32>;
@group(0) @binding(2) var<storage,read_write> output: array<u32>;
@group(0) @binding(3) var<uniform> cfg: Settings;
// The fill blends over a track on an opaque panel. Levels are relative to
// 203-nit diffuse white. stage: the stage's rect; everything outside it is the
// meter panel. paper: the stage paper, the panel paper, Peak (0 in SDR) and 1
// to measure light by luminance. tips.x: the tips' ceiling. boost: each tip's
// emission and sRGB colour.
struct MeterLights { extent:vec4f, track:vec4f, panel:vec4f, stage:vec4f, paper:vec4f, tips:vec4f,
                     tip:array<vec4f,24>, boost:array<vec4f,24> };
@group(0) @binding(4) var<uniform> meters:MeterLights;
fn inside(pos:vec2f, rect:vec4f)->bool { return all(pos>=rect.xy) && all(pos<rect.zw); }

fn srgb_decode(c:vec3f)->vec3f {
    return select(pow((c+0.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(0.04045));
}
fn pq(nits:f32)->u32{
    let p=pow(clamp(nits/10000.0,0.0,1.0),2610.0/16384.0);
    return u32(round(4095.0*pow((0.8359375+18.8515625*p)/(1.0+18.6875*p),2523.0/32.0)));
}
// Recover fill coverage from the fill/track/panel triangle in
// egui's gamma-space render target. The exposed panel matters where the track
// and fill are both antialiased. Marker ink falls outside this triangle.
fn meter_coverage(sample_rgb:vec3f, fill:vec3f, track:vec3f, panel:vec3f)->f32 {
    let span=fill-track;
    let background=panel-track;
    let normal=cross(span,background);
    let area2=dot(normal,normal);
    var base=track;
    if area2>1e-12 {
        let delta=sample_rgb-track;
        let fill_weight=dot(cross(delta,background),normal)/area2;
        let panel_weight=dot(cross(span,delta),normal)/area2;
        // Among the uncovered layers, what fraction is the panel?
        base=mix(track,panel,clamp(panel_weight/max(1.0-fill_weight,1e-6),0.0,1.0));
    }
    let ink=fill-base;
    let share=clamp(dot(sample_rgb-base,ink)/max(dot(ink,ink),1e-6),0.0,1.0);
    return select(0.0,share,distance(sample_rgb,base+share*ink)<2.0/255.0);
}
// How the export measures light: luminance, or the strongest primary.
fn light_measure(c:vec3f)->f32 {
    return select(max(c.r,max(c.g,c.b)),dot(c,vec3f(0.2126,0.7152,0.0722)),meters.paper.w>0.5);
}
// Where a primary would pass Peak, trade saturation for it at the same
// luminance: the highlight warms toward white instead of dimming. A luminance
// past Peak itself clips there as grey.
fn fit_peak(c:vec3f, peak:f32)->vec3f {
    let m=max(c.r,max(c.g,c.b));
    if peak<=0.0 || m<=peak {
        return c;
    }
    let y=dot(c,vec3f(0.2126,0.7152,0.0722));
    if y>=peak {
        return vec3f(peak);
    }
    return mix(c,vec3f(y),(m-peak)/(m-y));
}
fn composite(at:vec2u)->vec3f {
    let s=textureLoad(scene,at,0).rgb;
    let o=textureLoad(ui,at,0);
    let srgb=clamp(o.rgb/max(o.a,0.00001),vec3f(0),vec3f(1));
    let pos=vec2f(at)+0.5;
    let paper=select(meters.paper.y,meters.paper.x,inside(pos,meters.stage));
    let ink=srgb_decode(srgb)*paper;
    var glow=vec3f(0);
    if cfg.hdr!=0u && inside(pos,meters.extent+vec4f(0.0,-1.0,1.0,1.0)) {
        for(var i=0u;i<24u;i++){
            // A tip ends on a fractional pixel, so its last column and its top and
            // bottom rows are partly covered and their centres can fall outside the
            // rect: widen the test by a pixel everywhere but the side that joins the
            // rest of the fill.
            if inside(pos,meters.tip[i]+vec4f(0.0,-1.0,1.0,1.0)) {
                let fill=meters.boost[i].yzw;
                let share=meter_coverage(srgb,fill,meters.track.rgb,meters.panel.rgb);
                let lit=srgb_decode(fill);
                // The same rise as fragment_linear's, from the panel paper to the
                // ceiling, measured on the tip's own colour.
                let top=meters.tips.x/max(light_measure(lit),0.001);
                let base=min(paper,top);
                let gain=base*pow(top/base,meters.boost[i].x);
                glow=lit*(share*o.a*(gain-paper));
                break;
            }
        }
    }
    var lin=mix(s,ink,o.a)+glow;
    if cfg.hdr!=0u {
        lin=fit_peak(lin,meters.paper.z);
    }
    return lin;
}
const BT2020_Y=vec3f(0.2627,0.6780,0.0593);

// From linear sRGB at 203-nit diffuse white to scene light for a 1000-nit
// HLG reference display. Scale saturated highlights uniformly to fit the signal.
fn hlg_scene(lin:vec3f)->vec3f {
    let wide=vec3f(dot(lin,vec3f(0.627404,0.329283,0.043313)),
                   dot(lin,vec3f(0.069097,0.919540,0.011362)),
                   dot(lin,vec3f(0.016391,0.088013,0.895595)));
    let display=wide*0.203;
    let e=max(vec3f(0),display*pow(max(dot(display,BT2020_Y),1e-9),1.0/1.2-1.0));
    return e/max(1.0,max(e.r,max(e.g,e.b)));
}

fn pixel(at:vec2u)->vec3f {
    let lin=composite(at);
    var rgb:vec3f;
    var weights=vec3f(0.2126,0.7152,0.0722);
    if cfg.hdr!=0 {
        weights=BT2020_Y;
        let e=hlg_scene(lin);
        rgb=select(0.17883277*log(max(12.0*e-0.28466892,vec3f(1e-9)))+0.55991073,
                   sqrt(3.0*e),e<=vec3f(1.0/12.0));
    } else {
        let c=clamp(lin,vec3f(0),vec3f(1));
        rgb=select(1.099*pow(c,vec3f(0.45))-0.099,4.5*c,c<vec3f(0.018));
    }
    let y=dot(rgb,weights);
    return vec3f(y,(rgb.b-y)/(2.0*(1.0-weights.b)),(rgb.r-y)/(2.0*(1.0-weights.r)));
}
fn lum(y:f32)->u32{return u32(round(64.0+876.0*clamp(y,0.,1.)));}
fn chrom(c:f32)->u32{return u32(round(512.0+896.0*clamp(c,-0.5,0.5)));}
fn pair(a:u32,b:u32)->u32{return a|(b<<16u);}

@compute @workgroup_size(8,8)
fn pack(@builtin(global_invocation_id) id:vec3u){
    let x=id.x*4u;
    let y=id.y*2u;
    let area=cfg.width*cfg.height;
    if x<cfg.width && y<cfg.height {
        var previous:array<vec2f,2>;
        for(var row=0u;row<2u;row++) {
            var uv:array<vec2f,2>;
            // Chroma is signalled as co-sited with the left (even) pixel, so filter
            // it centred there with [1 2 1] taps; a pair average would sit between
            // the two and shift colour half a pixel against luma. The first column
            // repeats itself as its left neighbour.
            var left=pixel(vec2u(max(x,1u)-1u,y+row)).yz;
            for(var col=0u;col<2u;col++){
                let at=vec2u(x+2u*col,y+row);
                let a=pixel(at);let b=pixel(at+vec2u(1,0));
                let shift=select(6u,0u,cfg.packing==1u);
                output[(at.y*cfg.width+at.x)/2u]=pair(lum(a.x)<<shift,lum(b.x)<<shift);
                uv[col]=(left+2.0*a.yz+b.yz)*0.25;
                left=b.yz;
            }
            if cfg.packing==1u {
                let i=(y+row)*cfg.width/4u+x/4u;
                output[area/2u+i]=pair(chrom(uv[0].x),chrom(uv[1].x));
                output[3u*area/4u+i]=pair(chrom(uv[0].y),chrom(uv[1].y));
            } else if cfg.packing==2u {
                let base=area/2u+(y+row)*(cfg.width/2u)+x/2u;
                output[base]=pair(chrom(uv[0].x)<<6u,chrom(uv[0].y)<<6u);
                if x+2u<cfg.width {
                    output[base+1u]=pair(chrom(uv[1].x)<<6u,chrom(uv[1].y)<<6u);
                }
            } else if row==1u {
                for(var k=0u;k<2u;k++){
                    let c=(previous[k]+uv[k])*0.5;
                    output[area/2u+(y/2u)*cfg.width/2u+x/2u+k]=pair(chrom(c.x)<<6u,chrom(c.y)<<6u);
                }
            }
            previous=uv;
        }
    }
}

// The signed Q14 RGB-to-LMS rows carried by the Profile 8.4 RPU template.
// PQ is monotonic, so the maximum component can be taken before encoding.
fn analysis_codes(nits:vec3f)->vec2u {
    let lms=vec3f(dot(nits,vec3f(7222,8771,390)),
                  dot(nits,vec3f(2654,12430,1300)),
                  dot(nits,vec3f(0,422,15962)))/16384.0;
    return vec2u(pq(max(lms.x,max(lms.y,lms.z))),pq(max(nits.r,max(nits.g,nits.b))));
}

var<workgroup> minima:array<atomic<u32>,2>;
var<workgroup> maxima:array<atomic<u32>,2>;
var<workgroup> sums:array<atomic<u32>,2>;

@compute @workgroup_size(8,8)
fn analyze(@builtin(global_invocation_id) id:vec3u, @builtin(local_invocation_index) tid:u32,
           @builtin(workgroup_id) group:vec3u) {
    if tid==0u {
        for(var i=0u;i<2u;i++) {
            atomicStore(&minima[i],4095u);
            atomicStore(&maxima[i],0u);
            atomicStore(&sums[i],0u);
        }
    }
    workgroupBarrier();
    let origin=id.xy*vec2u(4,2);
    var lo=vec2u(4095);
    var hi=vec2u(0);
    var sum=vec2u(0);
    for(var y=origin.y;y<min(origin.y+2u,cfg.height);y++) {
        for(var x=origin.x;x<min(origin.x+4u,cfg.width);x++) {
            let e=hlg_scene(composite(vec2u(x,y)));
            let nits=1000.0*e*pow(max(dot(e,BT2020_Y),1e-9),0.2);
            let codes=analysis_codes(nits);
            lo=min(lo,codes);
            hi=max(hi,codes);
            sum+=codes;
        }
    }
    for(var i=0u;i<2u;i++) {
        atomicMin(&minima[i],lo[i]);
        atomicMax(&maxima[i],hi[i]);
        atomicAdd(&sums[i],sum[i]);
    }
    workgroupBarrier();
    if tid==0u {
        let tile=group.y*((cfg.width+31u)/32u)+group.x;
        for(var i=0u;i<2u;i++) {
            let base=6u*tile+3u*i;
            output[base]=atomicLoad(&minima[i]);
            output[base+1u]=atomicLoad(&maxima[i]);
            output[base+2u]=atomicLoad(&sums[i]);
        }
    }
}

// The Export Video window's HDR preview: the composite on an extended-range
// surface, in linear BT.709 where 1.0 is the system's SDR white. `scale` is
// that white in the surface's own units (1 on Apple EDR, SDR white / 80 nits
// on Windows scRGB) and `headroom` the brightest the display shows right now,
// as a multiple of it. peak is the maximum primary of the enabled elements,
// in the same units as headroom.
struct Display { scale:f32, headroom:f32, peak:f32, pad:f32 };
@group(0) @binding(5) var shown: texture_storage_2d<rgba16float,write>;
@group(0) @binding(6) var<uniform> display: Display;

// What the signal `pack` writes shows on that reference display, back in BT.709
// and relative to diffuse white. Quantisation and chroma subsampling aside, this
// is the file's picture: the same fit to the signal, the same OOTF.
fn reference_light(lin:vec3f)->vec3f {
    let e=hlg_scene(lin);
    let rel=1000.0*e*pow(max(dot(e,BT2020_Y),1e-9),0.2)/203.0;
    return max(vec3f(0),vec3f(dot(rel,vec3f(1.660491,-0.587641,-0.072850)),
                              dot(rel,vec3f(-0.124550,1.132900,-0.008349)),
                              dot(rel,vec3f(-0.018151,-0.100579,1.118730))));
}

// Fit the signal into the headroom the display has right now. Up to SDR white
// the light is shown as it is, so the picture's diffuse white matches the
// interface around it; above, a rational curve with slope 1 there reaches the
// headroom exactly at the composition's peak. Without headroom (macOS raises it only
// once extended-range content is on screen) highlights clip. Scaling by maxRGB
// keeps the hue.
fn fit_headroom(rel:vec3f, headroom:f32, peak:f32)->vec3f {
    let m=max(rel.r,max(rel.g,rel.b));
    let knee=1.0;
    if m<=knee {
        return rel;
    }
    if headroom>=peak || headroom<knee+1e-3 {
        return rel*min(1.0,headroom/m);
    }
    let a=(peak-knee)/(headroom-knee);
    let x=(min(m,peak)-knee)/(peak-knee);
    return rel*((knee+(headroom-knee)*a*x/(1.0+(a-1.0)*x))/m);
}

@compute @workgroup_size(8,8)
fn monitor(@builtin(global_invocation_id) id:vec3u) {
    if id.x>=cfg.width || id.y>=cfg.height {
        return;
    }
    let lin=composite(id.xy);
    var rel=clamp(lin,vec3f(0),vec3f(1));
    if cfg.hdr!=0u {
        rel=fit_headroom(reference_light(lin),display.headroom,display.peak);
    }
    textureStore(shown,id.xy,vec4f(rel*display.scale,1.0));
}

fn srgb_encode(c:vec3f)->vec3f {
    let x=clamp(c,vec3f(0),vec3f(1));
    return select(1.055*pow(x,vec3f(1.0/2.4))-0.055,12.92*x,x<=vec3f(0.0031308));
}

@compute @workgroup_size(8,8)
fn rgba8(@builtin(global_invocation_id) id:vec3u) {
    let origin=id.xy*vec2u(4,2);
    for(var y=origin.y;y<min(origin.y+2u,cfg.height);y++) {
        for(var x=origin.x;x<min(origin.x+4u,cfg.width);x++) {
            var lin=composite(vec2u(x,y));
            if cfg.hdr!=0u {
                lin=fit_headroom(reference_light(lin),1.0,max(meters.paper.z,1.0));
            }
            let rgb=vec3u(round(srgb_encode(lin)*255.0));
            output[y*cfg.width+x]=rgb.r|(rgb.g<<8u)|(rgb.b<<16u)|(255u<<24u);
        }
    }
}
