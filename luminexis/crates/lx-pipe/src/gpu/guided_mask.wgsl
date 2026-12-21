// SPDX-License-Identifier: GPL-3.0-or-later
// Mask feathering from darktable's guided_filter.cl.

@group(0) @binding(9) var<storage, read> guided_input: array<vec4<f32>>;
@group(0) @binding(10) var<storage, read_write> guided_output: array<vec4<f32>>;

fn guide_pixel(position: vec2<u32>) -> vec3<f32> {
    return min(vec3<f32>(100.0), input_image[input_index(position)].xyz);
}

@compute @workgroup_size(16, 8)
fn guided_moments(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.extent.x + id.x;
    let mask = input_mask[index];
    let pixel = guide_pixel(id.xy);
    let g = params.opacity * pixel;
    let covariance = (mask * params.opacity) * pixel;
    guided_output[index * 4u] = vec4<f32>(g, mask);
    guided_output[index * 4u + 1u] = vec4<f32>(covariance, g.x * g.x);
    guided_output[index * 4u + 2u] = vec4<f32>(g.x * g.y, g.x * g.z, g.y * g.y, g.y * g.z);
    guided_output[index * 4u + 3u] = vec4<f32>(g.z * g.z, 0.0, 0.0, 0.0);
}

struct GuidedSum {
    sum: vec4<f32>,
    correction: vec4<f32>,
}

fn guided_add(previous: GuidedSum, value: vec4<f32>) -> GuidedSum {
    let corrected = value - previous.correction;
    let sum = previous.sum + corrected;
    return GuidedSum(sum, (sum - previous.sum) - corrected);
}

@compute @workgroup_size(16)
fn guided_box_mean(@builtin(global_invocation_id) id: vec3<u32>) {
    let vertical = params.flags != 0u;
    let length = select(params.extent.x, params.extent.y, vertical);
    let lines = select(params.extent.y, params.extent.x, vertical);
    let packs = params.polarities;
    let line = id.x / packs;
    if line >= lines { return; }
    let pack = id.x % packs;
    let stride = 4u * select(1u, params.extent.x, vertical);
    let start = 4u * line * select(params.extent.x, 1u, vertical) + pack;
    let radius = params.active_channels;
    var total = GuidedSum(vec4<f32>(0.0), vec4<f32>(0.0));
    var count = min(radius + 1u, length);
    for (var i = 0u; i < count; i++) {
        total = guided_add(total, guided_input[start + i * stride]);
    }
    for (var i = 0u; i < length; i++) {
        let inverse = 1.0 / f32(count);
        guided_output[start + i * stride] = total.sum * inverse;
        let enter = i + radius + 1u;
        let add = enter < length;
        let remove = i >= radius;
        // The shipped rolling window reverses its update order when the line
        // is no longer than the diameter.
        if add && length > 2u * radius {
            total = guided_add(total, guided_input[start + enter * stride]);
            count++;
        }
        if remove {
            total = guided_add(total, -guided_input[start + (i - radius) * stride]);
            count--;
        }
        if add && length <= 2u * radius {
            total = guided_add(total, guided_input[start + enter * stride]);
            count++;
        }
    }
}

@compute @workgroup_size(16, 8)
fn guided_solve(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = (id.y * params.extent.x + id.x) * 4u;
    let mean = guided_input[index];
    let cross = guided_input[index + 1u];
    let moment = guided_input[index + 2u];
    let eps = params.contrast_gain;
    let rr = cross.w - mean.x * mean.x + eps;
    let rg = moment.x - mean.x * mean.y;
    let rb = moment.y - mean.x * mean.z;
    let gg = moment.z - mean.y * mean.y + eps;
    let gb = moment.w - mean.y * mean.z;
    let bb = guided_input[index + 3u].x - mean.z * mean.z + eps;
    let c = cross.xyz - mean.xyz * mean.w;
    let a = gg * bb - gb * gb;
    let b = rg * bb - rb * gb;
    let d = rg * gb - rb * gg;
    let determinant = rr * a - rg * b + rb * d;
    var coefficient = vec4<f32>(0.0, 0.0, 0.0, mean.w);
    if abs(determinant) > 4.0 * 1.1920928955078125e-7 {
        let dx = c.x * a - rg * (c.y * bb - c.z * gb) + rb * (c.y * gb - c.z * gg);
        let dy = rr * (c.y * bb - c.z * gb) - c.x * b + rb * (rg * c.z - rb * c.y);
        let dz = rr * (gg * c.z - gb * c.y) - rg * (rg * c.z - rb * c.y) + c.x * d;
        let slope = vec3<f32>(dx, dy, dz) * (1.0 / determinant);
        coefficient = vec4<f32>(slope,
            mean.w - slope.x * mean.x - slope.y * mean.y - slope.z * mean.z);
    }
    guided_output[index] = coefficient;
}

@compute @workgroup_size(16, 8)
fn guided_project(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.extent.x + id.x;
    let coefficient = guided_input[index * 4u];
    let pixel = guide_pixel(id.xy) * coefficient.xyz;
    weights[index] = clamp(params.opacity * (pixel.x + pixel.y + pixel.z) + coefficient.w, 0.0, 1.0);
}
