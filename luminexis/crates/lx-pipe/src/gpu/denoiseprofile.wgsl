// SPDX-License-Identifier: GPL-3.0-or-later
// Profiled denoise on linear camera RGBA, before color conversion.
struct Params {
    extent: vec2<u32>,
    kind: u32,
    offset_count: u32,
    exponent: vec4<f32>,
    inverse_exponent: vec4<f32>,
    forward_scale: vec4<f32>,
    inverse_scale: vec4<f32>,
    white_balance: vec4<f32>,
    to_yuv: array<vec4<f32>, 3>,
    to_rgb: array<vec4<f32>, 3>,
    bias: vec4<f32>,
    b: f32,
    radius: i32,
    center: f32,
    center_norm: f32,
    sharpness: f32,
    add_residual: u32,
    padding: vec2<u32>,
}

struct Band {
    adjustment: vec4<f32>,
    variance: f32,
    inv_variance: f32,
    band: u32,
    partials: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> detail: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> residual: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> offsets: array<vec2<i32>>;
@group(0) @binding(6) var<uniform> band: Band;
@group(0) @binding(7) var<storage, read_write> statistics: array<vec4<f32>>;

fn index(p: vec2<u32>) -> u32 {
    return p.y * params.extent.x + p.x;
}

fn inside(p: vec2<i32>) -> bool {
    return all(p >= vec2<i32>(0)) && all(p < vec2<i32>(params.extent));
}

fn forward_vst(p: vec4<f32>) -> vec4<f32> {
    if params.kind == 0u {
        return 2.0 * sqrt(max(vec4<f32>(0.0), p / params.white_balance + params.forward_scale));
    }
    if params.kind == 1u {
        let base = max(vec4<f32>(0.0), p / params.white_balance + params.b);
        return 2.0 * pow(base, params.exponent) / params.forward_scale;
    }
    let rgb = denoise_pow(max(vec4<f32>(0.0), p + params.b), params.exponent) * params.forward_scale;
    return (rgb.b * params.to_yuv[2] + rgb.g * params.to_yuv[1])
        + rgb.r * params.to_yuv[0];
}

fn inverse_vst(p: vec4<f32>) -> vec4<f32> {
    if params.kind == 0u {
        let p2 = p * p;
        let root = sqrt(1.5);
        let quadratic = (0.25 * root / p - params.inverse_scale) + 0.25 * p2;
        let correction = (0.625 * root) / (p * p2) - 1.375 / p2;
        var result = select(params.white_balance * (quadratic + correction),
                            vec4<f32>(0.0), p < vec4<f32>(0.5));
        // With a zero alpha coefficient the scalar legacy inverse returns
        // negative quiet NaN for a non-finite stabilized alpha.
        if params.white_balance.a == 0.0 && (bitcast<u32>(p.a) & 0x7f800000u) == 0x7f800000u {
            result.a = bitcast<f32>(0xffc00000u);
        }
        return result;
    }
    var rgb = p;
    if params.kind == 2u {
        rgb = (p.g * params.to_rgb[1] + p.r * params.to_rgb[0]) + p.b * params.to_rgb[2];
    }
    let x = max(vec4<f32>(0.0), rgb);
    let base = (x + sqrt(max(vec4<f32>(0.0), x * x + params.bias))) * params.inverse_scale;
    if params.kind == 2u {
        return denoise_pow(base, params.inverse_exponent) - params.b;
    }
    let value = pow(base, params.inverse_exponent) - params.b;
    var result = params.white_balance * value;
    if params.white_balance.a == 0.0 && (bitcast<u32>(result.a) & 0x7fffffffu) > 0x7f800000u {
        result.a = bitcast<f32>(0xffc00000u);
    }
    return result;
}

@compute @workgroup_size(8, 8)
fn copy_pixels(@builtin(global_invocation_id) id: vec3<u32>) {
    if all(id.xy < params.extent) {
        let i = index(id.xy);
        output[i] = input[i];
    }
}

@compute @workgroup_size(8, 8)
fn forward(@builtin(global_invocation_id) id: vec3<u32>) {
    if all(id.xy < params.extent) {
        let i = index(id.xy);
        output[i] = forward_vst(input[i]);
    }
}

@compute @workgroup_size(8, 8)
fn inverse(@builtin(global_invocation_id) id: vec3<u32>) {
    if all(id.xy < params.extent) {
        let i = index(id.xy);
        var p = input[i];
        if params.add_residual != 0u {
            p += residual[i];
        }
        output[i] = inverse_vst(p);
    }
}

fn square_difference(p: vec3<f32>, q: vec3<f32>) -> f32 {
    let d = p - q;
    let s = d * d;
    return (s.x + s.y) + s.z;
}

// The maximum patch radius is 12. Each workgroup loads differences for its
// 8×8 output tile plus the halo in both directions, once per search offset.
var<workgroup> patch_data: array<f32, 1024>;
var<workgroup> column_sums: array<f32, 256>;

@compute @workgroup_size(8, 8)
fn nlm(@builtin(global_invocation_id) id: vec3<u32>,
       @builtin(local_invocation_id) local: vec3<u32>,
       @builtin(local_invocation_index) lane: u32) {
    let p = vec2<i32>(id.xy);
    let origin = p - vec2<i32>(local.xy);
    let radius = params.radius;
    let tile_width = u32(8 + 2 * radius);
    let tile_area = tile_width * tile_width;
    let diameter = u32(2 * radius + 1);
    var accum = vec4<f32>(0.0);
    for (var n = 0u; n < params.offset_count; n++) {
        let shift = offsets[n].yx;
        for (var i = lane; i < tile_area; i += 64u) {
            let local_pos = vec2<i32>(i32(i % tile_width), i32(i / tile_width));
            let a = origin + local_pos - vec2<i32>(radius);
            let b = a + shift;
            var value = 0.0;
            if inside(a) && inside(b) {
                value = square_difference(input[index(vec2<u32>(a))].rgb,
                                          input[index(vec2<u32>(b))].rgb);
            }
            patch_data[i] = value;
        }
        workgroupBarrier();
        for (var i = lane; i < 8u * tile_width; i += 64u) {
            var sum = 0.0;
            for (var row = 0u; row < diameter; row++) {
                sum += patch_data[i + row * tile_width];
            }
            column_sums[i] = sum;
        }
        workgroupBarrier();
        let q = p + shift;
        if inside(p) && inside(q) {
            let pos = local.y * tile_width + local.x;
            var distortion = 0.0;
            for (var col = 0u; col < diameter; col++) {
                distortion += column_sums[pos + col];
            }
            let center_distance = patch_data[pos + u32(radius) * (tile_width + 1u)];
            var exponent = distortion * params.sharpness;
            if params.center >= 0.0 {
                let dissimilarity = (distortion + center_distance * params.center_norm) / (1.0 + params.center);
                exponent = max(0.0, dissimilarity * params.sharpness - 2.0);
            }
            let bits = 0x3f800000 + i32(exponent * -8388608.0);
            let weight = select(0.0, bitcast<f32>(bits), bits >= 0x800000);
            accum += vec4<f32>(input[index(vec2<u32>(q))].rgb, 1.0) * weight;
        }
        workgroupBarrier();
    }
    if inside(p) {
        output[index(id.xy)] = inverse_vst(accum / accum.a);
    }
}

@compute @workgroup_size(8, 8)
fn decompose(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = index(id.xy);
    let center = input[i];
    let stride = i32(1u << band.band);
    let hi = vec2<i32>(params.extent) - vec2<i32>(1);
    let kernel = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var y = 0; y < 5; y++) {
        var row_weights = array<f32, 5>();
        var row_values = array<vec4<f32>, 5>();
        for (var x = 0; x < 5; x++) {
            let coord = clamp(vec2<i32>(id.xy) + stride * vec2<i32>(x - 2, y - 2), vec2<i32>(0), hi);
            let neighbor = input[index(vec2<u32>(coord))];
            let distance = square_difference(center.rgb, neighbor.rgb) * band.inv_variance;
            let exponent = max(0.0, distance * 0.02 - 9.0);
            let bits = 1065353216.0 - exponent * 8388608.0;
            let weight = select(0.0, bitcast<f32>(u32(bits)), bits >= 8388608.0);
            let w = (kernel[x] * kernel[y] / 256.0) * weight;
            row_weights[x] = w;
            row_values[x] = w * neighbor;
        }
        weights += ((row_weights[0] + row_weights[1]) + row_weights[4]) + (row_weights[2] + row_weights[3]);
        sum += (row_values[4] + (row_values[0] + row_values[1])) + (row_values[2] + row_values[3]);
    }
    let coarse = sum / weights;
    output[i] = coarse;
    detail[i] = center - coarse;
}

