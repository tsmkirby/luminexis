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
    chunks: u32,
    pixel_count: u32,
}

struct Band {
    adjustment: vec3<f32>,
    inv_count: f32,
    variance: f32,
    inv_variance: f32,
    band: u32,
    slot: u32,
}

struct BandBatch {
    entries: array<Band, 7>,
    count: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> detail: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> residual: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> offsets: array<vec2<i32>>;
@group(0) @binding(6) var<uniform> bands: BandBatch;
@group(0) @binding(9) var<storage, read_write> noise_sums: array<f32>;
@group(0) @binding(7) var<storage, read_write> statistics: array<vec4<u32>>;

fn index(p: vec2<u32>) -> u32 {
    return p.y * params.extent.x + p.x;
}

fn inside(p: vec2<i32>) -> bool {
    return all(p >= vec2<i32>(0)) && all(p < vec2<i32>(params.extent));
}

// Refine the device reciprocal without contracting the CPU's other arithmetic.
fn divide4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    let reciprocal = vec4<f32>(1.0) / b;
    let estimate = a * reciprocal;
    let refined = fma(fma(-estimate, b, a), reciprocal, estimate);
    let normal = (abs(estimate) >= vec4<f32>(1.17549435e-38)) & (abs(estimate) <= vec4<f32>(3.402823466e38));
    return select(a / b, refined, normal);
}

fn forward_vst(p: vec4<f32>) -> vec4<f32> {
    if params.kind == 0u {
        return 2.0 * sqrt(max(vec4<f32>(0.0), p / params.white_balance + params.forward_scale));
    }
    if params.kind == 1u {
        let base = max(vec4<f32>(0.0), p / params.white_balance + params.b);
        if params.add_residual != 0u {
            let corrected = max(vec4<f32>(0.0), divide4(p, params.white_balance) + params.b);
            return divide4(2.0 * denoise_pow(corrected, params.exponent), params.forward_scale);
        }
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
    // SSE MAXPS selects its zero operand for NaN and negative zero.
    let x = select(vec4<f32>(0.0), rgb, rgb > vec4<f32>(0.0));
    let base = (x + sqrt(max(vec4<f32>(0.0), x * x + params.bias))) * params.inverse_scale;
    if params.kind == 2u {
        return denoise_pow(base, params.inverse_exponent) - params.b;
    }
    var value = pow(base, params.inverse_exponent) - params.b;
    if params.add_residual != 0u {
        value = denoise_pow(base, params.inverse_exponent) - params.b;
    }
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

struct Tap {
    value: vec4<f32>,
    weight: f32,
}

fn wavelet_tap(center: vec3<f32>, offset: u32, coefficient: f32) -> Tap {
    let neighbor = input[offset];
    let distance = square_difference(center, neighbor.rgb) * bands.entries[0].inv_variance;
    let exponent = max(0.0, distance * 0.02 - 9.0);
    let bits = 1065353216.0 - exponent * 8388608.0;
    let scaled_weight = coefficient * select(0.0, bitcast<f32>(u32(bits)), bits >= 8388608.0);
    // The shipped SSE worker flushes this product before multiplying the tap.
    let weight = select(0.0, scaled_weight, scaled_weight >= 1.17549435e-38);
    return Tap(weight * neighbor, weight);
}

fn coarse_pixel(id: vec3<u32>) -> vec4<f32> {
    let i = index(id.xy);
    let center = input[i];
    let stride = i32(1u << bands.entries[0].band);
    let hi = vec2<i32>(params.extent) - vec2<i32>(1);
    let kernel = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);
    let x = i32(id.x);
    let columns = vec4<u32>(clamp(x + stride * vec4<i32>(-2, -1, 1, 2),
                                  vec4<i32>(0), vec4<i32>(hi.x)));
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var y = 0; y < 5; y++) {
        let row = u32(clamp(i32(id.y) + stride * (y - 2), 0, hi.y)) * params.extent.x;
        let k = kernel[y] * (1.0 / 256.0);
        let a = wavelet_tap(center.rgb, row + columns.x, k);
        let b = wavelet_tap(center.rgb, row + columns.y, 4.0 * k);
        let c = wavelet_tap(center.rgb, row + id.x, 6.0 * k);
        let d = wavelet_tap(center.rgb, row + columns.z, 4.0 * k);
        let e = wavelet_tap(center.rgb, row + columns.w, k);
        weights += ((a.weight + b.weight) + e.weight) + (c.weight + d.weight);
        sum += (e.value + (a.value + b.value)) + (c.value + d.value);
    }
    return divide4(sum, vec4<f32>(weights));
}

@compute @workgroup_size(8, 8)
fn decompose(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = index(id.xy);
    let coarse = coarse_pixel(id);
    output[i] = coarse;
    detail[bands.entries[0].slot * params.pixel_count + i] = input[i] - coarse;
}

// With known whole-image statistics there is no cross-pixel dependency
// between decomposition and shrinkage. Keep just one running detail sum.
@compute @workgroup_size(8, 8)
fn shrink(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = index(id.xy);
    let band = bands.entries[0];
    let coarse = coarse_pixel(id);
    output[i] = coarse;
    let d = input[i] - coarse;
    var t = vec4<f32>(band.adjustment, 0.0);
    if band.inv_count > 0.0 {
        for (var c = 0u; c < 3u; c++) {
            let sum = noise_sums[3u * band.band + c];
            let deviation = sqrt(max(1e-6, sum * band.inv_count - band.variance));
            let numerator = band.adjustment[c] * band.variance;
            let q = numerator / deviation;
            t[c] = select(q, fma(fma(-q, deviation, numerator), 1.0 / deviation, q),
                          deviation < 3.402823466e38);
        }
    }
    var previous = vec4<f32>(0.0);
    if band.band != 0u { previous = detail[i]; }
    let amount = min(d + t, vec4<f32>(0.0)) + max(d - t, vec4<f32>(0.0));
    let nan = (bitcast<vec4<u32>>(d) & vec4<u32>(0x7fffffffu)) > vec4<u32>(0x7f800000u);
    detail[i] = previous + select(amount, vec4<f32>(0.0), nan);
}

@compute @workgroup_size(8, 8)
fn accumulate(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = index(id.xy);
    var previous = vec4<f32>(0.0);
    if bands.entries[0].band != 0u {
        previous = output[i];
    }
    output[i] = accumulate_bands(i, previous);
}

@compute @workgroup_size(8, 8)
fn finish_wavelets(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let i = index(id.xy);
    output[i] = inverse_vst(accumulate_bands(i, vec4<f32>(0.0)) + residual[i]);
}

fn accumulate_bands(i: u32, previous: vec4<f32>) -> vec4<f32> {
    var sum = previous;
    let stat_stride = 7u * params.chunks + 3u;
    for (var slot = 0u; slot < bands.count; slot++) {
        let d = detail[slot * params.pixel_count + i];
        let offset = slot * stat_stride + 7u * params.chunks;
        let t = bitcast<vec4<f32>>(vec4<u32>(
            statistics[offset].x, statistics[offset + 1u].x, statistics[offset + 2u].x, 0u));
        let amount = min(d + t, vec4<f32>(0.0)) + max(d - t, vec4<f32>(0.0));
        // A NaN detail contributes zero in the shipped SSE clamps.
        let nan = (bitcast<vec4<u32>>(d) & vec4<u32>(0x7fffffffu)) > vec4<u32>(0x7f800000u);
        sum += select(amount, vec4<f32>(0.0), nan);
    }
    return sum;
}
