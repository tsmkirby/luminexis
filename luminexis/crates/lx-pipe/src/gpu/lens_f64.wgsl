// Double intermediate arithmetic for metadata radii and the vignette gain.
fn lens_hypot(v: vec2<f32>) -> f32 {
    let x = f64(v.x);
    let y = f64(v.y);
    return f32(sqrt(x * x + y * y));
}

fn metadata_gain(pixel: vec4<f32>, value: f32) -> vec4<f32> {
    let gain = f64(1.0) / max(f64(0.0001), f64(value));
    return vec4<f32>(vec4<f64>(pixel) * gain);
}
