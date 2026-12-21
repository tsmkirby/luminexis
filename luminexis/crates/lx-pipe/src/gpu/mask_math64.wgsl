// SPDX-License-Identifier: GPL-3.0-or-later

fn mask_add(a: f32, b: f32) -> f32 { return f32(f64(a) + f64(b)); }
fn mask_sub(a: f32, b: f32) -> f32 { return f32(f64(a) - f64(b)); }
fn mask_mul(a: f32, b: f32) -> f32 { return f32(f64(a) * f64(b)); }
fn mask_div(a: f32, b: f32) -> f32 { return f32(f64(a) / f64(b)); }

fn mask_pow(base: f32, power: f32) -> f32 {
    if base == 0.0 {
        return 0.0;
    }
    let ln2 = f64(0.69314718055994530942);
    let raw = bitcast<u32>(base);
    var e = i32(raw >> 23u) - 127;
    var x = f64(bitcast<f32>((raw & 0x007fffffu) | 0x3f800000u));
    if e == -127 {
        let mantissa = raw & 0x007fffffu;
        let shift = countLeadingZeros(mantissa) - 8u;
        x = f64(bitcast<f32>(((mantissa << shift) & 0x007fffffu) | 0x3f800000u));
        e = -126 - i32(shift);
    }
    if x > f64(1.4142135623730950488) {
        x *= 0.5;
        e += 1;
    }
    let ratio = (x - 1.0) / (x + 1.0);
    let squared = ratio * ratio;
    var term = ratio;
    var sum = ratio;
    for (var n = 3u; n <= 25u; n += 2u) {
        term *= squared;
        sum += term / f64(n);
    }
    let log_result = f64(power) * ((sum * 2.0) + f64(e) * ln2);
    let scale = round(log_result / ln2);
    if scale > 128.0 { return bitcast<f32>(0x7f800000u); }
    if scale < -150.0 { return 0.0; }
    let t = log_result - scale * ln2;
    var series = f64(1.0);
    term = f64(1.0);
    for (var k = 1u; k <= 15u; k += 1u) {
        term *= t / f64(k);
        series += term;
    }
    let exponent = i32(scale);
    let half = exponent / 2;
    let a = f64(bitcast<f32>(u32(127 + half) << 23u));
    let b = f64(bitcast<f32>(u32(127 + exponent - half) << 23u));
    return f32((series * a) * b);
}
