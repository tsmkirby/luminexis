// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable data/kernels/hazeremoval.cl and guided_filter.cl.
// Copyright darktable developers.
struct Params {
    extent: vec2<u32>,
    radius: u32,
    mode: u32,
    ambient: vec3<f32>,
    strength: f32,
    floor: f32,
    origin: vec2<u32>,
    tile: vec2<u32>,
    tile_target: vec2<u32>,
    inverse_light: vec3<f32>,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> destination: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> auxiliary: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> params: Params;

// The dark channel and transmission have one value per pixel. The
// alternating second plane becomes the RGBA output after extrema.
@group(0) @binding(6) var<storage, read> field_in: array<f32>;
@group(0) @binding(7) var<storage, read_write> field_out: array<f32>;

var<workgroup> rounded: array<atomic<u32>, 64>;
var<private> lane: u32;
fn pin(v: f32) -> f32 {
    atomicStore(&rounded[lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[lane]));
}
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }
fn div(a: f32, b: f32) -> f32 {
    let q = pin(a / b);
    let inv = pin(1.0 / b);
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return pin(fma(pin(fma(-q, b, a)), inv, q));
    }
    return q;
}
fn div3(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(div(a.x, b.x), div(a.y, b.y), div(a.z, b.z));
}
fn mul3(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(mul(a.x, b.x), mul(a.y, b.y), mul(a.z, b.z));
}
fn add3(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z));
}
fn sub3(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(sub(a.x, b.x), sub(a.y, b.y), sub(a.z, b.z));
}
fn add4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z), add(a.w, b.w));
}
fn sub4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(sub(a.x, b.x), sub(a.y, b.y), sub(a.z, b.z), sub(a.w, b.w));
}

fn inside(pos: vec2<u32>) -> bool { return all(pos < params.extent); }
fn index(pos: vec2<u32>) -> u32 { return pos.y * params.extent.x + pos.x; }

@compute @workgroup_size(8, 8)
fn transition(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let normalized = div3(source[idx].xyz, params.ambient);
    field_out[idx] = sub(1.0, mul(min(min(normalized.x, normalized.y), normalized.z), params.strength));
}

@compute @workgroup_size(8, 8)
fn extremum(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    if params.tile.x != 0u && any(id.xy >= params.tile) { return; }
    let pos = id.xy + params.origin;
    lane = lid;
    if !inside(pos.xy) { return; }
    let vertical = (params.mode & 1u) != 0u;
    let maximum = (params.mode & 2u) != 0u;
    let coordinate = select(pos.x, pos.y, vertical);
    let size = select(params.extent.x, params.extent.y, vertical);
    let left = u32(max(0, i32(coordinate) - i32(params.radius)));
    let right = min(coordinate + params.radius + 1u, size);
    var value = select(3.4028234663852886e+38, -3.4028234663852886e+38, maximum);
    for (var i = left; i < right; i++) {
        let sample = field_in[index(select(vec2<u32>(i, pos.y), vec2<u32>(pos.x, i), vertical))];
        value = select(min(value, sample), max(value, sample), maximum);
    }
    field_out[index(pos.xy)] = value;
}

@compute @workgroup_size(8, 8)
fn moments(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let t = field_in[idx];
    let guide = min(source[idx].xyz, vec3<f32>(100.0));
    let r = guide.x;
    let g = guide.y;
    let b = guide.z;
    destination[4u * idx] = vec4<f32>(t, guide);
    destination[4u * idx + 1u] = vec4<f32>(mul3(guide, vec3<f32>(t)), mul(r, r));
    destination[4u * idx + 2u] = vec4<f32>(mul(r, g), mul(r, b), mul(g, g), mul(g, b));
    destination[4u * idx + 3u] = vec4<f32>(mul(b, b), 0.0, 0.0, 0.0);
}

fn scan_index(line: u32, position: u32, vertical: bool) -> u32 {
    return index(select(vec2<u32>(position, line), vec2<u32>(line, position), vertical));
}

fn accumulate(sum: ptr<function, vec4<f32>>, loss: ptr<function, vec4<f32>>, value: vec4<f32>) {
    let corrected = sub4(value, *loss);
    let next = add4(*sum, corrected);
    *loss = sub4(sub4(next, *sum), corrected);
    *sum = next;
}

