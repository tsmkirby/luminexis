// Base curve pointwise and exposure-bracket stages. The LUT and unbounded fit are the CPU commit.

struct BaseParams {
    width: u32,
    height: u32,
    stride: u32,
    preserve: u32,
    legacy: u32,
    mul: f32,
    y0: f32,
    y1: f32,
    y2: f32,
    e0: f32,
    e1: f32,
    e2: f32,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> table: array<f32>;
@group(0) @binding(3) var<storage, read> params: BaseParams;

fn f2i(v: f32) -> i32 {
    if (v != v || v >= 2147483648.0 || v < -2147483648.0) {
        return -2147483648;
    }
    return i32(v);
}

fn lut_at(x: f32) -> f32 {
    var i = f2i(x * 65536.0);
    if (i < 0) { i = 0; }
    if (i > 65535) { i = 65535; }
    return table[u32(i)];
}

fn curve_of(x: f32) -> f32 {
    if (x < 1.0) {
        return lut_at(x);
    }
    return params.e1 * pow(x * params.e0, params.e2);
}

fn fmax0(x: f32) -> f32 {
    if (x > 0.0) { return x; }
    return 0.0;
}

fn rgb_norm(p: vec4<f32>) -> f32 {
    let mode = params.preserve;
    if (mode == 1u) {
        return (params.y0 * p.x + params.y1 * p.y) + params.y2 * p.z;
    }
    if (mode == 2u) {
        return max(p.x, max(p.y, p.z));
    }
    if (mode == 5u) {
        return sqrt((p.x * p.x + p.y * p.y) + p.z * p.z);
    }
    if (mode == 4u) {
        return (p.x + p.y) + p.z;
    }
    if (mode == 6u) {
        let rr = p.x * p.x;
        let gg = p.y * p.y;
        let bb = p.z * p.z;
        return ((p.x * rr + p.y * gg) + p.z * bb) / ((rr + gg) + bb);
    }
    return ((p.x + p.y) + p.z) * bitcast<f32>(0x3eaaaaabu);
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let p = src[i];
    if (params.legacy != 0u) {
        let r = fmax0(curve_of(p.x));
        let g = fmax0(curve_of(p.y));
        let b = fmax0(curve_of(p.z));
        dst[i] = vec4<f32>(r, g, b, p.w);
        return;
    }
    let lum = rgb_norm(p);
    var ratio = 1.0;
    if (lum > 0.0) {
        ratio = curve_of(lum) / lum;
    }
    dst[i] = vec4<f32>(fmax0(ratio * p.x), fmax0(ratio * p.y), fmax0(ratio * p.z), p.w);
}

// Refine the hardware quotient: its approximation can move a feature weight
// across a fast-exponential bit boundary. The residual is computed by FMA.
fn fusion_div(a: f32,b: f32) -> f32 {
    let q = a/b;
    return q + fma(-q,b,a)/b;
}

// Fusion uses the same committed curve with a bracket multiplier and stores
// the saturation/exposure feature in the fourth lane (basecurve.cl:40-135).
@compute @workgroup_size(16, 16, 1)
fn fusion_curve(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let p = src[gid.y * params.stride + gid.x];
    let mul = params.mul;
    var rgb: vec3<f32>;
    if (params.legacy != 0u) {
        rgb = vec3<f32>(fmax0(curve_of(mul*p.x)), fmax0(curve_of(mul*p.y)), fmax0(curve_of(mul*p.z)));
    } else {
        let lum = mul * rgb_norm(p);
        var ratio = 1.0;
        if (lum > 0.0) { ratio = fusion_div(mul * curve_of(lum),lum); }
        rgb = vec3<f32>(fmax0(ratio*p.x),fmax0(ratio*p.y),fmax0(ratio*p.z));
    }
    let hi = max(rgb.x, max(rgb.y, rgb.z));
    let lo = min(rgb.x, min(rgb.y, rgb.z));
    let sat = 0.1 + fusion_div(0.1 * (hi-lo),max(0.0001, hi));
    let d = abs(rgb - vec3<f32>(0.54));
    let v = max(d.x, max(d.y, d.z));
    let e = 0.2 + bitcast<f32>(max(0, f2i((-v*v / 0.25) * 11401300.0 + 1065353216.0)));
    dst[gid.y * params.width + gid.x] = vec4<f32>(rgb, sat*e);
}
