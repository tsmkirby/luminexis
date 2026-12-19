// Exposure fusion pyramid, following darktable basecurve.cl and the CPU port.
// Compact pyramid rows; only original input/output use the graph stride.
struct Dims { w: u32, h: u32, stride: u32, first: u32, top_weight_scale: f32 }
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> coarse: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> d: Dims;

const weights = array<f32,5>(0.0625,0.25,0.375,0.25,0.0625);
fn mirror(x: i32, n: u32) -> u32 {
    return u32(min(abs(x), 2*i32(n)-x-1));
}
fn cw() -> u32 { return (d.w+1u)/2u; }
fn inside(g: vec3<u32>) -> bool { return g.x<d.w && g.y<d.h; }

// Reduction evaluates only samples retained by the even-coordinate decimation.
@compute @workgroup_size(16,16)
fn reduce_h(@builtin(global_invocation_id) g: vec3<u32>) {
    if (g.x>=cw() || g.y>=d.h) { return; }
    var value=vec4<f32>(0.0);
    for(var i=0; i<5; i++) {
        value += src[g.y*d.w+mirror(i32(2u*g.x)+i-2,d.w)]*weights[i];
    }
    dst[g.y*cw()+g.x]=value;
}
@compute @workgroup_size(16,16)
fn reduce_v(@builtin(global_invocation_id) g: vec3<u32>) {
    if(g.x>=cw() || g.y >= (d.h+1u)/2u) { return; }
    var value=vec4<f32>(0.0);
    for(var i=0; i<5; i++) {
        value += src[mirror(i32(2u*g.y)+i-2,d.h)*cw()+g.x]*weights[i];
    }
    dst[g.y*cw()+g.x]=value;
}
// Expansion inserts four times each coarse sample at even-even sites. Skip
// the zero sites while keeping the nonzero tap order of the separable blur.
fn expanded(x: u32,y: u32) -> vec3<f32> {
    var value=vec3<f32>(0.0);
    for(var j=0; j<5; j++) {
        let yy=mirror(i32(y)+j-2,d.h);
        if(yy%2u==0u) {
            var row=vec3<f32>(0.0);
            for(var i=0; i<5; i++) {
                let xx=mirror(i32(x)+i-2,d.w);
                if(xx%2u==0u) { row += (4.0*coarse[(yy/2u)*cw()+xx/2u].xyz)*weights[i]; }
            }
            value += row*weights[j];
        }
    }
    return value;
}
@compute @workgroup_size(16,16)
fn adjust(@builtin(global_invocation_id) g: vec3<u32>) {
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    var p=dst[i];
    let lap=p.xyz-expanded(g.x,g.y);
    let sq=lap*lap;
    p.w *= 0.1+sqrt((sq.x+sq.y)+sq.z);
    dst[i]=p;
}
@compute @workgroup_size(16,16)
fn blend(@builtin(global_invocation_id) g: vec3<u32>) {
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=src[i];
    var v=vec4<f32>((p.xyz-expanded(g.x,g.y))*p.w,p.w);
    if(d.first==0u) { v += dst[i]; }
    dst[i]=v;
}
@compute @workgroup_size(16,16)
fn blend_top(@builtin(global_invocation_id) g: vec3<u32>) {
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=src[i];
    let weight=p.w*d.top_weight_scale;
    var v=vec4<f32>(p.xyz*weight,weight);
    if(d.first==0u) { v += dst[i]; }
    dst[i]=v;
}
fn normalized(p: vec4<f32>) -> vec3<f32> {
    if(p.w>1e-8) {
        let q=p.xyz/p.w;
        return q+fma(-q,vec3<f32>(p.w),p.xyz)/p.w;
    }
    return p.xyz;
}
@compute @workgroup_size(16,16)
fn normalize_top(@builtin(global_invocation_id) g: vec3<u32>) {
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=dst[i];
    dst[i]=vec4<f32>(normalized(p),p.w);
}
@compute @workgroup_size(16,16)
fn reconstruct(@builtin(global_invocation_id) g: vec3<u32>) {
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=dst[i];
    dst[i]=vec4<f32>(normalized(p)+expanded(g.x,g.y),p.w);
}
@compute @workgroup_size(16,16)
fn finalize(@builtin(global_invocation_id) g: vec3<u32>) {
    if(!inside(g)) { return; }
    let i=g.y*d.stride+g.x;
    dst[i]=vec4<f32>(max(coarse[g.y*d.w+g.x].xyz,vec3<f32>(0.0)),src[i].w);
}
