// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable data/kernels/atrous.cl. Copyright darktable developers.
struct Params {
    extent: vec2<u32>,
    step: u32,
    sharpness: f32,
    threshold: vec4<f32>,
    boost: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> destination: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> detail: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> params: Params;

const TAPS = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);

// Range reduction recovered from the s4 NVIDIA OpenCL eaw_decompose PTX.
// The OpenCL target uses a downward-rounded FMA to choose a power of two.
// Recover that integer by testing the remainder from a rounded product.
fn opencl_exp(value: f32) -> f32 {
    let fraction = clamp(fma(value, bitcast<f32>(0x3bbb989du), 0.5), 0.0, 1.0);
    let rounded = floor(fraction * 252.0);
    let exponent = rounded - select(0.0, 1.0, fma(fraction, 252.0, -rounded) < 0.0);
    let power = bitcast<f32>(u32(exponent + 1.0) << 23u);
    let high = fma(value, bitcast<f32>(0x3fb8aa3bu), 126.0 - exponent);
    let low = fma(value, bitcast<f32>(0x32a57060u), high);
    return exp2(low) * power;
}

@compute @workgroup_size(8, 8)
fn decompose(@builtin(global_invocation_id) pos: vec3<u32>) {
    if any(pos.xy >= params.extent) { return; }
    let idx = pos.y * params.extent.x + pos.x;
    let center = source[idx];
    var sum = vec3<f32>(0.0);
    var weights = vec3<f32>(0.0);
    for (var y = 0; y < 5; y++) {
        for (var x = 0; x < 5; x++) {
            let offset = (vec2<i32>(x, y) - vec2<i32>(2)) * i32(params.step);
            let sample_pos = vec2<u32>(clamp(vec2<i32>(pos.xy) + offset,
                vec2<i32>(0), vec2<i32>(params.extent) - vec2<i32>(1)));
            let neighbor = source[sample_pos.y * params.extent.x + sample_pos.x].xyz;
            let delta = center.xyz - neighbor;
            let sq = delta * delta;
            let luma = opencl_exp(-sq.x * params.sharpness);
            let chroma = opencl_exp(-(sq.y + sq.z) * params.sharpness);
            let weight = (TAPS[x] * TAPS[y] * (1.0 / 256.0)) * vec3<f32>(luma, chroma, chroma);
            sum += weight * neighbor;
            weights += weight;
        }
    }
    let coarse = vec4<f32>(sum / weights, center.w);
    detail[idx] = center - coarse;
    destination[idx] = coarse;
}

@compute @workgroup_size(8, 8)
fn synthesize(@builtin(global_invocation_id) pos: vec3<u32>) {
    if any(pos.xy >= params.extent) { return; }
    let idx = pos.y * params.extent.x + pos.x;
    let coarse = source[idx];
    let delta = detail[idx].xyz;
    let amount = max(abs(delta) - params.threshold.xyz, vec3<f32>(0.0)) * sign(delta);
    destination[idx] = vec4<f32>(coarse.xyz + params.boost.xyz * amount, coarse.w);
}
