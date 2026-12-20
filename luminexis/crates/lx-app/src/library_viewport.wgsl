struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) colour: vec4<f32>,
    @location(2) sample: vec4<f32>,
}
@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@vertex fn vs(@builtin(vertex_index) vertex: u32, @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>, @location(2) colour: vec4<f32>,
    @location(3) params: vec4<f32>) -> Vertex {
    let corners = array(vec2(0.,0.), vec2(1.,0.), vec2(0.,1.), vec2(0.,1.), vec2(1.,0.), vec2(1.,1.));
    let p = corners[vertex];
    let xy = rect.xy + p * rect.zw;
    var out: Vertex;
    out.position = vec4(xy.x * 2. - 1., 1. - xy.y * 2., 0., 1.);
    out.uv = uv.xy + clamp(p,vec2(0.005),vec2(0.995)) * uv.zw;
    out.colour = colour;
    out.sample = params;
    return out;
}
fn encode(v: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(max(v,vec3(0.)),vec3(1./2.4)) - 0.055, v*12.92, v<=vec3(0.0031308));
}
@fragment fn fs(in: Vertex) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas,linear_sampler,in.uv);
    let rgb = mix(in.colour.rgb,encode(texel.rgb),in.sample.x);
    return vec4(rgb * in.sample.y,1.);
}
