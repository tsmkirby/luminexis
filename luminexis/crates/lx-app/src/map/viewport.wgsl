struct Camera {
    size: vec2f,
    scale: f32,
    morph: f32,
    centre_lon: f32,
    centre_y: f32,
    sin_pitch: f32,
    cos_pitch: f32,
};
@group(0) @binding(0) var<uniform> camera: Camera;

const TAU: f32 = 6.283185307179586;

fn quad(index: u32) -> vec2f {
    let corners = array<vec2f, 6>(vec2f(-1., -1.), vec2f(1., -1.), vec2f(-1., 1.),
        vec2f(-1., 1.), vec2f(1., -1.), vec2f(1., 1.));
    return corners[index];
}

fn mercator(latitude: f32) -> f32 {
    let lat = clamp(latitude, -1.4844222, 1.4844222);
    return 0.5 - log(tan(0.785398163 + 0.5 * lat)) / TAU;
}

struct Ground {
    @builtin(position) position: vec4f,
    @location(0) face: f32,
    @location(1) normal: vec3f,
};

@vertex
fn ground_vertex(@location(0) lon_lat: vec2f, @location(1) anchor: f32) -> Ground {
    let delta = anchor - camera.centre_lon;
    let turn = floor(delta / TAU + 0.5);
    let lon = lon_lat.x - camera.centre_lon - turn * TAU;
    let s = sin(lon_lat.y);
    let c = cos(lon_lat.y);
    let east = c * sin(lon);
    let z = c * cos(lon);
    let north = s * camera.cos_pitch - z * camera.sin_pitch;
    let face = s * camera.sin_pitch + z * camera.cos_pitch;
    let normal = vec3f(east, north, face);
    let globe = vec2f(east, north) / TAU;
    let flat = vec2f(lon / TAU, camera.centre_y - mercator(lon_lat.y));
    let clip = mix(globe, flat, camera.morph) * camera.scale * 2. / camera.size;
    return Ground(vec4f(clip, 0., 1.), face, normal);
}

fn opacity(face: f32) -> f32 {
    return select(smoothstep(0., 0.08, face + 1.08 * camera.morph * camera.morph), 1., camera.morph == 1.);
}

@fragment
fn land_fragment(input: Ground) -> @location(0) vec4f {
    let light = 0.82 + 0.18 * clamp(dot(input.normal, vec3f(-0.35, 0.52, 0.76)), 0., 1.);
    return vec4f(vec3f(0.19, 0.31, 0.31) * mix(light, 1., camera.morph), opacity(input.face));
}

@fragment
fn coast_fragment(input: Ground) -> @location(0) vec4f {
    return vec4f(0.34, 0.50, 0.49, 0.72 * opacity(input.face));
}

@fragment
fn border_fragment(input: Ground) -> @location(0) vec4f {
    return vec4f(0.54, 0.65, 0.61, 0.40 * opacity(input.face));
}

@vertex
fn background_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(quad(index), 0., 1.);
}

@fragment
fn background_fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let offset = pixel.xy - camera.size * 0.5;
    let radius = camera.scale / TAU;
    let normal = offset / radius;
    let r = length(normal);
    let disk = (1. - smoothstep(radius - 0.8, radius + 0.8, length(offset)));
    let glow = exp(-max(r - 1., 0.) * 45.) * 0.16;
    let phase = vec3f(0.043, 0.067, 0.10);
    let light = 0.70 + 0.30 * max(0., dot(vec3f(normal.x, -normal.y, sqrt(max(0., 1. - r * r))), vec3f(-0.35, 0.52, 0.76)));
    let ocean = vec3f(0.062, 0.12, 0.166);
    let globe = mix(phase + glow * vec3f(0.08, 0.25, 0.38), ocean * light, disk);
    return vec4f(mix(globe, ocean, camera.morph), 1.);
}

struct Marker {
    @builtin(position) position: vec4f,
    @location(0) local: vec2f,
    @location(1) style: vec3f,
    @location(2) @interpolate(flat) count: u32,
};

@vertex
fn pin_vertex(@builtin(vertex_index) index: u32, @location(0) xy: vec2f,
              @location(1) style: vec3f, @location(2) count: u32) -> Marker {
    let local = quad(index) * (style.x + 5.);
    let clip = (xy + local) / camera.size * 2. - 1.;
    return Marker(vec4f(clip.x, -clip.y, 0., 1.), local, style, count);
}

fn digits(point: vec2f, number: u32) -> f32 {
    let glyphs = array<u32, 10>(31599u, 29850u, 29671u, 31207u, 18925u,
        31183u, 31695u, 18727u, 31727u, 31215u);
    let count = 1u + select(0u, 1u, number >= 10u) + select(0u, 1u, number >= 100u)
        + select(0u, 1u, number >= 1000u) + select(0u, 1u, number >= 10000u);
    let p = vec2i(floor(point + vec2f(f32(count * 4u - 1u) * 0.5, 2.5)));
    if p.x < 0 || p.y < 0 || p.x >= i32(count * 4u - 1u) || p.y >= 5 || p.x % 4 == 3 {
        return 0.;
    }
    let divisor = array<u32, 5>(1u, 10u, 100u, 1000u, 10000u)[count - 1u - u32(p.x / 4)];
    let digit = (number / divisor) % 10u;
    return f32((glyphs[digit] >> u32(p.y * 3 + p.x % 4)) & 1u);
}

@fragment
fn pin_fragment(input: Marker) -> @location(0) vec4f {
    let distance = length(input.local);
    let radius = input.style.x;
    let fill = 1. - smoothstep(radius - 0.8, radius + 0.6, distance);
    let shade = 1. - smoothstep(radius - 3., radius - 1.2, distance);
    let glow = (1. - smoothstep(0., radius + 4.6, distance)) * 0.46;
    let accent = mix(vec3f(0.49, 0.84, 0.97), vec3f(1., 0.88, 0.60), input.style.z);
    var colour = mix(accent, vec3f(0.10, 0.31, 0.39), shade);
    if input.count == 1u {
        colour = mix(accent, vec3f(0.86, 0.97, 1.), shade);
    } else {
        colour = mix(colour, vec3f(0.94, 0.99, 1.), digits(input.local / 1.4, min(input.count, 99999u)));
    }
    return vec4f(colour, max(fill, glow) * input.style.y);
}
