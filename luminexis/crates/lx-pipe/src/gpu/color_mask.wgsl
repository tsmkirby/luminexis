// SPDX-License-Identifier: GPL-3.0-or-later

struct Params {
    extent: vec2<u32>,
    offset: vec2<u32>,
    input_stride: u32,
    output_stride: u32,
    active_channels: u32,
    polarities: u32,
    flags: u32,
    opacity: f32,
    contrast_gain: f32,
    brightness: f32,
    exposure_black: f32,
    exposure_scale: f32,
    pad: vec2<u32>,
    circle_origin: vec2<i32>,
    circle_step: u32,
    inverse_scale: f32,
    circle_center: vec2<f32>,
    outer_squared: f32,
    inverse_feather: f32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> input_image: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> processed_image: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> input_mask: array<f32>;
@group(0) @binding(4) var<storage, read_write> weights: array<f32>;
@group(0) @binding(5) var<storage, read> ranges: array<f32>;
@group(0) @binding(6) var<storage, read_write> output_image: array<vec4<f32>>;

fn factor(slot: u32, value: f32) -> f32 {
    let base = slot * 6u;
    let start = ranges[base];
    let low = ranges[base + 1u];
    let high = ranges[base + 2u];
    let end = ranges[base + 3u];
    var result = 0.0;
    if value > start {
        if value < low {
            result = (value - start) * ranges[base + 4u];
        } else if value <= high {
            result = 1.0;
        } else if value < end {
            result = 1.0 - (value - high) * ranges[base + 5u];
        }
    }
    return select(result, 1.0 - result, (params.polarities & (1u << slot)) != 0u);
}

// Range reduction keeps the odd polynomial on [0, tan(pi/8)]. Use the raw
// mantissas for subnormal pairs, which can flush in device transcendental units.
fn lab_hue(a: f32, b: f32) -> f32 {
    let abits = bitcast<u32>(a);
    let bbits = bitcast<u32>(b);
    let ax = abits & 0x7fffffffu;
    let ay = bbits & 0x7fffffffu;
    let negative_x = (abits & 0x80000000u) != 0u;
    let negative_y = (bbits & 0x80000000u) != 0u;
    if ay == 0u {
        return select(1.0, 0.5, negative_x);
    }
    var x = abs(a);
    var y = abs(b);
    if max(ax, ay) < 0x00800000u {
        x = f32(ax);
        y = f32(ay);
    }
    let swapped = ay > ax;
    var ratio = min(x, y) / max(x, y);
    let reduce = ratio > 0.41421356237;
    if reduce {
        ratio = (ratio - 1.0) / (ratio + 1.0);
    }
    let z = ratio * ratio;
    let poly = 1.0 + z * (-1.0 / 3.0 + z * (1.0 / 5.0 + z * (-1.0 / 7.0
        + z * (1.0 / 9.0 + z * (-1.0 / 11.0 + z * (1.0 / 13.0
        + z * (-1.0 / 15.0 + z / 17.0)))))));
    let reduced = ratio * poly + select(0.0, 0.7853981633974483, reduce);
    let quadrant = select(reduced, 1.5707963267948966 - reduced, swapped);
    let angle = select(quadrant, 3.141592653589793 - quadrant, negative_x);
    let hue = angle * 0.15915494309189535;
    return select(hue, 1.0 - hue, negative_y);
}

fn lab_factors(color: vec3<f32>, offset: u32, incoming: f32) -> f32 {
    var result = incoming;
    let scaled = color * vec3<f32>(0.01, 1.0 / 256.0, 1.0 / 256.0);
    let slots = params.active_channels >> offset;
    for (var i = 0u; i < 3u; i += 1u) {
        if (slots & (1u << i)) != 0u {
            result *= factor(offset + i, scaled[i]);
        }
    }
    if (slots & 0x300u) != 0u {
        let chroma = length(color.yz) * (1.0 / (128.0 * sqrt(2.0)));
        let hue = lab_hue(color.y, color.z);
        result *= factor(offset + 8u, chroma);
        result *= factor(offset + 9u, hue);
    }
    return result;
}

fn input_index(p: vec2<u32>) -> u32 {
    let source = p + params.offset;
    return source.y * params.input_stride + source.x;
}

@compute @workgroup_size(16, 8)
fn lab_mask(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) {
        return;
    }
    let index = id.y * params.extent.x + id.x;
    let conditional = (params.flags & 1u) != 0u;
    let inclusive = (params.flags & 2u) != 0u;
    let invert = (params.flags & 4u) != 0u;
    let cancels = (params.polarities & ~params.active_channels) != 0u;
    let shape = input_mask[index];
    if !conditional || (params.active_channels == 0u && !cancels) {
        weights[index] = params.opacity * select(shape, 1.0 - shape, invert);
        return;
    }
    if cancels {
        weights[index] = select(0.0, params.opacity, inclusive != invert);
        return;
    }
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[id.y * params.output_stride + id.x];
    let selected = lab_factors(dst.xyz, 4u, lab_factors(src.xyz, 0u, 1.0));
    let combined = select(shape, 1.0 - shape, inclusive) * selected;
    weights[index] = params.opacity * select(combined, 1.0 - combined, inclusive != invert);
}

