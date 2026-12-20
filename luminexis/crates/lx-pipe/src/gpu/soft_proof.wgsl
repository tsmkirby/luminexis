struct Params {
    extent: vec4<u32>,
    program: vec4<u32>,
    alarm: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> words: array<u32>;
@group(0) @binding(3) var<storage, read> matrices: array<f64>;
@group(0) @binding(4) var<storage, read> p: Params;

const xyz_range = 1.999969482421875lf;
const d50 = vec3<f64>(0.9642lf, 1.0lf, 0.8249lf);
const delta = 0.20689655172413793lf;

fn lab_inverse(x: f64) -> f64 {
    if x <= delta { return 0.12841854934601665lf * (x - 0.13793103448275862lf); }
    return x * x * x;
}

fn lab_to_xyz(v: vec4<f32>) -> vec4<f32> {
    let y = (f64(v.x) * 100.0lf + 16.0lf) / 116.0lf;
    let x = y + 0.002lf * (f64(v.y) * 255.0lf - 128.0lf);
    let z = y - 0.005lf * (f64(v.z) * 255.0lf - 128.0lf);
    let xyz = vec3<f64>(lab_inverse(x), lab_inverse(y), lab_inverse(z)) * d50;
    return vec4<f32>(vec3<f32>(xyz / vec3<f64>(xyz_range)), 0.0);
}

fn xyz_lightness(x: f64) -> f64 {
    if x <= 0.0088564516790356311lf { return 7.7870370370370372lf * x + 0.13793103448275862lf; }
    let q = f64(pow(f32(x), 1.0 / 3.0));
    let first = q + (x - q * q * q) / (3.0lf * q * q);
    return first + (x - first * first * first) / (3.0lf * first * first);
}

fn xyz_to_lab(v: vec4<f32>) -> vec4<f32> {
    let xyz = (vec3<f64>(v.xyz) * vec3<f64>(xyz_range)) / d50;
    let x = xyz_lightness(xyz.x);
    let y = xyz_lightness(xyz.y);
    let z = xyz_lightness(xyz.z);
    return vec4<f32>(f32((116.0lf * y - 16.0lf) / 100.0lf),
                     f32((500.0lf * (x - y) + 128.0lf) / 255.0lf),
                     f32((200.0lf * (y - z) + 128.0lf) / 255.0lf), 0.0);
}

fn code16(v: f32) -> u32 {
    let value = clamp(f64(v) * 65535.0lf + 0.5lf, 0.0lf, 65535.0lf);
    // Little CMS's fast floor first rounds to 16 fractional bits through
    // this double-precision bias. Plain truncation misses gamut boundaries.
    let biased = (value - 32767.0lf) + 103079215104.0lf;
    return u32((biased - 103079215104.0lf) + 32767.0lf);
}

fn normalized16(code: u32) -> f32 {
    return f32(f64(code) * 0.000015259021896696422lf);
}

fn curve_lookup(v: f32, start: u32) -> f32 {
    var index: u32;
    var fraction: f32;
    if v < -1.0 || v > 2.0 {
        let tail_cells = 31u * 2048u;
        let bits = min(bitcast<u32>(abs(v)) - 0x3f800000u, (tail_cells << 12u) - 1u);
        let tail = start + 393217u + select(0u, tail_cells + 1u, v < 0.0);
        index = tail + (bits >> 12u);
        fraction = f32(bits & 4095u) * (1.0 / 4096.0);
    } else {
        let x = v * 131072.0;
        let interval = i32(clamp(floor(x), -131072.0, 262143.0));
        index = start + u32(interval + 131072);
        fraction = x - f32(interval);
    }
    let a = bitcast<f32>(words[index]);
    let b = bitcast<f32>(words[index + 1u]);
    return a + fraction * (b - a);
}

fn curves(v: vec4<f32>, ptr: u32) -> vec4<f32> {
    var out = vec4<f32>(0.0);
    let count = min(words[ptr + 1u], 4u);
    for (var i = 0u; i < count; i++) {
        let start = words[ptr + 2u + i];
        if (words[ptr + 6u] & (1u << i)) != 0u {
            out[i] = curve_lookup(v[i], start);
        } else {
            out[i] = normalized16(words[start + code16(v[i])]);
        }
    }
    return out;
}

fn matrix(v: vec4<f32>, ptr: u32) -> vec4<f32> {
    let input_count = min(words[ptr + 1u], 4u);
    let output_count = min(words[ptr + 2u], 4u);
    let start = words[ptr + 3u];
    let offset = start + input_count * output_count;
    var out = vec4<f32>(0.0);
    for (var i = 0u; i < output_count; i++) {
        var value = 0.0lf;
        for (var j = 0u; j < input_count; j++) {
            value += f64(v[j]) * matrices[start + i * input_count + j];
        }
        out[i] = f32(value + matrices[offset + i]);
    }
    return out;
}

fn fixed_grid(code: u32, size: u32) -> u32 {
    let coord = code * (size - 1u);
    return coord + ((coord + 32767u) / 65535u);
}

fn tetrahedral(base: u32, stride: vec3<u32>, frac: vec3<i32>) -> u32 {
    // Select the tetrahedron by sorting the three fractional coordinates.
    var order = vec3<u32>(0u, 1u, 2u);
    if frac[order.x] < frac[order.y] { order = order.yxz; }
    if frac[order.y] < frac[order.z] { order = order.xzy; }
    if frac[order.x] < frac[order.y] { order = order.yxz; }
    let a = base + stride[order.x];
    let b = a + stride[order.y];
    let c = b + stride[order.z];
    let v0 = i32(words[base]);
    let v1 = i32(words[a]);
    let v2 = i32(words[b]);
    let v3 = i32(words[c]);
    let residual = (v1 - v0) * frac[order.x] + (v2 - v1) * frac[order.y] + (v3 - v2) * frac[order.z] + 32769;
    return u32(v0 + ((residual + (residual >> 16u)) >> 16u)) & 65535u;
}

fn clut(v: vec4<f32>, ptr: u32) -> vec4<f32> {
    let inputs = words[ptr + 1u];
    let outputs = min(words[ptr + 2u], 4u);
    let sizes = vec4<u32>(words[ptr + 4u], words[ptr + 5u], words[ptr + 6u], words[ptr + 7u]);
    let index = vec4<u32>(code16(v.x), code16(v.y), code16(v.z), code16(v.w));
    let q = vec4<u32>(fixed_grid(index.x, sizes.x), fixed_grid(index.y, sizes.y),
                      fixed_grid(index.z, sizes.z), fixed_grid(index.w, sizes.w));
    let origin = q >> vec4<u32>(16u);
    let fraction = q & vec4<u32>(65535u);
    var out = vec4<f32>(0.0);
    if inputs == 3u {
        let stride = vec3<u32>(sizes.y * sizes.z * outputs, sizes.z * outputs, outputs);
        let base = words[ptr + 3u] + origin.x * stride.x + origin.y * stride.y + origin.z * stride.z;
        let step = select(stride, vec3<u32>(0u), index.xyz == vec3<u32>(65535u));
        for (var i = 0u; i < outputs; i++) {
            out[i] = normalized16(tetrahedral(base + i, step, vec3<i32>(fraction.xyz)));
        }
    } else {
        let stride = vec3<u32>(sizes.z * sizes.w * outputs, sizes.w * outputs, outputs);
        let plane_size = sizes.y * stride.x;
        let base = words[ptr + 3u] + origin.x * plane_size + origin.y * stride.x + origin.z * stride.y + origin.w * stride.z;
        let other = base + select(plane_size, 0u, index.x == 65535u);
        let step = select(stride, vec3<u32>(0u), index.yzw == vec3<u32>(65535u));
        for (var i = 0u; i < outputs; i++) {
            let lo = tetrahedral(base + i, step, vec3<i32>(fraction.yzw));
            let hi = tetrahedral(other + i, step, vec3<i32>(fraction.yzw));
            let interpolated = (lo + (((hi - lo) * fraction.x + 32768u) >> 16u)) & 65535u;
            out[i] = normalized16(interpolated);
        }
    }
    return out;
}

fn evaluate(sample: vec4<f32>, first: u32, count: u32) -> vec4<f32> {
    var v = sample;
    for (var i = 0u; i < min(count, 24u); i++) {
        let ptr = (first + i) * 8u;
        switch words[ptr] {
            case 1u: { v = matrix(v, ptr); }
            case 2u: { v = lab_to_xyz(v); }
            case 3u: { v = xyz_to_lab(v); }
            case 4u: { v = vec4<f32>(vec4<f64>(v) * vec4<f64>(1.00390625lf)); }
            case 5u: { v = vec4<f32>(vec4<f64>(v) * vec4<f64>(0.99610894941634243lf)); }
            case 6u: { v = curves(v, ptr); }
            case 7u: { v = clut(v, ptr); }
            case 8u: { v = max(v, vec4<f32>(0.0)); }
            default: {}
        }
    }
    return v;
}

@compute @workgroup_size(16, 16)
fn proof(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.extent.x || id.y >= p.extent.w { return; }
    let index = (p.extent.z + id.y) * p.extent.x + id.x;
    let lab = source[index];
    let v = vec4<f32>(f32(f64(lab.x) / 100.0lf), f32(f64(lab.y + 128.0) / 255.0lf),
                      f32(f64(lab.z + 128.0) / 255.0lf), 0.0);
    var rgb: vec3<f32>;
    if p.program.z != 0u && evaluate(v, p.program.x, p.program.z).x > 0.0 {
        rgb = p.alarm.rgb;
    } else {
        rgb = evaluate(v, 0u, p.program.x).rgb;
    }
    if p.program.y != 0u && any(rgb < vec3<f32>(0.0)) { rgb = vec3<f32>(0.0, 1.0, 1.0); }
    output[index] = vec4<f32>(rgb, 0.0);
}
