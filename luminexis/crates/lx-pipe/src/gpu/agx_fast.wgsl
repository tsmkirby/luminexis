// AgX fast twin. Same operation order as the CPU port, with the GPU's f32
// log2/exp2/pow. A second pipeline keeps the f64 series for the parameter
// ranges where that pow misses the sigmoid gate. Nothing here is f64, and
// there is no per-pixel branch on the pixel value to choose the path.
// look_power == 1 is the identity: UCRT powf(v, 1) is v.

struct AgxParams {
    black_relative_ev: f32,
    inv_range_in_ev: f32,
    curve_gamma: f32,
    toe_transition_x: f32,
    shoulder_transition_x: f32,
    slope: f32,
    intercept: f32,
    target_black: f32,
    target_white: f32,
    toe_scale: f32,
    toe_power: f32,
    toe_transition_y: f32,
    toe_fallback_coefficient: f32,
    toe_fallback_power: f32,
    shoulder_scale: f32,
    shoulder_power: f32,
    shoulder_transition_y: f32,
    shoulder_fallback_coefficient: f32,
    shoulder_fallback_power: f32,
    look_lift: f32,
    look_slope: f32,
    look_power: f32,
    look_saturation: f32,
    look_original_hue_mix_ratio: f32,
    need_convex_toe: u32,
    need_concave_shoulder: u32,
    look_tuned: u32,
    restore_hue: u32,
    same_profile: u32,
    width: u32,
    height: u32,
    stride: u32,
    mats: array<f32, 64>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> params: AgxParams;

fn epsilon() -> f32 { return bitcast<f32>(0x358637bdu); }
fn inv_018() -> f32 { return bitcast<f32>(0x40b1c71cu); }
fn luma_r() -> f32 { return bitcast<f32>(0x3e88194du); }
fn luma_g() -> f32 { return bitcast<f32>(0x3f193552u); }
fn luma_b() -> f32 { return bitcast<f32>(0x3e0af81du); }
fn inv_six() -> f32 { return bitcast<f32>(0x3e2aaaabu); }
fn four() -> f32 { return bitcast<f32>(0x40800000u); }
fn clamp_lo() -> f32 { return bitcast<f32>((1u << 31u) | 0x49742400u); }
fn clamp_hi() -> f32 { return bitcast<f32>(0x49742400u); }

fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if (x >= lo) {
        if (x <= hi) { return x; }
        return hi;
    }
    return lo;
}

fn fmax(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a > b) { return a; }
    return b;
}

fn fmin(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a < b) { return a; }
    return b;
}

fn sanitise(x: f32) -> f32 {
    if (x != x) { return 0.0; }
    return clampf(x, clamp_lo(), clamp_hi());
}

fn floor_f(x: f32) -> f32 {
    if (abs(x) >= 8388608.0) { return x; }
    let i = i32(x);
    let f = f32(i);
    if (f > x) { return f - 1.0; }
    return f;
}

fn mat_at(base: u32, k: u32, r: u32) -> f32 {
    return params.mats[base + k * 4u + r];
}

fn apply_m(base: u32, x: f32, y: f32, z: f32) -> vec3<f32> {
    let o0 = mat_at(base, 0u, 0u) * x + mat_at(base, 1u, 0u) * y + mat_at(base, 2u, 0u) * z;
    let o1 = mat_at(base, 0u, 1u) * x + mat_at(base, 1u, 1u) * y + mat_at(base, 2u, 1u) * z;
    let o2 = mat_at(base, 0u, 2u) * x + mat_at(base, 1u, 2u) * y + mat_at(base, 2u, 2u) * z;
    return vec3<f32>(o0, o1, o2);
}

fn pow_pos(base: f32, exp: f32) -> f32 {
    if (!(base > 0.0)) { return 0.0; }
    if (exp == 0.0) { return 1.0; }
    if (exp == 1.0) { return base; }
    return pow(base, exp);
}

fn pow_real(base: f32, exp: f32) -> f32 {
    if (base < 0.0) {
        let whole = floor(exp);
        if (exp != whole) { return bitcast<f32>(0x7fc00000u); }
        let mag = pow_pos(-base, exp);
        let odd = (i32(whole) & 1) != 0;
        if (odd) { return -mag; }
        return mag;
    }
    return pow_pos(base, exp);
}

