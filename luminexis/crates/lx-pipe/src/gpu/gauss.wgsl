// Chunked in-place IIR Gaussian. One thread owns one chunk of one line.
// Chunk 0 (and any chunk whose warmup reaches the image edge) uses the CPU
// endpoint state. Later chunks start `warmup` samples early with a zero state;
// the Young–van Vliet tail is below an ulp by then, so the stored samples match
// the serial recurrence. Forward and backward of a chunk run in that thread.
// Only the channels in `chan_mask` are filtered. The others are copied through.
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

fn chan_mask4() -> vec4<f32> {
    let m = op.chan_mask;
    return vec4<f32>(
        f32(m & 1u),
        f32((m >> 1u) & 1u),
        f32((m >> 2u) & 1u),
        f32((m >> 3u) & 1u),
    );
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

var<workgroup> tile: array<vec4<f32>, 2048>;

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
    let keep = chan_mask4();

    var xp = vec4<f32>(0.0);
    var yb = vec4<f32>(0.0);
    var yp = vec4<f32>(0.0);
    if (begin == 0u) {
        let p0 = load_src(line, 0u, vertical);
        let s = clamp4(p0) * keep;
        xp = s;
        yb = s * coefp;
        yp = s * coefp;
    }
    for (var i = begin; i < end; i++) {
        let p = load_src(line, i, vertical);
        let xc = clamp4(p);
        var yc = (a0 * xc - b1 * yp) + (a1 * xp - b2 * yb);
        // Lane one of the general two-channel CPU recurrence groups sums.
        if (op.chan_mask == 3u) {
            yc.y = (a0 * xc.y + a1 * xp.y) - (b1 * yp.y + b2 * yb.y);
        }
        xp = xc * keep + xp * (vec4<f32>(1.0) - keep);
        yb = yp;
        yp = yc * keep + yp * (vec4<f32>(1.0) - keep);
        if (i >= origin) {
            store_dst(dst_index(line, i, vertical), vertical, yc * keep + p * (vec4<f32>(1.0) - keep));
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
        let s = clamp4(pe) * keep;
        xn = s;
        xa = s;
        yn = s * coefn;
        ya = s * coefn;
    }
    var i = start;
    loop {
        let p = load_src(line, i, vertical);
        let xc = clamp4(p);
        var y = (a2 * xn - b1 * yn) + (a3 * xa - b2 * ya);
        if (op.chan_mask == 3u) {
            y.y = (a2 * xn.y + a3 * xa.y) - (b1 * yn.y + b2 * ya.y);
        }
        xa = xn;
        xn = xc * keep + xn * (vec4<f32>(1.0) - keep);
        ya = yn;
        yn = y * keep + yn * (vec4<f32>(1.0) - keep);
        if (i < end) {
            let at = dst_index(line, i, vertical);
            let o = load_dst(at, vertical);
            store_dst(at, vertical, o + y * keep);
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
    if (live) {
        for (var row = 0u; row < span; row++) {
            tile[row * 32u + lid] = load_src(line, begin + row, vertical);
        }
    }
    workgroupBarrier();
    if (!live) { return; }

    let a0 = coef(0u); let a1 = coef(1u); let a2 = coef(2u); let a3 = coef(3u);
    let b1 = coef(4u); let b2 = coef(5u); let coefp = coef(6u); let coefn = coef(7u);
    let keep = chan_mask4();
    var fwd: array<vec4<f32>, 16>;

    var xp = vec4<f32>(0.0);
    var yb = vec4<f32>(0.0);
    var yp = vec4<f32>(0.0);
    if (begin == 0u) {
        let s = clamp4(tile[lid]) * keep;
        xp = s;
        yb = s * coefp;
        yp = s * coefp;
    }
    for (var i = begin; i < end; i++) {
        let p = tile[(i - begin) * 32u + lid];
        let xc = clamp4(p);
        var yc = (a0 * xc - b1 * yp) + (a1 * xp - b2 * yb);
        // Lane one of the general two-channel CPU recurrence groups sums.
        if (op.chan_mask == 3u) {
            yc.y = (a0 * xc.y + a1 * xp.y) - (b1 * yp.y + b2 * yb.y);
        }
        xp = xc * keep + xp * (vec4<f32>(1.0) - keep);
        yb = yp;
        yp = yc * keep + yp * (vec4<f32>(1.0) - keep);
        if (i >= origin) {
            fwd[i - origin] = yc * keep + p * (vec4<f32>(1.0) - keep);
        }
    }

    var xn = vec4<f32>(0.0);
    var xa = vec4<f32>(0.0);
    var yn = vec4<f32>(0.0);
    var ya = vec4<f32>(0.0);
    if (start == last) {
        let s = clamp4(tile[(start - begin) * 32u + lid]) * keep;
        xn = s;
        xa = s;
        yn = s * coefn;
        ya = s * coefn;
    }
    var i = start;
    loop {
        let p = tile[(i - begin) * 32u + lid];
        let xc = clamp4(p);
        var y = (a2 * xn - b1 * yn) + (a3 * xa - b2 * ya);
        if (op.chan_mask == 3u) {
            y.y = (a2 * xn.y + a3 * xa.y) - (b1 * yn.y + b2 * ya.y);
        }
        xa = xn;
        xn = xc * keep + xn * (vec4<f32>(1.0) - keep);
        ya = yn;
        yn = y * keep + yn * (vec4<f32>(1.0) - keep);
        if (i < end) {
            let slot = i - origin;
            fwd[slot] = fwd[slot] + y * keep;
        }
        if (i == origin) { break; }
        i = i - 1u;
    }
    let count = end - origin;
    for (var k = 0u; k < count; k++) {
        store_dst(dst_index(line, origin + k, vertical), vertical, fwd[k]);
    }
}

@compute @workgroup_size(32, 1, 1)
fn gauss_v(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    gauss_fast(gid, lid.x, true);
}

@compute @workgroup_size(32, 1, 1)
fn gauss_h(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    gauss_fast(gid, lid.x, false);
}

// FXC rejects the workgroup barrier in the tiled fast path. The existing
// line recurrence covers the same chunks without workgroup memory.
@compute @workgroup_size(32, 1, 1)
fn gauss_v_line(@builtin(global_invocation_id) gid: vec3<u32>) {
    gauss_line(gid, true);
}

@compute @workgroup_size(32, 1, 1)
fn gauss_h_line(@builtin(global_invocation_id) gid: vec3<u32>) {
    gauss_line(gid, false);
}

@compute @workgroup_size(32, 1, 1)
fn copy_hold(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.y >= op.prefix || gid.x >= op.width) { return; }
    let src_row = (op.row0 + op.rows) - op.prefix + gid.y;
    hold[gid.y * op.stride + gid.x] = buf[src_row * op.stride + gid.x];
}
