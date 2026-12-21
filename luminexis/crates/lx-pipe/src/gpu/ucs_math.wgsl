// Vulkan darktable UCS math. Round at the CPU libm call boundaries.
// The UCS lightness round trip magnifies the error from the native f32 pow
// instruction. Reduce the normal significand before evaluating ln and exp.
// Seed with the native reciprocal and refine against the f64 denominator.
fn ucs_div_normal64(numerator: f64, denominator: f64) -> f64 {
    let inv = f64(1.0 / f32(denominator));
    let q = numerator * inv;
    return fma(fma(-q, denominator, numerator), inv, q);
}

fn ucs_pow(x: f32, y: f32) -> f32 {
    if (y == 1.0) { return x; }
    if (y == 0.0 || x == 1.0) { return 1.0; }
    if (x == 0.0 && y > 0.0) { return 0.0; }
    let raw = bitcast<u32>(x);
    let field = (raw >> 23u) & 255u;
    if (x <= 0.0 || field == 0u || field == 255u) { return pow(x, y); }
    var e = i32(field) - 127;
    var m = f64(bitcast<f32>((raw & 0x007fffffu) | 0x3f800000u));
    if (m > f64(1.4142135623730951)) {
        m *= 0.5;
        e += 1;
    }
    let z = ucs_div_normal64(m - 1.0, m + 1.0);
    let z2 = z * z;
    // |z| <= 0.172. High-order terms can round in f32 before their
    // contribution is scaled down by the remaining powers of z.
    let t = f32(z2);
    var tail = fma(1.0 / 17.0, t, 1.0 / 15.0);
    tail = fma(tail, t, 1.0 / 13.0);
    tail = fma(tail, t, 1.0 / 11.0);
    var logp = fma(f64(tail), z2, f64(1.0 / 9.0));
    logp = fma(logp, z2, f64(1.0 / 7.0));
    logp = fma(logp, z2, f64(1.0 / 5.0));
    logp = fma(logp, z2, f64(1.0 / 3.0));
    let logx = fma(f64(e), f64(0.6931471805599453), 2.0 * z * fma(logp, z2, f64(1.0)));
    let p = f64(y) * logx;
    let n = round(p * f64(1.4426950408889634));
    if (n < -150.0 || n > 128.0) { return pow(x, y); }
    return ucs_exp_reduced(p, n);
}

fn ucs_exp(x: f32) -> f32 {
    let p = f64(x);
    let n = round(p * f64(1.4426950408889634));
    if (!(n >= -150.0 && n <= 128.0)) { return exp(x); }
    return ucs_exp_reduced(p, n);
}

fn ucs_exp_reduced(p: f64, n: f64) -> f32 {
    let r = fma(-n, f64(0.6931471805599453), p);
    // |r| <= ln(2)/2. Terms from degree 6 onward may use f32
    // coefficients and arithmetic because their roundoff is scaled by r^6.
    let t = f32(r);
    var tail = fma(1.0 / 3628800.0, t, 1.0 / 362880.0);
    tail = fma(tail, t, 1.0 / 40320.0);
    tail = fma(tail, t, 1.0 / 5040.0);
    tail = fma(tail, t, 1.0 / 720.0);
    var expp = fma(f64(tail), r, f64(1.0 / 120.0));
    expp = fma(expp, r, f64(1.0 / 24.0));
    expp = fma(expp, r, f64(1.0 / 6.0));
    expp = fma(expp, r, f64(0.5));
    expp = fma(expp, r, f64(1.0));
    expp = fma(expp, r, f64(1.0));
    let exponent = i32(n);
    if (exponent >= -126 && exponent <= 127) {
        let scale = f64(bitcast<f32>(u32(127 + exponent) << 23u));
        return f32(expp * scale);
    }
    let half = exponent / 2;
    let a = f64(bitcast<f32>(u32(127 + half) << 23u));
    let b = f64(bitcast<f32>(u32(127 + exponent - half) << 23u));
    return f32((expp * a) * b);
}

