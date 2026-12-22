// IEEE f32 rounding and Dekker df64 for adapters without SHADER_F64.
// Workgroup atomics keep DXC from contracting or reassociating the rounded bits.
// Including shaders must set `ieee_lane` from `local_invocation_index` in each entry.

var<workgroup> ieee_round: array<atomic<u32>, 256>;
var<private> ieee_lane: u32;

fn ieee_pin(v: f32) -> f32 {
    let i = ieee_lane & 255u;
    atomicStore(&ieee_round[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&ieee_round[i]));
}

fn ieee_add(a: f32, b: f32) -> f32 { return ieee_pin(a + b); }
fn ieee_sub(a: f32, b: f32) -> f32 { return ieee_pin(a - b); }
fn ieee_mul(a: f32, b: f32) -> f32 { return ieee_pin(a * b); }

fn ieee_div(a: f32, b: f32) -> f32 {
    let q = ieee_pin(a / b);
    let inv = ieee_pin(1.0 / b);
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return ieee_pin(fma(ieee_pin(fma(-q, b, a)), inv, q));
    }
    return q;
}

fn ieee_sqrt(x: f32) -> f32 {
    if (x <= 0.0) { return x; }
    var y = df_from(ieee_pin(sqrt(x)));
    let a = df_from(x);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    return df_to_f32(y);
}

fn ieee_split(a: f32) -> vec2<f32> {
    let c = ieee_pin(4097.0 * a);
    let hi = ieee_pin(c - ieee_pin(c - a));
    return vec2<f32>(hi, ieee_pin(a - hi));
}

fn ieee_two_prod(a: f32, b: f32) -> vec2<f32> {
    let p = ieee_pin(a * b);
    let as_ = ieee_split(a);
    let bs = ieee_split(b);
    var t = ieee_pin(-p + ieee_pin(as_.x * bs.x));
    t = ieee_pin(t + ieee_pin(as_.x * bs.y));
    t = ieee_pin(t + ieee_pin(as_.y * bs.x));
    return vec2<f32>(p, ieee_pin(t + ieee_pin(as_.y * bs.y)));
}

fn ieee_two_sum(a: f32, b: f32) -> vec2<f32> {
    let s = ieee_pin(a + b);
    let bb = ieee_pin(s - a);
    return vec2<f32>(s, ieee_pin(ieee_pin(a - ieee_pin(s - bb)) + ieee_pin(b - bb)));
}

fn df_from(x: f32) -> vec2<f32> { return vec2<f32>(x, 0.0); }
fn df_hi(a: vec2<f32>) -> f32 { return a.x; }
fn df_to_f32(a: vec2<f32>) -> f32 { return ieee_add(a.x, a.y); }

fn df_add(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let s = ieee_two_sum(a.x, b.x);
    return ieee_two_sum(s.x, ieee_add(ieee_add(s.y, a.y), b.y));
}
fn df_neg(a: vec2<f32>) -> vec2<f32> { return vec2<f32>(-a.x, -a.y); }
fn df_sub(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> { return df_add(a, df_neg(b)); }
fn df_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let p = ieee_two_prod(a.x, b.x);
    return ieee_two_sum(p.x, ieee_add(ieee_add(p.y, ieee_mul(a.x, b.y)), ieee_mul(a.y, b.x)));
}
fn df_mul_f(a: vec2<f32>, b: f32) -> vec2<f32> {
    let p = ieee_two_prod(a.x, b);
    return ieee_two_sum(p.x, ieee_add(p.y, ieee_mul(a.y, b)));
}
fn df_div(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let q1 = ieee_div(a.x, b.x);
    let r = df_sub(a, df_mul_f(b, q1));
    let q2 = ieee_div(r.x, b.x);
    return ieee_two_sum(q1, q2);
}
fn df_abs(a: vec2<f32>) -> vec2<f32> {
    if (a.x < 0.0 || (a.x == 0.0 && a.y < 0.0)) { return df_neg(a); }
    return a;
}
fn df_lt(a: vec2<f32>, b: vec2<f32>) -> bool {
    return a.x < b.x || (a.x == b.x && a.y < b.y);
}

fn df_ln(x: f32) -> vec2<f32> {
    if (!(x > 0.0)) { return df_from(log(x)); }
    let bits = bitcast<u32>(x);
    var e = i32((bits >> 23u) & 0xffu) - 127;
    var f = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    if (f > bitcast<f32>(0x3fb504f3u)) { f = ieee_mul(f, 0.5); e = e + 1; }
    let s = ieee_sub(f, 1.0);
    var term = vec2<f32>(s, 0.0);
    var sum = term;
    var sign = -1.0;
    for (var n = 2; n < 16; n = n + 1) {
        term = df_mul(term, vec2<f32>(s, 0.0));
        sum = df_add(sum, df_mul_f(term, sign / f32(n)));
        sign = -sign;
    }
    return df_add(df_mul_f(vec2<f32>(bitcast<f32>(0x3f317218u), bitcast<f32>(0xb102e308u)), f32(e)), sum);
}

