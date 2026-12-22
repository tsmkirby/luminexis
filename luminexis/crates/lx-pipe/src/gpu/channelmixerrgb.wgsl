// IEEE f32 rounding and Dekker df64 for adapters without SHADER_F64.
// Workgroup atomics keep DXC from contracting or reassociating the rounded bits.
// Including shaders must set `ieee_lane` from `local_invocation_index` in each entry.

var<workgroup> ieee_round: array<atomic<u32>, 256>;
var<private> ieee_lane: u32;

fn ieee_pin(v: f32) -> f32 {
    let i = ieee_lane & 255u;
    atomicStore(&ieee_round[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&ieee_round[i]));
}

fn ieee_add(a: f32, b: f32) -> f32 { return ieee_pin(a + b); }
fn ieee_sub(a: f32, b: f32) -> f32 { return ieee_pin(a - b); }
fn ieee_mul(a: f32, b: f32) -> f32 { return ieee_pin(a * b); }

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
    var y = df_from(ieee_pin(sqrt(x)));
    let a = df_from(x);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    return df_to_f32(y);
}

fn ieee_split(a: f32) -> vec2<f32> {
    let c = ieee_pin(4097.0 * a);
    let hi = ieee_pin(c - ieee_pin(c - a));
    return vec2<f32>(hi, ieee_pin(a - hi));
}

fn ieee_two_prod(a: f32, b: f32) -> vec2<f32> {
    let p = ieee_pin(a * b);
    let as_ = ieee_split(a);
    let bs = ieee_split(b);
    var t = ieee_pin(-p + ieee_pin(as_.x * bs.x));
    t = ieee_pin(t + ieee_pin(as_.x * bs.y));
    t = ieee_pin(t + ieee_pin(as_.y * bs.x));
    return vec2<f32>(p, ieee_pin(t + ieee_pin(as_.y * bs.y)));
}

fn ieee_two_sum(a: f32, b: f32) -> vec2<f32> {
    let s = ieee_pin(a + b);
    let bb = ieee_pin(s - a);
    return vec2<f32>(s, ieee_pin(ieee_pin(a - ieee_pin(s - bb)) + ieee_pin(b - bb)));
}

fn df_from(x: f32) -> vec2<f32> { return vec2<f32>(x, 0.0); }
fn df_hi(a: vec2<f32>) -> f32 { return a.x; }
fn df_to_f32(a: vec2<f32>) -> f32 { return ieee_add(a.x, a.y); }

fn df_add(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let s = ieee_two_sum(a.x, b.x);
    return ieee_two_sum(s.x, ieee_add(ieee_add(s.y, a.y), b.y));
}
fn df_neg(a: vec2<f32>) -> vec2<f32> { return vec2<f32>(-a.x, -a.y); }
fn df_sub(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> { return df_add(a, df_neg(b)); }
fn df_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let p = ieee_two_prod(a.x, b.x);
    return ieee_two_sum(p.x, ieee_add(ieee_add(p.y, ieee_mul(a.x, b.y)), ieee_mul(a.y, b.x)));
}
fn df_mul_f(a: vec2<f32>, b: f32) -> vec2<f32> {
    let p = ieee_two_prod(a.x, b);
    return ieee_two_sum(p.x, ieee_add(p.y, ieee_mul(a.y, b)));
}
fn df_div(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let q1 = ieee_div(a.x, b.x);
    let r = df_sub(a, df_mul_f(b, q1));
    let q2 = ieee_div(r.x, b.x);
    return ieee_two_sum(q1, q2);
}
fn df_abs(a: vec2<f32>) -> vec2<f32> {
    if (a.x < 0.0 || (a.x == 0.0 && a.y < 0.0)) { return df_neg(a); }
    return a;
}
fn df_lt(a: vec2<f32>, b: vec2<f32>) -> bool {
    return a.x < b.x || (a.x == b.x && a.y < b.y);
}

