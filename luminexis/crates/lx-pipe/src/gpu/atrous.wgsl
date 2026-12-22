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

var<workgroup> rounded: array<atomic<u32>, 64>;
var<private> lane: u32;
fn pin(v: f32) -> f32 {
    atomicStore(&rounded[lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[lane]));
}
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }
fn add4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z), add(a.w, b.w));
}
fn sub4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(sub(a.x, b.x), sub(a.y, b.y), sub(a.z, b.z), sub(a.w, b.w));
}
fn mul4(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(mul(a.x, b.x), mul(a.y, b.y), mul(a.z, b.z), mul(a.w, b.w));
}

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

// Reproduce the integer approximation and out-of-range conversion in the CPU port.
fn cpu_exp(value: vec4<f32>) -> vec4<f32> {
    let scaled = value * f32(0x00adf854);
    let valid = (scaled >= vec4<f32>(-2147483648.0)) & (scaled < vec4<f32>(2147483648.0));
    let bits = select(vec4<u32>(0x80000000u), bitcast<vec4<u32>>(vec4<i32>(scaled)), valid);
    return bitcast<vec4<f32>>(max(bitcast<vec4<i32>>(bits + 0x3f800000u), vec4<i32>(0)));
}

fn decompose_pixel(pos: vec3<u32>, cpu: bool) {
    if any(pos.xy >= params.extent) { return; }
    let idx = pos.y * params.extent.x + pos.x;
    let center = source[idx];
    var sum = vec4<f32>(0.0);
    var weights = vec4<f32>(0.0);
    for (var y = 0; y < 5; y++) {
        for (var x = 0; x < 5; x++) {
            let offset = (vec2<i32>(x, y) - vec2<i32>(2)) * i32(params.step);
            let sample_pos = vec2<u32>(clamp(vec2<i32>(pos.xy) + offset,
                vec2<i32>(0), vec2<i32>(params.extent) - vec2<i32>(1)));
            let neighbor = source[sample_pos.y * params.extent.x + sample_pos.x];
            let delta = sub4(center, neighbor);
            let sq = mul4(delta, delta);
            var range: vec4<f32>;
            if cpu {
                let chroma = mul(-params.sharpness, add(sq.y, sq.z));
                range = cpu_exp(vec4<f32>(mul(mul(-0.5, params.sharpness), add(sq.x, sq.x)),
                    chroma, chroma, 0.0));
            } else {
                let luma = opencl_exp(mul(-sq.x, params.sharpness));
                let chroma = opencl_exp(mul(-add(sq.y, sq.z), params.sharpness));
                range = vec4<f32>(luma, chroma, chroma, 1.0);
            }
            let weight = mul4(vec4<f32>(mul(mul(TAPS[x], TAPS[y]), 1.0 / 256.0)), range);
            sum = add4(sum, mul4(weight, neighbor));
            weights = add4(weights, weight);
        }
    }
    var coarse = vec4<f32>(
        pin(sum.x / weights.x), pin(sum.y / weights.y),
        pin(sum.z / weights.z), pin(sum.w / weights.w),
    );
    if cpu {
        // Correct the hardware quotient with the fused residual before it
        // becomes the input to the next wavelet band.
        coarse = add4(coarse, vec4<f32>(
            pin(fma(-coarse.x, weights.x, sum.x) / weights.x),
            pin(fma(-coarse.y, weights.y, sum.y) / weights.y),
            pin(fma(-coarse.z, weights.z, sum.z) / weights.z),
            pin(fma(-coarse.w, weights.w, sum.w) / weights.w),
        ));
    } else {
        coarse.w = center.w;
    }
    detail[idx] = sub4(center, coarse);
    destination[idx] = coarse;
}

@compute @workgroup_size(8, 8)
fn decompose(@builtin(global_invocation_id) pos: vec3<u32>,
             @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    decompose_pixel(pos, false);
}

@compute @workgroup_size(8, 8)
fn decompose_cpu(@builtin(global_invocation_id) pos: vec3<u32>,
                 @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    decompose_pixel(pos, true);
}

@compute @workgroup_size(8, 8)
fn synthesize(@builtin(global_invocation_id) pos: vec3<u32>,
              @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if any(pos.xy >= params.extent) { return; }
    let idx = pos.y * params.extent.x + pos.x;
    let coarse = source[idx];
    let delta = detail[idx].xyz;
    let amount = vec3<f32>(
        mul(max(sub(abs(delta.x), params.threshold.x), 0.0), sign(delta.x)),
        mul(max(sub(abs(delta.y), params.threshold.y), 0.0), sign(delta.y)),
        mul(max(sub(abs(delta.z), params.threshold.z), 0.0), sign(delta.z)),
    );
    destination[idx] = vec4<f32>(
        add(coarse.x, mul(params.boost.x, amount.x)),
        add(coarse.y, mul(params.boost.y, amount.y)),
        add(coarse.z, mul(params.boost.z, amount.z)),
        coarse.w,
    );
}

@compute @workgroup_size(8, 8)
fn accumulate_cpu(@builtin(global_invocation_id) pos: vec3<u32>,
                  @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if any(pos.xy >= params.extent) { return; }
    let idx = pos.y * params.extent.x + pos.x;
    let delta = detail[idx];
    let amount = add4(
        min(add4(delta, params.threshold), vec4<f32>(0.0)),
        max(sub4(delta, params.threshold), vec4<f32>(0.0)),
    );
    destination[idx] = add4(destination[idx], mul4(params.boost, amount));
}

@compute @workgroup_size(8, 8)
fn finish_cpu(@builtin(global_invocation_id) pos: vec3<u32>,
              @builtin(local_invocation_index) lid: u32) {
    lane = lid;
    if any(pos.xy >= params.extent) { return; }
    let idx = pos.y * params.extent.x + pos.x;
    destination[idx] = add4(destination[idx], source[idx]);
}
