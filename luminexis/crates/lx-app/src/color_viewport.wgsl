struct Settings {
    size: f32,
    count: u32,
    half_sector: f32,
    radius: f32,
    nodes: vec4f,
}
@group(0) @binding(0) var<uniform> cfg: Settings;

const QUAD = array<vec2f, 6>(
    vec2f(-1., -1.), vec2f(1., -1.), vec2f(-1., 1.),
    vec2f(-1., 1.), vec2f(1., -1.), vec2f(1., 1.)
);

@vertex
fn grid_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let triangle = array<vec2f, 3>(vec2f(-1., -1.), vec2f(3., -1.), vec2f(-1., 3.));
    return vec4f(triangle[i], 0., 1.);
}

@fragment
fn grid_fragment(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = 2. / cfg.size;
    let p = pos.xy * px - 1.;
    let r = length(p);
    let tau = 6.283185307;
    let h = atan2(p.x, -p.y);
    var delta = tau;
    for (var i = 0u; i < cfg.count; i += 1u) {
        let d = h - cfg.nodes[i];
        delta = min(delta, abs(d - tau * round(d / tau)));
    }
    let inside = r <= cfg.radius;
    let sector = inside && delta <= cfg.half_sector;
    var rgb = vec3f(26.) / 255.;
    if sector { rgb = vec3f(28., 34., 41.) / 255.; }
    let ring = abs(r - round(r / (cfg.radius / 4.)) * (cfg.radius / 4.));
    if inside && (ring < px || min(abs(p.x), abs(p.y)) < px * 0.58) {
        rgb = vec3f(51.) / 255.;
    }
    if sector && (r > cfg.radius - 0.024 || (delta < 0.0174533 && r > 0.10)) {
        rgb = vec3f(93., 141., 188.) / 255.;
    }
    if abs(r - (cfg.radius + 0.05)) < 2. * px {
        let wave = fract(h / tau + vec3f(3., 1., 5.) / 6.) * 6.;
        rgb = (65. + 118. * clamp(2. - abs(wave - 3.), vec3f(0.), vec3f(1.))) / 255.;
    }
    return vec4f(rgb, 1.);
}

struct DotVertex {
    @builtin(position) pos: vec4f,
    @location(0) local: vec2f,
    @location(1) color: vec4f,
}
@vertex
fn dot_vertex(@builtin(vertex_index) i: u32, @location(0) point: vec2f, @location(1) color: vec4f) -> DotVertex {
    let pos = point + QUAD[i] * (3.5 / cfg.size);
    return DotVertex(vec4f(pos.x, -pos.y, 0., 1.), QUAD[i], color);
}
@fragment
fn dot_fragment(v: DotVertex) -> @location(0) vec4f {
    return vec4f(v.color.rgb, v.color.a * (1. - smoothstep(0.55, 1., length(v.local))));
}
