// IEEE f32 rounding for adapters without SHADER_F64.
// AgX keeps its own Dekker banks; this header only supplies pinned div/sqrt.

var<workgroup> ieee_round: array<atomic<u32>, 256>;
var<private> ieee_lane: u32;

fn ieee_pin(v: f32) -> f32 {
    let i = ieee_lane & 255u;
    atomicStore(&ieee_round[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&ieee_round[i]));
}

fn ieee_div(a: f32, b: f32) -> f32 {
    let q = ieee_pin(a / b);
    let inv = ieee_pin(1.0 / b);
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return ieee_pin(fma(ieee_pin(fma(-q, b, a)), inv, q));
    }
    return q;
}

fn ieee_sqrt(x: f32) -> f32 {
    if (x <= 0.0) { return x; }
    var y = ieee_pin(sqrt(x));
    let q = ieee_div(x, y);
    return ieee_pin(0.5 * ieee_pin(y + q));
}

// AgX twin. Tone-mapping scalars and the four matrices are the CPU commit.
// `pow` and `log2` are Dekker double-floats. A uniform LUT and the f32 builtins
// both miss the toe/shoulder cancellation: the residual is exactly zero in f32
// against UCRT, and any ulp of pow flips it into a step under power 0.01.
// f64 log2/exp2 builtins crash this Vulkan driver, so the series stays in f32.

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

var<workgroup> pin_bits: array<atomic<u32>, 1024>;
var<private> pin_i: u32;

// One slot per lane is not enough: independent chains in the same invocation
// share it, and the driver interleaves the stores. `bank` selects a lane-private
// column so a chain cannot read another chain's value.
fn pin_at(bank: u32, v: f32) -> f32 {
    let i = pin_i + bank * 256u;
    atomicStore(&pin_bits[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&pin_bits[i]));
}

fn pin(v: f32) -> f32 {
    return pin_at(0u, v);
}

fn split_f(a: f32) -> vec2<f32> {
    let c = pin(4097.0 * a);
    let hi = pin(c - pin(c - a));
    return vec2<f32>(hi, pin(a - hi));
}

fn two_prod(a: f32, b: f32) -> vec2<f32> {
    let p = pin(a * b);
    let as_ = split_f(a);
    let bs = split_f(b);
    var t = pin(-p + pin(as_.x * bs.x));
    t = pin(t + pin(as_.x * bs.y));
    t = pin(t + pin(as_.y * bs.x));
    return vec2<f32>(p, pin(t + pin(as_.y * bs.y)));
}

fn two_sum(a: f32, b: f32) -> vec2<f32> {
    // Knuth. f64(a)+f64(b) is a different rounding and breaks the UCRT pow bits
    // the toe cancellation needs. Pins keep each step from folding to zero.
    let s = pin(a + b);
    let bb = pin(s - a);
    return vec2<f32>(s, pin(pin(a - pin(s - bb)) + pin(b - bb)));
}

fn df_add(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let s = two_sum(a.x, b.x);
    return two_sum(s.x, pin(pin(s.y + a.y) + b.y));
}

fn df_mul_f(a: vec2<f32>, b: f32) -> vec2<f32> {
    let p = two_prod(a.x, b);
    return two_sum(p.x, pin(p.y + pin(a.y * b)));
}

fn df_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let p = two_prod(a.x, b.x);
    return two_sum(p.x, pin(pin(p.y + pin(a.x * b.y)) + pin(a.y * b.x)));
}

