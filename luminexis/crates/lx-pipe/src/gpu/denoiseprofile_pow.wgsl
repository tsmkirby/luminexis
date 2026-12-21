// SPDX-License-Identifier: GPL-3.0-or-later
// Range-reduced log/exp for the cancellation-sensitive Y0U0V0 transform.
// The built-in f32 pow can move the stabilized luma by several ulps.
fn denoise_pow(base: vec4<f32>, power: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(power_positive(base.r, power.r), power_positive(base.g, power.g),
                     power_positive(base.b, power.b), pow(base.a, power.a));
}

fn power_positive(x: f32, y: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let field = (bits >> 23u) & 255u;
    if field == 0u || field == 255u || x < 0.0 {
        return pow(x, y);
    }
    let ln2 = f64(0.69314718055994530942);
    var m = f64(bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u));
    var e = i32(field) - 127;
    if m > f64(1.4142135623730950488) {
        m *= f64(0.5);
        e += 1;
    }
    let t = (m - f64(1.0)) / (m + f64(1.0));
    let t2 = t * t;
    var sum = f64(1.0) / f64(15.0);
    for (var n = 13; n >= 3; n -= 2) {
        sum = f64(1.0) / f64(n) + t2 * sum;
    }
    let log_x = f64(e) * ln2 + f64(2.0) * t * (f64(1.0) + t2 * sum);
    let p = f64(y) * log_x;
    if p < f64(-87.0) || p > f64(88.0) {
        return pow(x, y);
    }
    let n = i32(round(f32(p / ln2)));
    let r = p - f64(n) * ln2;
    var exp_r = f64(1.0);
    for (var k = 12; k >= 1; k--) {
        exp_r = f64(1.0) + r * exp_r / f64(k);
    }
    let scale = f64(bitcast<f32>(u32(n + 127) << 23u));
    return f32(exp_r * scale);
}
