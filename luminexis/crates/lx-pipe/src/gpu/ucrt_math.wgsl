fn hadd(a: f32, b: f32) -> f32 { return f32(f64(a) + f64(b)); }
fn hsub(a: f32, b: f32) -> f32 { return f32(f64(a) - f64(b)); }
fn hmul(a: f32, b: f32) -> f32 { return f32(f64(a) * f64(b)); }
fn hdiv(a: f32, b: f32) -> f32 { return f32(f64(a) / f64(b)); }

// The shipped highlights module imports cbrtf from UCRT. Its scalar
// rational approximation differs from a correctly rounded cube root.
// UCRT 10.0.26100.10248: cbrtf RVA 0x54ed0, constants at RVA 0x1029e0.
fn cbrt_ucrt(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let sign = bits & 0x80000000u;
    var fraction = bits & 0x007fffffu;
    var exponent = i32((bits >> 23u) & 255u) - 126;
    if exponent == 129 || (exponent == -126 && fraction == 0u) { return x; }
    if exponent == -126 {
        let top = firstLeadingBit(fraction);
        fraction = (fraction << (23u - top)) & 0x007fffffu;
        exponent = i32(top) - 148;
    }
    let shift = (3 - exponent % 3) % 3;
    let mantissa = bitcast<f32>(fraction | (u32(126 - shift) << 23u));
    let a = hadd(hmul(mantissa, bitcast<f32>(0x3e79a416u)), bitcast<f32>(0x3f754413u));
    let b = hadd(hmul(a, mantissa), bitcast<f32>(0x3da1a0cfu));
    let estimate = hdiv(b, hadd(mantissa, bitcast<f32>(0x3e8f2a5au)));
    let divisor = hadd(hmul(estimate, estimate), hdiv(hmul(0.5, mantissa), estimate));
    let root = hmul(hadd(estimate, hdiv(hmul(1.5, mantissa), divisor)), 0.5);
    let result = bitcast<u32>(root);
    let scaled_exponent = i32(result >> 23u) + (exponent + shift) / 3;
    return bitcast<f32>(sign | (result & 0x007fffffu) | (u32(scaled_exponent) << 23u));
}

