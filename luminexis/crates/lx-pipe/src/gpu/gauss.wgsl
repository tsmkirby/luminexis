// In-place IIR Gaussian, one thread per column (vertical) or per row (horizontal).
// Only the channels in `chan_mask` are filtered. The others are copied through.
// Coefficients are UCRT expf products uploaded by the CPU. Endpoint samples and
// every recursion input are clamped to ±1e9.

struct GaussOp {
    width: u32,
    height: u32,
    stride: u32,
    chan_mask: u32,
    coef_index: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
}

@group(0) @binding(0) var<storage, read_write> buf: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> temp: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> coefs: array<f32>;
@group(0) @binding(3) var<storage, read> op: GaussOp;

const RANGE: f32 = 1e9;

fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if (x >= lo) { if (x <= hi) { return x; } return hi; }
    return lo;
}
fn lane(v: vec4<f32>, c: u32) -> f32 {
    switch c {
        case 0u: { return v.x; }
        case 1u: { return v.y; }
        case 2u: { return v.z; }
        default: { return v.w; }
    }
}
fn set_lane(v: ptr<function, vec4<f32>>, c: u32, x: f32) {
    switch c {
        case 0u: { (*v).x = x; }
        case 1u: { (*v).y = x; }
        case 2u: { (*v).z = x; }
        default: { (*v).w = x; }
    }
}
fn on(c: u32) -> bool { return (op.chan_mask & (1u << c)) != 0u; }

fn coef(k: u32) -> f32 { return coefs[op.coef_index * 8u + k]; }

@compute @workgroup_size(64, 1, 1)
fn gauss_v(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    if (x >= op.width || op.height == 0u) { return; }
    let a0 = coef(0u); let a1 = coef(1u); let a2 = coef(2u); let a3 = coef(3u);
    let b1 = coef(4u); let b2 = coef(5u); let coefp = coef(6u); let coefn = coef(7u);
    var xp = vec4<f32>(0.0);
    var yb = vec4<f32>(0.0);
    var yp = vec4<f32>(0.0);
    let p0 = buf[x];
    for (var c = 0u; c < 4u; c++) {
        if (on(c)) {
            let s = clampf(lane(p0, c), -RANGE, RANGE);
            set_lane(&xp, c, s);
            set_lane(&yb, c, s * coefp);
            set_lane(&yp, c, s * coefp);
        }
    }
    for (var y = 0u; y < op.height; y++) {
        let id = y * op.stride + x;
        let p = buf[id];
        var o = p;
        for (var c = 0u; c < 4u; c++) {
            if (on(c)) {
                let xc = clampf(lane(p, c), -RANGE, RANGE);
                let yc = (a0 * xc) + (a1 * lane(xp, c)) - (b1 * lane(yp, c)) - (b2 * lane(yb, c));
                set_lane(&o, c, yc);
                set_lane(&xp, c, xc);
                set_lane(&yb, c, lane(yp, c));
                set_lane(&yp, c, yc);
            }
        }
        temp[id] = o;
    }
    var xn = vec4<f32>(0.0);
    var xa = vec4<f32>(0.0);
    var yn = vec4<f32>(0.0);
    var ya = vec4<f32>(0.0);
    let edge = (op.height - 1u) * op.stride + x;
    let pe = buf[edge];
    for (var c = 0u; c < 4u; c++) {
        if (on(c)) {
            let s = clampf(lane(pe, c), -RANGE, RANGE);
            set_lane(&xn, c, s);
            set_lane(&xa, c, s);
            set_lane(&yn, c, s * coefn);
            set_lane(&ya, c, s * coefn);
        }
    }
    for (var y = op.height; y > 0u; y--) {
        let yy = y - 1u;
        let id = yy * op.stride + x;
        let p = buf[id];
        var o = temp[id];
        for (var c = 0u; c < 4u; c++) {
            if (on(c)) {
                let xc = clampf(lane(p, c), -RANGE, RANGE);
                let yc = (a2 * lane(xn, c)) + (a3 * lane(xa, c)) - (b1 * lane(yn, c)) - (b2 * lane(ya, c));
                set_lane(&xa, c, lane(xn, c));
                set_lane(&xn, c, xc);
                set_lane(&ya, c, lane(yn, c));
                set_lane(&yn, c, yc);
                set_lane(&o, c, lane(o, c) + yc);
            }
        }
        temp[id] = o;
    }
}

@compute @workgroup_size(64, 1, 1)
fn gauss_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    let y = gid.x;
    if (y >= op.height || op.width == 0u) { return; }
    let a0 = coef(0u); let a1 = coef(1u); let a2 = coef(2u); let a3 = coef(3u);
    let b1 = coef(4u); let b2 = coef(5u); let coefp = coef(6u); let coefn = coef(7u);
    let row = y * op.stride;
    var xp = vec4<f32>(0.0);
    var yb = vec4<f32>(0.0);
    var yp = vec4<f32>(0.0);
    let p0 = temp[row];
    for (var c = 0u; c < 4u; c++) {
        if (on(c)) {
            let s = clampf(lane(p0, c), -RANGE, RANGE);
            set_lane(&xp, c, s);
            set_lane(&yb, c, s * coefp);
            set_lane(&yp, c, s * coefp);
        }
    }
    for (var x = 0u; x < op.width; x++) {
        let id = row + x;
        let p = temp[id];
        var o = p;
        for (var c = 0u; c < 4u; c++) {
            if (on(c)) {
                let xc = clampf(lane(p, c), -RANGE, RANGE);
                let yc = (a0 * xc) + (a1 * lane(xp, c)) - (b1 * lane(yp, c)) - (b2 * lane(yb, c));
                set_lane(&o, c, yc);
                set_lane(&xp, c, xc);
                set_lane(&yb, c, lane(yp, c));
                set_lane(&yp, c, yc);
            }
        }
        buf[id] = o;
    }
    var xn = vec4<f32>(0.0);
    var xa = vec4<f32>(0.0);
    var yn = vec4<f32>(0.0);
    var ya = vec4<f32>(0.0);
    let edge = row + op.width - 1u;
    let pe = temp[edge];
    for (var c = 0u; c < 4u; c++) {
        if (on(c)) {
            let s = clampf(lane(pe, c), -RANGE, RANGE);
            set_lane(&xn, c, s);
            set_lane(&xa, c, s);
            set_lane(&yn, c, s * coefn);
            set_lane(&ya, c, s * coefn);
        }
    }
    for (var x = op.width; x > 0u; x--) {
        let xx = x - 1u;
        let id = row + xx;
        let p = temp[id];
        var o = buf[id];
        for (var c = 0u; c < 4u; c++) {
            if (on(c)) {
                let xc = clampf(lane(p, c), -RANGE, RANGE);
                let yc = (a2 * lane(xn, c)) + (a3 * lane(xa, c)) - (b1 * lane(yn, c)) - (b2 * lane(ya, c));
                set_lane(&xa, c, lane(xn, c));
                set_lane(&xn, c, xc);
                set_lane(&ya, c, lane(yn, c));
                set_lane(&yn, c, yc);
                set_lane(&o, c, lane(o, c) + yc);
            }
        }
        buf[id] = o;
    }
}
