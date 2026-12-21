// SPDX-License-Identifier: GPL-3.0-or-later
// GreyCard's tiled Richardson–Lucy kernel with a full (one-valued) blend plane.

struct Params {
    width: u32,
    height: u32,
    tile: u32,
    border: u32,
    half_width: u32,
    iterations: u32,
    first_tile: u32,
    pedestal: f32,
    taps: array<f32, 13>,
}

@group(0) @binding(0) var<storage, read> input_luma: array<f32>;
@group(0) @binding(1) var<storage, read_write> output_luma: array<f32>;
@group(0) @binding(2) var<storage, read_write> planes: array<f32>;
@group(0) @binding(3) var<storage, read> p: Params;

var<workgroup> votes: array<u32, 256>;
var<workgroup> settled: u32;
var<workgroup> committing: u32;

fn horizontal(src: u32, x: i32, y: u32, side: u32) -> f32 {
    var total = 0.0;
    let row = src + y * side;
    let half_width = i32(p.half_width);
    for (var i = -half_width; i <= half_width; i++) {
        let sample = u32(clamp(x + i, 0, i32(side) - 1));
        total += p.taps[u32(i + half_width)] * planes[row + sample];
    }
    return total;
}

fn vertical(src: u32, x: u32, y: i32, side: u32) -> f32 {
    var total = 0.0;
    let half_width = i32(p.half_width);
    for (var i = -half_width; i <= half_width; i++) {
        let sample = u32(clamp(y + i, 0, i32(side) - 1));
        total += p.taps[u32(i + half_width)] * planes[src + x + sample * side];
    }
    return total;
}

fn original(corner: vec2<i32>, x: u32, y: u32) -> f32 {
    let xy = clamp(corner + vec2<i32>(i32(x), i32(y)), vec2<i32>(0), vec2<i32>(i32(p.width) - 1, i32(p.height) - 1));
    return input_luma[u32(xy.y) * p.width + u32(xy.x)];
}

fn ratio_for(a: f32, b: f32) -> f32 {
    let seed = a / b;
    let q = seed + fma(-seed, b, a) / b;
    let residual = fma(-q, b, a);
    let bits = bitcast<u32>(q);
    let adjacent = bitcast<f32>(select(bits - 1u, bits + 1u, residual > 0.0));
    let midpoint = abs(adjacent - q) * 0.5 * b;
    if (abs(residual) > midpoint || (abs(residual) == midpoint && (bits & 1u) != 0u)) {
        return adjacent;
    }
    return q;
}

@compute @workgroup_size(256)
fn capture_sharpen(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let side = p.tile + 2u * p.border;
    let area = side * side;
    let estimate = group.x * 3u * area;
    let scratch = estimate + area;
    let ratio = scratch + area;
    let tile_id = p.first_tile + group.x;
    let tiles_wide = (p.width + p.tile - 1u) / p.tile;
    let origin = vec2<u32>(tile_id % tiles_wide, tile_id / tiles_wide) * p.tile;
    let corner = vec2<i32>(origin) - vec2<i32>(i32(p.border));
    let extent = min(vec2<u32>(p.tile), vec2<u32>(p.width, p.height) - origin);

    if (lane == 0u) { settled = 0u; }
    for (var i = lane; i < area; i += 256u) {
        planes[estimate + i] = original(corner, i % side, i / side);
    }
    workgroupBarrier();
    storageBarrier();

    for (var iteration = 0u; iteration < p.iterations; iteration++) {
        for (var i = lane; i < area; i += 256u) {
            planes[scratch + i] = horizontal(estimate, i32(i % side), i / side, side);
        }
        storageBarrier();
        for (var i = lane; i < area; i += 256u) {
            let blurred = vertical(scratch, i % side, i32(i / side), side);
            planes[ratio + i] = ratio_for(original(corner, i % side, i / side), max(blurred, 1e-6));
        }
        storageBarrier();
        for (var i = lane; i < area; i += 256u) {
            planes[scratch + i] = horizontal(ratio, i32(i % side), i / side, side);
        }
        storageBarrier();
        for (var i = lane; i < area; i += 256u) {
            planes[estimate + i] *= vertical(scratch, i % side, i32(i / side), side);
        }
        storageBarrier();

        var vote = 0u;
        for (var i = lane; i < extent.x * extent.y; i += 256u) {
            let at = vec2<u32>(i % extent.x, i / extent.x);
            let block = at.x / 32u + 4u * (at.y / 32u);
            let ix = (origin.y + at.y) * p.width + origin.x + at.x;
            let floor_value = (input_luma[ix] - p.pedestal) * 0.5 + p.pedestal * 0.9;
            let next = planes[estimate + (at.y + p.border) * side + at.x + p.border];
            if (iteration + 1u == p.iterations || next < floor_value) {
                vote |= 1u << block;
            }
        }
        votes[lane] = vote;
        workgroupBarrier();
        if (lane == 0u) {
            var stopping = 0u;
            for (var other = 0u; other < 256u; other++) { stopping |= votes[other]; }
            committing = stopping & ~settled;
            settled |= stopping;
        }
        workgroupBarrier();
        for (var i = lane; i < extent.x * extent.y; i += 256u) {
            let at = vec2<u32>(i % extent.x, i / extent.x);
            let block = at.x / 32u + 4u * (at.y / 32u);
            if ((committing & (1u << block)) != 0u) {
                let ix = (origin.y + at.y) * p.width + origin.x + at.x;
                let next = planes[estimate + (at.y + p.border) * side + at.x + p.border];
                let start = input_luma[ix];
                output_luma[ix] = start + (next - start);
            }
        }
        workgroupBarrier();
        storageBarrier();
    }
}
