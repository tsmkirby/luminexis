// DX12 UCS math matching the Vulkan f64 series, evaluated in software binary64.

fn ucs_div_normal64(numerator: vec2<u32>, denominator: vec2<u32>) -> vec2<u32> {
    let inv = sf64_from_f32(1.0 / sf64_to_f32(denominator));
    let q = sf64_mul(numerator, inv);
    let resid = sf64_add(sf64_mul(sf64_neg(q), denominator), numerator);
    return sf64_add(sf64_mul(resid, inv), q);
}

fn ucs_pow(x: f32, y: f32) -> f32 {
    if (y == 1.0) { return x; }
    if (y == 0.0 || x == 1.0) { return 1.0; }
    if (x == 0.0 && y > 0.0) { return 0.0; }
    let raw = bitcast<u32>(x);
    let field = (raw >> 23u) & 255u;
    if (x <= 0.0 || field == 0u || field == 255u) { return pow(x, y); }
    var e = i32(field) - 127;
    var m = sf64_from_f32(bitcast<f32>((raw & 0x007fffffu) | 0x3f800000u));
    if (sf64_to_f32(m) > 1.4142135623730951) {
        m = sf64_mul(m, vec2<u32>(0x00000000u, 0x3fe00000u));
        e += 1;
    }
    let z = ucs_div_normal64(sf64_sub(m, vec2<u32>(0x00000000u, 0x3ff00000u)), sf64_add(m, vec2<u32>(0x00000000u, 0x3ff00000u)));
    let z2 = sf64_mul(z, z);
    let t = sf64_to_f32(z2);
    var tail = fma(1.0 / 17.0, t, 1.0 / 15.0);
    tail = fma(tail, t, 1.0 / 13.0);
    tail = fma(tail, t, 1.0 / 11.0);
    var logp = sf64_add(sf64_mul(z2, sf64_from_f32(tail)), vec2<u32>(0x1c71c71cu, 0x3fbc71c7u));
    logp = sf64_add(sf64_mul(logp, z2), vec2<u32>(0x92492492u, 0x3fc24924u));
    logp = sf64_add(sf64_mul(logp, z2), vec2<u32>(0x9999999au, 0x3fc99999u));
    logp = sf64_add(sf64_mul(logp, z2), vec2<u32>(0x55555555u, 0x3fd55555u));
    let logx = sf64_add(
        sf64_mul(sf64_from_i32(e), vec2<u32>(0xfefa39efu, 0x3fe62e42u)),
        sf64_mul(vec2<u32>(0x00000000u, 0x40000000u), sf64_mul(z, sf64_add(sf64_mul(logp, z2), vec2<u32>(0x00000000u, 0x3ff00000u)))),
    );
    let p = sf64_mul(sf64_from_f32(y), logx);
    let n = sf64_to_f32(sf64_round_even(sf64_mul(p, vec2<u32>(0x652b82feu, 0x3ff71547u))));
    if (n < -150.0 || n > 128.0) { return pow(x, y); }
    return ucs_exp_reduced(p, n);
}

fn ucs_exp(x: f32) -> f32 {
    let p = sf64_from_f32(x);
    let n = sf64_to_f32(sf64_round_even(sf64_mul(p, vec2<u32>(0x652b82feu, 0x3ff71547u))));
    if (!(n >= -150.0 && n <= 128.0)) { return exp(x); }
    return ucs_exp_reduced(p, n);
}

fn ucs_exp_reduced(p: vec2<u32>, n: f32) -> f32 {
    let r = sf64_add(p, sf64_mul(sf64_neg(sf64_from_f32(n)), vec2<u32>(0xfefa39efu, 0x3fe62e42u)));
    let t = sf64_to_f32(r);
    var tail = fma(1.0 / 3628800.0, t, 1.0 / 362880.0);
    tail = fma(tail, t, 1.0 / 40320.0);
    tail = fma(tail, t, 1.0 / 5040.0);
    tail = fma(tail, t, 1.0 / 720.0);
    var expp = sf64_add(sf64_mul(r, sf64_from_f32(tail)), vec2<u32>(0x11111111u, 0x3f811111u));
    expp = sf64_add(sf64_mul(expp, r), vec2<u32>(0x55555555u, 0x3fa55555u));
    expp = sf64_add(sf64_mul(expp, r), vec2<u32>(0x55555555u, 0x3fc55555u));
    expp = sf64_add(sf64_mul(expp, r), vec2<u32>(0x00000000u, 0x3fe00000u));
    expp = sf64_add(sf64_mul(expp, r), vec2<u32>(0x00000000u, 0x3ff00000u));
    expp = sf64_add(sf64_mul(expp, r), vec2<u32>(0x00000000u, 0x3ff00000u));
    let exponent = i32(n);
    if (exponent >= -126 && exponent <= 127) {
        let scale = sf64_from_f32(bitcast<f32>(u32(127 + exponent) << 23u));
        return sf64_to_f32(sf64_mul(expp, scale));
    }
    let half = exponent / 2;
    let a = sf64_from_f32(bitcast<f32>(u32(127 + half) << 23u));
    let b = sf64_from_f32(bitcast<f32>(u32(127 + exponent - half) << 23u));
    return sf64_to_f32(sf64_mul(sf64_mul(expp, a), b));
}