fn gamma_pow(x: f32) -> f32 {
    let y = fmax(0.0, x);
    if (params.curve_gamma == 0.0) { return 1.0; }
    if (params.curve_gamma == 1.0) { return y; }
    return pow_pos(y, params.curve_gamma);
}

fn apply_log(x: f32) -> f32 {
    let x_rel = fmax(epsilon(), x * inv_018());
    let mapped = (log2(x_rel) - params.black_relative_ev) * params.inv_range_in_ev;
    return clampf(mapped, 0.0, 1.0);
}

fn scaled_sigmoid(x: f32, scale: f32, power: f32, tx: f32, ty: f32) -> f32 {
    let u = (params.slope * (x - tx)) / scale;
    let z = pow_real(u, power);
    let prod = (u * scale) * pow_real(1.0 + z, -(1.0 / power));
    return prod + ty;
}

fn apply_curve(x: f32) -> f32 {
    var result = 0.0;
    if (x < params.toe_transition_x) {
        if (params.need_convex_toe != 0u) {
            if (x < 0.0) {
                result = params.target_black;
            } else {
                result = params.target_black + fmax(0.0, params.toe_fallback_coefficient * pow_pos(x, params.toe_fallback_power));
            }
        } else {
            result = scaled_sigmoid(x, params.toe_scale, params.toe_power, params.toe_transition_x, params.toe_transition_y);
        }
    } else if (x <= params.shoulder_transition_x) {
        result = params.slope * x + params.intercept;
    } else if (params.need_concave_shoulder != 0u) {
        if (x >= 1.0) {
            result = params.target_white;
        } else {
            result = params.target_white - fmax(0.0, params.shoulder_fallback_coefficient * pow_pos(1.0 - x, params.shoulder_fallback_power));
        }
    } else {
        result = scaled_sigmoid(x, params.shoulder_scale, params.shoulder_power, params.shoulder_transition_x, params.shoulder_transition_y);
    }
    return clampf(result, params.target_black, params.target_white);
}

fn slope_lift(x: f32) -> f32 {
    let m = params.look_slope / (1.0 + params.look_lift);
    return (x + params.look_lift) * m;
}

fn agx_look(r: ptr<function, f32>, g: ptr<function, f32>, b: ptr<function, f32>) {
    var x = slope_lift(*r);
    var y = slope_lift(*g);
    var z = slope_lift(*b);
    let p = params.look_power;
    if (p != 1.0) {
        if (x > 0.0) { x = pow_pos(x, p); }
        if (y > 0.0) { y = pow_pos(y, p); }
        if (z > 0.0) { z = pow_pos(z, p); }
    }
    let luma = apply_m(0u, x, y, z).y;
    let sat = params.look_saturation;
    *r = luma + sat * (x - luma);
    *g = luma + sat * (y - luma);
    *b = luma + sat * (z - luma);
}

fn compress_gamut(r: ptr<function, f32>, g: ptr<function, f32>, b: ptr<function, f32>) {
    let rr = *r;
    let gg = *g;
    let bb = *b;
    let max_rgb = fmax(fmax(rr, gg), bb);
    let o0 = max_rgb - rr;
    let o1 = max_rgb - gg;
    let o2 = max_rgb - bb;
    let max_opp = fmax(fmax(o0, o1), o2);
    let t1 = bb * luma_b() + max_opp;
    let t2 = o1 * luma_g() + o0 * luma_r();
    let d = (luma_r() * rr + luma_g() * gg) - o2 * luma_b();
    let y_comp = (t1 - t2) + d;
    let min_rgb = fmin(fmin(rr, gg), bb);
    let offset = fmax(-min_rgb, 0.0);
    let ro = rr + offset;
    let go = gg + offset;
    let bo = bb + offset;
    let max_off = fmax(fmax(ro, go), bo);
    let oo0 = max_off - ro;
    let oo1 = max_off - go;
    let oo2 = max_off - bo;
    let max_inv = fmax(fmax(oo0, oo1), oo2);
    let u1 = bo * luma_b() + max_inv;
    let u2 = oo1 * luma_g() + oo0 * luma_r();
    let ud = (luma_r() * ro + luma_g() * go) - oo2 * luma_b();
    let y_new = (u1 - u2) + ud;
    var ratio = 1.0;
    if (y_new > y_comp && y_new > epsilon()) {
        ratio = y_comp / y_new;
    }
    *r = ratio * ro;
    *g = ratio * go;
    *b = ratio * bo;
}

