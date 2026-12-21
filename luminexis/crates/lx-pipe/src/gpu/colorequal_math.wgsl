// Vulkan Color Equalizer math. Round at the CPU libm call boundaries.
// The UCS lightness round trip magnifies the error from the native f32 pow
// instruction. Reduce the normal significand before evaluating ln and exp.
fn ce_pow(x: f32, y: f32) -> f32 {
    let raw = bitcast<u32>(x);
    let field = (raw >> 23u) & 255u;
    if (x <= 0.0 || field == 0u || field == 255u) { return pow(x, y); }
    var e = i32(field) - 127;
    var m = f64(bitcast<f32>((raw & 0x007fffffu) | 0x3f800000u));
    if (m > f64(1.4142135623730951)) {
        m *= 0.5;
        e += 1;
    }
    let z = (m - 1.0) / (m + 1.0);
    let z2 = z * z;
    var logp = f64(1.0 / 21.0);
    logp = fma(logp, z2, f64(1.0 / 19.0));
    logp = fma(logp, z2, f64(1.0 / 17.0));
    logp = fma(logp, z2, f64(1.0 / 15.0));
    logp = fma(logp, z2, f64(1.0 / 13.0));
    logp = fma(logp, z2, f64(1.0 / 11.0));
    logp = fma(logp, z2, f64(1.0 / 9.0));
    logp = fma(logp, z2, f64(1.0 / 7.0));
    logp = fma(logp, z2, f64(1.0 / 5.0));
    logp = fma(logp, z2, f64(1.0 / 3.0));
    let logx = fma(f64(e), f64(0.6931471805599453), 2.0 * z * fma(logp, z2, f64(1.0)));
    let p = f64(y) * logx;
    let n = round(p * f64(1.4426950408889634));
    if (n < -150.0 || n > 128.0) { return pow(x, y); }
    let r = fma(-n, f64(0.6931471805599453), p);
    var expp = f64(1.0 / 39916800.0);
    expp = fma(expp, r, f64(1.0 / 3628800.0));
    expp = fma(expp, r, f64(1.0 / 362880.0));
    expp = fma(expp, r, f64(1.0 / 40320.0));
    expp = fma(expp, r, f64(1.0 / 5040.0));
    expp = fma(expp, r, f64(1.0 / 720.0));
    expp = fma(expp, r, f64(1.0 / 120.0));
    expp = fma(expp, r, f64(1.0 / 24.0));
    expp = fma(expp, r, f64(1.0 / 6.0));
    expp = fma(expp, r, f64(0.5));
    expp = fma(expp, r, f64(1.0));
    expp = fma(expp, r, f64(1.0));
    let exponent = i32(n);
    let half = exponent / 2;
    let a = f64(bitcast<f32>(u32(127 + half) << 23u));
    let b = f64(bitcast<f32>(u32(127 + exponent - half) << 23u));
    return f32((expp * a) * b);
}

fn ce_atan2(y: f32, x: f32) -> f32 {
    let ax = abs(f64(x));
    let ay = abs(f64(y));
    if (max(ax, ay) == 0.0) { return atan2(y, x); }
    var r = min(ax, ay) / max(ax, ay);
    var offset = f64(0.0);
    if (r > f64(0.41421356237309505)) {
        r = (r - 1.0) / (r + 1.0);
        offset = f64(0.7853981633974483);
    }
    let t = -r * r;
    var p = f64(1.0 / 27.0);
    p = fma(p, t, f64(1.0 / 25.0));
    p = fma(p, t, f64(1.0 / 23.0));
    p = fma(p, t, f64(1.0 / 21.0));
    p = fma(p, t, f64(1.0 / 19.0));
    p = fma(p, t, f64(1.0 / 17.0));
    p = fma(p, t, f64(1.0 / 15.0));
    p = fma(p, t, f64(1.0 / 13.0));
    p = fma(p, t, f64(1.0 / 11.0));
    p = fma(p, t, f64(1.0 / 9.0));
    p = fma(p, t, f64(1.0 / 7.0));
    p = fma(p, t, f64(1.0 / 5.0));
    p = fma(p, t, f64(1.0 / 3.0));
    p = fma(p, t, f64(1.0 / 1.0));
    var h = fma(r, p, offset);
    if (ay > ax) { h = f64(1.5707963267948966) - h; }
    if (x < 0.0) { h = f64(3.141592653589793) - h; }
    return select(f32(h), -f32(h), (bitcast<u32>(y) >> 31u) != 0u);
}

// Reduce to [-pi/4, pi/4] once for both output coordinates.
fn ce_direction(h: f32) -> vec2<f32> {
    let x = f64(h);
    let q = round(x * f64(0.63661977236758134));
    let r = fma(-q, f64(1.5707963267948966), x);
    let t = -r * r;
    var s = f64(1.0 / 6227020800.0);
    s = fma(s, t, f64(1.0 / 39916800.0));
    s = fma(s, t, f64(1.0 / 362880.0));
    s = fma(s, t, f64(1.0 / 5040.0));
    s = fma(s, t, f64(1.0 / 120.0));
    s = fma(s, t, f64(1.0 / 6.0));
    s = fma(s, t, f64(1.0)) * r;
    var c = f64(1.0 / 479001600.0);
    c = fma(c, t, f64(1.0 / 3628800.0));
    c = fma(c, t, f64(1.0 / 40320.0));
    c = fma(c, t, f64(1.0 / 720.0));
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

fn ce_hypot(x: f32, y: f32) -> f32 {
    let a = f64(x);
    let b = f64(y);
    return f32(sqrt(a * a + b * b));
}
