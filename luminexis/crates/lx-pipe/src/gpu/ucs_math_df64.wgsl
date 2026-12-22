
// DX12 UCS math matching the Vulkan f64 series, evaluated in pinned df64.

fn ucs_div_normal64(numerator: vec2<f32>, denominator: vec2<f32>) -> vec2<f32> {
    let inv = df_from(1.0 / df_to_f32(denominator));
    let q = df_mul(numerator, inv);
    let resid = df_add(df_mul(df_neg(q), denominator), numerator);
    return df_add(df_mul(resid, inv), q);
}

fn ucs_pow(x: f32, y: f32) -> f32 {
    if (y == 1.0) { return x; }
    if (y == 0.0 || x == 1.0) { return 1.0; }
    if (x == 0.0 && y > 0.0) { return 0.0; }
    let raw = bitcast<u32>(x);
    let field = (raw >> 23u) & 255u;
    if (x <= 0.0 || field == 0u || field == 255u) { return pow(x, y); }
    var e = i32(field) - 127;
    var m = df_from(bitcast<f32>((raw & 0x007fffffu) | 0x3f800000u));
    if (df_to_f32(m) > 1.4142135623730951) {
        m = df_mul(m, vec2<f32>(0.5, 0.0));
        e += 1;
    }
    let z = ucs_div_normal64(df_sub(m, vec2<f32>(1.0, 0.0)), df_add(m, vec2<f32>(1.0, 0.0)));
    let z2 = df_mul(z, z);
    let t = df_to_f32(z2);
    var tail = fma(1.0 / 17.0, t, 1.0 / 15.0);
    tail = fma(tail, t, 1.0 / 13.0);
    tail = fma(tail, t, 1.0 / 11.0);
    var logp = df_add(df_mul(z2, df_from(tail)), vec2<f32>(0.1111111119389534, -8.278422947149977e-10));
    logp = df_add(df_mul(logp, z2), vec2<f32>(0.1428571492433548, -6.38621200366174e-09));
    logp = df_add(df_mul(logp, z2), vec2<f32>(0.20000000298023224, -2.9802322831784522e-09));
    logp = df_add(df_mul(logp, z2), vec2<f32>(0.3333333432674408, -9.934107758624577e-09));
    let logx = df_add(
        df_mul(df_from_i32(e), vec2<f32>(0.6931471824645996, -1.9046542121259336e-09)),
        df_mul(vec2<f32>(2.0, 0.0), df_mul(z, df_add(df_mul(logp, z2), vec2<f32>(1.0, 0.0)))),
    );
    let p = df_mul(df_from(y), logx);
    let n = df_to_f32(df_round_even_pair(df_mul(p, vec2<f32>(1.4426950216293335, 1.925963033500011e-08))));
    if (n < -150.0 || n > 128.0) { return pow(x, y); }
    return ucs_exp_reduced(p, n);
}

fn ucs_exp(x: f32) -> f32 {
    let p = df_from(x);
    let n = df_to_f32(df_round_even_pair(df_mul(p, vec2<f32>(1.4426950216293335, 1.925963033500011e-08))));
    if (!(n >= -150.0 && n <= 128.0)) { return exp(x); }
    return ucs_exp_reduced(p, n);
}

fn ucs_exp_reduced(p: vec2<f32>, n: f32) -> f32 {
    let r = df_add(p, df_mul(df_neg(df_from(n)), vec2<f32>(0.6931471824645996, -1.9046542121259336e-09)));
    let t = df_to_f32(r);
    var tail = fma(1.0 / 3628800.0, t, 1.0 / 362880.0);
    tail = fma(tail, t, 1.0 / 40320.0);
    tail = fma(tail, t, 1.0 / 5040.0);
    tail = fma(tail, t, 1.0 / 720.0);
    var expp = df_add(df_mul(r, df_from(tail)), vec2<f32>(0.008333333767950535, -4.34617203337595e-10));
    expp = df_add(df_mul(expp, r), vec2<f32>(0.0416666679084301, -1.2417634698280722e-09));
    expp = df_add(df_mul(expp, r), vec2<f32>(0.1666666716337204, -4.967053879312289e-09));
    expp = df_add(df_mul(expp, r), vec2<f32>(0.5, 0.0));
    expp = df_add(df_mul(expp, r), vec2<f32>(1.0, 0.0));
    expp = df_add(df_mul(expp, r), vec2<f32>(1.0, 0.0));
    let exponent = i32(n);
    if (exponent >= -126 && exponent <= 127) {
        let scale = df_from(bitcast<f32>(u32(127 + exponent) << 23u));
        return df_to_f32(df_mul(expp, scale));
    }
    let half = exponent / 2;
    let a = df_from(bitcast<f32>(u32(127 + half) << 23u));
    let b = df_from(bitcast<f32>(u32(127 + exponent - half) << 23u));
    return df_to_f32(df_mul(df_mul(expp, a), b));
}