fn rgb_2_hue(r: f32, g: f32, b: f32, mx: f32, delta: f32) -> f32 {
    var hue = 0.0;
    if (r == mx) {
        hue = (g - b) / delta;
    } else if (g == mx) {
        hue = 2.0 + (b - r) / delta;
    } else {
        hue = four() + (r - g) / delta;
    }
    hue = hue * inv_six();
    return hue - floor_f(hue);
}

fn rgb_2_hsv(r: f32, g: f32, b: f32) -> vec3<f32> {
    let mn = fmin(fmin(r, g), b);
    let mx = fmax(fmax(r, g), b);
    let delta = mx - mn;
    var s = 0.0;
    var h = 0.0;
    if (abs(mx) > epsilon() && abs(delta) > epsilon()) {
        s = delta / mx;
        h = rgb_2_hue(r, g, b, mx, delta);
    }
    return vec3<f32>(h, s, mx);
}

fn hue_2_rgb(h: f32, c: f32, m: f32) -> vec3<f32> {
    let hh = h * 6.0;
    let i = floor_f(hh);
    let f = hh - i;
    let fc = f * c;
    let top = c + m;
    let inc = fc + m;
    let dec = top - fc;
    let idx = i32(i);
    if (idx == 0) { return vec3<f32>(top, inc, m); }
    if (idx == 1) { return vec3<f32>(dec, top, m); }
    if (idx == 2) { return vec3<f32>(m, top, inc); }
    if (idx == 3) { return vec3<f32>(m, dec, top); }
    if (idx == 4) { return vec3<f32>(inc, m, top); }
    return vec3<f32>(top, m, dec);
}

fn remainder1(x: f32) -> f32 {
    let n = x;
    let f = floor(n);
    let frac = n - f;
    var r = f;
    if (frac > 0.5) {
        r = f + 1.0;
    } else if (frac < 0.5) {
        r = f;
    } else {
        let bits = i32(f);
        if ((bits & 1) == 0) { r = f; } else { r = f + 1.0; }
    }
    return x - r;
}

fn lerp_hue(original: f32, processed: f32, mix: f32) -> f32 {
    let dist = remainder1(processed - original);
    let mixed = (1.0 - mix) * dist + original;
    return mixed - floor_f(mixed);
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let p = src[i];
    let a = sanitise(p.w);
    var r = sanitise(p.x);
    var g = sanitise(p.y);
    var b = sanitise(p.z);
    if (params.same_profile == 0u) {
        let q = apply_m(16u, r, g, b);
        r = q.x; g = q.y; b = q.z;
    }
    compress_gamut(&r, &g, &b);
    let rend = apply_m(32u, r, g, b);
    r = rend.x; g = rend.y; b = rend.z;

    var h_before = 0.0;
    if (params.restore_hue != 0u) {
        h_before = rgb_2_hsv(r, g, b).x;
    }
    r = apply_curve(apply_log(r));
    g = apply_curve(apply_log(g));
    b = apply_curve(apply_log(b));
    if (params.look_tuned != 0u) {
        agx_look(&r, &g, &b);
    }
    r = gamma_pow(r);
    g = gamma_pow(g);
    b = gamma_pow(b);
    if (params.restore_hue != 0u) {
        let hsv = rgb_2_hsv(r, g, b);
        let h = lerp_hue(h_before, hsv.x, params.look_original_hue_mix_ratio);
        let c = hsv.y * hsv.z;
        let rgb = hue_2_rgb(h, c, hsv.z - c);
        r = rgb.x; g = rgb.y; b = rgb.z;
    }
    let out_rgb = apply_m(48u, r, g, b);
    dst[i] = vec4<f32>(out_rgb.x, out_rgb.y, out_rgb.z, a);
}
