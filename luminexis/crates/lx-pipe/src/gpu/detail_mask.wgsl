// SPDX-License-Identifier: GPL-3.0-or-later
// Darktable blendop.cl detail source and response, then gaussian_kernel_9x9.

@compute @workgroup_size(16, 8)
fn detail_luminance(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let rgb = max(input_image[input_index(id.xy)].xyz, vec3<f32>(0.0));
    let pt = rgb * vec3<f32>(params.opacity, params.contrast_gain, params.brightness);
    weights[id.y * params.extent.x + id.x] = sqrt(mask_div((pt.x + pt.y) + pt.z, 3.0));
}

@compute @workgroup_size(16, 8)
fn detail_scharr(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let w = params.extent.x;
    let center = clamp(id.xy, vec2<u32>(1), params.extent - vec2<u32>(2));
    let i = center.y * w + center.x;
    let nw = input_mask[i - w - 1u];
    let ne = input_mask[i - w + 1u];
    let sw = input_mask[i + w - 1u];
    let se = input_mask[i + w + 1u];
    let gx = (47.0 / 255.0) * (nw - ne + sw - se)
        + (162.0 / 255.0) * (input_mask[i - 1u] - input_mask[i + 1u]);
    let gy = (47.0 / 255.0) * (nw - sw + ne - se)
        + (162.0 / 255.0) * (input_mask[i - w] - input_mask[i + w]);
    let small = min(abs(gx), abs(gy));
    let large = max(abs(gx), abs(gy));
    let magnitude = select(sqrt(fma(large, large, small * small)), large, small == 0.0);
    weights[id.y * w + id.x] = clamp(magnitude / 16.0, 0.0, 1.0);
}

@compute @workgroup_size(16, 8)
fn detail_response(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = id.y * params.extent.x + id.x;
    let value = 16.0 - (16.0 / params.contrast_gain) * input_mask[i];
    let bits = max(i32(1065353216.0 + value * 11401300.0), 0);
    let coverage = clamp(1.0 / (1.0 + bitcast<f32>(bits)), 0.0, 1.0);
    weights[i] = select(1.0 - coverage, coverage, params.flags != 0u);
}

@compute @workgroup_size(16, 8)
fn detail_blur(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let extent = vec2<i32>(params.extent);
    let pixel = vec2<i32>(id.xy);
    let first = max(pixel - vec2<i32>(4), vec2<i32>(0));
    let last = min(pixel + vec2<i32>(4), extent - vec2<i32>(1));
    var sum = 0.0;
    for (var y = first.y; y <= last.y; y++) {
        for (var x = first.x; x <= last.x; x++) {
            let coefficient = 5 * abs(y - pixel.y) + abs(x - pixel.x);
            sum += input_mask[u32(y) * params.extent.x + u32(x)] * ranges[coefficient];
        }
    }
    weights[id.y * params.extent.x + id.x] = clamp(sum, 0.0, 1.0);
}

@compute @workgroup_size(16, 8)
fn apply_detail(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = id.y * params.extent.x + id.x;
    weights[i] *= clamp(input_mask[i], 0.0, 1.0);
}
