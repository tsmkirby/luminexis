// SPDX-License-Identifier: GPL-3.0-or-later
// Residual colour fringes, darktable cacorrectrgb.c. GPU twin of
// ports/lx-op-cacorrect/src/rgb.rs, standard preparation without refinement.
struct Params {
    size: vec4<u32>,   // input width, height, reduced width, height
    whole: vec4<u32>,  // whole picture, its reduced grid
    origin: vec4<u32>, // input origin, first reduced sample
    inner: vec4<u32>,  // published rectangle inside the input
    mode: vec4<u32>,   // operation, guide, mode, axis
    step: vec4<f32>,   // down x, y, up x, y
    ahead: vec4<f32>,  // a0, a1, cp, warmup
    back: vec4<f32>,   // a2, a3, cn, safety
    feed: vec4<f32>,   // b1, b2
}
@group(0) @binding(0) var<storage, read> p: Params;
@group(0) @binding(1) var<storage, read_write> a: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> b: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> c: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> d: array<vec4<f32>>;
const MIN = 1e-6;

struct Tap { at: vec2<u32>, weight: vec2<f32> }

// Bilinear weights in whole-picture coordinates. Only the two indices
// become relative to the local allocation.
fn tap(i: u32, first: u32, n: u32, step: f32, start: u32, count: u32) -> Tap {
    let x = f32(i + first) * step;
    let l = min(u32(x), n - 1u);
    let r = min(l + 1u, n - 1u);
    let edge = count - 1u;
    return Tap(vec2(min(max(l, start) - start, edge), min(max(r, start) - start, edge)),
        vec2(f32(r) - x, x + 1. - f32(r)));
}

fn others(g: u32) -> vec2<u32> { return vec2((g + 1u) % 3u, (g + 2u) % 3u); }

fn normalized(v: vec4<f32>, mean: vec4<f32>, g: u32) -> vec4<f32> {
    let w = max(v.w, 0.01);
    var o = v;
    o[g] = v[g] / w;
    let e = others(g);
    o[e.x] = exp2(v[e.x] / w) * o[g];
    o[e.y] = exp2(v[e.y] / w) * o[g];
    if (w < 0.05) {
        let t = (w - 0.01) / (0.05 - 0.01);
        o = vec4(t * o.xyz + (1. - t) * mean.xyz, o.w);
    }
    return o;
}

