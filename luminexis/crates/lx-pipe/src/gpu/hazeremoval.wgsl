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
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> destination: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> auxiliary: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> params: Params;

fn inside(pos: vec2<u32>) -> bool { return all(pos < params.extent); }
fn index(pos: vec2<u32>) -> u32 { return pos.y * params.extent.x + pos.x; }

@compute @workgroup_size(8, 8)
fn transition(@builtin(global_invocation_id) pos: vec3<u32>) {
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let normalized = source[idx].xyz / params.ambient;
    destination[idx] = vec4<f32>(1.0 - min(min(normalized.x, normalized.y), normalized.z) * params.strength);
}

@compute @workgroup_size(8, 8)
fn extremum(@builtin(global_invocation_id) pos: vec3<u32>) {
    if !inside(pos.xy) { return; }
    let vertical = (params.mode & 1u) != 0u;
    let maximum = (params.mode & 2u) != 0u;
    let coordinate = select(pos.x, pos.y, vertical);
    let size = select(params.extent.x, params.extent.y, vertical);
    let left = u32(max(0, i32(coordinate) - i32(params.radius)));
    let right = min(coordinate + params.radius + 1u, size);
    var value = select(3.4028234663852886e+38, -3.4028234663852886e+38, maximum);
    for (var i = left; i < right; i++) {
        let sample = source[index(select(vec2<u32>(i, pos.y), vec2<u32>(pos.x, i), vertical))].x;
        value = select(min(value, sample), max(value, sample), maximum);
    }
    destination[index(pos.xy)] = vec4<f32>(value);
}

@compute @workgroup_size(8, 8)
fn moments(@builtin(global_invocation_id) pos: vec3<u32>) {
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let t = auxiliary[idx].x;
    let guide = min(source[idx].xyz, vec3<f32>(100.0));
    let r = guide.x;
    let g = guide.y;
    let b = guide.z;
    destination[4u * idx] = vec4<f32>(t, guide);
    destination[4u * idx + 1u] = vec4<f32>(t * guide, r * r);
    destination[4u * idx + 2u] = vec4<f32>(r * g, r * b, g * g, g * b);
    destination[4u * idx + 3u] = vec4<f32>(b * b, 0.0, 0.0, 0.0);
}

fn scan_index(line: u32, position: u32, vertical: bool) -> u32 {
    return index(select(vec2<u32>(position, line), vec2<u32>(line, position), vertical));
}

fn accumulate(sum: ptr<function, vec4<f32>>, loss: ptr<function, vec4<f32>>, value: vec4<f32>) {
    let corrected = value - *loss;
    let next = *sum + corrected;
    *loss = (next - *sum) - corrected;
    *sum = next;
}

@compute @workgroup_size(64)
fn box_mean(@builtin(global_invocation_id) pos: vec3<u32>) {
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
        destination[planes * scan_index(line, i, vertical) + plane] = sum / f32(hits);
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
fn solve(@builtin(global_invocation_id) pos: vec3<u32>) {
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let m = source[4u * idx];
    let cov = source[4u * idx + 1u];
    let var0 = source[4u * idx + 2u];
    let var1 = source[4u * idx + 3u];
    let eps = sqrt(0.025) * sqrt(0.025);
    let rr = cov.w - m.y * m.y + eps;
    let rg = var0.x - m.y * m.z;
    let rb = var0.y - m.y * m.w;
    let gg = var0.z - m.z * m.z + eps;
    let gb = var0.w - m.z * m.w;
    let bb = var1.x - m.w * m.w + eps;
    let det = rr * (gg * bb - gb * gb) - rg * (rg * bb - rb * gb) + rb * (rg * gb - rb * gg);
    var result = vec4<f32>(0.0, 0.0, 0.0, m.x);
    if abs(det) > (4.0 * 1.1920928955078125e-7) {
        let c = cov.xyz - m.yzw * m.x;
        let dr = c.x * (gg * bb - gb * gb) - rg * (c.y * bb - c.z * gb) + rb * (c.y * gb - c.z * gg);
        let dg = rr * (c.y * bb - c.z * gb) - c.x * (rg * bb - rb * gb) + rb * (rg * c.z - rb * c.y);
        let db = rr * (gg * c.z - gb * c.y) - rg * (rg * c.z - rb * c.y) + c.x * (rg * gb - rb * gg);
        let a = vec3<f32>(dr, dg, db) / det;
        result = vec4<f32>(a, m.x - a.x * m.y - a.y * m.z - a.z * m.w);
    }
    destination[idx] = result;
}

@compute @workgroup_size(8, 8)
fn recover(@builtin(global_invocation_id) pos: vec3<u32>) {
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let pixel = source[idx];
    let coeff = auxiliary[idx];
    let product = min(pixel.xyz, vec3<f32>(100.0)) * coeff.xyz;
    let t = max(product.x + product.y + product.z + coeff.w, params.floor);
    destination[idx] = vec4<f32>((pixel.xyz - params.ambient) / t + params.ambient, pixel.w);
}
