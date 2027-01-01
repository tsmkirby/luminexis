// Chunked in-place IIR Gaussian. One thread owns one chunk of one line.
// Chunk 0 (and any chunk whose warmup reaches the image edge) uses the CPU
// endpoint state. Later chunks start `warmup` samples early with a zero state;
// the Young–van Vliet tail is below an ulp by then, so the stored samples match
// the serial recurrence. Forward and backward of a chunk run in that thread.
// Recurrence lanes are independent. Select the active outputs at the store
// and carry the other channels through verbatim.
// Coefficients are UCRT expf products uploaded by the CPU. Endpoint samples and
// every recursion input are clamped to ±1e9.
//
// pad0 = chunk length in pixels, pad1 = warmup samples.
// row0/rows select a horizontal band. The vertical pass reads the full source
// (warmup included) and writes only that band into `temp`. The horizontal pass
// reads the band back. A band on a chunk boundary matches the full-frame IIR.

struct GaussOp {
    width: u32,
    height: u32,
    stride: u32,
    chan_mask: u32,
    coef_index: u32,
    pad0: u32,
    pad1: u32,
    row0: u32,
    rows: u32,
    prefix: u32,
}

@group(0) @binding(0) var<storage, read_write> buf: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> temp: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> coefs: array<f32>;
@group(0) @binding(3) var<storage, read> op: GaussOp;
// Original samples from the previous band. The horizontal pass overwrites those
// rows in `buf`; the next band's vertical warmup still has to see them.
@group(0) @binding(4) var<storage, read_write> hold: array<vec4<f32>>;

// DX12 FXC contracts the IIR mul/add recurrence. Pin each CPU rounding point.
const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>, 32>;
var<private> rounding_lane: u32;
fn pin(v: f32) -> f32 {
    if (native_rounding) { return v; }
    atomicStore(&rounded[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[rounding_lane]));
}
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }
fn add4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z), add(a.w, b.w));
}
fn sub4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(sub(a.x, b.x), sub(a.y, b.y), sub(a.z, b.z), sub(a.w, b.w));
}
fn mul4s(a: vec4<f32>, s: f32) -> vec4<f32> {
    return vec4<f32>(mul(a.x, s), mul(a.y, s), mul(a.z, s), mul(a.w, s));
}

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

fn active_channels() -> vec4<bool> {
    return (vec4<u32>(op.chan_mask) & vec4<u32>(1u, 2u, 4u, 8u)) != vec4<u32>(0u);
}

fn clamp4(v: vec4<f32>) -> vec4<f32> {
    return clamp(v, vec4<f32>(-RANGE), vec4<f32>(RANGE));
}

fn coef(k: u32) -> f32 { return coefs[op.coef_index * 8u + k]; }

fn line_of(gid_x: u32, vertical: bool) -> u32 {
    if (vertical) { return gid_x; }
    return gid_x + op.row0;
}

fn origin_of(gid_y: u32, chunk: u32, vertical: bool) -> u32 {
    if (vertical) { return op.row0 + gid_y * chunk; }
    return gid_y * chunk;
}

fn row_ok(line: u32, vertical: bool) -> bool {
    if (vertical) { return true; }
    return line >= op.row0 && (line - op.row0) < op.rows;
}

fn src_index(line: u32, i: u32, vertical: bool) -> u32 {
    if (vertical) { return i * op.stride + line; }
    return (line - op.row0) * op.stride + i;
}

fn dst_index(line: u32, i: u32, vertical: bool) -> u32 {
    if (vertical) { return (i - op.row0) * op.stride + line; }
    return line * op.stride + i;
}

fn load_row(row: u32, col: u32) -> vec4<f32> {
    if (row < op.row0) {
        let base = op.row0 - op.prefix;
        return hold[(row - base) * op.stride + col];
    }
    return buf[row * op.stride + col];
}

fn load_src(line: u32, i: u32, vertical: bool) -> vec4<f32> {
    if (vertical) { return load_row(i, line); }
    return temp[src_index(line, i, vertical)];
}

fn load_dst(id: u32, vertical: bool) -> vec4<f32> {
    if (vertical) { return temp[id]; }
    return buf[id];
}