@compute @workgroup_size(64)
fn box_mean(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    let vertical = (params.mode & 1u) != 0u;
    let planes = select(1u, 4u, (params.mode & 2u) != 0u);
    let line = pos.x / planes;
    let plane = pos.x % planes;
    let length = select(params.extent.x, params.extent.y, vertical);
    let lines = select(params.extent.y, params.extent.x, vertical);
    if line >= lines { return; }
    let radius = params.radius;
    var sum = vec4<f32>(0.0);
    var loss = vec4<f32>(0.0);
    for (var i = 0u; i < min(radius + 1u, length); i++) {
        accumulate(&sum, &loss, source[planes * scan_index(line, i, vertical) + plane]);
    }
    for (var i = 0u; i < length; i++) {
        let hits = min(i + radius + 1u, length) - u32(max(0, i32(i) - i32(radius)));
        let hits_f = f32(hits);
        destination[planes * scan_index(line, i, vertical) + plane] = vec4<f32>(div(sum.x, hits_f), div(sum.y, hits_f), div(sum.z, hits_f), div(sum.w, hits_f));
        // OpenCL adds the entering sample first in the interior, then removes
        // the old sample. Short lines cannot reach an interior with both.
        if i + radius + 1u < length {
            accumulate(&sum, &loss, source[planes * scan_index(line, i + radius + 1u, vertical) + plane]);
        }
        if i >= radius {
            accumulate(&sum, &loss, -source[planes * scan_index(line, i - radius, vertical) + plane]);
        }
    }
}

@compute @workgroup_size(8, 8)
fn solve(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let m = source[4u * idx];
    let cov = source[4u * idx + 1u];
    let var0 = source[4u * idx + 2u];
    let var1 = source[4u * idx + 3u];
    let sqrt_eps = pin(sqrt(0.025));
    let eps = mul(sqrt_eps, sqrt_eps);
    let rr = add(sub(cov.w, mul(m.y, m.y)), eps);
    let rg = sub(var0.x, mul(m.y, m.z));
    let rb = sub(var0.y, mul(m.y, m.w));
    let gg = add(sub(var0.z, mul(m.z, m.z)), eps);
    let gb = sub(var0.w, mul(m.z, m.w));
    let bb = add(sub(var1.x, mul(m.w, m.w)), eps);
    let det = add(sub(mul(rr, sub(mul(gg, bb), mul(gb, gb))), mul(rg, sub(mul(rg, bb), mul(rb, gb)))), mul(rb, sub(mul(rg, gb), mul(rb, gg))));
    var result = vec4<f32>(0.0, 0.0, 0.0, m.x);
    if abs(det) > (4.0 * 1.1920928955078125e-7) {
        let c = sub3(cov.xyz, mul3(m.yzw, vec3<f32>(m.x)));
        let dr = add(sub(mul(c.x, sub(mul(gg, bb), mul(gb, gb))), mul(rg, sub(mul(c.y, bb), mul(c.z, gb)))), mul(rb, sub(mul(c.y, gb), mul(c.z, gg))));
        let dg = add(sub(mul(rr, sub(mul(c.y, bb), mul(c.z, gb))), mul(c.x, sub(mul(rg, bb), mul(rb, gb)))), mul(rb, sub(mul(rg, c.z), mul(rb, c.y))));
        let db = add(sub(mul(rr, sub(mul(gg, c.z), mul(gb, c.y))), mul(rg, sub(mul(rg, c.z), mul(rb, c.y)))), mul(c.x, sub(mul(rg, gb), mul(rb, gg))));
        let a = vec3<f32>(div(dr, det), div(dg, det), div(db, det));
        result = vec4<f32>(a, sub(sub(sub(m.x, mul(a.x, m.y)), mul(a.y, m.z)), mul(a.z, m.w)));
    }
    destination[idx] = result;
}

@compute @workgroup_size(8, 8)
fn recover(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let pixel = source[idx];
    let coeff = auxiliary[idx];
    let product = mul3(min(pixel.xyz, vec3<f32>(100.0)), coeff.xyz);
    let t = max(add(add(add(product.x, product.y), product.z), coeff.w), params.floor);
    destination[idx] = vec4<f32>(add3(div3(sub3(pixel.xyz, params.ambient), vec3<f32>(t)), params.ambient), pixel.w);
}

