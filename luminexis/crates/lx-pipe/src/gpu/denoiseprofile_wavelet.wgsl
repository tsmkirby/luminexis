// SPDX-License-Identifier: GPL-3.0-or-later
// Wavelet band kernels from darktable 5.6.2 data/kernels/denoiseprofile.cl.
struct Params {
    extent: vec2<u32>,
    band: u32,
    inv_sigma2: f32,
    threshold: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> coarse_out: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> detail_out: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> detail_in: array<vec4<f32>>;

fn offset(p: vec2<u32>) -> u32 {
    return p.y * params.extent.x + p.x;
}

fn weight(exponent: f32) -> f32 {
    let bits = 1065353216.0 - exponent * 8388608.0;
    return select(0.0, bitcast<f32>(u32(bits)), bits >= 8388608.0);
}

@compute @workgroup_size(8, 8)
fn decompose(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= params.extent) { return; }
    let i = offset(gid.xy);
    let center = input[i];
    let step = i32(1u << params.band);
    let limit = vec2<i32>(params.extent) - vec2<i32>(1);
    let kernel = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);
    var sum = vec3<f32>(0.0);
    var weights = 0.0;
    for (var y = 0; y < 5; y += 1) {
        for (var x = 0; x < 5; x += 1) {
            let coord = clamp(vec2<i32>(gid.xy) + step * vec2<i32>(x - 2, y - 2),
                              vec2<i32>(0), limit);
            let neighbor = input[offset(vec2<u32>(coord))].rgb;
            let delta = center.rgb - neighbor;
            let squares = delta * delta;
            let distance = (squares.x + squares.y + squares.z) * params.inv_sigma2;
            let w = kernel[x] * kernel[y] * (1.0 / 256.0) * weight(max(0.0, distance * 0.02 - 9.0));
            sum += w * neighbor;
            weights += w;
        }
    }
    let coarse = vec4<f32>(sum / weights, center.a);
    coarse_out[i] = coarse;
    detail_out[i] = center - coarse;
}

@compute @workgroup_size(8, 8)
fn synthesize(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= params.extent) { return; }
    let i = offset(gid.xy);
    let detail = detail_in[i].rgb;
    let magnitude = max(vec3<f32>(0.0), abs(detail) - params.threshold.rgb);
    let signed_bits = bitcast<vec3<u32>>(magnitude)
        | (bitcast<vec3<u32>>(detail) & vec3<u32>(0x80000000u));
    let coarse = input[i];
    coarse_out[i] = vec4<f32>(coarse.rgb + bitcast<vec3<f32>>(signed_bits), coarse.a);
}