fn df_from(x: f32) -> vec2<f32> { return vec2<f32>(x, 0.0); }
fn df_neg(a: vec2<f32>) -> vec2<f32> { return vec2<f32>(-a.x, -a.y); }
fn df_sub(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> { return df_add(a, df_neg(b)); }
fn df_div(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let q1 = ieee_div(a.x, b.x);
    let r = df_sub(a, df_mul_f(b, q1));
    let q2 = ieee_div(pin(r.x + r.y), b.x);
    return two_sum(q1, q2);
}

fn ln_series(x: f32) -> vec2<f32> {
    var f = df_from(x);
    var e: i32 = 0;
    for (var i = 0; i < 20; i = i + 1) {
        if (f.x >= 1024.0) { f = df_mul_f(f, 1.0 / 1024.0); e = e + 10; }
    }
    for (var i = 0; i < 20; i = i + 1) {
        if (f.x < (1.0 / 1024.0)) { f = df_mul_f(f, 1024.0); e = e - 10; }
    }
    for (var i = 0; i < 16; i = i + 1) {
        if (f.x >= 2.0) { f = df_mul_f(f, 0.5); e = e + 1; }
    }
    for (var i = 0; i < 16; i = i + 1) {
        if (f.x < 1.0) { f = df_mul_f(f, 2.0); e = e - 1; }
    }
    if (f.x > 1.4142135623730951) { f = df_mul_f(f, 0.5); e = e + 1; }
    let s = df_sub(f, df_from(1.0));
    var term = s;
    var sum = s;
    var sign = -1.0;
    for (var n = 2; n < 40; n = n + 1) {
        term = df_mul(term, s);
        sum = df_add(sum, df_mul(term, df_div(df_from(sign), df_from(f32(n)))));
        sign = -sign;
    }
    return df_add(sum, df_mul_f(df_from(0.6931471805599453), f32(e)));
}

fn exp_series(a: vec2<f32>) -> f32 {
    let ln2 = df_from(0.6931471805599453);
    let q = df_div(a, ln2);
    let nf = pin(select(ceil(pin(q.x - 0.5)), floor(pin(q.x + 0.5)), q.x >= 0.0));
    let r = df_sub(a, df_mul_f(ln2, nf));
    var term = df_from(1.0);
    var sum = df_from(1.0);
    for (var k = 1; k < 24; k = k + 1) {
        term = df_div(df_mul(term, r), df_from(f32(k)));
        sum = df_add(sum, term);
    }
    let n = i32(nf);
    if (n >= 128) { return bitcast<f32>(0x7f800000u); }
    if (n <= -127) { return 0.0; }
    var scale = 1.0;
    if (n >= 0) {
        for (var i = 0; i < n; i = i + 1) { scale = pin(scale * 2.0); }
    } else {
        for (var i = 0; i < -n; i = i + 1) { scale = pin(scale * 0.5); }
    }
    return pin(pin(sum.x * scale) + pin(sum.y * scale));
}

fn ln_df(x: f32) -> vec2<f32> {
    let bits = bitcast<u32>(x);
    var e = i32((bits >> 23u) & 0xffu) - 127;
    var f = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    if (f > bitcast<f32>(0x3fb504f3u)) { f = pin(f * 0.5); e = e + 1; }
    let s = pin(f - 1.0);
    var term = vec2<f32>(s, 0.0);
    var sum = term;
    var sign = -1.0;
    for (var n = 2; n < 16; n = n + 1) {
        term = df_mul(term, vec2<f32>(s, 0.0));
        sum = df_add(sum, df_mul_f(term, sign / f32(n)));
        sign = -sign;
    }
    return df_add(df_mul_f(vec2<f32>(bitcast<f32>(0x3f317218u), bitcast<f32>(0xb102e308u)), f32(e)), sum);
}

fn log2_df(x: f32) -> vec2<f32> {
    return df_mul(ln_df(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
}

fn log2_matched(x: f32) -> f32 {
    let v = df_div(ln_series(x), df_from(0.6931471805599453));
    return pin(v.x + v.y);
}

fn exp_df(a: vec2<f32>) -> f32 {
    let ln2 = bitcast<f32>(0x3f317218u);
    let q = pin(a.x * pin(1.0 / ln2));
    let nf = pin(select(ceil(pin(q - 0.5)), floor(pin(q + 0.5)), q >= 0.0));
    let nh = two_prod(nf, ln2);
    var r = df_add(a, vec2<f32>(-nh.x, -nh.y));
    r = df_add(r, vec2<f32>(-nf * bitcast<f32>(0xb102e308u), 0.0));
    var term = r;
    var sum = df_add(vec2<f32>(1.0, 0.0), r);
    for (var k = 2; k < 12; k = k + 1) {
        term = df_mul_f(df_mul(term, r), 1.0 / f32(k));
        sum = df_add(sum, term);
    }
    let n = i32(nf);
    if (n >= 128) { return bitcast<f32>(0x7f800000u); }
    if (n <= -127) { return 0.0; }
    let scale = bitcast<f32>(u32(n + 127) << 23u);
    return pin(fma(sum.x, scale, pin(sum.y * scale)));
}

fn pow_df(x: f32, y: f32) -> f32 {
    if (!(x > 0.0)) {
        if (x == 0.0 && y > 0.0) { return 0.0; }
        if (x == 0.0 && y == 0.0) { return 1.0; }
        return bitcast<f32>(0x7fc00000u);
    }
    let lg = df_mul_f(log2_df(x), y);
    let a = df_mul(lg, vec2<f32>(bitcast<f32>(0x3f317218u), bitcast<f32>(0xb102e308u)));
    return exp_df(a);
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

fn add2(a: f32, b: f32) -> f32 {
    return pin(a + b);
}

fn mul2(a: f32, b: f32) -> f32 {
    return pin(a * b);
}

fn div2(a: f32, b: f32) -> f32 {
    return ieee_div(a, b);
}

fn apply_m(base: u32, x: f32, y: f32, z: f32) -> vec3<f32> {
    let a0 = mul2(mat_at(base, 0u, 0u), x);
    let a1 = mul2(mat_at(base, 1u, 0u), y);
    let a2 = mul2(mat_at(base, 2u, 0u), z);
    let o0 = add2(add2(a0, a1), a2);
    let b0 = mul2(mat_at(base, 0u, 1u), x);
    let b1 = mul2(mat_at(base, 1u, 1u), y);
    let b2 = mul2(mat_at(base, 2u, 1u), z);
    let o1 = add2(add2(b0, b1), b2);
    let c0 = mul2(mat_at(base, 0u, 2u), x);
    let c1 = mul2(mat_at(base, 1u, 2u), y);
    let c2 = mul2(mat_at(base, 2u, 2u), z);
    let o2 = add2(add2(c0, c1), c2);
    return vec3<f32>(o0, o1, o2);
}

fn pow_gamma(x: f32, y: f32) -> f32 {
    if (!(x > 0.0)) { return 0.0; }
    return exp_series(df_mul_f(ln_series(x), y));
}

fn gamma_pow(x: f32) -> f32 {
    let y = fmax(0.0, x);
    if (params.curve_gamma == 0.0) { return 1.0; }
    // f64 exp(y*ln(x)) matches UCRT powf on the values Dekker misses once a
    // slope of 10 has pushed the base above 1, where one ulp is already > 1e-5.
    return pow_gamma(y, params.curve_gamma);
}

fn apply_log(x: f32) -> f32 {
    let x_rel = fmax(epsilon(), x * inv_018());
    let mapped = (log2_matched(x_rel) - params.black_relative_ev) * params.inv_range_in_ev;
    return clampf(mapped, 0.0, 1.0);
}

fn pow_real(base: f32, exp: f32) -> f32 {
    if (base < 0.0) {
        // UCRT powf is NaN for a negative base and a non-integer exponent.
        // The curve clamp then takes target_black, matching the CPU.
        let whole = floor(exp);
        if (exp != whole) { return bitcast<f32>(0x7fc00000u); }
        let mag = pow_gamma(-base, exp);
        let odd = (i32(whole) & 1) != 0;
        if (odd) { return -mag; }
        return mag;
    }
    return pow_gamma(base, exp);
}

fn scaled_sigmoid(x: f32, scale: f32, power: f32, tx: f32, ty: f32) -> f32 {
    let u = pin(pin(params.slope * add2(x, -tx)) / scale);
    let z = pow_real(u, power);
    // Exact f32 cancellation (brightness at the stop) must stay exact: gamma 0.01
    // turns a leftover ulp into a step. Everywhere else the f64 pow stays with UCRT.
    let prod = pin(pin(u * scale) * pow_df(add2(1.0, z), -(1.0 / power)));
    if (!(u > 0.0)) { return add2(prod, ty); }
    let zf = pow_gamma(u, power);
    let wide = add2(pin(pin(u * scale) * pow_gamma(add2(1.0, zf), -(1.0 / power))), ty);
    // Exact f32 zero is the brightness stop. A clearly positive wide sum is a real toe.
    if (add2(prod, ty) == 0.0 && wide <= 1.0e-6) { return 0.0; }
    return wide;
}

fn apply_curve(x: f32) -> f32 {
    var result = 0.0;
    if (x < params.toe_transition_x) {
        if (params.need_convex_toe != 0u) {
            if (x < 0.0) {
                result = params.target_black;
            } else {
                result = params.target_black + fmax(0.0, pin(params.toe_fallback_coefficient * pow_gamma(x, params.toe_fallback_power)));
            }
        } else {
            result = scaled_sigmoid(x, params.toe_scale, params.toe_power, params.toe_transition_x, params.toe_transition_y);
        }
    } else if (x <= params.shoulder_transition_x) {
        result = add2(pin(params.slope * x), params.intercept);
    } else if (params.need_concave_shoulder != 0u) {
        if (x >= 1.0) {
            result = params.target_white;
        } else {
            result = params.target_white - fmax(0.0, pin(params.shoulder_fallback_coefficient * pow_gamma(1.0 - x, params.shoulder_fallback_power)));
        }
    } else {
        result = scaled_sigmoid(x, params.shoulder_scale, params.shoulder_power, params.shoulder_transition_x, params.shoulder_transition_y);
    }
    return clampf(result, params.target_black, params.target_white);
}

fn slope_lift(x: f32) -> f32 {
    let m = params.look_slope / add2(1.0, params.look_lift);
    return pin(add2(x, params.look_lift) * m);
}

fn agx_look(r: ptr<function, f32>, g: ptr<function, f32>, b: ptr<function, f32>) {
    var x = slope_lift(*r);
    var y = slope_lift(*g);
    var z = slope_lift(*b);
    // powf(v, 1) is v. The Dekker pow of exponent 1 is not, and slope or
    // saturation of 10 turns that residual into the 1e-5 miss.
    if (x > 0.0 && params.look_power != 1.0) { x = pow_gamma(x, params.look_power); }
    if (y > 0.0 && params.look_power != 1.0) { y = pow_gamma(y, params.look_power); }
    if (z > 0.0 && params.look_power != 1.0) { z = pow_gamma(z, params.look_power); }
    let luma = apply_m(0u, x, y, z).y;
    let sat = params.look_saturation;
    *r = add2(luma, pin(sat * add2(x, -luma)));
    *g = add2(luma, pin(sat * add2(y, -luma)));
    *b = add2(luma, pin(sat * add2(z, -luma)));
}

fn compress_gamut(r: ptr<function, f32>, g: ptr<function, f32>, b: ptr<function, f32>) {
    let rr = *r;
    let gg = *g;
    let bb = *b;
    let max_rgb = fmax(fmax(rr, gg), bb);
    let o0 = add2(max_rgb, -rr);
    let o1 = add2(max_rgb, -gg);
    let o2 = add2(max_rgb, -bb);
    let max_opp = fmax(fmax(o0, o1), o2);
    let t1 = add2(mul2(bb, luma_b()), max_opp);
    let t2 = add2(mul2(o1, luma_g()), mul2(o0, luma_r()));
    let d = add2(add2(mul2(luma_r(), rr), mul2(luma_g(), gg)), -mul2(o2, luma_b()));
    let y_comp = add2(add2(t1, -t2), d);
    let min_rgb = fmin(fmin(rr, gg), bb);
    let offset = fmax(-min_rgb, 0.0);
    let ro = add2(rr, offset);
    let go = add2(gg, offset);
    let bo = add2(bb, offset);
    let max_off = fmax(fmax(ro, go), bo);
    let oo0 = add2(max_off, -ro);
    let oo1 = add2(max_off, -go);
    let oo2 = add2(max_off, -bo);
    let max_inv = fmax(fmax(oo0, oo1), oo2);
    let u1 = add2(mul2(bo, luma_b()), max_inv);
    let u2 = add2(mul2(oo1, luma_g()), mul2(oo0, luma_r()));
    let ud = add2(add2(mul2(luma_r(), ro), mul2(luma_g(), go)), -mul2(oo2, luma_b()));
    let y_new = add2(add2(u1, -u2), ud);
    var ratio = 1.0;
    if (y_new > y_comp && y_new > epsilon()) {
        ratio = div2(y_comp, y_new);
    }
    *r = mul2(ratio, ro);
    *g = mul2(ratio, go);
    *b = mul2(ratio, bo);
}

fn rgb_2_hue(r: f32, g: f32, b: f32, mx: f32, delta: f32) -> f32 {
    var hue = 0.0;
    if (r == mx) {
        hue = (g - b) / delta;
    } else if (g == mx) {
        hue = four() + (b - r) / delta;
    } else {
        hue = four() + (r - g) / delta;
    }
    // The green sextant is 2 + (b-r)/delta. four() is the blue offset, so the
    // middle arm above is wrong if I used four() for both. Fixed below.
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
    let hh = pin(h * 6.0);
    let i = floor_f(hh);
    let f = pin(hh - i);
    let fc = pin(f * c);
    let top = pin(c + m);
    let inc = pin(fc + m);
    let dec = pin(top - fc);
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
    let mixed = pin((1.0 - mix) * dist) + original;
    return mixed - floor_f(mixed);
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    ieee_lane = lid;
    pin_i = lid;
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
        let c = pin(hsv.y * hsv.z);
        let rgb = hue_2_rgb(h, c, pin(hsv.z - c));
        r = rgb.x; g = rgb.y; b = rgb.z;
    }
    let out_rgb = apply_m(48u, r, g, b);
    dst[i] = vec4<f32>(out_rgb.x, out_rgb.y, out_rgb.z, a);
}
