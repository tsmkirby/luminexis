// SPDX-License-Identifier: GPL-3.0-or-later

// The resident plane stores nonnegative coverage. Its f32 and u32 layouts
// coincide, and integer atomicMax orders those f32 values by magnitude.
@group(0) @binding(8) var<storage, read_write> stroke_mask: array<atomic<u32>>;

fn stamp_coverage(point: vec2<i32>, value: f32) {
    if value > 0.0 && all(point >= vec2<i32>(0)) && all(point < vec2<i32>(params.extent)) {
        let index = u32(point.y) * params.extent.x + u32(point.x);
        atomicMax(&stroke_mask[index], bitcast<u32>(value));
    }
}

@compute @workgroup_size(64)
fn brush_roi(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.active_channels { return; }
    let index = id.x * 8u;
    var position = vec2<f32>(f32(bitcast<i32>(ranges[index])), f32(bitcast<i32>(ranges[index + 1u])));
    let step = vec2<f32>(ranges[index + 2u], ranges[index + 3u]);
    let length = bitcast<i32>(ranges[index + 4u]);
    let solid = bitcast<i32>(ranges[index + 5u]);
    var coverage = ranges[index + 6u];
    let decrement = ranges[index + 7u];
    let pad = select(vec2<i32>(-1), vec2<i32>(1), step > vec2<f32>(0.0));
    for (var i = 0; i < length; i++) {
        let point = vec2<i32>(position);
        position += step;
        if i > solid { coverage -= decrement; }
        if all(point >= vec2<i32>(0)) && all(point < vec2<i32>(params.extent)) {
            stamp_coverage(point, coverage);
            stamp_coverage(point + vec2<i32>(pad.x, 0), coverage);
            stamp_coverage(point + vec2<i32>(0, pad.y), coverage);
        }
    }
}

@compute @workgroup_size(64)
fn path_crossings(@builtin(global_invocation_id) id: vec3<u32>) {
    let count = params.active_channels;
    if id.x >= count { return; }
    let current = id.x * 2u;
    let previous = select(current - 2u, (count - 1u) * 2u, current == 0u);
    let start = vec2<f32>(ranges[previous], ranges[previous + 1u]);
    let end = vec2<f32>(ranges[current], ranges[current + 1u]);
    let low = select(start, end, start.y > end.y);
    let high = select(end, start, start.y > end.y);
    let slope = mask_div(low.x - high.x, low.y - high.y);
    for (var y = max(i32(ceil(low.y)), 0); y < min(i32(ceil(high.y)), i32(params.extent.y)); y++) {
        let crossing = mask_add(low.x, mask_mul(slope, f32(y) - low.y));
        let base = floor(crossing);
        let x = i32(base) + i32(base + 0.5 <= crossing);
        if x >= 0 && x < i32(params.extent.x) {
            atomicXor(&stroke_mask[u32(y) * params.extent.x + u32(x)], 0x3f800000u);
        }
    }
}

@compute @workgroup_size(64)
fn path_scan_rows(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.output_stride { return; }
    let row = (id.x + u32(params.circle_origin.y)) * params.extent.x;
    var inside = false;
    for (var x = u32(params.circle_origin.x); x < params.input_stride; x++) {
        let crossing = atomicLoad(&stroke_mask[row + x]) == 0x3f800000u;
        inside = inside != crossing;
        if inside { atomicStore(&stroke_mask[row + x], 0x3f800000u); }
    }
}

@compute @workgroup_size(16, 8)
fn path_fill(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    atomicStore(&stroke_mask[id.y * params.extent.x + id.x], 0x3f800000u);
}

@compute @workgroup_size(64)
fn path_radials(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.active_channels { return; }
    let index = id.x * 4u;
    let start = vec2<i32>(bitcast<i32>(ranges[index]), bitcast<i32>(ranges[index + 1u]));
    let end = vec2<i32>(bitcast<i32>(ranges[index + 2u]), bitcast<i32>(ranges[index + 3u]));
    let delta = end - start;
    let length = i32(sqrt(f32(delta.x * delta.x + delta.y * delta.y)) + 1.0);
    let inverse = mask_div(1.0, f32(length));
    let step = vec2<f32>(delta) * inverse;
    let pad = select(vec2<i32>(1), vec2<i32>(-1), delta < vec2<i32>(0));
    for (var i = 0; i < length; i++) {
        let point = start + vec2<i32>(f32(i) * step);
        let coverage = mask_sub(1.0, mask_mul(f32(i), inverse));
        stamp_coverage(point, coverage);
        stamp_coverage(point + vec2<i32>(pad.x, 0), coverage);
        stamp_coverage(point + vec2<i32>(0, pad.y), coverage);
    }
}
