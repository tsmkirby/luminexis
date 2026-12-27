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
    blend_mode: u32,
    blend_flags: u32,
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
@group(0) @binding(7) var<storage, read> display_profile: array<f32>;

@compute @workgroup_size(16)
fn mask_blur(@builtin(global_invocation_id) id: vec3<u32>) {
    let vertical = params.flags == 0u;
    let lines = select(params.extent.y, params.extent.x, vertical);
    if id.x >= lines {
        return;
    }
    let length = select(params.extent.x, params.extent.y, vertical);
    let step = select(1u, params.extent.x, vertical);
    let start = select(id.x * params.extent.x, id.x, vertical);
    let a0 = ranges[0];
    let a1 = ranges[1];
    let a2 = ranges[2];
    let a3 = ranges[3];
    let b1 = ranges[4];
    let b2 = ranges[5];
    var previous_sample = clamp(input_mask[start], 0.0, 1.0);
    var previous = previous_sample * ranges[6];
    var older = previous;
    for (var i = 0u; i < length; i += 1u) {
        let index = start + i * step;
        let sample = clamp(input_mask[index], 0.0, 1.0);
        let value = (a0 * sample + a1 * previous_sample) - b1 * previous - b2 * older;
        weights[index] = value;
        previous_sample = sample;
        older = previous;
        previous = value;
    }
    var next_sample = clamp(input_mask[start + (length - 1u) * step], 0.0, 1.0);
    var later_sample = next_sample;
    var next = next_sample * ranges[7];
    var later = next;
    for (var i = length; i > 0u; i -= 1u) {
        let index = start + (i - 1u) * step;
        let value = (a2 * next_sample + a3 * later_sample) - b1 * next - b2 * later;
        weights[index] += value;
        later_sample = next_sample;
        next_sample = clamp(input_mask[index], 0.0, 1.0);
        later = next;
        next = value;
    }
}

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
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.extent.x + id.x;
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[id.y * params.output_stride + id.x];
    weights[index] = lab_coverage(input_mask[index], src.xyz, dst.xyz);
}

fn lab_coverage(shape: f32, src: vec3<f32>, dst: vec3<f32>) -> f32 {
    let conditional = (params.flags & 1u) != 0u;
    let inclusive = (params.flags & 2u) != 0u;
    let invert = (params.flags & 4u) != 0u;
    let cancels = (params.polarities & ~params.active_channels) != 0u;
    if !conditional || (params.active_channels == 0u && !cancels) {
        return params.opacity * select(shape, 1.0 - shape, invert);
    }
    if cancels {
        return select(0.0, params.opacity, inclusive != invert);
    }
    let selected = lab_factors(dst, 4u, lab_factors(src, 0u, 1.0));
    let combined = select(shape, 1.0 - shape, inclusive) * selected;
    return params.opacity * select(combined, 1.0 - combined, inclusive != invert);
}

fn linearize(value: f32, channel: u32, round_steps: bool) -> f32 {
    let length = bitcast<u32>(display_profile[3u + channel]);
    if length < 2u {
        return value;
    }
    if value >= 1.0 {
        let i = 6u + 3u * channel;
        if round_steps {
            return mask_mul(display_profile[i + 1u], mask_pow(mask_mul(value, display_profile[i]), display_profile[i + 2u]));
        }
        return display_profile[i + 1u] * pow(value * display_profile[i], display_profile[i + 2u]);
    }
    var start = 25u;
    for (var i = 0u; i < channel; i += 1u) {
        start += bitcast<u32>(display_profile[3u + i]);
    }
    let last = length - 1u;
    let x = clamp(value * f32(last), 0.0, f32(last));
    let i = min(u32(x), last - 1u);
    if round_steps {
        let a = mask_mul(display_profile[start + i], mask_add(mask_sub(1.0, x), f32(i)));
        let b = mask_mul(display_profile[start + i + 1u], mask_sub(x, f32(i)));
        return mask_add(a, b);
    }
    return display_profile[start + i] * ((1.0 - x) + f32(i))
        + display_profile[start + i + 1u] * (x - f32(i));
}

