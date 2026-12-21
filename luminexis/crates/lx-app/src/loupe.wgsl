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
    let rim = d - radius;
    let edge = 1. - smoothstep(-0.5, 0.5, rim);
    // Adjacent coverage bands place both hairlines outside the sampled photo.
    let inner_edge = 1. - smoothstep(0.5, 1.5, rim);
    let outer_edge = 1. - smoothstep(1.5, 2.5, rim);
    let dark = inner_edge - edge;
    let light = outer_edge - inner_edge;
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
    let a = abs(delta);
    if (min(a.x, a.y) < 0.75 && max(a.x, a.y) > 2. && max(a.x, a.y) < 7.) {
        let contrast = select(0.92, 0.08, dot(colour, vec3(0.2126, 0.7152, 0.0722)) > 0.5);
        colour = mix(colour, vec3(contrast), 0.7);
    }
    let alpha = outer_edge + (1. - outer_edge) * shadow;
    let premultiplied = colour * edge + vec3((25. * dark + 209. * light) / 255.);
    return vec4(premultiplied / max(alpha, 0.0001), alpha);
}