fn ucs_atan2(y: f32, x: f32) -> f32 {
    let ax = abs(x);
    let ay = abs(y);
    if (max(ax, ay) == 0.0) { return atan2(y, x); }
    let large = max(ax, ay);
    var r = df_from(0.0);
    if (large >= 1.17549435e-38 && large <= 8.507059e37) {
        r = ucs_div_normal64(df_from(min(ax, ay)), df_from(large));
    } else {
        r = df_from(min(ax, ay) / large);
    }
    var offset = df_from(0.0);
    if (df_to_f32(r) > 0.41421356237309505) {
        r = ucs_div_normal64(df_sub(r, vec2<f32>(1.0, 0.0)), df_add(r, vec2<f32>(1.0, 0.0)));
        offset = vec2<f32>(0.7853981852531433, -2.1855694143368964e-08);
    }
    let t = df_neg(df_mul(r, r));
    let tf = df_to_f32(t);
    var tail = fma(1.0 / 27.0, tf, 1.0 / 25.0);
    tail = fma(tail, tf, 1.0 / 23.0);
    tail = fma(tail, tf, 1.0 / 21.0);
    tail = fma(tail, tf, 1.0 / 19.0);
    tail = fma(tail, tf, 1.0 / 17.0);
    tail = fma(tail, tf, 1.0 / 15.0);
    tail = fma(tail, tf, 1.0 / 13.0);
    var p = df_add(df_mul(t, df_from(tail)), vec2<f32>(0.09090909361839294, -2.709302115988521e-09));
    p = df_add(df_mul(p, t), vec2<f32>(0.1111111119389534, -8.278422947149977e-10));
    p = df_add(df_mul(p, t), vec2<f32>(0.1428571492433548, -6.38621200366174e-09));
    p = df_add(df_mul(p, t), vec2<f32>(0.20000000298023224, -2.9802322831784522e-09));
    p = df_add(df_mul(p, t), vec2<f32>(0.3333333432674408, -9.934107758624577e-09));
    p = df_add(df_mul(p, t), vec2<f32>(1.0, 0.0));
    var h = df_add(df_mul(r, p), offset);
    if (ay > ax) { h = df_sub(vec2<f32>(1.5707963705062866, -4.371138828673793e-08), h); }
    if (x < 0.0) { h = df_sub(vec2<f32>(3.1415927410125732, -8.742277657347586e-08), h); }
    let out = df_to_f32(h);
    return select(out, -out, (bitcast<u32>(y) >> 31u) != 0u);
}

fn ucs_direction(h: f32) -> vec2<f32> {
    let x = df_from(h);
    let q = df_to_f32(df_round_even_pair(df_mul(x, vec2<f32>(0.6366197466850281, 2.5682552973194106e-08))));
    let r = df_add(x, df_mul(df_neg(df_from(q)), vec2<f32>(1.5707963705062866, -4.371138828673793e-08)));
    let t = df_neg(df_mul(r, r));
    let tf = df_to_f32(t);
    var sin_tail = fma(1.0 / 6227020800.0, tf, 1.0 / 39916800.0);
    sin_tail = fma(sin_tail, tf, 1.0 / 362880.0);
    sin_tail = fma(sin_tail, tf, 1.0 / 5040.0);
    var s = df_add(df_mul(t, df_from(sin_tail)), vec2<f32>(0.008333333767950535, -4.34617203337595e-10));
    s = df_add(df_mul(s, t), vec2<f32>(0.1666666716337204, -4.967053879312289e-09));
    s = df_mul(df_add(df_mul(s, t), vec2<f32>(1.0, 0.0)), r);
    var c = df_add(df_mul(t, df_from(fma(1.0 / 479001600.0, tf, 1.0 / 3628800.0))), vec2<f32>(2.4801587642286904e-05, -3.40699609366682e-13));
    c = df_add(df_mul(c, t), vec2<f32>(0.0013888889225199819, -3.3631094437103215e-11));
    c = df_add(df_mul(c, t), vec2<f32>(0.0416666679084301, -1.2417634698280722e-09));
    c = df_add(df_mul(c, t), vec2<f32>(0.5, 0.0));
    c = df_add(df_mul(c, t), vec2<f32>(1.0, 0.0));
    switch (i32(q) & 3) {
        case 0: { return vec2<f32>(df_to_f32(c), df_to_f32(s)); }
        case 1: { return vec2<f32>(-df_to_f32(s), df_to_f32(c)); }
        case 2: { return vec2<f32>(-df_to_f32(c), -df_to_f32(s)); }
        default: { return vec2<f32>(df_to_f32(s), -df_to_f32(c)); }
    }
}

fn ucs_hypot(x: f32, y: f32) -> f32 {
    let a = df_from(x);
    let b = df_from(y);
    return df_to_f32(df_sqrt64(df_add(df_mul(a, a), df_mul(b, b))));
}

fn ucs_sqrt(x: f32) -> f32 { return df_to_f32(df_sqrt64(df_from(x))); }
