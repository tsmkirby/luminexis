// Device fallback. Metadata geometry and gains come from the host, so only
// manual vignette uses this radius calculation.
fn lens_hypot(v: vec2<f32>) -> f32 {
    return sqrt(v.x * v.x + v.y * v.y);
}

fn metadata_gain(pixel: vec4<f32>, value: f32) -> vec4<f32> {
    return pixel * (1.0f / max(0.0001f, value));
}