@compute @workgroup_size(8, 8)
fn cs(@builtin(global_invocation_id) id: vec3<u32>) {
    let g = p.mode.y;
    let e = others(g);
    switch p.mode.x {
        case 0u: { // reduce
            if (id.x >= p.size.z || id.y >= p.size.w) { return; }
            let x = tap(id.x, p.origin.z, p.whole.x, p.step.x, p.origin.x, p.size.x);
            let y = tap(id.y, p.origin.w, p.whole.y, p.step.y, p.origin.y, p.size.y);
            let t = y.at.x * p.size.x;
            let u = y.at.y * p.size.x;
            b[id.y * p.size.z + id.x] =
                y.weight.y * (a[u + x.at.x] * x.weight.x + a[u + x.at.y] * x.weight.y)
                + y.weight.x * (a[t + x.at.x] * x.weight.x + a[t + x.at.y] * x.weight.y);
        }
        case 1u: { // split into both manifolds
            if (id.x >= p.size.z || id.y >= p.size.w) { return; }
            let i = id.y * p.size.z + id.x;
            let v = a[i];
            let pg = max(v[g], MIN);
            let mean = b[i][g];
            let diff = log2(max(vec2(v[e.x], v[e.y]), vec2(MIN)) / pg);
            let distance = max(abs(diff.x), abs(diff.y));
            let weight = select(1., 2. / distance, distance > 2.);
            var o = vec4(0., 0., 0., weight);
            o[e.x] = diff.x * weight;
            o[e.y] = diff.y * weight;
            o[g] = pg * weight;
            c[i] = select(vec4(0.), o, pg >= mean);
            d[i] = select(vec4(0.), o, pg <= mean);
        }
        case 2u: { // normalize one manifold
            if (id.x >= p.size.z || id.y >= p.size.w) { return; }
            let i = id.y * p.size.z + id.x;
            a[i] = normalized(a[i], b[i], g);
        }
        case 3u: { // corrected picture beside the original, both other channels
            if (id.x >= p.size.x || id.y >= p.size.y) { return; }
            let x = tap(id.x, p.origin.x, p.whole.z, p.step.z, p.origin.z, p.size.z);
            let y = tap(id.y, p.origin.y, p.whole.w, p.step.w, p.origin.w, p.size.w);
            let t = y.at.x * p.size.z;
            let u = y.at.y * p.size.z;
            let hi = y.weight.y * (c[u + x.at.x] * x.weight.x + c[u + x.at.y] * x.weight.y)
                + y.weight.x * (c[t + x.at.x] * x.weight.x + c[t + x.at.y] * x.weight.y);
            let lo = y.weight.y * (d[u + x.at.x] * x.weight.x + d[u + x.at.y] * x.weight.y)
                + y.weight.x * (d[t + x.at.x] * x.weight.x + d[t + x.at.y] * x.weight.y);
            let i = id.y * p.size.x + id.x;
            let v = a[i];
            let hg = max(hi[g], MIN);
            let lg = max(lo[g], MIN);
            let pg = max(v[g], 0.);
            let top = log2(hg);
            let dist = top - log2(lg);
            var wl = abs(top - log2(max(min(max(pg, lg), hg), MIN))) / max(dist, MIN);
            if (dist < 0.25) {
                let f = dist / 0.25;
                wl = wl * f + 0.5 * (1. - f);
            }
            let wh = max(1. - wl, 0.);
            let own = vec2(v[e.x], v[e.y]);
            let low = max(vec2(lo[e.x], lo[e.y]) / lg, vec2(1e-30));
            let high = max(vec2(hi[e.x], hi[e.y]) / hg, vec2(1e-30));
            var q = pg * (pow(low, vec2(wl)) * pow(high, vec2(wh)));
            if (p.mode.z == 1u) { q = min(q, max(own, vec2(0.))); }
            if (p.mode.z == 2u) { q = max(q, max(own, vec2(0.))); }
            b[i] = max(vec4(own.x, q.x, own.y, q.y), vec4(0.));
        }
        case 4u: { // keep the corrected channels and one log distance
            if (id.x >= p.size.x || id.y >= p.size.y) { return; }
            let i = id.y * p.size.x + id.x;
            let v = log2(max(a[i], vec4(MIN)));
            let q = b[i];
            b[i] = vec4(q.y, q.w, -(max(abs(v.y - v.x), 0.01) + max(abs(v.w - v.z), 0.01)), 0.);
        }
        default: { // amount
            if (id.x >= p.inner.z || id.y >= p.inner.w) { return; }
            let i = (id.y + p.inner.y) * p.size.x + id.x + p.inner.x;
            let v = a[i];
            let q = b[i];
            let w = exp(q.z * p.back.w);
            var o = vec4(0., 0., 0., v.w);
            o[g] = max(v[g], 0.);
            o[e.x] = (1. - w) * max(v[e.x], 0.) + w * q.x;
            o[e.y] = (1. - w) * max(v[e.y], 0.) + w * q.y;
            c[id.y * p.inner.z + id.x] = o;
        }
    }
}

// Recursive Gaussian of order zero, common/gaussian.c. A line is cut into
// chunks. Each starts `warmup` samples early from the steady state, by
// which time the tail is below a rounding step.
const CHUNK = 128u;
var<workgroup> tile: array<vec4<f32>, 2048>;

@compute @workgroup_size(16)
fn blur(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let extent = select(p.size.zw, p.size.xy, p.mode.z == 1u);
    let columns = p.mode.w == 0u;
    let line = group.x * 16u + lane;
    let length = select(extent.x, extent.y, columns);
    let origin = group.y * CHUNK;
    if (line >= select(extent.y, extent.x, columns) || origin >= length) { return; }
    let stride = select(1u, extent.x, columns);
    let base = select(line * extent.x, line, columns);
    let end = min(origin + CHUNK, length);
    let warm = u32(p.ahead.w);
    let begin = max(origin, warm) - warm;
    var xp = a[base + begin * stride];
    var yp = xp * p.ahead.z;
    var yb = yp;
    for (var i = begin; i < end; i++) {
        let x = a[base + i * stride];
        let y = (p.ahead.x * x - p.feed.x * yp) + (p.ahead.y * xp - p.feed.y * yb);
        xp = x;
        yb = yp;
        yp = y;
        if (i >= origin) { tile[lane * CHUNK + i - origin] = y; }
    }
    let start = min(end - 1u + warm, length - 1u);
    var xn = a[base + min(start + 1u, length - 1u) * stride];
    var xa = xn;
    var yn = xn * p.back.z;
    var ya = yn;
    for (var i = start; ; i--) {
        let y = (p.back.x * xn - p.feed.x * yn) + (p.back.y * xa - p.feed.y * ya);
        if (i < end) { b[base + i * stride] = tile[lane * CHUNK + i - origin] + y; }
        if (i == origin) { break; }
        xa = xn;
        xn = a[base + i * stride];
        ya = yn;
        yn = y;
    }
}
