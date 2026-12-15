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

fn index_of(line: u32, i: u32, vertical: bool) -> u32 {
    if (vertical) { return i * op.stride + line; }
    return line * op.stride + i;
}

fn load_src(id: u32, vertical: bool) -> vec4<f32> {
    if (vertical) { return buf[id]; }
    return temp[id];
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
    let line = gid.x;
    if (line >= nlines || length == 0u) { return; }
    let chunk = max(op.pad0, 1u);
    let warm = op.pad1;
    let origin = gid.y * chunk;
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
        let p0 = load_src(index_of(line, 0u, vertical), vertical);
        let s = clamp4(p0) * keep;
        xp = s;
        yb = s * coefp;
        yp = s * coefp;
    }
    for (var i = begin; i < end; i++) {
        let id = index_of(line, i, vertical);
        let p = load_src(id, vertical);
        let xc = clamp4(p);
        let yc = (a0 * xc) + (a1 * xp) - (b1 * yp) - (b2 * yb);
        xp = xc * keep + xp * (vec4<f32>(1.0) - keep);
        yb = yp;
        yp = yc * keep + yp * (vec4<f32>(1.0) - keep);
        if (i >= origin) {
            store_dst(id, vertical, yc * keep + p * (vec4<f32>(1.0) - keep));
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
        let pe = load_src(index_of(line, last, vertical), vertical);
        let s = clamp4(pe) * keep;
        xn = s;
        xa = s;
        yn = s * coefn;
        ya = s * coefn;
    }
    var i = start;
    loop {
        let id = index_of(line, i, vertical);
        let p = load_src(id, vertical);
        let xc = clamp4(p);
        let y = (a2 * xn) + (a3 * xa) - (b1 * yn) - (b2 * ya);
        xa = xn;
        xn = xc * keep + xn * (vec4<f32>(1.0) - keep);
        ya = yn;
        yn = y * keep + yn * (vec4<f32>(1.0) - keep);
        if (i < end) {
            let o = load_dst(id, vertical);
            store_dst(id, vertical, o + y * keep);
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
    let origin = gid.y * chunk;
    let line = gid.x;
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
    let live = line < nlines && origin < length && length > 0u;
    if (span == 0u || span > 64u || chunk > 16u) {
        if (live) { gauss_line(gid, vertical); }
        return;
    }
    if (live) {
        for (var row = 0u; row < span; row++) {
            tile[row * 32u + lid] = load_src(index_of(line, begin + row, vertical), vertical);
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
        let yc = (a0 * xc) + (a1 * xp) - (b1 * yp) - (b2 * yb);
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
        let y = (a2 * xn) + (a3 * xa) - (b1 * yn) - (b2 * ya);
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
        store_dst(index_of(line, origin + k, vertical), vertical, fwd[k]);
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