fn store_dst(id: u32, vertical: bool, v: vec4<f32>) {
    if (vertical) { temp[id] = v; }
    else { buf[id] = v; }
}

var<workgroup> tile: array<vec4<f32>, 1024>;

fn gauss_line(gid: vec3<u32>, vertical: bool) {
    let nlines = select(op.height, op.width, vertical);
    let length = select(op.width, op.height, vertical);
    let line = line_of(gid.x, vertical);
    if (!row_ok(line, vertical) || line >= nlines || length == 0u) { return; }
    let chunk = max(op.pad0, 1u);
    let warm = op.pad1;
    let origin = origin_of(gid.y, chunk, vertical);
    if (origin >= length) { return; }
    let end = min(origin + chunk, length);
    var begin = 0u;
    if (origin > warm) { begin = origin - warm; }

    let a0 = coef(0u); let a1 = coef(1u); let a2 = coef(2u); let a3 = coef(3u);
    let b1 = coef(4u); let b2 = coef(5u); let coefp = coef(6u); let coefn = coef(7u);
    let keep = active_channels();

    var xp = vec4<f32>(0.0);
    var yb = vec4<f32>(0.0);
    var yp = vec4<f32>(0.0);
    if (begin == 0u) {
        let p0 = load_src(line, 0u, vertical);
        let s = clamp4(p0);
        xp = s;
        yb = mul4s(s, coefp);
        yp = mul4s(s, coefp);
    }
    for (var i = begin; i < end; i++) {
        let p = load_src(line, i, vertical);
        let xc = clamp4(p);
        var yc = add4(sub4(mul4s(xc, a0), mul4s(yp, b1)), sub4(mul4s(xp, a1), mul4s(yb, b2)));
        // Lane one of the general two-channel CPU recurrence groups sums.
        if (op.chan_mask == 3u) {
            yc.y = sub(add(mul(a0, xc.y), mul(a1, xp.y)), add(mul(b1, yp.y), mul(b2, yb.y)));
        }
        xp = xc;
        yb = yp;
        yp = yc;
        if (i >= origin) {
            store_dst(dst_index(line, i, vertical), vertical, select(p, yc, keep));
        }
    }

    let last = length - 1u;
    var start = end - 1u + warm;
    if (start > last) { start = last; }
    var xn = vec4<f32>(0.0);
    var xa = vec4<f32>(0.0);
    var yn = vec4<f32>(0.0);
    var ya = vec4<f32>(0.0);
    if (start == last) {
        let pe = load_src(line, last, vertical);
        let s = clamp4(pe);
        xn = s;
        xa = s;
        yn = mul4s(s, coefn);
        ya = mul4s(s, coefn);
    }
    var i = start;
    loop {
        let p = load_src(line, i, vertical);
        let xc = clamp4(p);
        var y = add4(sub4(mul4s(xn, a2), mul4s(yn, b1)), sub4(mul4s(xa, a3), mul4s(ya, b2)));
        if (op.chan_mask == 3u) {
            y.y = sub(add(mul(a2, xn.y), mul(a3, xa.y)), add(mul(b1, yn.y), mul(b2, ya.y)));
        }
        xa = xn;
        xn = xc;
        ya = yn;
        yn = y;
        if (i < end) {
            let at = dst_index(line, i, vertical);
            let o = load_dst(at, vertical);
            store_dst(at, vertical, select(o, add4(o, y), keep));
        }
        if (i == origin) { break; }
        i = i - 1u;
    }
}

