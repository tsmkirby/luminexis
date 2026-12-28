// SPDX-License-Identifier: GPL-3.0-or-later
struct Params {
    width: u32, height: u32, stride: u32,
    out_width: u32, out_height: u32, out_stride: u32,
    first: u32, rows: u32, half_width: u32, lanczos: u32,
    warp: u32, alpha: u32, linear_copy: u32, dx: i32, dy: i32,
    manual: u32, mask: u32, optical: u32, clip_rgb: u32, clip_alpha: u32,
    in_x: i32, in_y: i32, out_x: i32, out_y: i32,
    radial_count: u32, radial_green: u32,
    center_x: f32, center_y: f32, normalizer: f32, inverse_scale: f32,
    manual_center_x: f32, manual_center_y: f32, manual_normalizer: f32, manual_strength: f32,
}
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> map: array<f32>;
@group(0) @binding(3) var<storage, read> p: Params;

fn flush(v: f32) -> f32 {
    let bits = bitcast<u32>(v);
    return bitcast<f32>(select(bits, bits & 0x80000000u, (bits & 0x7f800000u) == 0u));
}

fn reflect(index: i32, extent: u32) -> u32 {
    let last = i32(extent) - 1;
    let reflected = select(select(index, 2 * last - index, index > last), -index, index < 0);
    return u32(clamp(reflected, 0, last));
}

fn sinus(arg: f32) -> vec2<f32> {
    let pi = 3.141592653589793f;
    let scaled = (pi - abs(arg)) * (arg * (4.0f / (pi * pi)));
    return vec2(scaled, 0.225f * (abs(scaled) - 1.0f) + 1.0f);
}

fn weight(v: f32) -> f32 {
    if p.half_width == 1u {
        return 1.0f - abs(v);
    }
    if p.lanczos == 0u {
        let magnitude = abs(v);
        let square = v * v;
        if magnitude <= 1.0f {
            return ((3.0f * square - 5.0f * magnitude) * magnitude + 2.0f) * 0.5f;
        }
        return (magnitude * ((5.0f * magnitude - square) - 8.0f) + 4.0f) * 0.5f;
    }
    let pi = 3.141592653589793f;
    let width = f32(p.half_width);
    let a = i32(v);
    let s1 = sinus((v - f32(a)) * pi);
    let s2 = sinus((v * pi) * select(0.5f, 0.3333333333333333f, p.half_width == 3u));
    let sign = select(width, -width, (a & 1) != 0);
    return ((((s1.x * s2.x) * s2.y) * (sign * s1.y)) + 1e-9f) /
        (((v * v) * (pi * pi)) + 1e-9f);
}

fn norm(w: array<f32, 6>, n: u32) -> f32 {
    if p.lanczos == 0u {
        return 1.0f;
    }
    let total = (w[0] + w[2]) + (w[1] + w[3]);
    if n == 6u {
        return (total + w[4]) + w[5];
    }
    return total;
}

