const native_rounding = false;

fn ucs_div(a: f32, b: f32) -> f32 {
    let q = a / b;
    if (!native_rounding) { return q; }
    // Recover the quotient error with a fused residual. Plain Vulkan division
    // loses low bits before the cancellations in the UCS matrix.
    let inv = 1.0 / b;
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return fma(fma(-q, b, a), inv, q);
    }
    return q;
}

fn ucs_soft_floor(j: f32, floor_by_lightness: vec4<f32>) -> f32 {
    if (j < 1.0e-8) { return 0.0; }
    if (j <= 0.25) { return floor_by_lightness.x; }
    if (j <= 0.5) { return floor_by_lightness.y; }
    if (j <= 1.0) { return floor_by_lightness.z; }
    if (j <= 2.0) { return floor_by_lightness.w; }
    return 0.0;
}
