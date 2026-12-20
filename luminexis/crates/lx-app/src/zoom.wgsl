struct Params { rect: vec4<f32>, clipping: vec4<f32> };
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0, 0.0, 1.0);
}
fn sample_pixel(p: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    var colour = textureLoad(source, clamp(p, vec2<i32>(0), size - 1), 0).rgb;
    if params.clipping.x > 0.5 {
        if max(colour.r, max(colour.g, colour.b)) >= 254. / 255. { colour = mix(colour, vec3(255., 106., 92.) / 255., 215. / 255.); }
        else if colour.r + colour.g + colour.b < 6. / 255. { colour = mix(colour, vec3(79., 140., 255.) / 255., 215. / 255.); }
    }
    return vec4<f32>(colour, 1.0);
}
@fragment fn fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (position.xy - params.rect.xy) / params.rect.zw;
    if any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) { return vec4<f32>(0.0); }
    let size = vec2<i32>(textureDimensions(source));
    let p = uv * vec2<f32>(size);
    let footprint = min(vec2<f32>(size) / params.rect.zw, vec2<f32>(64.0));
    if max(footprint.x, footprint.y) <= 1.001 { return sample_pixel(vec2<i32>(floor(p)), size); }
    // Area integration of the source pixels covered by this display pixel.
    let low = p - footprint * 0.5;
    let high = p + footprint * 0.5;
    let start = vec2<i32>(floor(low));
    let end = vec2<i32>(ceil(high));
    var sum = vec4<f32>(0.0);
    for (var y = start.y; y < end.y; y++) {
        for (var x = start.x; x < end.x; x++) {
            let cell = vec2<f32>(f32(x), f32(y));
            let weight = max(vec2<f32>(0.0), min(high, cell + 1.0) - max(low, cell));
            sum += sample_pixel(vec2<i32>(x, y), size) * weight.x * weight.y;
        }
    }
    return sum / (footprint.x * footprint.y);
}
