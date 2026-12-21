@group(0) @binding(0) var photo: texture_2d<f32>;
@group(0) @binding(1) var<uniform> lens: array<vec4<f32>, 2>;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = array<vec2<f32>, 3>(vec2(-1., -1.), vec2(3., -1.), vec2(-1., 3.));
    return vec4(p[i], 0., 1.);
}
@fragment fn fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let params = lens[0];
    let radius = params.z * 0.5;
    let delta = position.xy - vec2(radius + 12.);
    let d = length(delta);
    let edge = 1. - smoothstep(radius - 0.5, radius + 0.5, d);
    let shadow = 0.34 * exp(-pow(max(0., length(delta - vec2(0., 3.)) - radius) / 4.5, 2.));
    let pixel = vec2<i32>(params.xy) + vec2<i32>(floor(delta));
    let dimensions = vec2<i32>(textureDimensions(photo));
    var colour = vec3(lens[1].x);
    if all(pixel >= vec2(0)) && all(pixel < dimensions) {
        colour = textureLoad(photo, pixel, 0).rgb;
        if params.w > 0.5 {
            if max(colour.r, max(colour.g, colour.b)) >= 254. / 255. { colour = mix(colour, vec3(255., 106., 92.) / 255., 215. / 255.); }
            else if colour.r + colour.g + colour.b < 6. / 255. { colour = mix(colour, vec3(79., 140., 255.) / 255., 215. / 255.); }
        }
    }
    let ring = smoothstep(radius - 1.5, radius - 0.5, d);
    colour = mix(colour, vec3(0.37), ring);
    let highlight = 0.22 * (1. - smoothstep(0.2, 1.1, abs(d - radius + 2.2)));
    colour = mix(colour, vec3(0.85), highlight);
    let a = abs(delta);
    if (min(a.x, a.y) < 0.75 && max(a.x, a.y) > 2. && max(a.x, a.y) < 7.) {
        let contrast = select(0.92, 0.08, dot(colour, vec3(0.2126, 0.7152, 0.0722)) > 0.5);
        colour = mix(colour, vec3(contrast), 0.7);
    }
    let alpha = edge + (1. - edge) * shadow;
    return vec4(colour * edge / max(alpha, 0.0001), alpha);
}
