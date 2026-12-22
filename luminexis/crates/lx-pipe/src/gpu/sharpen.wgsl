// Sharpen twin. The kernel is built on the CPU (same products as the port) and uploaded.
// Vertical sums land in `temp`; the horizontal unsharp reads them. Interior alpha is 0.
// A width that does not fit the radius, or rad == 0, copies the input.

struct SharpParams {
    amount: f32,
    threshold: f32,
    width: u32,
    height: u32,
    stride: u32,
    rad: u32,
    wd: u32,
    end_bulk: u32,
    copy_all: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> temp: array<f32>;
@group(0) @binding(2) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> kernel: array<f32>;
@group(0) @binding(4) var<storage, read> params: SharpParams;

var<workgroup> rounded: array<atomic<u32>, 256>;
var<private> lane: u32;
fn pin(v: f32) -> f32 {
    atomicStore(&rounded[lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[lane]));
}
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }

fn pix(y: u32, x: u32) -> vec4<f32> {
    return src[y * params.stride + x];
}

fn vert_at(y: u32, x: u32) -> f32 {
    return src[y * params.stride + x].x;
}

fn sequential_v(x: u32, y0: u32) -> f32 {
    var s = 0.0;
    for (var k = 0u; k < params.wd; k++) {
        s = add(s, mul(kernel[k], vert_at(y0 + k, x)));
    }
    return s;
}

fn red4_v(x: u32, y0: u32) -> f32 {
    let n = params.wd;
    if (n <= 3u) {
        return sequential_v(x, y0);
    }
    var l0 = 0.0;
    var l1 = 0.0;
    var l2 = 0.0;
    var l3 = 0.0;
    let n4 = n / 4u;
    for (var q = 0u; q < n4; q++) {
        let b = 4u * q;
        l0 = add(l0, mul(kernel[b], vert_at(y0 + b, x)));
        l1 = add(l1, mul(kernel[b + 1u], vert_at(y0 + b + 1u, x)));
        l2 = add(l2, mul(kernel[b + 2u], vert_at(y0 + b + 2u, x)));
        l3 = add(l3, mul(kernel[b + 3u], vert_at(y0 + b + 3u, x)));
    }
    var s = add(add(l0, l2), add(l1, l3));
    let tail = n4 * 4u;
    for (var k = tail; k < n; k++) {
        s = add(s, mul(kernel[k], vert_at(y0 + k, x)));
    }
    return s;
}

fn red4_h(row: u32, x: u32) -> f32 {
    let n = params.wd;
    let rad = params.rad;
    let base = row + x - rad;
    if (n <= 3u) {
        var s = 0.0;
        for (var k = 0u; k < n; k++) {
            s = add(s, mul(kernel[k], temp[base + k]));
        }
        return s;
    }
    var l0 = 0.0;
    var l1 = 0.0;
    var l2 = 0.0;
    var l3 = 0.0;
    let n4 = n / 4u;
    for (var q = 0u; q < n4; q++) {
        let b = 4u * q;
        l0 = add(l0, mul(kernel[b], temp[base + b]));
        l1 = add(l1, mul(kernel[b + 1u], temp[base + b + 1u]));
        l2 = add(l2, mul(kernel[b + 2u], temp[base + b + 2u]));
        l3 = add(l3, mul(kernel[b + 3u], temp[base + b + 3u]));
    }
    var s = add(add(l0, l2), add(l1, l3));
    let tail = n4 * 4u;
    for (var k = tail; k < n; k++) {
        s = add(s, mul(kernel[k], temp[base + k]));
    }
    return s;
}

@compute @workgroup_size(16, 16, 1)
fn vertical(@builtin(global_invocation_id) gid: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let rad = params.rad;
    let row = gid.y * params.stride;
    if (params.copy_all != 0u || gid.y < rad || gid.y >= params.height - rad) {
        temp[row + gid.x] = pix(gid.y, gid.x).x;
        return;
    }
    let y0 = gid.y - rad;
    var sum = 0.0;
    if (gid.x < params.end_bulk || params.wd <= 3u) {
        sum = sequential_v(gid.x, y0);
    } else {
        sum = red4_v(gid.x, y0);
    }
    temp[row + gid.x] = sum;
}

@compute @workgroup_size(16, 16, 1)
fn horizontal(@builtin(global_invocation_id) gid: vec3<u32>,
              @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let p = src[i];
    let rad = params.rad;
    if (params.copy_all != 0u || gid.y < rad || gid.y >= params.height - rad || gid.x < rad || gid.x + rad >= params.width) {
        dst[i] = p;
        return;
    }
    let sum = red4_h(gid.y * params.stride, gid.x);
    let diff = pin(p.x - sum);
    let absdiff = abs(diff);
    var detail = 0.0;
    if (absdiff > params.threshold) {
        let sign = select(-1.0, 1.0, diff > 0.0);
        detail = mul(sign, max(pin(absdiff - params.threshold), 0.0));
    }
    dst[i] = vec4<f32>(add(p.x, mul(detail, params.amount)), p.y, p.z, 0.0);
}