fn ucs_atan2(y: f32, x: f32) -> f32 {
    let ax = abs(f64(x));
    let ay = abs(f64(y));
    if (max(ax, ay) == 0.0) { return atan2(y, x); }
    let large = max(ax, ay);
    // UCS UV is normally in the f32 reciprocal range. Keep subnormal and
    // exceptional inputs on the full division path.
    var r = 0.0lf;
    if (large >= f64(1.17549435e-38) && large <= f64(8.507059e37)) {
        r = ucs_div_normal64(min(ax, ay), large);
    } else {
        r = min(ax, ay) / large;
    }
    var offset = f64(0.0);
    if (r > f64(0.41421356237309505)) {
        r = ucs_div_normal64(r - 1.0, r + 1.0);
        offset = f64(0.7853981633974483);
    }
    let t = -r * r;
    let tf = f32(t);
    var tail = fma(1.0 / 27.0, tf, 1.0 / 25.0);
    tail = fma(tail, tf, 1.0 / 23.0);
    tail = fma(tail, tf, 1.0 / 21.0);
    tail = fma(tail, tf, 1.0 / 19.0);
    tail = fma(tail, tf, 1.0 / 17.0);
    tail = fma(tail, tf, 1.0 / 15.0);
    tail = fma(tail, tf, 1.0 / 13.0);
    var p = fma(f64(tail), t, f64(1.0 / 11.0));
    p = fma(p, t, f64(1.0 / 9.0));
    p = fma(p, t, f64(1.0 / 7.0));
    p = fma(p, t, f64(1.0 / 5.0));
    p = fma(p, t, f64(1.0 / 3.0));
    p = fma(p, t, f64(1.0));
    var h = fma(r, p, offset);
    if (ay > ax) { h = f64(1.5707963267948966) - h; }
    if (x < 0.0) { h = f64(3.141592653589793) - h; }
    return select(f32(h), -f32(h), (bitcast<u32>(y) >> 31u) != 0u);
}

// Reduce to [-pi/4, pi/4] once for both output coordinates.
fn ucs_direction(h: f32) -> vec2<f32> {
    let x = f64(h);
    let q = round(x * f64(0.63661977236758134));
    let r = fma(-q, f64(1.5707963267948966), x);
    let t = -r * r;
    let tf = f32(t);
    var sin_tail = fma(1.0 / 6227020800.0, tf, 1.0 / 39916800.0);
    sin_tail = fma(sin_tail, tf, 1.0 / 362880.0);
    sin_tail = fma(sin_tail, tf, 1.0 / 5040.0);
    var s = fma(f64(sin_tail), t, f64(1.0 / 120.0));
    s = fma(s, t, f64(1.0 / 6.0));
    s = fma(s, t, f64(1.0)) * r;
    var cos_tail = fma(1.0 / 479001600.0, tf, 1.0 / 3628800.0);
    cos_tail = fma(cos_tail, tf, 1.0 / 40320.0);
    var c = fma(f64(cos_tail), t, f64(1.0 / 720.0));
    c = fma(c, t, f64(1.0 / 24.0));
    c = fma(c, t, f64(0.5));
    c = fma(c, t, f64(1.0));
    switch (i32(q) & 3) {
        case 0: { return vec2<f32>(f32(c), f32(s)); }
        case 1: { return vec2<f32>(-f32(s), f32(c)); }
        case 2: { return vec2<f32>(-f32(c), -f32(s)); }
        default: { return vec2<f32>(f32(s), -f32(c)); }
    }
}

fn ucs_hypot(x: f32, y: f32) -> f32 {
    let a = f64(x);
    let b = f64(y);
    return f32(sqrt(a * a + b * b));
}

fn ucs_sqrt(x: f32) -> f32 { return f32(sqrt(f64(x))); }
