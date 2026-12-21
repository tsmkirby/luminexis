// SPDX-License-Identifier: GPL-3.0-or-later
// Positive-normal power follows the range reduction and cubic kernels used
// by the Windows UCRT powf called by the shipped CPU denoise operator.
struct PowerTables {
    log_entries: array<vec2<f64>, 257>,
    exp_entries: array<f64, 64>,
}
@group(0) @binding(8) var<storage, read> power_tables: PowerTables;

fn denoise_pow(base: vec4<f32>, power: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(power_positive(base.r, power.r), power_positive(base.g, power.g),
                     power_positive(base.b, power.b), pow(base.a, power.a));
}

fn power_positive(x: f32, y: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let field = (bits >> 23u) & 255u;
    if y == 1.0 { return x; }
    if field == 0u || field == 255u || x < 0.0 || y == 0.0 {
        return pow(x, y);
    }
    let xx = f64(x);
    let near_one = abs(xx - f64(1.0)) < f64(0.0625);
    var log_x = f64(0.0);
    if near_one {
        let delta = xx - f64(1.0);
        let t = delta / (delta + f64(2.0));
        let u = f64(2.0) * t;
        let u2 = u * u;
        let u3 = u * u2;
        let u7 = (u2 * u2) * u3;
        let a = (f64(0.08333333333333179) + f64(0.012500000003771751) * u2) * u3;
        let b = (f64(0.0022321399879194482) + f64(0.0004348877777076146) * u2) * u7;
        log_x = delta + ((a + b) - delta * t);
    } else {
        let fraction = bits & 0x007fffffu;
        let k = (fraction + 0x00004000u) >> 15u;
        let f = f64(bitcast<f32>(fraction | 0x3f000000u));
        let entry = power_tables.log_entries[k];
        let r = (f64(0.5) + f64(k) * f64(0.001953125) - f) * entry.x;
        let correction = r * fma(r, fma(r, f64(1.0) / f64(3.0), f64(0.5)), f64(1.0));
        log_x = (f64(i32(field) - 127) * f64(0.69314718055994530942) + entry.y) - correction;
    }
    let p = f64(y) * log_x;
    if p < f64(-86.0) || p > f64(88.0) {
        return pow(x, y);
    }
    let n = i32(round(p * f64(92.33248261689366)));
    let scale = f64(bitcast<f32>(u32((n >> 6) + 127) << 23u));
    let table = power_tables.exp_entries[u32(n & 63)];
    let step = f64(0.010830424696249145);
    if near_one {
        let r = p - f64(n) * step;
        let correction = r + (r * r) * (f64(0.5) + r * (f64(1.0) / f64(6.0)));
        return f32((table * correction + table) * scale);
    }
    let r = fma(-f64(n), step, p);
    let correction = r * fma(r, fma(r, f64(1.0) / f64(6.0), f64(0.5)), f64(1.0));
    return f32(fma(table, correction, table) * scale);
}
