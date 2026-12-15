// Base curve twin, exposure fusion off. The LUT and the unbounded fit are the CPU commit.

struct BaseParams {
    width: u32,
    height: u32,
    stride: u32,
    preserve: u32,
    legacy: u32,
    pad0: u32,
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