fn gauss_fast(gid: vec3<u32>, lid: u32, vertical: bool) {
    let nlines = select(op.height, op.width, vertical);
    let length = select(op.width, op.height, vertical);
    let chunk = max(op.pad0, 1u);
    let warm = op.pad1;
    let line = line_of(gid.x, vertical);
    let origin = origin_of(gid.y, chunk, vertical);
    var end = length;
    if (origin < length) { end = min(origin + chunk, length); }
    var begin = 0u;
    if (origin > warm) { begin = origin - warm; }
    let last = select(0u, length - 1u, length > 0u);
    var start = 0u;
    if (length > 0u && origin < length) {
        start = end - 1u + warm;
        if (start > last) { start = last; }
    }
    var span = 0u;
    if (length > 0u && origin < length && start >= begin) { span = start - begin + 1u; }
    let live = row_ok(line, vertical) && line < nlines && origin < length && length > 0u;
    if (span == 0u || span > 64u || chunk > 16u) {
        if (live) { gauss_line(gid, vertical); }
        return;
    }
    if (!live) { return; }
    // Only the central chunk is used twice. Cache its input and forward
    // result in separate halves of the tile. Warmup samples are streamed
    // once. Each lane owns a column and never waits for its neighbours.
    let a0 = coef(0u); let a1 = coef(1u); let a2 = coef(2u); let a3 = coef(3u);
    let b1 = coef(4u); let b2 = coef(5u); let coefp = coef(6u); let coefn = coef(7u);
    let keep = active_channels();

    var xp = vec4<f32>(0.0);
    var yb = vec4<f32>(0.0);
    var yp = vec4<f32>(0.0);
    if (begin == 0u) {
        let s = clamp4(load_src(line, 0u, vertical));
        xp = s;
        yb = mul4s(s, coefp);
        yp = mul4s(s, coefp);
    }
    for (var i = begin; i < end; i++) {
        let p = load_src(line, i, vertical);
        let xc = clamp4(p);
        var yc = add4(sub4(mul4s(xc, a0), mul4s(yp, b1)), sub4(mul4s(xp, a1), mul4s(yb, b2)));
        // Lane one of the general two-channel CPU recurrence groups sums.
        if (op.chan_mask == 3u) {
            yc.y = sub(add(mul(a0, xc.y), mul(a1, xp.y)), add(mul(b1, yp.y), mul(b2, yb.y)));
        }
        xp = xc;
        yb = yp;
        yp = yc;
        if (i >= origin) {
            let slot = (i - origin) * 32u + lid;
            tile[slot] = xc;
            tile[512u + slot] = select(p, yc, keep);
        }
    }

    var xn = vec4<f32>(0.0);
    var xa = vec4<f32>(0.0);
    var yn = vec4<f32>(0.0);
    var ya = vec4<f32>(0.0);
    if (start == last) {
        let s = clamp4(load_src(line, start, vertical));
        xn = s;
        xa = s;
        yn = mul4s(s, coefn);
        ya = mul4s(s, coefn);
    }
    var i = start;
    loop {
        var xc: vec4<f32>;
        if (i < end) {
            xc = tile[(i - origin) * 32u + lid];
        } else {
            xc = clamp4(load_src(line, i, vertical));
        }
        var y = add4(sub4(mul4s(xn, a2), mul4s(yn, b1)), sub4(mul4s(xa, a3), mul4s(ya, b2)));
        if (op.chan_mask == 3u) {
            y.y = sub(add(mul(a2, xn.y), mul(a3, xa.y)), add(mul(b1, yn.y), mul(b2, ya.y)));
        }
        xa = xn;
        xn = xc;
        ya = yn;
        yn = y;
        if (i < end) {
            let f = tile[512u + (i - origin) * 32u + lid];
            store_dst(dst_index(line, i, vertical), vertical, select(f, add4(f, y), keep));
        }
        if (i == origin) { break; }
        i = i - 1u;
    }
}

@compute @workgroup_size(32, 1, 1)
fn gauss_v(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>,
           @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    gauss_fast(gid, lid.x, true);
}

@compute @workgroup_size(32, 1, 1)
fn gauss_h(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>,
           @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    gauss_fast(gid, lid.x, false);
}

// FXC rejects the workgroup barrier in the tiled fast path. The existing
// line recurrence covers the same chunks without workgroup memory.
@compute @workgroup_size(32, 1, 1)
fn gauss_v_line(@builtin(global_invocation_id) gid: vec3<u32>,
                @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    gauss_line(gid, true);
}

@compute @workgroup_size(32, 1, 1)
fn gauss_h_line(@builtin(global_invocation_id) gid: vec3<u32>,
                @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    gauss_line(gid, false);
}

@compute @workgroup_size(32, 1, 1)
fn copy_hold(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.y >= op.prefix || gid.x >= op.width) { return; }
    let src_row = (op.row0 + op.rows) - op.prefix + gid.y;
    hold[gid.y * op.stride + gid.x] = buf[src_row * op.stride + gid.x];
}
