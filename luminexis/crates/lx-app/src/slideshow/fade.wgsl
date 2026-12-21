struct Parameters {
    size: vec2f,
    progress: f32,
    backdrop: vec4f,
}

@group(0) @binding(0) var<uniform> params: Parameters;
@group(0) @binding(1) var slide_sampler: sampler;
@group(0) @binding(2) var current: texture_2d<f32>;
@group(0) @binding(3) var incoming: texture_2d<f32>;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corners = array(vec2f(-1., -1.), vec2f(3., -1.), vec2f(-1., 3.));
    return vec4f(corners[index], 0., 1.);
}

fn fit(slide: texture_2d<f32>, position: vec2f) -> vec4f {
    let dimensions = vec2f(textureDimensions(slide));
    let scale = min(params.size.x / dimensions.x, params.size.y / dimensions.y);
    let uv = (position - params.size * 0.5) / (dimensions * scale) + 0.5;
    if any(uv < vec2f(0.)) || any(uv > vec2f(1.)) {
        return params.backdrop;
    }
    return textureSampleLevel(slide, slide_sampler, uv, 0.);
}

@fragment fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let first = fit(current, position.xy);
    if params.progress == 0. {
        return first;
    }
    let second = fit(incoming, position.xy);
    return mix(first, second, smoothstep(0., 1., params.progress));
}
