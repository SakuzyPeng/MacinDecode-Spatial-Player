// Each invocation owns four columns by two rows, so even the two planar 4:2:2
// chroma planes can be packed in aligned words without write races.
// packing: 0 = P010LE (4:2:0 semi-planar), 1 = YUV422P10LE (4:2:2 planar),
//          2 = P210LE (4:2:2 semi-planar).
struct Settings { width:u32, height:u32, hdr:u32, packing:u32 };
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var ui: texture_2d<f32>;
@group(0) @binding(2) var<storage,read_write> output: array<u32>;
@group(0) @binding(3) var<uniform> cfg: Settings;
// The fill blends over a track on an opaque panel. boost contains its strength and sRGB colour.
struct MeterLights { extent:vec4f, track:vec4f, panel:vec4f, tip:array<vec4f,24>, boost:array<vec4f,24> };
@group(0) @binding(4) var<uniform> meters:MeterLights;
fn inside(pos:vec2f, rect:vec4f)->bool { return all(pos>=rect.xy) && all(pos<rect.zw); }
var<workgroup> min_pq:atomic<u32>;
var<workgroup> max_pq:atomic<u32>;
var<workgroup> sum_pq:atomic<u32>;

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
fn pixel(at:vec2u)->vec4f {
    let s=textureLoad(scene,at,0).rgb;
    let o=textureLoad(ui,at,0);
    let srgb=clamp(o.rgb/max(o.a,0.00001),vec3f(0),vec3f(1));
    let ink=srgb_decode(srgb);
    let pos=vec2f(at)+0.5;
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
                glow=lit*(share*o.a*meters.boost[i].x/max(0.001,max(lit.r,max(lit.g,lit.b))));
                break;
            }
        }
    }
    let lin=mix(s,ink,o.a)+glow;
    var rgb:vec3f;
    var weights=vec3f(0.2126,0.7152,0.0722);
    var nits=lin*203.0;
    if cfg.hdr!=0 {
        weights=vec3f(0.2627,0.6780,0.0593);
        let wide=vec3f(dot(lin,vec3f(0.627404,0.329283,0.043313)),
                      dot(lin,vec3f(0.069097,0.919540,0.011362)),
                      dot(lin,vec3f(0.016391,0.088013,0.895595)));
        // Reference HLG display at 1000 nits, gamma 1.2, diffuse white 203 nits.
        let display=wide*0.203;
        var e=max(vec3f(0),display*pow(max(dot(display,weights),1e-9),1.0/1.2-1.0));
        // HLG defines scene light only up to 1. The inverse OOTF lifts a saturated
        // highlight past that in its strongest channel, which a decoder would clip
        // into a hue shift: scale the whole vector instead, keeping the hue.
        e/=max(1.0,max(e.r,max(e.g,e.b)));
        // What the reference display shows for this signal (forward OOTF), so L1
        // describes the delivered picture, scaled highlights included.
        nits=1000.0*e*pow(max(dot(e,weights),1e-9),0.2);
        rgb=select(0.17883277*log(max(12.0*e-0.28466892,vec3f(1e-9)))+0.55991073,
                   sqrt(3.0*e),e<=vec3f(1.0/12.0));
    } else {
        let c=clamp(lin,vec3f(0),vec3f(1));
        rgb=select(1.099*pow(c,vec3f(0.45))-0.099,4.5*c,c<vec3f(0.018));
    }
    let y=dot(rgb,weights);
    // Dolby Vision L1 is a statistic of each pixel's maxRGB, not of its luminance:
    // luminance puts a saturated 1000-nit highlight near 70 nits.
    return vec4f(y,(rgb.b-y)/(2.0*(1.0-weights.b)),(rgb.r-y)/(2.0*(1.0-weights.r)),
                 f32(pq(max(nits.r,max(nits.g,nits.b)))));
}
fn lum(y:f32)->u32{return u32(round(64.0+876.0*clamp(y,0.,1.)));}
fn chrom(c:f32)->u32{return u32(round(512.0+896.0*clamp(c,-0.5,0.5)));}
fn pair(a:u32,b:u32)->u32{return a|(b<<16u);}

@compute @workgroup_size(8,8)
fn pack(@builtin(global_invocation_id) id:vec3u,@builtin(local_invocation_index) tid:u32,@builtin(workgroup_id) group:vec3u){
    if tid==0 {atomicStore(&min_pq,4095u);atomicStore(&max_pq,0u);atomicStore(&sum_pq,0u);}
    workgroupBarrier();
    let x=id.x*4u;
    let y=id.y*2u;
    let area=cfg.width*cfg.height;
    if x<cfg.width && y<cfg.height {
        var previous:array<vec2f,2>;
        var lo=4095u;var hi=0u;var total=0u;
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
                lo=min(lo,min(u32(a.w),u32(b.w)));hi=max(hi,max(u32(a.w),u32(b.w)));
                total+=u32(a.w)+u32(b.w);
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
        atomicMin(&min_pq,lo);atomicMax(&max_pq,hi);atomicAdd(&sum_pq,total);
    }
    workgroupBarrier();
    if tid==0u{
        let payload=select(3u*area/4u,area,cfg.packing!=0u);
        let tile=group.y*((cfg.width+31u)/32u)+group.x;
        output[payload+3u*tile]=atomicLoad(&min_pq);
        output[payload+3u*tile+1u]=atomicLoad(&max_pq);
        output[payload+3u*tile+2u]=atomicLoad(&sum_pq);
    }
}
