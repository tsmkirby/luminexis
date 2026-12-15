// rgbcurve twin. The 65536-entry tables and the unbounded fits are built on the CPU.

struct RgbParams {
    width: u32,
    height: u32,
    stride: u32,
    autoscale: u32,
    preserve: u32,
    pad0: u32,
    y0: f32,
    y1: f32,
    y2: f32,
    exp0: f32,
    exp1: f32,
    exp2: f32,
    exp3: f32,
    exp4: f32,
    exp5: f32,
    exp6: f32,
    exp7: f32,
    exp8: f32,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> table: array<f32>;
@group(0) @binding(3) var<storage, read> params: RgbParams;

fn f2i_sat(v: f32) -> i32 {
    if (v != v) {
        return 0;
    }
    if (v >= 2147483647.0) {
        return 2147483647;
    }
    if (v <= -2147483648.0) {
        return -2147483648;
    }
    return i32(v);
}

fn eval_exp(e0: f32, e1: f32, e2: f32, x: f32) -> f32 {
    return e1 * pow(x * e0, e2);
}

fn apply_ch(base: u32, e0: f32, e1: f32, e2: f32, x: f32) -> f32 {
    if (x < 1.0 / e0) {
        var i = f2i_sat(x * 65536.0);
        if (i < 0) { i = 0; }
        if (i > 65535) { i = 65535; }
        return table[base + u32(i)];
    }
    return eval_exp(e0, e1, e2, x);
}

fn curve0(x: f32) -> f32 { return apply_ch(0u, params.exp0, params.exp1, params.exp2, x); }
fn curve1(x: f32) -> f32 { return apply_ch(65536u, params.exp3, params.exp4, params.exp5, x); }
fn curve2(x: f32) -> f32 { return apply_ch(131072u, params.exp6, params.exp7, params.exp8, x); }

fn norm_of(p: vec4<f32>) -> f32 {
    let mode = params.preserve;
    if (mode == 1u) {
        return (params.y0 * p.x + params.y1 * p.y) + params.y2 * p.z;
    }
    if (mode == 2u) {
        return max(p.x, max(p.y, p.z));
    }
    if (mode == 3u) {
        return (p.x + p.y + p.z) / 3.0;
    }
    if (mode == 4u) {
        return p.x + p.y + p.z;
    }
    if (mode == 5u) {
        return sqrt((p.x * p.x + p.y * p.y) + p.z * p.z);
    }
    if (mode == 6u) {
        let r = p.x * p.x;
        let g = p.y * p.y;
        let b = p.z * p.z;
        return (p.x * r + p.y * g + p.z * b) / ((r + g) + b);
    }
    return (p.x + p.y + p.z) / 3.0;
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let p = src[i];
    var r = p.x;
    var g = p.y;
    var b = p.z;
    if (params.autoscale == 1u) {
        r = curve0(p.x);
        g = curve1(p.y);
        b = curve2(p.z);
    } else if (params.preserve == 0u) {
        r = curve0(p.x);
        g = curve0(p.y);
        b = curve0(p.z);
    } else {
        let lum = norm_of(p);
        var ratio = 1.0;
        if (lum > 0.0) {
            ratio = curve0(lum) / lum;
        }
        r = ratio * p.x;
        g = ratio * p.y;
        b = ratio * p.z;
    }
    dst[i] = vec4<f32>(r, g, b, p.w);
}