@compute @workgroup_size(16, 8)
fn scene_normal(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) {
        return;
    }
    let index = id.y * params.output_stride + id.x;
    let weight = input_mask[id.y * params.extent.x + id.x];
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[index];
    let reverse = (params.flags & 1u) != 0u;
    let a = select(src.xyz, dst.xyz, reverse);
    let b = select(dst.xyz, src.xyz, reverse);
    let alpha = select(weight, src.w, (params.flags & 2u) != 0u);
    output_image[index] = vec4<f32>(a * (1.0 - weight) + b * weight, alpha);
}

@compute @workgroup_size(16, 8)
fn mask_tone(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) {
        return;
    }
    let index = id.y * params.extent.x + id.x;
    let weight = weights[index];
    let brightness = params.brightness;
    let gain = params.contrast_gain;
    var scaled = weight * (2.0 / params.opacity) - 1.0;
    if brightness >= 1.0 {
        scaled = select(-1.0, 1.0, weight > 0.0000019073486328125);
    } else if brightness <= -1.0 {
        scaled = select(-1.0, 1.0, weight >= 1.0 - 0.0000019073486328125);
    } else if brightness > 0.0 {
        scaled = min((scaled + brightness) / (1.0 - brightness), 1.0);
    } else {
        scaled = max((scaled + brightness) / (1.0 + brightness), -1.0);
    }
    let curved = 0.5 * (scaled * gain / (1.0 + (gain - 1.0) * abs(scaled))) + 0.5;
    weights[index] = select(0.0, min(curved, 1.0) * params.opacity, curved > 0.000001);
}


@compute @workgroup_size(16, 8)
fn masked_exposure(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) {
        return;
    }
    let index = id.y * params.output_stride + id.x;
    let weight = input_mask[id.y * params.extent.x + id.x] * params.opacity;
    let orig = output_image[index].xyz;
    let edited = (orig - params.exposure_black) * params.exposure_scale;
    output_image[index] = vec4<f32>(orig * (1.0 - weight) + edited * weight, weight);
}

fn circle_weight(local: vec2<u32>) -> f32 {
    let p = vec2<f32>(params.circle_origin + vec2<i32>(local)) * params.inverse_scale;
    let delta = p - params.circle_center;
    let excess = (params.outer_squared - delta.x * delta.x) - delta.y * delta.y;
    let ramp = clamp(excess * params.inverse_feather, 0.0, 1.0);
    return ramp * ramp;
}

@compute @workgroup_size(16, 8)
fn circle_roi(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) {
        return;
    }
    let index = id.y * params.extent.x + id.x;
    if params.flags != 0u {
        weights[index] = 0.0;
        return;
    }
    let step = params.circle_step;
    let base = (id.xy / step) * step;
    let offset = id.xy % step;
    let wx0 = f32(step - offset.x);
    let wx1 = f32(offset.x);
    let upper = circle_weight(base) * wx0 + circle_weight(base + vec2<u32>(step, 0u)) * wx1;
    let lower = circle_weight(base + vec2<u32>(0u, step)) * wx0
        + circle_weight(base + vec2<u32>(step, step)) * wx1;
    weights[index] = (upper * f32(step - offset.y) + lower * f32(offset.y)) / f32(step * step);
}
