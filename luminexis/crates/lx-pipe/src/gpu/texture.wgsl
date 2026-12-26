// SPDX-License-Identifier: GPL-3.0-or-later
// L component of decompose_cpu, accumulate_cpu and finish_cpu (atrous.wgsl).
// Chroma has independent weights and the global blend keeps the input a,b.
struct TextureBand {
    width: u32, height: u32, stride: u32, first: u32,
    spacing: u32, sharpness: f32, threshold: f32, boost: f32,
}
@group(0) @binding(4) var<storage, read> t: TextureBand;
@group(0) @binding(5) var<storage, read> lightness: array<f32>;
@group(0) @binding(6) var<storage, read_write> reduced: array<f32>;
@group(0) @binding(7) var<storage, read_write> accumulated: array<f32>;

@compute @workgroup_size(8, 8)
fn extract_l(@builtin(global_invocation_id) p: vec3<u32>) {
    if p.x >= t.width || p.y >= t.height { return; }
    reduced[p.y * t.width + p.x] = source[p.y * t.stride + p.x].x;
}

@compute @workgroup_size(8, 8)
fn texture_band(@builtin(global_invocation_id) p: vec3<u32>) {
    let pos = vec2<u32>(p.x, t.first + p.y);
    let size = vec2<u32>(t.width, t.height);
    if any(pos >= size) { return; }
    let i = pos.y * t.width + pos.x;
    let center = lightness[i];
    var sum = 0.0;
    var weights = 0.0;
    for (var y = 0; y < 5; y++) {
        for (var x = 0; x < 5; x++) {
            let offset = (vec2<i32>(x, y) - vec2<i32>(2)) * i32(t.spacing);
            let q = vec2<u32>(clamp(vec2<i32>(pos) + offset, vec2<i32>(0), vec2<i32>(size) - 1));
            let v = lightness[q.y * t.width + q.x];
            let sq = (center - v) * (center - v);
            let range = cpu_exp(vec4<f32>((-0.5 * t.sharpness) * (sq + sq))).x;
            let weight = (TAPS[x] * TAPS[y] * (1.0 / 256.0)) * range;
            sum += weight * v;
            weights += weight;
        }
    }
    let quotient = sum / weights;
    let coarse = quotient + fma(-quotient, weights, sum) / weights;
    reduced[i] = coarse;
    let delta = center - coarse;
    let amount = min(delta + t.threshold, 0.0) + max(delta - t.threshold, 0.0);
    var previous = 0.0;
    if t.spacing > 1u { previous = accumulated[i]; }
    accumulated[i] = previous + t.boost * amount;
}

@compute @workgroup_size(8, 8)
fn restore_l(@builtin(global_invocation_id) p: vec3<u32>) {
    let y = t.first + p.y;
    if p.x >= t.width || y >= t.height { return; }
    let i = y * t.width + p.x;
    destination[y * t.stride + p.x].x = accumulated[i] + lightness[i];
}