// CPU-reference Develop path. Each guided-filter tile starts its scans
// independently, including the halo used by the shipped CPU implementation.
@compute @workgroup_size(8, 8)
fn transition_cpu(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    if params.tile.x != 0u && any(id.xy >= params.tile) { return; }
    let pos = id.xy + params.origin;
    lane = lid;
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let normalized = mul3(source[idx].xyz, params.inverse_light);
    field_out[idx] = sub(1.0, mul(min(min(normalized.x, normalized.y), normalized.z), params.strength));
}

@compute @workgroup_size(8, 8)
fn moments_cpu(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if any(pos.xy >= params.tile) { return; }
    let idx = index(pos.xy + params.origin);
    let offset = 4u * (pos.y * params.tile.x + pos.x);
    let t = field_in[idx];
    let guide = source[idx].xyz;
    let r = guide.x;
    let g = guide.y;
    let b = guide.z;
    destination[offset] = vec4<f32>(t, guide);
    destination[offset + 1u] = vec4<f32>(mul3(guide, vec3<f32>(t)), mul(r, r));
    destination[offset + 2u] = vec4<f32>(mul(r, g), mul(r, b), mul(g, g), mul(g, b));
    destination[offset + 3u] = vec4<f32>(mul(b, b), 0.0, 0.0, 0.0);
}

fn cpu_scan_index(line: u32, position: u32, vertical: bool) -> u32 {
    return select(line * params.tile.x + position, position * params.tile.x + line, vertical);
}

@compute @workgroup_size(64)
fn box_mean_cpu(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    let vertical = (params.mode & 1u) != 0u;
    let planes = select(1u, 4u, (params.mode & 2u) != 0u);
    let line = pos.x / planes;
    let plane = pos.x % planes;
    let length = select(params.tile.x, params.tile.y, vertical);
    let lines = select(params.tile.y, params.tile.x, vertical);
    if line >= lines { return; }

    let radius = params.radius;
    let prefix = min(radius, length);
    let pair_horizontal = !vertical && plane == 0u;
    let paired_prefix = select(0u, (max(1u, prefix) - 1u) / 2u * 2u, pair_horizontal);
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < paired_prefix; i += 2u) {
        let a = source[planes * cpu_scan_index(line, i, vertical) + plane];
        let b = source[planes * cpu_scan_index(line, i + 1u, vertical) + plane];
        sum = vec4<f32>(add(sum.x, add(a.x, b.x)), add(sum.y, add(a.y, b.y)), add(sum.z, add(a.z, b.z)), add(sum.w, add(a.w, b.w)));
    }
    for (var i = paired_prefix; i < prefix; i++) {
        let sample = source[planes * cpu_scan_index(line, i, vertical) + plane];
        sum = vec4<f32>(add(sum.x, sample.x), add(sum.y, sample.y), add(sum.z, sample.z), add(sum.w, sample.w));
    }
    // The nine product channels have a scalar tail when a column group
    // does not fill the shipped CPU's final packed vector.
    let channel = (plane - min(1u, plane)) * 4u + vec4<u32>(0u, 1u, 2u, 3u);
    let scalar_start = (lines * 9u) & ~3u;
    let scalar = (vec4<u32>(line * 9u) + channel >= vec4<u32>(scalar_start))
        & vec4<bool>(vertical && plane != 0u);
    let paired = scalar | vec4<bool>(pair_horizontal);

    for (var i = 0u; i < length; i++) {
        let left = i > radius;
        let right = i + radius < length;
        if left && right {
            let a = source[planes * cpu_scan_index(line, i - radius - 1u, vertical) + plane];
            let b = source[planes * cpu_scan_index(line, i + radius, vertical) + plane];
            let left_form = vec4<f32>(add(sub(sum.x, a.x), b.x), add(sub(sum.y, a.y), b.y), add(sub(sum.z, a.z), b.z), add(sub(sum.w, a.w), b.w));
            let paired_form = vec4<f32>(add(sum.x, sub(b.x, a.x)), add(sum.y, sub(b.y, a.y)), add(sum.z, sub(b.z, a.z)), add(sum.w, sub(b.w, a.w)));
            sum = select(left_form, paired_form, paired);
        } else if left {
            let sample = source[planes * cpu_scan_index(line, i - radius - 1u, vertical) + plane];
            sum = vec4<f32>(sub(sum.x, sample.x), sub(sum.y, sample.y), sub(sum.z, sample.z), sub(sum.w, sample.w));
        } else if right {
            let sample = source[planes * cpu_scan_index(line, i + radius, vertical) + plane];
            sum = vec4<f32>(add(sum.x, sample.x), add(sum.y, sample.y), add(sum.z, sample.z), add(sum.w, sample.w));
        }
        let hits = f32(min(i + radius + 1u, length) - u32(max(0, i32(i) - i32(radius))));
        let inv = div(1.0, hits);
        var mean = vec4<f32>(mul(sum.x, inv), mul(sum.y, inv), mul(sum.z, inv), mul(sum.w, inv));
        if any(scalar) && (!left || !right) {
            let quot = vec4<f32>(div(sum.x, hits), div(sum.y, hits), div(sum.z, hits), div(sum.w, hits));
            mean = select(mean, quot, scalar);
        }
        destination[planes * cpu_scan_index(line, i, vertical) + plane] = mean;
    }
}

