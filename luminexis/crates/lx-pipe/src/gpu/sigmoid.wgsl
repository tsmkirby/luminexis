// Sigmoid twin of lx-op-sigmoid::process. Matrices and the f64 luma cut are
// computed on the CPU and uploaded. Indexing stays on arrays and on
// scalar switches: a dynamic vec3 index crashes naga on this toolchain.

struct SigParams {
    white_target: f32,
    black_target: f32,
    paper_exposure: f32,
    film_fog: f32,
    film_power: f32,
    paper_power: f32,
    hue: f32,
    color_processing: u32,
    luma_cut: f32,
    one_third: f32,
    epsilon: f32,
    neg_eps: f32,
    one_plus_eps: f32,
    width: u32,
    height: u32,
    stride: u32,
    // Three matrices, each 3 rows of 4. Column 3 is unused.
    mats: array<f32, 36>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> params: SigParams;

fn film(value: f32, magnitude: f32, paper_exp: f32, fog: f32, film_power: f32, paper_power: f32) -> f32 {
    let clamped = max(value, 0.0);
    let response = pow(fog + clamped, film_power);
    let paper = magnitude * pow(response / (paper_exp + response), paper_power);
    if (paper == paper) {
        return paper;
    }
    return magnitude;
}

fn at(v: vec3<f32>, i: u32) -> f32 {
    switch i {
        case 0u: { return v.x; }
        case 1u: { return v.y; }
        default: { return v.z; }
    }
}

fn channel_order(v: vec3<f32>) -> vec3<u32> {
    if (v.x >= v.y) {
        if (v.y > v.z) {
            return vec3<u32>(2u, 1u, 0u);
        } else if (v.z > v.x) {
            return vec3<u32>(1u, 0u, 2u);
        } else if (v.z > v.y) {
            return vec3<u32>(1u, 2u, 0u);
        }
        return vec3<u32>(2u, 1u, 0u);
    } else if (v.x >= v.z) {
        return vec3<u32>(2u, 0u, 1u);
    } else if (v.z > v.y) {
        return vec3<u32>(0u, 1u, 2u);
    }
    return vec3<u32>(0u, 2u, 1u);
}

fn desaturate(px: vec3<f32>, one_third: f32) -> vec3<f32> {
    let avg = max(((px.x + px.y) + px.z) * one_third, 0.0);
    let mn = min(min(px.x, px.y), px.z);
    var factor = 1.0;
    if (mn < 0.0) {
        factor = -avg / (mn - avg);
    }
    return vec3<f32>(
        avg + factor * (px.x - avg),
        avg + factor * (px.y - avg),
        avg + factor * (px.z - avg),
    );
}

fn mat_at(base: u32, elem: u32) -> f32 {
    return params.mats[base + elem];
}

// o[c] = (row0[c] * in.x + row1[c] * in.y) + row2[c] * in.z
fn apply(base: u32, inp: vec3<f32>) -> vec3<f32> {
    let x = (mat_at(base, 0u) * inp.x + mat_at(base, 4u) * inp.y) + mat_at(base, 8u) * inp.z;
    let y = (mat_at(base, 1u) * inp.x + mat_at(base, 5u) * inp.y) + mat_at(base, 9u) * inp.z;
    let z = (mat_at(base, 2u) * inp.x + mat_at(base, 6u) * inp.y) + mat_at(base, 10u) * inp.z;
    return vec3<f32>(x, y, z);
}

fn scatter(lo: u32, mid: u32, hi: u32, lo_v: f32, mid_v: f32, hi_v: f32) -> vec3<f32> {
    var x = 0.0;
    var y = 0.0;
    var z = 0.0;
    if (lo == 0u) { x = lo_v; } else if (mid == 0u) { x = mid_v; } else { x = hi_v; }
    if (lo == 1u) { y = lo_v; } else if (mid == 1u) { y = mid_v; } else { y = hi_v; }
    if (lo == 2u) { z = lo_v; } else if (mid == 2u) { z = mid_v; } else { z = hi_v; }
    return vec3<f32>(x, y, z);
}

fn preserve_hue(src_rgb: vec3<f32>, pc: vec3<f32>, h: f32) -> vec3<f32> {
    let ord = channel_order(src_rgb);
    let lo = ord.x;
    let mid = ord.y;
    let hi = ord.z;
    let chroma = at(src_rgb, hi) - at(src_rgb, lo);
    var slope = 0.0;
    if (chroma != 0.0) {
        slope = (at(src_rgb, mid) - at(src_rgb, lo)) / chroma;
    }
    let full = at(pc, lo) + (at(pc, hi) - at(pc, lo)) * slope;
    let naive = (1.0 - h) * at(pc, mid) + h * full;
    let energy = (pc.x + pc.y) + pc.z;
    let naive_energy = (at(pc, lo) + at(pc, hi)) + naive;
    let sum = at(src_rgb, lo) + at(src_rgb, mid);
    var blend = 0.0;
    if (sum != 0.0) {
        blend = (2.0 * at(src_rgb, lo)) / sum;
    }
    let aimed = blend * energy + (1.0 - blend) * naive_energy;
    if (naive <= at(pc, mid)) {
        let corrected = ((1.0 - h) * at(pc, mid)
            + h * (slope * at(pc, hi) + (1.0 - slope) * (aimed - at(pc, hi))))
            / (1.0 + h * (1.0 - slope));
        return scatter(lo, mid, hi, (aimed - at(pc, hi)) - corrected, corrected, at(pc, hi));
    }
    let corrected = ((1.0 - h) * at(pc, mid)
        + h * (at(pc, lo) * (1.0 - slope) + slope * (aimed - at(pc, lo))))
        / (1.0 + h * slope);
    return scatter(lo, mid, hi, at(pc, lo), corrected, (aimed - at(pc, lo)) - corrected);
}

fn rgb_ratio(rgb: vec3<f32>) -> vec3<f32> {
    let luma = ((rgb.x + rgb.y) + rgb.z) * params.one_third;
    let mapped = film(luma, params.white_target, params.paper_exposure, params.film_fog, params.film_power, params.paper_power);
    var pre: vec3<f32>;
    if (luma > params.luma_cut) {
        let s = mapped / luma;
        pre = vec3<f32>(s * rgb.x, s * rgb.y, s * rgb.z);
    } else {
        pre = vec3<f32>(mapped, mapped, mapped);
    }
    let ord = channel_order(pre);
    let pixel_min = at(pre, ord.x);
    let pixel_max = at(pre, ord.z);
    let white = (params.white_target - mapped) / (pixel_max + (params.epsilon - mapped));
    let black = (params.black_target - mapped) / (pixel_min + (params.neg_eps - mapped));
    let border = min(white, black);
    let mapping = (mapped - pixel_min) / (mapped + params.epsilon);
    let adj = 1.0 / ((mapping * border) + params.epsilon);
    let two_map = mapping + mapping;
    let hyper = (two_map / (params.one_plus_eps - (mapping * mapping))) * adj;
    let z = sqrt((hyper * hyper) + 1.0);
    let factor = (hyper / (z + 1.0)) * border;
    return vec3<f32>(
        mapped + factor * (pre.x - mapped),
        mapped + factor * (pre.y - mapped),
        mapped + factor * (pre.z - mapped),
    );
}

fn tone(value: f32) -> f32 {
    return film(value, params.white_target, params.paper_exposure, params.film_fog, params.film_power, params.paper_power);
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let px = src[i];
    var rgb: vec3<f32>;
    if (params.color_processing == 0u) {
        let in_base = apply(0u, px.xyz);
        let positive = desaturate(in_base, params.one_third);
        let rendering = apply(12u, positive);
        let pc = vec3<f32>(tone(rendering.x), tone(rendering.y), tone(rendering.z));
        let corrected = preserve_hue(rendering, pc, params.hue);
        rgb = apply(24u, corrected);
    } else {
        rgb = rgb_ratio(desaturate(px.xyz, params.one_third));
    }
    dst[i] = vec4<f32>(rgb, px.w);
}