fn df_exp(a: vec2<f32>) -> f32 {
    let ln2 = bitcast<f32>(0x3f317218u);
    let q = ieee_pin(a.x * ieee_pin(1.0 / ln2));
    let nf = ieee_pin(select(ceil(ieee_pin(q - 0.5)), floor(ieee_pin(q + 0.5)), q >= 0.0));
    let nh = ieee_two_prod(nf, ln2);
    var r = df_add(a, vec2<f32>(-nh.x, -nh.y));
    r = df_add(r, vec2<f32>(-nf * bitcast<f32>(0xb102e308u), 0.0));
    var term = r;
    var sum = df_add(df_from(1.0), r);
    for (var k = 2; k < 12; k = k + 1) {
        term = df_mul_f(df_mul(term, r), 1.0 / f32(k));
        sum = df_add(sum, term);
    }
    let n = i32(nf);
    if (n >= 128) { return bitcast<f32>(0x7f800000u); }
    if (n <= -127) { return 0.0; }
    let scale = bitcast<f32>(u32(n + 127) << 23u);
    return ieee_pin(fma(sum.x, scale, ieee_pin(sum.y * scale)));
}

fn df_pow(x: f32, y: f32) -> f32 {
    if (!(x > 0.0)) {
        if (x == 0.0 && y > 0.0) { return 0.0; }
        if (x == 0.0 && y == 0.0) { return 1.0; }
        return pow(x, y);
    }
    if (y == 1.0) { return x; }
    if (y == 0.0) { return 1.0; }
    let lg = df_mul(df_ln(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
    let prod = df_mul_f(lg, y);
    let ln2 = bitcast<f32>(0x3f317218u);
    let a = df_mul(prod, vec2<f32>(ln2, bitcast<f32>(0xb102e308u)));
    return df_exp(a);
}

fn df_sqrt_f32(x: f32) -> f32 {
    return ieee_sqrt(x);
}

fn df_from_i32(v: i32) -> vec2<f32> { return df_from(f32(v)); }
fn df_round_even_pair(a: vec2<f32>) -> vec2<f32> { return df_from(df_round_even(a)); }
fn df_to_i32(a: vec2<f32>) -> i32 { return i32(df_round_even(a)); }
fn df_pair(hi: f32, lo: f32) -> vec2<f32> { return vec2<f32>(hi, lo); }
fn df_gt(a: vec2<f32>, b: vec2<f32>) -> bool {
    return a.x > b.x || (a.x == b.x && a.y > b.y);
}
fn df_round_even(a: vec2<f32>) -> f32 { return round(ieee_add(a.x, a.y)); }

fn df_sqrt64(a: vec2<f32>) -> vec2<f32> {
    if (a.x < 0.0 || (a.x == 0.0 && a.y < 0.0)) { return df_from(bitcast<f32>(0x7fc00000u)); }
    if (a.x == 0.0 && a.y == 0.0) { return a; }
    var y = df_from(ieee_sqrt(abs(a.x)));
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    return y;
}

fn df_nearby_i(a: vec2<f32>) -> i32 {
    return i32(round(ieee_add(a.x, a.y)));
}

fn df_pow2_i(n: i32) -> vec2<f32> {
    if (n >= 128) { return df_from(bitcast<f32>(0x7f800000u)); }
    if (n <= -150) { return df_from(0.0); }
    if (n >= -126) {
        return df_from(bitcast<f32>(u32(n + 127) << 23u));
    }
    let shift = u32(-n - 126);
    return df_from(bitcast<f32>(0x00800000u >> shift));
}

// Cody-Waite log/exp matching the original f64 twins, evaluated in df64.
fn df_ln_cw(x: vec2<f32>) -> vec2<f32> {
    let ln2_hi = df_pair(0.6931471824645996, -2.0954757928848267e-09);
    let ln2_lo = df_pair(1.9082149749216626e-10, -4.5651076438745094e-18);
    let p64 = 65536.0 * 65536.0 * 65536.0 * 65536.0;
    let p32 = 65536.0 * 65536.0;
    let p16 = 65536.0;
    var f = x;
    var e: i32 = 0;
    if (f.x >= p64) { f = df_mul_f(f, 1.0 / p64); e = e + 64; }
    if (f.x >= p32) { f = df_mul_f(f, 1.0 / p32); e = e + 32; }
    if (f.x >= p16) { f = df_mul_f(f, 1.0 / p16); e = e + 16; }
    if (f.x >= 256.0) { f = df_mul_f(f, 1.0 / 256.0); e = e + 8; }
    if (f.x >= 16.0) { f = df_mul_f(f, 0.0625); e = e + 4; }
    if (f.x >= 4.0) { f = df_mul_f(f, 0.25); e = e + 2; }
    if (f.x >= 2.0) { f = df_mul_f(f, 0.5); e = e + 1; }
    if (f.x < 1.0) {
        if (f.x < 1.0 / p64) { f = df_mul_f(f, p64); e = e - 64; }
        if (f.x < 1.0 / p32) { f = df_mul_f(f, p32); e = e - 32; }
        if (f.x < 1.0 / p16) { f = df_mul_f(f, p16); e = e - 16; }
        if (f.x < 1.0 / 256.0) { f = df_mul_f(f, 256.0); e = e - 8; }
        if (f.x < 1.0 / 16.0) { f = df_mul_f(f, 16.0); e = e - 4; }
        if (f.x < 0.25) { f = df_mul_f(f, 4.0); e = e - 2; }
        if (f.x < 1.0) { f = df_mul_f(f, 2.0); e = e - 1; }
    }
    if (f.x > 1.4142135623730951) { f = df_mul_f(f, 0.5); e = e + 1; }
    let s = df_div(df_sub(f, df_from(1.0)), df_add(f, df_from(1.0)));
    let s2 = df_mul(s, s);
    var term = s;
    var acc = df_from(0.0);
    for (var n = 0; n < 20; n = n + 1) {
        acc = df_add(acc, df_div(term, df_from(f32(2 * n + 1))));
        term = df_mul(term, s2);
    }
    let ee = f32(e);
    return df_add(df_add(df_mul_f(acc, 2.0), df_mul_f(ln2_hi, ee)), df_mul_f(ln2_lo, ee));
}

fn df_exp_cw(a: vec2<f32>) -> vec2<f32> {
    let ln2_hi = df_pair(0.6931471824645996, -2.0954757928848267e-09);
    let ln2_lo = df_pair(1.9082149749216626e-10, -4.5651076438745094e-18);
    let inv_ln2 = 1.4426950408889634;
    let n = df_nearby_i(df_mul_f(a, inv_ln2));
    let nf = f32(n);
    var r = df_sub(a, df_mul_f(ln2_hi, nf));
    r = df_sub(r, df_mul_f(ln2_lo, nf));
    var term = df_from(1.0);
    var acc = df_from(1.0);
    for (var k = 1; k < 20; k = k + 1) {
        term = df_div(df_mul(term, r), df_from(f32(k)));
        acc = df_add(acc, term);
    }
    return df_mul(acc, df_pow2_i(n));
}

fn df_pow_cw(base: f32, expn: f32) -> f32 {
    if (!(base > 0.0)) {
        if (base == 0.0 && expn > 0.0) { return 0.0; }
        if (base == 0.0 && expn == 0.0) { return 1.0; }
        return bitcast<f32>(0x7fc00000u);
    }
    return df_to_f32(df_exp_cw(df_mul_f(df_ln_cw(df_from(base)), expn)));
}

fn df_log2_cw(x: f32) -> f32 {
    if (!(x > 0.0)) { return bitcast<f32>(0xff800000u); }
    let bits = bitcast<u32>(x);
    let exp = i32((bits >> 23u) & 0xffu) - 127;
    let mant = bitcast<f32>((bits & 0x7fffffu) | 0x3f800000u);
    let ln2 = df_pair(0.6931471824645996, -1.9046542121259336e-09);
    return df_to_f32(df_add(df_div(df_ln_cw(df_from(mant)), ln2), df_from(f32(exp))));
}

struct Params {
    extent: vec4<u32>,
    program: vec4<u32>,
    alarm: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> words: array<u32>;
@group(0) @binding(3) var<storage, read> matrices: array<f32>;
@group(0) @binding(4) var<storage, read> p: Params;

const xyz_range = 1.999969482421875;
const d50 = vec3<f32>(0.9642, 1.0, 0.8249);
const delta = 0.20689655172413793;

fn lab_inverse(x: f32) -> f32 {
    if x <= delta { return ieee_mul(0.12841854934601665, ieee_sub(x, 0.13793103448275862)); }
    return ieee_mul(ieee_mul(x, x), x);
}

fn lab_to_xyz(v: vec4<f32>) -> vec4<f32> {
    let y = ieee_div(ieee_add(ieee_mul(v.x, 100.0), 16.0), 116.0);
    let x = ieee_add(y, ieee_mul(0.002, ieee_sub(ieee_mul(v.y, 255.0), 128.0)));
    let z = ieee_sub(y, ieee_mul(0.005, ieee_sub(ieee_mul(v.z, 255.0), 128.0)));
    let xyz = vec3<f32>(
        ieee_mul(lab_inverse(x), d50.x),
        ieee_mul(lab_inverse(y), d50.y),
        ieee_mul(lab_inverse(z), d50.z),
    );
    return vec4<f32>(ieee_div(xyz.x, xyz_range), ieee_div(xyz.y, xyz_range), ieee_div(xyz.z, xyz_range), 0.0);
}

fn xyz_lightness(x: f32) -> f32 {
    if x <= 0.0088564516790356311 { return ieee_add(ieee_mul(7.7870370370370372, x), 0.13793103448275862); }
    let q = pow(x, 1.0 / 3.0);
    let first = ieee_add(q, ieee_div(ieee_sub(x, ieee_mul(ieee_mul(q, q), q)), ieee_mul(3.0, ieee_mul(q, q))));
    return ieee_add(first, ieee_div(ieee_sub(x, ieee_mul(ieee_mul(first, first), first)), ieee_mul(3.0, ieee_mul(first, first))));
}

fn xyz_to_lab(v: vec4<f32>) -> vec4<f32> {
    let xyz = vec3<f32>(
        ieee_div(ieee_mul(v.x, xyz_range), d50.x),
        ieee_div(ieee_mul(v.y, xyz_range), d50.y),
        ieee_div(ieee_mul(v.z, xyz_range), d50.z),
    );
    let x = xyz_lightness(xyz.x);
    let y = xyz_lightness(xyz.y);
    let z = xyz_lightness(xyz.z);
    return vec4<f32>(ieee_div(ieee_sub(ieee_mul(116.0, y), 16.0), 100.0),
                     ieee_div(ieee_add(ieee_mul(500.0, ieee_sub(x, y)), 128.0), 255.0),
                     ieee_div(ieee_add(ieee_mul(200.0, ieee_sub(y, z)), 128.0), 255.0), 0.0);
}

fn code16(v: f32) -> u32 {
    let value = clamp(ieee_add(ieee_mul(v, 65535.0), 0.5), 0.0, 65535.0);
    return u32(floor(value));
}

fn normalized16(code: u32) -> f32 {
    return ieee_mul(f32(code), 0.000015259021896696422);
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
        var value = 0.0;
        for (var j = 0u; j < input_count; j++) {
            value = ieee_add(value, ieee_mul(v[j], matrices[start + i * input_count + j]));
        }
        out[i] = ieee_add(value, matrices[offset + i]);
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
            case 4u: { v = vec4<f32>(ieee_mul(v.x, 1.00390625), ieee_mul(v.y, 1.00390625), ieee_mul(v.z, 1.00390625), ieee_mul(v.w, 1.00390625)); }
            case 5u: { v = vec4<f32>(ieee_mul(v.x, 0.99610894941634243), ieee_mul(v.y, 0.99610894941634243), ieee_mul(v.z, 0.99610894941634243), ieee_mul(v.w, 0.99610894941634243)); }
            case 6u: { v = curves(v, ptr); }
            case 7u: { v = clut(v, ptr); }
            case 8u: { v = max(v, vec4<f32>(0.0)); }
            default: {}
        }
    }
    return v;
}

@compute @workgroup_size(16, 16)
fn proof(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if id.x >= p.extent.x || id.y >= p.extent.w { return; }
    let index = (p.extent.z + id.y) * p.extent.x + id.x;
    let lab = source[index];
    let v = vec4<f32>(ieee_div(lab.x, 100.0), ieee_div(ieee_add(lab.y, 128.0), 255.0),
                      ieee_div(ieee_add(lab.z, 128.0), 255.0), 0.0);
    var rgb: vec3<f32>;
    if p.program.z != 0u && evaluate(v, p.program.x, p.program.z).x > 0.0 {
        rgb = p.alarm.rgb;
    } else {
        rgb = evaluate(v, 0u, p.program.x).rgb;
    }
    if p.program.y != 0u && any(rgb < vec3<f32>(0.0)) { rgb = vec3<f32>(0.0, 1.0, 1.0); }
    output[index] = vec4<f32>(rgb, 0.0);
}
