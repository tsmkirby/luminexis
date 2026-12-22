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

// CPU-reference Develop path. Each guided-filter tile starts its scans
// independently, including the halo used by the shipped CPU implementation.
@compute @workgroup_size(8, 8)
fn transition_cpu(@builtin(global_invocation_id) pos: vec3<u32>) {
    if !inside(pos.xy) { return; }
    let idx = index(pos.xy);
    let normalized = source[idx].xyz * params.inverse_light;
    destination[idx] = vec4<f32>(1.0 - min(min(normalized.x, normalized.y), normalized.z) * params.strength);
}

@compute @workgroup_size(8, 8)
fn moments_cpu(@builtin(global_invocation_id) pos: vec3<u32>) {
    if any(pos.xy >= params.tile) { return; }
    let idx = index(pos.xy + params.origin);
    let offset = 4u * (pos.y * params.tile.x + pos.x);
    let t = auxiliary[idx].x;
    let guide = source[idx].xyz;
    let r = guide.x;
    let g = guide.y;
    let b = guide.z;
    destination[offset] = vec4<f32>(t, guide);
    destination[offset + 1u] = vec4<f32>(guide * t, r * r);
    destination[offset + 2u] = vec4<f32>(r * g, r * b, g * g, g * b);
    destination[offset + 3u] = vec4<f32>(b * b, 0.0, 0.0, 0.0);
}

fn cpu_scan_index(line: u32, position: u32, vertical: bool) -> u32 {
    return select(line * params.tile.x + position, position * params.tile.x + line, vertical);
}

@compute @workgroup_size(64)
fn box_mean_cpu(@builtin(global_invocation_id) pos: vec3<u32>) {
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
        sum += a + b;
    }
    for (var i = paired_prefix; i < prefix; i++) {
        sum += source[planes * cpu_scan_index(line, i, vertical) + plane];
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
            sum = select((sum - a) + b, sum + (b - a), paired);
        } else if left {
            sum -= source[planes * cpu_scan_index(line, i - radius - 1u, vertical) + plane];
        } else if right {
            sum += source[planes * cpu_scan_index(line, i + radius, vertical) + plane];
        }
        let hits = f32(min(i + radius + 1u, length) - u32(max(0, i32(i) - i32(radius))));
        destination[planes * cpu_scan_index(line, i, vertical) + plane] =
            select(sum * (1.0 / hits), sum / hits, scalar & vec4<bool>(!left || !right));
    }
}

@compute @workgroup_size(8, 8)
fn solve_cpu(@builtin(global_invocation_id) pos: vec3<u32>) {
    if any(pos.xy >= params.tile) { return; }
    let idx = pos.y * params.tile.x + pos.x;
    let m = source[4u * idx];
    let cov = source[4u * idx + 1u];
    let var0 = source[4u * idx + 2u];
    let var1 = source[4u * idx + 3u];
    let sqrt_eps = bitcast<f32>(0x3e21e89bu);
    let eps = sqrt_eps * sqrt_eps;
    let rr = (cov.w + eps) - m.y * m.y;
    let rg = var0.x - m.y * m.z;
    let rb = var0.y - m.y * m.w;
    let gg = (var0.z + eps) - m.z * m.z;
    let gb = var0.w - m.z * m.w;
    let bb = (var1.x + eps) - m.w * m.w;
    let minor_r = gg * bb - gb * gb;
    let minor_g = rb * gb - rg * bb;
    let minor_b = rg * gb - rb * gg;
    let det = rr * minor_r + rg * minor_g + rb * minor_b;
    var result = vec4<f32>(0.0, 0.0, 0.0, m.x);
    if abs(det) > (4.0 * 1.1920928955078125e-7) {
        let c = cov.xyz - m.yzw * m.x;
        let dr = c.x * minor_r + (rg * (c.z * gb - c.y * bb) + rb * (c.y * gb - c.z * gg));
        let dg = rb * (rg * c.z - rb * c.y) + (rr * (c.y * bb - c.z * gb) + c.x * minor_g);
        let db = (rr * (gg * c.z - gb * c.y) + rg * (rb * c.y - rg * c.z)) + c.x * minor_b;
        let a = vec3<f32>(dr, dg, db) * (1.0 / det);
        result = vec4<f32>(a, (m.x - a.x * m.y) - (a.y * m.z + a.z * m.w));
    }
    destination[idx] = result;
}

@compute @workgroup_size(8, 8)
fn recover_cpu(@builtin(global_invocation_id) pos: vec3<u32>) {
    let target_extent = min(vec2<u32>(512u), params.extent - params.tile_target);
    if any(pos.xy >= target_extent) { return; }
    let coord = pos.xy + params.tile_target;
    let idx = index(coord);
    let local = coord - params.origin;
    let pixel = source[idx];
    let coeff = auxiliary[local.y * params.tile.x + local.x];
    let product = pixel.xyz * coeff.xyz;
    let packed = pos.x < (target_extent.x & ~1u);
    let rgb = select((product.x + product.y) + product.z, product.x + (product.y + product.z), packed);
    let t = max(rgb + coeff.w, params.floor);
    let light = vec4<f32>(params.ambient, 0.0);
    destination[idx] = (pixel - light) * (1.0 / t) + light;
}