@compute @workgroup_size(8, 8)
fn solve_cpu(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if any(pos.xy >= params.tile) { return; }
    let idx = pos.y * params.tile.x + pos.x;
    let m = source[4u * idx];
    let cov = source[4u * idx + 1u];
    let var0 = source[4u * idx + 2u];
    let var1 = source[4u * idx + 3u];
    let sqrt_eps = bitcast<f32>(0x3e21e89bu);
    let eps = mul(sqrt_eps, sqrt_eps);
    let rr = sub(add(cov.w, eps), mul(m.y, m.y));
    let rg = sub(var0.x, mul(m.y, m.z));
    let rb = sub(var0.y, mul(m.y, m.w));
    let gg = sub(add(var0.z, eps), mul(m.z, m.z));
    let gb = sub(var0.w, mul(m.z, m.w));
    let bb = sub(add(var1.x, eps), mul(m.w, m.w));
    let minor_r = sub(mul(gg, bb), mul(gb, gb));
    let minor_g = sub(mul(rb, gb), mul(rg, bb));
    let minor_b = sub(mul(rg, gb), mul(rb, gg));
    let det = add(add(mul(rr, minor_r), mul(rg, minor_g)), mul(rb, minor_b));
    var result = vec4<f32>(0.0, 0.0, 0.0, m.x);
    if abs(det) > (4.0 * 1.1920928955078125e-7) {
        let c = sub3(cov.xyz, mul3(m.yzw, vec3<f32>(m.x)));
        let dr = add(mul(c.x, minor_r), add(mul(rg, sub(mul(c.z, gb), mul(c.y, bb))), mul(rb, sub(mul(c.y, gb), mul(c.z, gg)))));
        let dg = add(mul(rb, sub(mul(rg, c.z), mul(rb, c.y))), add(mul(rr, sub(mul(c.y, bb), mul(c.z, gb))), mul(c.x, minor_g)));
        let db = add(add(mul(rr, sub(mul(gg, c.z), mul(gb, c.y))), mul(rg, sub(mul(rb, c.y), mul(rg, c.z)))), mul(c.x, minor_b));
        let inv = div(1.0, det);
        let a = vec3<f32>(mul(dr, inv), mul(dg, inv), mul(db, inv));
        result = vec4<f32>(a, sub(sub(m.x, mul(a.x, m.y)), add(mul(a.y, m.z), mul(a.z, m.w))));
    }
    destination[idx] = result;
}

@compute @workgroup_size(8, 8)
fn recover_cpu(@builtin(global_invocation_id) pos: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    let target_extent = min(vec2<u32>(512u), params.extent - params.tile_target);
    if any(pos.xy >= target_extent) { return; }
    let coord = pos.xy + params.tile_target;
    let idx = index(coord);
    let local = coord - params.origin;
    let pixel = source[idx];
    let coeff = auxiliary[local.y * params.tile.x + local.x];
    let product = vec3<f32>(mul(pixel.x, coeff.x), mul(pixel.y, coeff.y), mul(pixel.z, coeff.z));
    let packed = pos.x < (target_extent.x & ~1u);
    let rgb = select(add(add(product.x, product.y), product.z), add(product.x, add(product.y, product.z)), packed);
    let t = max(add(rgb, coeff.w), params.floor);
    let light = vec4<f32>(params.ambient, 0.0);
    let inv_t = div(1.0, t);
    destination[idx] = vec4<f32>(
        add(mul(sub(pixel.x, light.x), inv_t), light.x),
        add(mul(sub(pixel.y, light.y), inv_t), light.y),
        add(mul(sub(pixel.z, light.z), inv_t), light.z),
        add(mul(sub(pixel.w, light.w), inv_t), light.w),
    );
}
