// SPDX-License-Identifier: GPL-3.0-or-later
// From darktable 5.6.2 data/kernels/blendop.cl, blendop_mask_RAW, blendop_RAW and blendop_RAW4.
// Copyright (C) darktable developers.

struct Params {
    extent: vec2<u32>,
    input_offset: vec2<u32>,
    input_width: u32,
    mode: u32,
    opacity: f32,
    invert: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> input: array<f32>;
@group(0) @binding(2) var<storage, read> processed: array<f32>;
@group(0) @binding(3) var<storage, read> mask: array<f32>;
@group(0) @binding(4) var<storage, read_write> output: array<f32>;

@compute @workgroup_size(32, 4)
fn prepare_mask(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= params.extent) { return; }
    let i = gid.y * params.extent.x + gid.x;
    let form = mask[i];
    output[i] = mask_weight(form);
}

fn mask_weight(form: f32) -> f32 {
    return params.opacity * select(form, 1.0 - form, params.invert != 0u);
}

fn mix_sample(a: f32, b: f32, opacity: f32) -> f32 {
    return a * (1.0 - opacity) + b * opacity;
}

fn clip(value: f32) -> f32 {
    return clamp(value, 0.0, 1.0);
}

fn hard_edge(a: f32, b: f32, pivot: f32) -> f32 {
    return select(2.0 * a * b, 1.0 - (1.0 - 2.0 * (a - 0.5)) * (1.0 - b), pivot > 0.5);
}

fn vivid(a: f32, b: f32) -> f32 {
    if b > 0.5 {
        return a / select(2.0 * (1.0 - b), 1.0, b >= 1.0);
    }
    if b <= 0.0 { return 0.0; }
    return 1.0 - (1.0 - a) / (2.0 * b);
}

fn blend_sample(a: f32, b: f32, opacity: f32, mode: u32) -> f32 {
    let la = clip(a);
    let lb = clip(b);
    let opacity2 = opacity * opacity;
    switch mode {
        case 0x02u: { return clip(mix_sample(a, max(a, b), opacity)); }
        case 0x03u: { return clip(mix_sample(a, min(a, b), opacity)); }
        case 0x04u: { return clip(mix_sample(a, a * b, opacity)); }
        case 0x05u: { return clip(mix_sample(a, (a + b) / 2.0, opacity)); }
        case 0x06u: { return clip(mix_sample(a, a + b, opacity)); }
        case 0x07u: { return clip(mix_sample(a, b + a - 1.0, opacity)); }
        case 0x08u, 0x17u: { return clip(mix_sample(la, abs(la - lb), opacity)); }
        case 0x09u: { return clip(mix_sample(la, 1.0 - (1.0 - la) * (1.0 - lb), opacity)); }
        case 0x0au: { return clip(mix_sample(la, hard_edge(la, lb, la), opacity2)); }
        case 0x0bu: {
            let applied = select(la * (lb + 0.5), 1.0 - (1.0 - la) * (1.0 - (lb - 0.5)), lb > 0.5);
            return clip(mix_sample(la, applied, opacity2));
        }
        case 0x0cu: { return clip(mix_sample(la, hard_edge(la, lb, lb), opacity2)); }
        case 0x0du: { return clip(mix_sample(la, vivid(la, lb), opacity2)); }
        case 0x0eu: { return clip(mix_sample(la, la + 2.0 * lb - 1.0, opacity2)); }
        case 0x0fu: {
            let applied = select(min(la, 2.0 * lb), max(la, 2.0 * (lb - 0.5)), lb > 0.5);
            return clip(mix_sample(la, applied, opacity2));
        }
        case 0x10u, 0x11u, 0x12u, 0x13u, 0x16u: { return la; }
        case 0x19u: { return clip(mix_sample(a, b, opacity)); }
        case 0x1au, 0x1bu, 0x1cu, 0x1du, 0x1eu, 0x1fu, 0x20u, 0x21u, 0x22u, 0x23u: { return a; }
        default: { return mix_sample(a, b, opacity); }
    }
}

fn blend_lanes(gid: vec2<u32>, lanes: u32) {
    let pixel = vec2<u32>(gid.x / lanes, gid.y);
    if any(pixel >= params.extent) { return; }
    let i = pixel.y * params.extent.x + pixel.x;
    let src = pixel + params.input_offset;
    let offset = gid.x % lanes;
    let original = input[(src.y * params.input_width + src.x) * lanes + offset];
    let modified = processed[i * lanes + offset];
    let reverse = (params.mode & 0x80000000u) != 0u;
    let a = select(original, modified, reverse);
    let b = select(modified, original, reverse);
    output[i * lanes + offset] = blend_sample(a, b, mask[i], params.mode & 0xffu);
}


@compute @workgroup_size(32, 4)
fn blend(@builtin(global_invocation_id) gid: vec3<u32>) {
    blend_lanes(gid.xy, 1u);
}

@compute @workgroup_size(32, 4)
fn blend_raw4(@builtin(global_invocation_id) gid: vec3<u32>) {
    blend_lanes(gid.xy, 4u);
}

@compute @workgroup_size(128)
fn normal_with_mask(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if x >= params.extent.x || y >= params.extent.y { return; }
    let i = y * params.extent.x + x;
    let src = (y + params.input_offset.y) * params.input_width + x + params.input_offset.x;
    let original = input[src];
    let modified = processed[i];
    let weight = mask_weight(mask[i]);
    let reverse = params.mode != 0u;
    output[i] = mix_sample(select(original, modified, reverse), select(modified, original, reverse), weight);
}

@group(0) @binding(1) var<storage, read> input_vec4: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> processed_vec4: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> mask_vec4: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> output_vec4: array<vec4<f32>>;

@compute @workgroup_size(128)
fn normal_with_mask_aligned(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.extent.x / 4u;
    if gid.x >= width || gid.y >= params.extent.y { return; }
    let i = gid.y * width + gid.x;
    let src = (gid.y + params.input_offset.y) * (params.input_width / 4u)
        + gid.x + params.input_offset.x / 4u;
    let original = input_vec4[src];
    let modified = processed_vec4[i];
    let form = mask_vec4[i];
    let weight = params.opacity * select(form, vec4<f32>(1.0) - form, params.invert != 0u);
    let reverse = params.mode != 0u;
    let a = select(original, modified, reverse);
    let b = select(modified, original, reverse);
    output_vec4[i] = a * (vec4<f32>(1.0) - weight) + b * weight;
}