var<workgroup> sums: array<vec4<f32>, 128>;

fn reduce_group(lane: u32, value: vec4<f32>) {
    sums[lane] = value;
    workgroupBarrier();
    for (var stride = 64u; stride != 0u; stride /= 2u) {
        if lane < stride {
            sums[lane] += sums[lane + stride];
        }
        workgroupBarrier();
    }
}

@compute @workgroup_size(128)
fn partial_sums(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let count = params.extent.x * params.extent.y;
    var sum = vec3<f32>(0.0);
    for (var i = group.x * 128u + lane; i < count; i += band.partials * 128u) {
        let value = detail[i].rgb;
        sum += value * value;
    }
    reduce_group(lane, vec4<f32>(sum, 0.0));
    if lane == 0u {
        statistics[group.x] = sums[0];
    }
}

@compute @workgroup_size(128)
fn threshold(@builtin(local_invocation_index) lane: u32) {
    var sum = vec4<f32>(0.0);
    for (var i = lane; i < band.partials; i += 128u) {
        sum += statistics[i];
    }
    reduce_group(lane, sum);
    if lane == 0u {
        let inv_count = 1.0 / (f32(params.extent.x * params.extent.y) - 1.0);
        let deviation = sqrt(max(vec3<f32>(1e-6), sums[0].rgb * inv_count - band.variance));
        statistics[band.partials] = vec4<f32>(band.adjustment.rgb * band.variance / deviation, 0.0);
    }
}

@compute @workgroup_size(8, 8)
fn accumulate(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = index(id.xy);
    let d = detail[i];
    let t = statistics[band.partials];
    let amount = min(d + t, vec4<f32>(0.0)) + max(d - t, vec4<f32>(0.0));
    if band.band == 0u {
        output[i] = amount;
    } else {
        output[i] += amount;
    }
}