fn ucs_atan2(y: f32, x: f32) -> f32 {
    let ax = abs(x);
    let ay = abs(y);
    if (max(ax, ay) == 0.0) { return atan2(y, x); }
    let large = max(ax, ay);
    var r = sf64_zero(0u);
    if (large >= 1.17549435e-38 && large <= 8.507059e37) {
        r = ucs_div_normal64(sf64_from_f32(min(ax, ay)), sf64_from_f32(large));
    } else {
        r = sf64_from_f32(min(ax, ay) / large);
    }
    var offset = sf64_zero(0u);
    if (sf64_to_f32(r) > 0.41421356237309505) {
        r = ucs_div_normal64(sf64_sub(r, vec2<u32>(0x00000000u, 0x3ff00000u)), sf64_add(r, vec2<u32>(0x00000000u, 0x3ff00000u)));
        offset = vec2<u32>(0x54442d18u, 0x3fe921fbu);
    }
    let t = sf64_neg(sf64_mul(r, r));
    let tf = sf64_to_f32(t);
    var tail = fma(1.0 / 27.0, tf, 1.0 / 25.0);
    tail = fma(tail, tf, 1.0 / 23.0);
    tail = fma(tail, tf, 1.0 / 21.0);
    tail = fma(tail, tf, 1.0 / 19.0);
    tail = fma(tail, tf, 1.0 / 17.0);
    tail = fma(tail, tf, 1.0 / 15.0);
    tail = fma(tail, tf, 1.0 / 13.0);
    var p = sf64_add(sf64_mul(t, sf64_from_f32(tail)), vec2<u32>(0x745d1746u, 0x3fb745d1u));
    p = sf64_add(sf64_mul(p, t), vec2<u32>(0x1c71c71cu, 0x3fbc71c7u));
    p = sf64_add(sf64_mul(p, t), vec2<u32>(0x92492492u, 0x3fc24924u));
    p = sf64_add(sf64_mul(p, t), vec2<u32>(0x9999999au, 0x3fc99999u));
    p = sf64_add(sf64_mul(p, t), vec2<u32>(0x55555555u, 0x3fd55555u));
    p = sf64_add(sf64_mul(p, t), vec2<u32>(0x00000000u, 0x3ff00000u));
    var h = sf64_add(sf64_mul(r, p), offset);
    if (ay > ax) { h = sf64_sub(vec2<u32>(0x54442d18u, 0x3ff921fbu), h); }
    if (x < 0.0) { h = sf64_sub(vec2<u32>(0x54442d18u, 0x400921fbu), h); }
    let out = sf64_to_f32(h);
    return select(out, -out, (bitcast<u32>(y) >> 31u) != 0u);
}

fn ucs_direction(h: f32) -> vec2<f32> {
    let x = sf64_from_f32(h);
    let q = sf64_to_f32(sf64_round_even(sf64_mul(x, vec2<u32>(0x6dc9c883u, 0x3fe45f30u))));
    let r = sf64_add(x, sf64_mul(sf64_neg(sf64_from_f32(q)), vec2<u32>(0x54442d18u, 0x3ff921fbu)));
    let t = sf64_neg(sf64_mul(r, r));
    let tf = sf64_to_f32(t);
    var sin_tail = fma(1.0 / 6227020800.0, tf, 1.0 / 39916800.0);
    sin_tail = fma(sin_tail, tf, 1.0 / 362880.0);
    sin_tail = fma(sin_tail, tf, 1.0 / 5040.0);
    var s = sf64_add(sf64_mul(t, sf64_from_f32(sin_tail)), vec2<u32>(0x11111111u, 0x3f811111u));
    s = sf64_add(sf64_mul(s, t), vec2<u32>(0x55555555u, 0x3fc55555u));
    s = sf64_mul(sf64_add(sf64_mul(s, t), vec2<u32>(0x00000000u, 0x3ff00000u)), r);
    var c = sf64_add(sf64_mul(t, sf64_from_f32(fma(1.0 / 479001600.0, tf, 1.0 / 3628800.0))), vec2<u32>(0x1a01a01au, 0x3efa01a0u));
    c = sf64_add(sf64_mul(c, t), vec2<u32>(0x16c16c17u, 0x3f56c16cu));
    c = sf64_add(sf64_mul(c, t), vec2<u32>(0x55555555u, 0x3fa55555u));
    c = sf64_add(sf64_mul(c, t), vec2<u32>(0x00000000u, 0x3fe00000u));
    c = sf64_add(sf64_mul(c, t), vec2<u32>(0x00000000u, 0x3ff00000u));
    switch (i32(q) & 3) {
        case 0: { return vec2<f32>(sf64_to_f32(c), sf64_to_f32(s)); }
        case 1: { return vec2<f32>(-sf64_to_f32(s), sf64_to_f32(c)); }
        case 2: { return vec2<f32>(-sf64_to_f32(c), -sf64_to_f32(s)); }
        default: { return vec2<f32>(sf64_to_f32(s), -sf64_to_f32(c)); }
    }
}

fn ucs_hypot(x: f32, y: f32) -> f32 {
    let a = sf64_from_f32(x);
    let b = sf64_from_f32(y);
    return sf64_to_f32(sf64_sqrt(sf64_add(sf64_mul(a, a), sf64_mul(b, b))));
}

fn ucs_sqrt(x: f32) -> f32 { return sf64_to_f32(sf64_sqrt(sf64_from_f32(x))); }