fn rgb_hsl(rgb: vec3<f32>) -> vec3<f32> {
    let low = min(min(rgb.x, rgb.y), rgb.z);
    let high = max(max(rgb.x, rgb.y), rgb.z);
    let span = high - low;
    let sum = high + low;
    if abs(high) <= 1e-6 || abs(span) <= 1e-6 {
        return vec3<f32>(0.0, 0.0, sum * 0.5);
    }
    let saturation = span / select(2.0 - sum, sum, sum * 0.5 < 0.5);
    var hue: f32;
    if high == rgb.x {
        hue = (rgb.y - rgb.z) / span;
    } else if high == rgb.y {
        hue = 2.0 + (rgb.z - rgb.x) / span;
    } else {
        hue = 4.0 + (rgb.x - rgb.y) / span;
    }
    hue *= 1.0 / 6.0;
    return vec3<f32>(hue - floor(hue), saturation, sum * 0.5);
}

fn pq(value: f32) -> f32 {
    let v = mask_pow(max(mask_mul(value, 0.0001), 0.0), 0.159301758);
    let numerator = mask_add(0.8359375, mask_mul(18.8515625, v));
    let denominator = mask_add(1.0, mask_mul(18.6875, v));
    return mask_pow(mask_div(numerator, denominator), 134.034375);
}

fn mask_dot(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return mask_add(mask_add(mask_mul(a.x, b.x), mask_mul(a.y, b.y)), mask_mul(a.z, b.z));
}

fn scene_channels(rgb: vec3<f32>) -> vec3<f32> {
    let rgb_linear = vec3<f32>(linearize(rgb.x, 0u, true), linearize(rgb.y, 1u, true), linearize(rgb.z, 2u, true));
    var xyz: vec3<f32>;
    for (var i = 0u; i < 3u; i += 1u) {
        let at = 16u + i * 3u;
        xyz[i] = mask_dot(vec3<f32>(display_profile[at], display_profile[at + 1u], display_profile[at + 2u]), rgb_linear);
    }
    let x = mask_sub(mask_mul(1.15, xyz.x), mask_mul(1.15f - 1.0f, xyz.z));
    let y = mask_sub(mask_mul(0.66, xyz.y), mask_mul(0.66f - 1.0f, xyz.x));
    let adjusted = vec3<f32>(x, y, xyz.z);
    let l = pq(mask_dot(vec3<f32>(0.41478972, 0.57999900, 0.01464800), adjusted));
    let m = pq(mask_dot(vec3<f32>(-0.2015100, 1.1206490, 0.0531008), adjusted));
    let s = pq(mask_dot(vec3<f32>(-0.0166008, 0.2648000, 0.6684799), adjusted));
    let lms = vec3<f32>(l, m, s);
    let i = mask_dot(vec3<f32>(0.5, 0.5, 0.0), lms);
    let a = mask_dot(vec3<f32>(3.524000, -4.066708, 0.542708), lms);
    let b = mask_dot(vec3<f32>(0.199076, 1.096799, -1.295875), lms);
    let j = max(mask_sub(mask_div(mask_mul(1.0f - 0.56f, i), mask_sub(1.0, mask_mul(0.56, i))), 1.6295499532821566e-11), 0.0);
    let hue = select(lab_hue(a, b), select(0.0, 0.5, a < 0.0), b == 0.0);
    return vec3<f32>(j, length(vec2<f32>(a, b)), hue);
}

fn rgb_factors(rgb: vec3<f32>, offset: u32, incoming: f32, scene: bool) -> f32 {
    let slots = params.active_channels >> offset;
    var result = incoming;
    if (slots & 1u) != 0u {
        let red = linearize(rgb.x, 0u, scene) * display_profile[0];
        let green = linearize(rgb.y, 1u, scene) * display_profile[1];
        let blue = linearize(rgb.z, 2u, scene) * display_profile[2];
        result *= factor(offset, (red + green) + blue);
    }
    for (var i = 0u; i < 3u; i += 1u) {
        if (slots & (2u << i)) != 0u {
            result *= factor(offset + i + 1u, rgb[i]);
        }
    }
    if (slots & 0x700u) != 0u {
        var perceptual: vec3<f32>;
        if scene {
            perceptual = scene_channels(rgb);
        } else {
            perceptual = rgb_hsl(rgb);
        }
        result = (result * factor(offset + 8u, perceptual.x))
            * (factor(offset + 9u, perceptual.y) * factor(offset + 10u, perceptual.z));
    }
    return result;
}

@compute @workgroup_size(16, 8)
fn rgb_mask(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.extent.x + id.x;
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[id.y * params.output_stride + id.x];
    // Without a drawn form the mask is one constant.
    let shape = input_mask[min(index, arrayLength(&input_mask) - 1u)];
    weights[index] = rgb_coverage(shape, src.xyz, dst.xyz);
}

