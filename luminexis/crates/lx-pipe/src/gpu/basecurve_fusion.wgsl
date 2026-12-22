// Exposure fusion pyramid, following darktable basecurve.cl and the CPU port.
// Compact pyramid rows; only original input/output use the graph stride.
struct Dims { w: u32, h: u32, stride: u32, first: u32, top_weight_scale: f32 }
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> coarse: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> d: Dims;

const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;
fn pin(v: f32) -> f32 {
    if (native_rounding) { return v; }
    atomicStore(&rounded[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[rounding_lane]));
}
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }
fn div(a: f32, b: f32) -> f32 { return pin(a / b); }
fn add3(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> { return vec3<f32>(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z)); }
fn sub3(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> { return vec3<f32>(sub(a.x, b.x), sub(a.y, b.y), sub(a.z, b.z)); }
fn mul3(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> { return vec3<f32>(mul(a.x, b.x), mul(a.y, b.y), mul(a.z, b.z)); }
fn mul3s(a: vec3<f32>, s: f32) -> vec3<f32> { return vec3<f32>(mul(a.x, s), mul(a.y, s), mul(a.z, s)); }
fn add4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z), add(a.w, b.w));
}
fn mul4s(a: vec4<f32>, s: f32) -> vec4<f32> {
    return vec4<f32>(mul(a.x, s), mul(a.y, s), mul(a.z, s), mul(a.w, s));
}

const weights = array<f32,5>(0.0625,0.25,0.375,0.25,0.0625);
fn mirror(x: i32, n: u32) -> u32 {
    return u32(min(abs(x), 2*i32(n)-x-1));
}
fn cw() -> u32 { return (d.w+1u)/2u; }
fn inside(g: vec3<u32>) -> bool { return g.x<d.w && g.y<d.h; }

// Reduction evaluates only samples retained by the even-coordinate decimation.
@compute @workgroup_size(16,16)
fn reduce_h(@builtin(global_invocation_id) g: vec3<u32>,
            @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if (g.x>=cw() || g.y>=d.h) { return; }
    var value=vec4<f32>(0.0);
    for(var i=0; i<5; i++) {
        value = add4(value, mul4s(src[g.y*d.w+mirror(i32(2u*g.x)+i-2,d.w)], weights[i]));
    }
    dst[g.y*cw()+g.x]=value;
}
@compute @workgroup_size(16,16)
fn reduce_v(@builtin(global_invocation_id) g: vec3<u32>,
            @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if(g.x>=cw() || g.y >= (d.h+1u)/2u) { return; }
    var value=vec4<f32>(0.0);
    for(var i=0; i<5; i++) {
        value = add4(value, mul4s(src[mirror(i32(2u*g.y)+i-2,d.h)*cw()+g.x], weights[i]));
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
                if(xx%2u==0u) { row = add3(row, mul3s(mul3s(coarse[(yy/2u)*cw()+xx/2u].xyz, 4.0), weights[i])); }
            }
            value = add3(value, mul3s(row, weights[j]));
        }
    }
    return value;
}
@compute @workgroup_size(16,16)
fn adjust(@builtin(global_invocation_id) g: vec3<u32>,
          @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    var p=dst[i];
    let lap=sub3(p.xyz, expanded(g.x,g.y));
    let sq=mul3(lap, lap);
    // Match the CPU 32-way partition: packed groups use (r²+g²)+b²; the first
    // scalar tail lane uses r²+(g²+b²).
    let npixels = d.w * d.h;
    let base = npixels / 32u;
    let extra = npixels % 32u;
    let long_end = (base + 1u) * extra;
    var local = 0u;
    var count = 1u;
    if (i < long_end) {
        local = i % (base + 1u);
        count = base + 1u;
    } else if (base != 0u) {
        local = (i - long_end) % base;
        count = base;
    }
    let packed_end = (count - 1u) / 4u * 4u;
    var sumsq = add(add(sq.x, sq.y), sq.z);
    if (packed_end != 0u && local == packed_end) {
        sumsq = add(sq.x, add(sq.y, sq.z));
    }
    p.w = mul(p.w, add(bitcast<f32>(0x3dcccccdu), sqrt_cpu(sumsq)));
    dst[i]=p;
}
@compute @workgroup_size(16,16)
fn blend(@builtin(global_invocation_id) g: vec3<u32>,
         @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=src[i];
    var v=vec4<f32>(mul3s(sub3(p.xyz, expanded(g.x,g.y)), p.w), p.w);
    if(d.first==0u) { v = add4(v, dst[i]); }
    dst[i]=v;
}
@compute @workgroup_size(16,16)
fn blend_top(@builtin(global_invocation_id) g: vec3<u32>,
             @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=src[i];
    let weight=mul(p.w, d.top_weight_scale);
    var v=vec4<f32>(mul3s(p.xyz, weight), weight);
    if(d.first==0u) { v = add4(v, dst[i]); }
    dst[i]=v;
}
fn normalized(p: vec4<f32>) -> vec3<f32> {
    if(p.w>1e-8) {
        let q=vec3<f32>(div(p.x, p.w), div(p.y, p.w), div(p.z, p.w));
        return add3(q, vec3<f32>(
            div(pin(fma(-q.x, p.w, p.x)), p.w),
            div(pin(fma(-q.y, p.w, p.y)), p.w),
            div(pin(fma(-q.z, p.w, p.z)), p.w)));
    }
    return p.xyz;
}
@compute @workgroup_size(16,16)
fn normalize_top(@builtin(global_invocation_id) g: vec3<u32>,
                 @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=dst[i];
    dst[i]=vec4<f32>(normalized(p),p.w);
}
@compute @workgroup_size(16,16)
fn reconstruct(@builtin(global_invocation_id) g: vec3<u32>,
               @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if(!inside(g)) { return; }
    let i=g.y*d.w+g.x;
    let p=dst[i];
    dst[i]=vec4<f32>(add3(normalized(p), expanded(g.x,g.y)), p.w);
}
@compute @workgroup_size(16,16)
fn finalize(@builtin(global_invocation_id) g: vec3<u32>,
            @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if(!inside(g)) { return; }
    let i=g.y*d.stride+g.x;
    dst[i]=vec4<f32>(max(coarse[g.y*d.w+g.x].xyz,vec3<f32>(0.0)),src[i].w);
}