fn sample_warp(x: f32, y: f32, channel: u32) -> f32 {
    if x < 0.0f || y < 0.0f
        || (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u
        || (bitcast<u32>(y) & 0x7f800000u) == 0x7f800000u {
        return 0.0f;
    }
    let ix = i32(x);
    let iy = i32(y);
    if ix >= i32(p.width) || iy >= i32(p.height) {
        return 0.0f;
    }
    let radius = i32(p.half_width);
    let first_x = ix - radius + 1;
    let first_y = iy - radius + 1;
    let phase_x = x - f32(first_x);
    let phase_y = y - f32(first_y);
    let count = 2u * p.half_width;
    let interior = first_x >= 0 && first_y >= 0
        && ix < i32(p.width) - radius && iy < i32(p.height) - radius;
    var h: array<f32, 6>;
    var v: array<f32, 6>;
    for (var i = 0u; i < 6u; i++) {
        if i >= count { break; }
        // The second vector batch advances the phase from the first batch's
        // already-rounded coordinates.
        let offset = f32(i % 4u);
        let batch = f32(i / 4u) * 4.0f;
        h[i] = weight((phase_x - offset) - batch);
        v[i] = weight((phase_y - offset) - batch);
    }
    var sum = 0.0f;
    for (var row = 0u; row < 6u; row++) {
        if row >= count { break; }
        let base = reflect(first_y + i32(row), p.height) * p.stride;
        var terms: array<f32, 6>;
        for (var col = 0u; col < 6u; col++) {
            if col >= count { break; }
            let j = base + reflect(first_x + i32(col), p.width);
            terms[col] = flush(h[col] * src[j][channel]);
        }
        var horizontal = terms[0];
        var start = 1u;
        if interior && count >= 4u {
            horizontal = flush(flush(terms[0] + terms[2]) + flush(terms[1] + terms[3]));
            start = 4u;
        }
        for (var col = start; col < 6u; col++) {
            if col >= count { break; }
            horizontal = flush(horizontal + terms[col]);
        }
        sum = flush(sum + flush(v[row] * horizontal));
    }
    return flush(sum * (1.0f / (norm(h, count) * norm(v, count))));
}

fn segment(radius: f32, knots: u32) -> vec2<u32> {
    if radius < map[knots] {
        return vec2(0u, 0u);
    }
    for (var i = 0u; i < 15u; i++) {
        if i + 1u >= p.radial_count { break; }
        if radius >= map[knots + i] && radius <= map[knots + i + 1u] {
            return vec2(i, 1u);
        }
    }
    return vec2(p.radial_count - 1u, 0u);
}

fn radial_spline(at: vec2<u32>, radius: f32, knots: u32, values: u32) -> f32 {
    let base = map[values + at.x];
    if at.y == 0u {
        return base;
    }
    return base + (radius - map[knots + at.x]) * map[values + 16u + at.x];
}

fn embedded_warp(x: u32, y: u32) -> vec4<f32> {
    let center = vec2(p.center_x, p.center_y);
    let point = vec2(f32(p.out_x + i32(x)), f32(p.out_y + i32(y)));
    let delta = (point - center) * p.inverse_scale;
    let radius = p.normalizer * lens_hypot(delta);
    let at = segment(radius, 0u);
    let green = radial_spline(at, radius, 0u, 48u);
    var factors = vec3(green);
    if p.radial_green == 0u {
        factors = vec3(radial_spline(at, radius, 0u, 16u), green, radial_spline(at, radius, 0u, 80u));
    }
    let offset = center - vec2(f32(p.in_x), f32(p.in_y));
    let bounds = vec2(f32(p.width - 1u), f32(p.height - 1u));
    let red_xy = clamp(delta * factors.r + offset, vec2(0.0f), bounds);
    let green_xy = clamp(delta * factors.g + offset, vec2(0.0f), bounds);
    let blue_xy = clamp(delta * factors.b + offset, vec2(0.0f), bounds);
    return vec4(
        sample_warp(red_xy.x, red_xy.y, 0u),
        sample_warp(green_xy.x, green_xy.y, 1u),
        sample_warp(blue_xy.x, blue_xy.y, 2u),
        sample_warp(green_xy.x, green_xy.y, 3u),
    );
}

// Each optical plane packs centre, focal lengths, k1..3, ty, tx, scale and inverse focal lengths.
fn lcp_normal(i: u32, q: vec2<f32>) -> vec2<f32> {
    return (q - vec2(map[i], map[i+1u])) * vec2(map[i+10u], map[i+11u]);
}
fn lcp_radial(i: u32, r: f32) -> f32 {
    return 1.0f + r * (map[i+4u] + r * (map[i+5u] + r * map[i+6u]));
}
fn lcp_project(i: u32, q: vec2<f32>) -> vec2<f32> {
    let r = q.x*q.x + q.y*q.y;
    let t = vec2(map[i+8u], map[i+7u]);
    let k = lcp_radial(i,r) + 2.0f*(t.y*q.y + t.x*q.x);
    return vec2(map[i],map[i+1u]) + vec2(map[i+2u],map[i+3u]) * (map[i+9u]*(q*k+t*r));
}
fn lcp_warp(x: u32, y: u32) -> vec4<f32> {
    let center = vec2(p.center_x, p.center_y);
    let point = vec2(f32(p.out_x + i32(x)), f32(p.out_y + i32(y)));
    let q = center + (point-center)*p.inverse_scale;
    let green = lcp_project(0u,lcp_normal(0u,q));
    let offset = vec2(f32(p.in_x), f32(p.in_y));
    let bounds = vec2(f32(p.width - 1u), f32(p.height - 1u));
    let g = clamp(green-offset,vec2(0.0f),bounds);
    var r = g;
    var b = g;
    if p.radial_green == 0u {
        let xy = lcp_normal(24u,green);
        r = clamp(lcp_project(12u,xy)-offset,vec2(0.0f),bounds);
        b = clamp(lcp_project(36u,xy)-offset,vec2(0.0f),bounds);
    }
    return vec4(sample_warp(r.x,r.y,0u),sample_warp(g.x,g.y,1u),
                sample_warp(b.x,b.y,2u),sample_warp(g.x,g.y,3u));
}

@compute @workgroup_size(16, 8)
fn warp(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.out_width || id.y >= p.rows { return; }
    let y = p.first + id.y;
    let index = y * p.out_stride + id.x;
    if p.warp == 0u {
        var u = i32(id.x) + p.dx;
        var v = i32(y) + p.dy;
        if p.linear_copy != 0u {
            let pixel = y * p.out_width + id.x;
            u = i32(pixel % p.width);
            v = i32(pixel / p.width);
        }
        dst[index] = vec4(0.0f);
        if u >= 0 && v >= 0 && u < i32(p.width) && v < i32(p.height) {
            dst[index] = src[u32(v) * p.stride + u32(u)];
        }
        return;
    }
    if p.warp == 2u {
        dst[index] = lcp_warp(id.x,y);
        return;
    }
    if p.radial_count != 0u {
        dst[index] = embedded_warp(id.x, y);
        return;
    }
    let coord = 6u * (id.y * p.out_width + id.x);
    dst[index] = vec4(
        sample_warp(map[coord], map[coord + 1u], 0u),
        sample_warp(map[coord + 2u], map[coord + 3u], 1u),
        sample_warp(map[coord + 4u], map[coord + 5u], 2u),
        0.0f,
    );
    if p.alpha != 0u {
        dst[index][3] = sample_warp(map[coord + 2u], map[coord + 3u], 3u);
    }
}

@compute @workgroup_size(16, 8)
fn color(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.width || id.y >= p.rows { return; }
    let index = (p.first + id.y) * p.stride + id.x;
    let point = vec2(f32(p.in_x + i32(id.x)), f32(p.in_y + i32(p.first + id.y)));
    var pixel = src[index];
    if p.manual != 0u {
        let relative = point - vec2(p.manual_center_x, p.manual_center_y);
        let radius = lens_hypot(relative) * p.manual_normalizer;
        var lut_value = map[511];
        if radius < 1.0f {
            let phase = radius * 511.0f;
            let i = u32(phase);
            let base = map[i];
            lut_value = base + (map[i + 1u] - base) * (phase - f32(i));
        }
        let delta = max(0.0f, p.manual_strength * lut_value);
        pixel = vec4(pixel.rgb * (1.0f + delta), select(pixel.a, delta, p.mask != 0u));
    }
    if p.optical != 0u {
        if p.optical == 2u {
            let q = lcp_normal(512u,point);
            let gain = 1.0f / max(1e-4f,lcp_radial(512u,q.x*q.x+q.y*q.y));
            pixel = vec4(pixel.rgb * gain,pixel.a);
        } else if p.radial_count != 0u {
            let relative = point - vec2(p.center_x, p.center_y);
            let radius = p.normalizer * lens_hypot(relative);
            let value = radial_spline(segment(radius, 512u), radius, 512u, 528u);
            pixel = metadata_gain(pixel, value);
        } else {
            let position = 512u + id.y * p.width + id.x;
            let gain = map[position];
            pixel = vec4(pixel.rgb * gain, select(pixel.a, pixel.a * gain, p.alpha != 0u));
        }
        if p.clip_rgb != 0u {
            pixel = vec4(select(pixel.rgb, vec3(0.0f), pixel.rgb < vec3(0.0f)), pixel.a);
        }
        if p.clip_alpha != 0u {
            pixel = select(vec4(0.0f), pixel, pixel > vec4(0.0f));
        }
    }
    dst[index] = pixel;
}