fn rgb_coverage(shape: f32, src: vec3<f32>, dst: vec3<f32>) -> f32 {
    let conditional = (params.flags & 1u) != 0u;
    let inclusive = (params.flags & 2u) != 0u;
    let invert = (params.flags & 4u) != 0u;
    let scene = (params.flags & 8u) != 0u;
    let cancels = (params.polarities & ~params.active_channels) != 0u;
    if !conditional || (params.active_channels == 0u && !cancels) {
        return params.opacity * select(shape, 1.0 - shape, invert);
    }
    if cancels {
        return select(0.0, params.opacity, inclusive != invert);
    }
    if scene && display_profile[15] == 0.0 {
        return shape;
    }
    let selected = rgb_factors(dst, 4u, rgb_factors(src, 0u, 1.0, scene), scene);
    let drawn = select(shape, 1.0 - shape, inclusive);
    if inclusive && invert {
        return (params.opacity * selected) * drawn;
    }
    let combined = drawn * selected;
    return params.opacity * select(combined, 1.0 - combined, inclusive != invert);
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

fn rgb_norm(rgb: vec3<f32>) -> f32 {
    let squared = rgb * rgb;
    return max(sqrt((squared.x + squared.y) + squared.z), 1e-6);
}

@compute @workgroup_size(16, 8)
fn scene_blend(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) {
        return;
    }
    let index = id.y * params.output_stride + id.x;
    let weight = input_mask[id.y * params.extent.x + id.x];
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[index];
    output_image[index] = scene_color(src, dst, weight, params.flags, params.active_channels != 0u);
}

fn scene_color(src: vec4<f32>, dst: vec4<f32>, weight: f32, flags: u32, inherit: bool) -> vec4<f32> {
    let reverse = (flags & 0x80000000u) != 0u;
    let first = select(src, dst, reverse);
    let a = first.xyz;
    let b = select(dst.xyz, src.xyz, reverse);
    let p = params.exposure_scale;
    let base = a * (1.0 - weight);
    var color: vec3<f32>;
    let mode = flags & 0xffu;
    switch mode {
        case 4u: { color = base + ((a * b) * p) * weight; }
        case 5u: { color = base + (0.5 * (a + b)) * weight; }
        case 6u: { color = base + (a + p * b) * weight; }
        case 7u: { color = base + max(a - p * b, vec3<f32>(0.0)) * weight; }
        case 8u, 0x17u: { color = base + abs(a - b) * weight; }
        case 0x10u: { color = base + ((a * rgb_norm(b)) / rgb_norm(a)) * weight; }
        case 0x11u: { color = base + ((b * rgb_norm(a)) / rgb_norm(b)) * weight; }
        case 0x21u, 0x22u, 0x23u: {
            let channel = mode - 0x21u;
            color = a;
            color[channel] = base[channel] + (p * b[channel]) * weight;
        }
        case 0x25u: { color = base + max(b - p * a, vec3<f32>(0.0)) * weight; }
        case 0x26u: { color = base + (a / max(b * p, vec3<f32>(1e-6))) * weight; }
        case 0x27u: { color = base + (b / max(a * p, vec3<f32>(1e-6))) * weight; }
        case 0x28u: { color = base + sqrt(max(a * b, vec3<f32>(0.0))) * weight; }
        case 0x29u: {
            let floor = vec3<f32>(5e-7);
            color = base + ((2.0 * a * b) / (max(a, floor) + max(b, floor))) * weight;
        }
        default: { color = base + b * weight; }
    }
    return vec4<f32>(color, select(weight, first.w, inherit));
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
    let sample = input_mask[min(id.y * params.extent.x + id.x, arrayLength(&input_mask) - 1u)];
    let weight = select(sample, 1.0 - sample, params.flags != 0u) * params.opacity;
    let orig = output_image[index].xyz;
    let edited = (orig - params.exposure_black) * params.exposure_scale;
    output_image[index] = vec4<f32>(orig * (1.0 - weight) + edited * weight, weight);
}

@compute @workgroup_size(16, 8)
fn combine_drawn_group(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) {
        return;
    }
    let index = id.y * params.extent.x + id.x;
    let sample = input_mask[index];
    let value = params.opacity * select(sample, 1.0 - sample, (params.flags & 4u) != 0u);
    if (params.flags & 8u) != 0u {
        weights[index] = max(weights[index], value);
    } else if (params.flags & 32u) != 0u {
        let old = weights[index];
        weights[index] = old * (1.0 - select(0.0, value, old > 0.0 && value > 0.0));
    } else {
        weights[index] = value;
    }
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

