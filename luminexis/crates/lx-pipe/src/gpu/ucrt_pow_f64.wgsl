// Positive-normal power matching Windows UCRT powf, evaluated in f64.
// Tables are the same range reduction used by denoiseprofile_pow.wgsl.

fn ucrt_pow(x: f32, y: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let field = (bits >> 23u) & 255u;
    if (y == 1.0) { return x; }
    if (field == 0u || field == 255u || x < 0.0 || y == 0.0) {
        return pow(x, y);
    }
    let xx = f64(x);
    let near_one = abs(xx - f64(1.0)) < f64(0.0625);
    var log_x = f64(0.0);
    if (near_one) {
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
        let r = (f64(0.5) + f64(k) * f64(0.001953125) - f) * UCRT_LOG_REC[k];
        let correction = r * fma(r, fma(r, f64(1.0) / f64(3.0), f64(0.5)), f64(1.0));
        log_x = (f64(i32(field) - 127) * f64(0.69314718055994530942) + UCRT_LOG_LN[k]) - correction;
    }
    let p = f64(y) * log_x;
    if (p < f64(-86.0) || p > f64(88.0)) {
        return pow(x, y);
    }
    let n = i32(round(p * f64(92.33248261689366)));
    let scale = f64(bitcast<f32>(u32((n >> 6) + 127) << 23u));
    let table = UCRT_EXP[u32(n & 63)];
    let step = f64(0.010830424696249145);
    if (near_one) {
        let r = p - f64(n) * step;
        let correction = r + (r * r) * (f64(0.5) + r * (f64(1.0) / f64(6.0)));
        return f32((table * correction + table) * scale);
    }
    let r = fma(-f64(n), step, p);
    let correction = r * fma(r, fma(r, f64(1.0) / f64(6.0), f64(0.5)), f64(1.0));
    return f32(fma(table, correction, table) * scale);
}

fn ucrt_exp(x: f32) -> f32 {
    if (x == 0.0) { return 1.0; }
    let p = f64(x);
    if (p < f64(-86.0) || p > f64(88.0) || x != x) {
        return exp(x);
    }
    let n = i32(round(p * f64(92.33248261689366)));
    let scale = f64(bitcast<f32>(u32((n >> 6) + 127) << 23u));
    let table = UCRT_EXP[u32(n & 63)];
    let step = f64(0.010830424696249145);
    let r = fma(-f64(n), step, p);
    let correction = r * fma(r, fma(r, f64(1.0) / f64(6.0), f64(0.5)), f64(1.0));
    return f32(fma(table, correction, table) * scale);
}