fn df_ln(x: f32) -> vec2<f32> {
    if (!(x > 0.0)) { return df_from(log(x)); }
    let bits = bitcast<u32>(x);
    var e = i32((bits >> 23u) & 0xffu) - 127;
    var f = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    if (f > bitcast<f32>(0x3fb504f3u)) { f = ieee_mul(f, 0.5); e = e + 1; }
    let s = ieee_sub(f, 1.0);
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

fn df_exp(a: vec2<f32>) -> f32 {
    let ln2 = bitcast<f32>(0x3f317218u);
    let q = ieee_pin(a.x * ieee_pin(1.0 / ln2));
    let nf = ieee_pin(select(ceil(ieee_pin(q - 0.5)), floor(ieee_pin(q + 0.5)), q >= 0.0));
    let nh = ieee_two_prod(nf, ln2);
    var r = df_add(a, vec2<f32>(-nh.x, -nh.y));
    r = df_add(r, vec2<f32>(-nf * bitcast<f32>(0xb102e308u), 0.0));
    var term = r;
    var sum = df_add(df_from(1.0), r);
    for (var k = 2; k < 12; k = k + 1) {
        term = df_mul_f(df_mul(term, r), 1.0 / f32(k));
        sum = df_add(sum, term);
    }
    let n = i32(nf);
    if (n >= 128) { return bitcast<f32>(0x7f800000u); }
    if (n <= -127) { return 0.0; }
    let scale = bitcast<f32>(u32(n + 127) << 23u);
    return ieee_pin(fma(sum.x, scale, ieee_pin(sum.y * scale)));
}

fn df_pow(x: f32, y: f32) -> f32 {
    if (!(x > 0.0)) {
        if (x == 0.0 && y > 0.0) { return 0.0; }
        if (x == 0.0 && y == 0.0) { return 1.0; }
        return pow(x, y);
    }
    if (y == 1.0) { return x; }
    if (y == 0.0) { return 1.0; }
    let lg = df_mul(df_ln(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
    let prod = df_mul_f(lg, y);
    let ln2 = bitcast<f32>(0x3f317218u);
    let a = df_mul(prod, vec2<f32>(ln2, bitcast<f32>(0xb102e308u)));
    return df_exp(a);
}

fn df_sqrt_f32(x: f32) -> f32 {
    return ieee_sqrt(x);
}

fn df_from_i32(v: i32) -> vec2<f32> { return df_from(f32(v)); }
fn df_round_even_pair(a: vec2<f32>) -> vec2<f32> { return df_from(df_round_even(a)); }
fn df_to_i32(a: vec2<f32>) -> i32 { return i32(df_round_even(a)); }
fn df_pair(hi: f32, lo: f32) -> vec2<f32> { return vec2<f32>(hi, lo); }
fn df_gt(a: vec2<f32>, b: vec2<f32>) -> bool {
    return a.x > b.x || (a.x == b.x && a.y > b.y);
}
fn df_round_even(a: vec2<f32>) -> f32 { return round(ieee_add(a.x, a.y)); }

fn df_sqrt64(a: vec2<f32>) -> vec2<f32> {
    if (a.x < 0.0 || (a.x == 0.0 && a.y < 0.0)) { return df_from(bitcast<f32>(0x7fc00000u)); }
    if (a.x == 0.0 && a.y == 0.0) { return a; }
    var y = df_from(ieee_sqrt(abs(a.x)));
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    return y;
}

fn df_nearby_i(a: vec2<f32>) -> i32 {
    return i32(round(ieee_add(a.x, a.y)));
}

fn df_pow2_i(n: i32) -> vec2<f32> {
    if (n >= 128) { return df_from(bitcast<f32>(0x7f800000u)); }
    if (n <= -150) { return df_from(0.0); }
    if (n >= -126) {
        return df_from(bitcast<f32>(u32(n + 127) << 23u));
    }
    let shift = u32(-n - 126);
    return df_from(bitcast<f32>(0x00800000u >> shift));
}

// Cody-Waite log/exp matching the original f64 twins, evaluated in df64.
fn df_ln_cw(x: vec2<f32>) -> vec2<f32> {
    let ln2_hi = df_pair(0.6931471824645996, -2.0954757928848267e-09);
    let ln2_lo = df_pair(1.9082149749216626e-10, -4.5651076438745094e-18);
    let p64 = 65536.0 * 65536.0 * 65536.0 * 65536.0;
    let p32 = 65536.0 * 65536.0;
    let p16 = 65536.0;
    var f = x;
    var e: i32 = 0;
    if (f.x >= p64) { f = df_mul_f(f, 1.0 / p64); e = e + 64; }
    if (f.x >= p32) { f = df_mul_f(f, 1.0 / p32); e = e + 32; }
    if (f.x >= p16) { f = df_mul_f(f, 1.0 / p16); e = e + 16; }
    if (f.x >= 256.0) { f = df_mul_f(f, 1.0 / 256.0); e = e + 8; }
    if (f.x >= 16.0) { f = df_mul_f(f, 0.0625); e = e + 4; }
    if (f.x >= 4.0) { f = df_mul_f(f, 0.25); e = e + 2; }
    if (f.x >= 2.0) { f = df_mul_f(f, 0.5); e = e + 1; }
    if (f.x < 1.0) {
        if (f.x < 1.0 / p64) { f = df_mul_f(f, p64); e = e - 64; }
        if (f.x < 1.0 / p32) { f = df_mul_f(f, p32); e = e - 32; }
        if (f.x < 1.0 / p16) { f = df_mul_f(f, p16); e = e - 16; }
        if (f.x < 1.0 / 256.0) { f = df_mul_f(f, 256.0); e = e - 8; }
        if (f.x < 1.0 / 16.0) { f = df_mul_f(f, 16.0); e = e - 4; }
        if (f.x < 0.25) { f = df_mul_f(f, 4.0); e = e - 2; }
        if (f.x < 1.0) { f = df_mul_f(f, 2.0); e = e - 1; }
    }
    if (f.x > 1.4142135623730951) { f = df_mul_f(f, 0.5); e = e + 1; }
    let s = df_div(df_sub(f, df_from(1.0)), df_add(f, df_from(1.0)));
    let s2 = df_mul(s, s);
    var term = s;
    var acc = df_from(0.0);
    for (var n = 0; n < 20; n = n + 1) {
        acc = df_add(acc, df_div(term, df_from(f32(2 * n + 1))));
        term = df_mul(term, s2);
    }
    let ee = f32(e);
    return df_add(df_add(df_mul_f(acc, 2.0), df_mul_f(ln2_hi, ee)), df_mul_f(ln2_lo, ee));
}

fn df_exp_cw(a: vec2<f32>) -> vec2<f32> {
    let ln2_hi = df_pair(0.6931471824645996, -2.0954757928848267e-09);
    let ln2_lo = df_pair(1.9082149749216626e-10, -4.5651076438745094e-18);
    let inv_ln2 = 1.4426950408889634;
    let n = df_nearby_i(df_mul_f(a, inv_ln2));
    let nf = f32(n);
    var r = df_sub(a, df_mul_f(ln2_hi, nf));
    r = df_sub(r, df_mul_f(ln2_lo, nf));
    var term = df_from(1.0);
    var acc = df_from(1.0);
    for (var k = 1; k < 20; k = k + 1) {
        term = df_div(df_mul(term, r), df_from(f32(k)));
        acc = df_add(acc, term);
    }
    return df_mul(acc, df_pow2_i(n));
}

fn df_pow_cw(base: f32, expn: f32) -> f32 {
    if (!(base > 0.0)) {
        if (base == 0.0 && expn > 0.0) { return 0.0; }
        if (base == 0.0 && expn == 0.0) { return 1.0; }
        return bitcast<f32>(0x7fc00000u);
    }
    return df_to_f32(df_exp_cw(df_mul_f(df_ln_cw(df_from(base)), expn)));
}

fn df_log2_cw(x: f32) -> f32 {
    if (!(x > 0.0)) { return bitcast<f32>(0xff800000u); }
    let bits = bitcast<u32>(x);
    let exp = i32((bits >> 23u) & 0xffu) - 127;
    let mant = bitcast<f32>((bits & 0x7fffffu) | 0x3f800000u);
    let ln2 = df_pair(0.6931471824645996, -1.9046542121259336e-09);
    return df_to_f32(df_add(df_div(df_ln_cw(df_from(mant)), ln2), df_from(f32(exp))));
}

// channelmixerrgb twin of the P4-36 port.
// Forward mixes are `(M[1]·v[1] + M[0]·v[0]) + M[2]·v[2]`. The final XYZ→RGB
// site is `M[0]·v[0] + (M[1]·v[1] + M[2]·v[2])`. Divisions that are divss on
// the CPU go through f64 and back, because this GPU's f32 division is 1 ulp
// high. Widen the add/subtract after each f32 product to prevent contraction,
// then round at the original f32 boundary. Exponent 1 is identity; 0 skips pow.
// Any other gamut exponent uses the Cody-Waite pow on the precise entry.

struct CmParams {
    width: u32,
    height: u32,
    stride: u32,
    kind: u32,
    version: u32,
    clip: u32,
    grey: u32,
    pow_mode: u32,
    gamut: f32,
    p: f32,
    floorv: f32,
    norm_min: f32,
    one_third: f32,
    sqrt3: f32,
    inv_sqrt3: f32,
    pad0: f32,
    ill0: f32,
    ill1: f32,
    ill2: f32,
    ill3: f32,
    sat0: f32,
    sat1: f32,
    sat2: f32,
    sat3: f32,
    lit0: f32,
    lit1: f32,
    lit2: f32,
    lit3: f32,
    gry0: f32,
    gry1: f32,
    gry2: f32,
    gry3: f32,
    d50_0: f32,
    d50_1: f32,
    d50_2: f32,
    d50_3: f32,
    uv0: f32,
    uv1: f32,
    xy0: f32,
    xy1: f32,
    mats: array<f32, 96>,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> params: CmParams;

fn hdiv(a: f32, b: f32) -> f32 { return ieee_div(a, b); }
fn hsqrt(x: f32) -> f32 { return ieee_sqrt(x); }
fn hmul(a: f32, b: f32) -> f32 { return ieee_mul(a, b); }
fn hadd(a: f32, b: f32) -> f32 { return ieee_add(a, b); }
fn hsub(a: f32, b: f32) -> f32 { return ieee_sub(a, b); }

fn pow_ucrt(base: f32, expn: f32) -> f32 {
    if (base > 0.0) { return df_pow_cw(base, expn); }
    if (base == 0.0) { return 0.0; }
    return bitcast<f32>(0x7fc00000u);
}

fn mat(which: u32, c: u32, r: u32) -> f32 {
    return params.mats[which * 16u + c * 4u + r];
}

fn apply_row(which: u32, r: u32, v0: f32, v1: f32, v2: f32, back: bool) -> f32 {
    let a = hmul(mat(which, 0u, r), v0);
    let b = hmul(mat(which, 1u, r), v1);
    let c = hmul(mat(which, 2u, r), v2);
    if (back) { return hadd(a, hadd(b, c)); }
    return hadd(hadd(b, a), c);
}

fn apply4(which: u32, v: vec4<f32>, back: bool) -> vec4<f32> {
    return vec4<f32>(
        apply_row(which, 0u, v.x, v.y, v.z, back),
        apply_row(which, 1u, v.x, v.y, v.z, back),
        apply_row(which, 2u, v.x, v.y, v.z, back),
        apply_row(which, 3u, v.x, v.y, v.z, back),
    );
}

fn illum(c: u32) -> f32 {
    if (c == 0u) { return params.ill0; }
    if (c == 1u) { return params.ill1; }
    return params.ill2;
}

fn d50(c: u32) -> f32 {
    if (c == 0u) { return params.d50_0; }
    if (c == 1u) { return params.d50_1; }
    return params.d50_2;
}

fn sat(c: u32) -> f32 {
    if (c == 0u) { return params.sat0; }
    if (c == 1u) { return params.sat1; }
    if (c == 2u) { return params.sat2; }
    return params.sat3;
}

fn lit(c: u32) -> f32 {
    if (c == 0u) { return params.lit0; }
    if (c == 1u) { return params.lit1; }
    if (c == 2u) { return params.lit2; }
    return params.lit3;
}

fn gry(c: u32) -> f32 {
    if (c == 0u) { return params.gry0; }
    if (c == 1u) { return params.gry1; }
    return params.gry2;
}

fn adapt_lane(v: f32, c: u32, mul_first: bool) -> f32 {
    let ill = illum(c);
    let d = d50(c);
    if (mul_first) { return hdiv(hmul(v, d), ill); }
    return hmul(d, hdiv(v, ill));
}

fn adapt3(v: vec4<f32>, mul_first: bool) -> vec4<f32> {
    return vec4<f32>(
        adapt_lane(v.x, 0u, mul_first),
        adapt_lane(v.y, 1u, mul_first),
        adapt_lane(v.z, 2u, mul_first),
        v.w,
    );
}

fn floor4(v: vec4<f32>) -> vec4<f32> {
    let f = params.floorv;
    return vec4<f32>(max(v.x, f), max(v.y, f), max(v.z, f), max(v.w, f));
}

fn clip0(v: vec4<f32>) -> vec4<f32> {
    if (params.clip == 0u) { return v; }
    return vec4<f32>(max(v.x, 0.0), max(v.y, 0.0), max(v.z, 0.0), max(v.w, 0.0));
}

fn dot3(a0: f32, a1: f32, a2: f32, b0: f32, b1: f32, b2: f32) -> f32 {
    let p0 = hmul(a0, b0);
    let p1 = hmul(a1, b1);
    let p2 = hmul(a2, b2);
    return hadd(hadd(p2, p0), p1);
}

fn gamut_of(x: f32, y: f32, z: f32, use_pow: bool) -> vec3<f32> {
    let sum = hadd(hadd(x, y), z);
    var cx: f32;
    var cy: f32;
    if (sum > 0.0) {
        cx = hdiv(x, sum);
        cy = hdiv(y, sum);
    } else {
        cx = params.xy0;
        cy = params.xy1;
    }
    let cz = y;
    let den_uv = hadd(hadd(hmul(-2.0, cx), hmul(12.0, cy)), 3.0);
    let u = hdiv(hmul(4.0, cx), den_uv);
    let v = hdiv(hmul(9.0, cy), den_uv);
    let du = hsub(params.uv0, u);
    let dv = hsub(params.uv1, v);
    let big = hmul(hadd(hmul(du, du), hmul(dv, dv)), cz);
    let compression = params.gamut;
    var corr = 0.0;
    if (compression == 0.0) {
        corr = 0.0;
    } else if (compression == 1.0) {
        corr = big;
    } else if (use_pow) {
        corr = pow_ucrt(big, compression);
    } else {
        corr = pow(big, compression);
    }
    let tmp_u = hadd(hmul(corr, du), u);
    let tmp_v = hadd(hmul(corr, dv), v);
    var ou: f32;
    var ov: f32;
    if (u > params.uv0) { ou = max(tmp_u, params.uv0); } else { ou = min(tmp_u, params.uv0); }
    if (v > params.uv1) { ov = max(tmp_v, params.uv1); } else { ov = min(tmp_v, params.uv1); }
    let den_xy = hsub(hadd(hmul(6.0, ou), 12.0), hmul(16.0, ov));
    var ox = hdiv(hmul(9.0, ou), den_xy);
    var oy = hdiv(hmul(4.0, ov), den_xy);
    let oz = cz;
    if (params.clip != 0u) {
        ox = max(ox, 0.0);
        oy = max(oy, 0.0);
    }
    oy = max(oy, params.norm_min);
    let scale = hadd(ox, oy);
    if (scale >= 1.0) {
        ox = hdiv(ox, scale);
        oy = hdiv(oy, scale);
    }
    if (oy == 0.0) { return vec3<f32>(0.0, 0.0, 0.0); }
    let xx = hdiv(hmul(ox, oz), oy);
    let zz = hdiv(hmul(hsub(1.0, hadd(ox, oy)), oz), oy);
    return vec3<f32>(xx, oz, zz);
}

fn luma_of(v: vec4<f32>) -> vec4<f32> {
    let r2 = hmul(v.x, v.x);
    let g2 = hmul(v.y, v.y);
    let b2 = hmul(v.z, v.z);
    var norm = max(hsqrt(hadd(hadd(b2, g2), r2)), params.norm_min);
    let avg = max(hmul(hadd(hadd(v.y, v.z), v.x), params.one_third), params.norm_min);
    if (!(norm > 0.0) || !(avg > 0.0)) { return v; }
    let mix = dot3(v.x, v.y, v.z, params.lit0, params.lit1, params.lit2);
    var o0: f32;
    var o1: f32;
    var o2: f32;
    if (params.version == 2u) {
        let scale = hdiv(params.sqrt3, norm);
        o0 = hmul(v.x, scale);
        o1 = hmul(v.y, scale);
        o2 = hmul(v.z, scale);
        norm = hmul(norm, params.inv_sqrt3);
    } else {
        let inv = hdiv(1.0, norm);
        o0 = hmul(v.x, inv);
        o1 = hmul(v.y, inv);
        o2 = hmul(v.z, inv);
    }
    var coeff: f32;
    if (params.version == 0u) {
        let d0 = hsub(1.0, o0);
        let d1 = hsub(1.0, o1);
        let d2 = hsub(1.0, o2);
        coeff = hadd(hadd(hmul(hmul(d0, d0), sat(0u)), hmul(hmul(d1, d1), sat(1u))), hmul(hmul(d2, d2), sat(2u)));
    } else {
        coeff = hmul(dot3(o0, o1, o2, params.sat0, params.sat1, params.sat2), params.one_third);
    }
    let m0 = select(0.0, o0, o0 < 0.0);
    let m1 = select(0.0, o1, o1 < 0.0);
    let m2 = select(0.0, o2, o2 < 0.0);
    o0 = max(hadd(hmul(hsub(1.0, o0), coeff), o0), m0);
    o1 = max(hadd(hmul(hsub(1.0, o1), coeff), o1), m1);
    o2 = max(hadd(hmul(hsub(1.0, o2), coeff), o2), m2);
    if (params.version == 2u) {
        let rr = hmul(o0, o0);
        let gg = hmul(o1, o1);
        let bb = hmul(o2, o2);
        let euc = max(hsqrt(hadd(bb, hadd(gg, rr))), params.norm_min);
        norm = hdiv(hmul(norm, params.sqrt3), euc);
    }
    norm = hmul(norm, max(hadd(1.0, hdiv(mix, avg)), 0.0));
    return vec4<f32>(hmul(o0, norm), hmul(o1, norm), hmul(o2, norm), v.w);
}

fn shade(px: vec4<f32>, use_pow: bool) -> vec4<f32> {
    let orig_a = px.w;
    var v = floor4(px);
    let kind = params.kind;
    if (kind == 0u) {
        v = adapt3(apply4(1u, v, false), false);
    } else if (kind == 1u) {
        v = adapt3(apply4(1u, v, false), true);
    } else if (kind == 3u) {
        v = adapt3(apply4(0u, v, false), true);
    }
    v = clip0(apply4(2u, v, false));
    let g = gamut_of(v.x, v.y, v.z, use_pow);
    var basis = vec4<f32>(g.x, g.y, g.z, v.w);
    if (kind == 0u || kind == 1u) {
        basis = apply4(4u, basis, false);
        basis.w = v.w;
    } else if (kind == 4u) {
        basis = apply4(3u, basis, false);
    }
    basis = clip0(basis);
    var mixed = clip0(luma_of(basis));
    var out: vec4<f32>;
    if (params.grey != 0u) {
        let gmix = max(dot3(mixed.x, mixed.y, mixed.z, params.gry0, params.gry1, params.gry2), 0.0);
        out = vec4<f32>(gmix, gmix, gmix, mixed.w);
    } else {
        var xyz = mixed;
        if (kind == 0u || kind == 1u) {
            xyz = apply4(5u, mixed, false);
            xyz.w = mixed.w;
        } else if (kind == 4u) {
            xyz = apply4(0u, mixed, false);
        }
        xyz = clip0(xyz);
        out = apply4(3u, xyz, true);
        out = clip0(out);
    }
    out.w = orig_a;
    return out;
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let base = (gid.y * params.stride + gid.x) * 4u;
    let px = vec4<f32>(src[base], src[base + 1u], src[base + 2u], src[base + 3u]);
    let out = shade(px, false);
    dst[base] = out.x;
    dst[base + 1u] = out.y;
    dst[base + 2u] = out.z;
    dst[base + 3u] = out.w;
}

@compute @workgroup_size(16, 16, 1)
fn cs_precise(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let base = (gid.y * params.stride + gid.x) * 4u;
    let px = vec4<f32>(src[base], src[base + 1u], src[base + 2u], src[base + 3u]);
    let out = shade(px, true);
    dst[base] = out.x;
    dst[base + 1u] = out.y;
    dst[base + 2u] = out.z;
    dst[base + 3u] = out.w;
}