fn gradient_weight(index: u32) -> f32 {
    let x = display_profile[2u * index];
    let y = display_profile[2u * index + 1u];
    let sine = ranges[0];
    let cosine = ranges[1];
    // The shipped grid rounds the products before translating the anchor.
    // Fusing a product with the subtraction moves steep ramp boundaries.
    let cx = mask_mul(cosine, x);
    let sx = mask_mul(sine, x);
    let cy = mask_mul(cosine, y);
    let sy = mask_mul(sine, y);
    let tangent = mask_mul(mask_add(mask_sub(cx, ranges[2]), sy), ranges[4]);
    let normal = mask_mul(mask_sub(mask_sub(sx, ranges[3]), cy), ranges[4]);
    let distance = mask_sub(normal, mask_mul(ranges[6], mask_mul(tangent, tangent)));
    let cutoff = ranges[7];
    if distance <= -cutoff { return 0.0; }
    if distance >= cutoff { return 1.0; }
    let lookup = distance * ranges[5];
    let low = i32(lookup);
    let high = i32(lookup + 1.0);
    let zero = 8 + i32(params.active_channels);
    return ranges[zero + low] * ((1.0 - lookup) + f32(low))
        + ranges[zero + high] * (lookup - f32(low));
}

@compute @workgroup_size(16, 8)
fn gradient_roi(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let step = params.circle_step;
    let base = id.xy / step;
    let offset = id.xy % step;
    let i = base.y * params.input_stride + base.x;
    let j = i + params.input_stride;
    let left = f32(step - offset.x);
    let right = f32(offset.x);
    let top = gradient_weight(i) * left + gradient_weight(i + 1u) * right;
    let bottom = gradient_weight(j) * left + gradient_weight(j + 1u) * right;
    weights[id.y * params.extent.x + id.x] =
        (top * f32(step - offset.y) + bottom * f32(offset.y)) * (1.0 / f32(step * step));
}

fn shape_weight(index: u32, ellipse: bool) -> f32 {
    let dx = display_profile[2u * index] - ranges[0];
    let dy = display_profile[2u * index + 1u] - ranges[1];
    var fraction: f32;
    if ellipse {
        let length_squared = dx * dx + dy * dy;
        var direction = vec2<f32>(0.0, 1.0);
        if length_squared != 0.0 {
            let length = sqrt(length_squared);
            direction = vec2<f32>(mask_div(dx, length), mask_div(dy, length));
        }
        let sine = ranges[6];
        let cosine = ranges[7];
        let rx = direction.x * cosine + direction.y * sine;
        let ry = direction.y * cosine - direction.x * sine;
        let c2 = rx * rx;
        let s2 = ry * ry;
        let a = ranges[2];
        let b = ranges[3];
        let ta = ranges[4];
        let tb = ranges[5];
        let inner = mask_div(a * b, a * s2 + b * c2);
        let outer = mask_div(ta * tb, ta * s2 + tb * c2);
        fraction = mask_div(outer - length_squared, outer - inner);
    } else {
        fraction = ((ranges[2] - dx * dx) - dy * dy) * ranges[3];
    }
    let clipped = clamp(select(fraction, 0.0, fraction != fraction), 0.0, 1.0);
    return clipped * clipped;
}

@compute @workgroup_size(16, 8)
fn transformed_shape_roi(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.extent.x + id.x;
    let ellipse = params.flags != 0u;
    let step = params.circle_step;
    let base = vec2<i32>(id.xy / step) - params.circle_origin;
    let size = vec2<i32>(i32(params.input_stride), i32(params.output_stride));
    if any(base < vec2<i32>(0)) || any(base + vec2<i32>(1) >= size) {
        if !ellipse { weights[index] = 0.0; }
        return;
    }
    let offset = id.xy % step;
    let i = u32(base.y) * params.input_stride + u32(base.x);
    let j = i + params.input_stride;
    let left = f32(step - offset.x);
    let right = f32(offset.x);
    let top = shape_weight(i, ellipse) * left + shape_weight(i + 1u, ellipse) * right;
    let bottom = shape_weight(j, ellipse) * left + shape_weight(j + 1u, ellipse) * right;
    weights[index] =
        (top * f32(step - offset.y) + bottom * f32(offset.y)) * params.inverse_scale;
}
