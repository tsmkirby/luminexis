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

// toneequal twin.
// CPU LUT edges correct the native log2 seed. The guided box mean keeps the
// port's running sum and separately rounded reciprocal. EIGF and averaged
// guided blending follow the oracle's packed reciprocal/root and scalar-tail
// arithmetic. Scalar sqrt uses f64 to reproduce sqrtss rounding.

struct TeParams {
    op: u32,
    width: u32,
    height: u32,
    stride: u32,
    width_out: u32,
    height_out: u32,
    ch: u32,
    radius: u32,
    method: u32,
    blend: u32,
    flags: u32,
    lut_last: u32,
    exposure_boost: f32,
    fulcrum: f32,
    contrast: f32,
    feathering: f32,
    sampling: f32,
    quant_min: f32,
    quant_max: f32,
    min_float: f32,
    min_ev: f32,
    lut_res: f32,
    third_boost: f32,
    half_boost: f32,
    a0: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    b1: f32,
    b2: f32,
    coefp: f32,
    coefn: f32,
    gmin: f32,
    scale_x: f32,
    scale_y: f32,
    quant_reciprocal: f32,
    reference_team: u32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read_write> scratch: array<f32>;
@group(0) @binding(3) var<storage, read> extra: array<f32>;
@group(0) @binding(4) var<storage, read> params: TeParams;
@group(0) @binding(5) var<storage, read> lut: array<f32>;
@group(0) @binding(6) var<storage, read_write> mm: array<atomic<u32>>;

fn hdiv(a: f32, b: f32) -> f32 { return df_to_f32(df_div(df_from(a), df_from(b))); }

// Oracle virtual OpenMP chunk tails use scalar SSE instead of packed estimates.
fn packed_lane(k: u32, n: u32) -> bool {
    let q = n / params.reference_team;
    let r = n % params.reference_team;
    let boundary = (q + 1u) * r;
    if (k < boundary) { return (q % 2u == 1u) || (k % (q + 1u) != q); }
    return (q % 2u == 0u) || ((k - boundary) % max(q, 1u) != q - 1u);
}
fn div_cpu(x: f32, d: f32, packed: bool) -> f32 {
    let bits = bitcast<u32>(d);
    let exp = (bits >> 23u) & 255u;
    // DXC finite-math can turn a finite/Inf quotient into a non-zero value.
    // The CPU unpacked path is a correctly rounded divide, so finite/Inf is 0.
    if (!packed) {
        if (exp == 255u && (bits & 0x7fffffu) == 0u) {
            let xb = bitcast<u32>(x);
            if (((xb >> 23u) & 255u) != 255u) {
                return bitcast<f32>((xb ^ bits) & 0x80000000u);
            }
            return bitcast<f32>(0x7fc00000u);
        }
        return hdiv(x, d);
    }
    let sign = bits & 0x80000000u;
    if (exp == 255u || exp == 0u) { return bitcast<f32>(0x7fc00000u); }
    let offset = 2u * (params.lut_last + 1u);
    let mant = bitcast<u32>(lut[offset + ((bits >> 12u) & 2047u)]);
    let r = bitcast<f32>(sign | (max(253u, exp) - exp) << 23u | select(mant, 0u, exp >= 253u));
    return ieee_mul(x, ieee_sub(ieee_add(r, r), ieee_mul(ieee_mul(d, r), r)));
}
fn sqrt_cpu(x: f32, packed: bool) -> f32 {
    if (!packed) { return ieee_sqrt(x); }
    if (x == 0.0) { return 0.0; }
    let bits = bitcast<u32>(x);
    let exp = i32((bits >> 23u) & 255u);
    let parity = (exp + 1) & 1;
    let shift = (127 + parity - exp) / 2;
    let offset = 2u * (params.lut_last + 1u) + 2048u;
    let r = bitcast<f32>(bitcast<u32>(lut[offset + u32(parity) * 2048u + ((bits >> 12u) & 2047u)]) + u32(shift * 0x800000));
    let xr = ieee_mul(x, r);
    return ieee_mul(ieee_sub(ieee_mul(r, xr), 3.0), ieee_mul(xr, -0.5));
}

fn log2_f(x: f32) -> f32 {
    return df_log2_cw(x);
}

fn ucrt_poly(m: f32) -> f32 {
    let c1 = bitcast<f32>(0x3e79a416u);
    let c3 = bitcast<f32>(0x3f754413u);
    let c4 = bitcast<f32>(0x3e8f2a5au);
    let c6 = bitcast<f32>(0x3da1a0cfu);
    let t2a = m * c1;
    let t3 = m * 1.5;
    let t2b = t2a + c3;
    let t0 = m + c4;
    let t2c = t2b * m;
    let half_m = m * 0.5;
    let t2d = t2c + c6;
    let t2 = hdiv(t2d, t0);
    let sq = t2 * t2;
    let t4 = hdiv(half_m, t2) + sq;
    let t3b = hdiv(t3, t4) + t2;
    return t3b * 0.5;
}

fn cbrt_ucrt(x: f32) -> f32 {
    let u = bitcast<u32>(x);
    let exp = (u >> 23u) & 0xffu;
    if (exp == 0u || exp == 0xffu) { return x; }
    let mant = u & 0x7fffffu;
    var m = bitcast<f32>((0x7eu << 23u) | mant);
    var bx = i32(exp) - 126;
    var edi = 0;
    let q0 = bx / 3;
    if (q0 * 3 != bx) {
        bx = bx + 1;
        edi = edi - 1;
        let q1 = bx / 3;
        if (q1 * 3 != bx) {
            bx = bx + 1;
            edi = edi - 1;
        }
    }
    if (edi != 0) {
        let mu = bitcast<u32>(m);
        let me = i32((mu >> 23u) & 0xffu) + edi;
        m = bitcast<f32>((mu & 0x807fffffu) | (u32(me) << 23u));
    }
    let y = ucrt_poly(m);
    let quot = bx / 3;
    let yu = bitcast<u32>(y);
    let ye = i32((yu >> 23u) & 0xffu) + quot;
    var out = (yu & 0x807fffffu) | (u32(ye) << 23u);
    if ((u & 0x80000000u) != 0u) { out = out | 0x80000000u; }
    return bitcast<f32>(out);
}

fn round_half_away(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let sign = bits & 0x80000000u;
    let mag = bitcast<f32>(bits & 0x7fffffffu);
    if (mag >= bitcast<f32>(0x5f000000u)) { return x; }
    let t = i32(mag + bitcast<f32>(0x3effffffu));
    return bitcast<f32>(bitcast<u32>(f32(t)) | sign);
}

fn load4(buf: u32, i: u32, ch: u32) -> vec4<f32> {
    var v = vec4<f32>(0.0);
    if (buf == 0u) {
        v.x = src[i];
        if (ch > 1u) { v.y = src[i + 1u]; }
        if (ch > 2u) { v.z = src[i + 2u]; v.w = src[i + 3u]; }
    } else {
        v.x = scratch[i];
        if (ch > 1u) { v.y = scratch[i + 1u]; }
        if (ch > 2u) { v.z = scratch[i + 2u]; v.w = scratch[i + 3u]; }
    }
    return v;
}

fn store_scratch(i: u32, v: vec4<f32>, ch: u32) {
    scratch[i] = v.x;
    if (ch > 1u) { scratch[i + 1u] = v.y; }
    if (ch > 2u) { scratch[i + 2u] = v.z; scratch[i + 3u] = v.w; }
}

fn store_scaled(i: u32, l: vec4<f32>, hits: u32, ch: u32) {
    let inv = hdiv(1.0, f32(hits));
    dst[i] = ieee_mul(l.x, inv);
    if (ch > 1u) { dst[i + 1u] = ieee_mul(l.y, inv); }
    if (ch > 2u) { dst[i + 2u] = ieee_mul(l.z, inv); dst[i + 3u] = ieee_mul(l.w, inv); }
}

fn acc_add(l: vec4<f32>, v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(ieee_add(l.x, v.x), ieee_add(l.y, v.y), ieee_add(l.z, v.z), ieee_add(l.w, v.w));
}

fn acc_sub(l: vec4<f32>, v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(ieee_sub(l.x, v.x), ieee_sub(l.y, v.y), ieee_sub(l.z, v.z), ieee_sub(l.w, v.w));
}

fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if (a >= mn) {
        if (a <= mx) { return a; }
        return mx;
    }
    return mn;
}

fn bk_min(k: u32) -> f32 { return bitcast<f32>(atomicLoad(&mm[k * 2u])); }
fn bk_max(k: u32) -> f32 { return bitcast<f32>(atomicLoad(&mm[k * 2u + 1u])); }

fn extend_bounds(k: u32, v: f32) {
    let bits = bitcast<u32>(v);
    atomicMin(&mm[k * 2u], bits);
    atomicMax(&mm[k * 2u + 1u], bits);
}

@compute @workgroup_size(16, 16, 1)
fn lum(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let base = (gid.y * params.stride + gid.x) * 4u;
    let p0 = src[base];
    let p1 = src[base + 1u];
    let p2 = src[base + 2u];
    let m = params.method;
    var raw = 0.0;
    if (m == 0u) {
        raw = ieee_mul(ieee_add(ieee_add(p2, p0), p1), params.third_boost);
    } else if (m == 1u) {
        let mx = max(max(p0, p1), p2);
        let mn = min(min(p0, p1), p2);
        raw = ieee_mul(ieee_add(mx, mn), params.half_boost);
    } else if (m == 2u) {
        raw = ieee_mul(max(max(p0, p1), p2), params.exposure_boost);
    } else if (m == 3u) {
        raw = ieee_mul(ieee_add(ieee_add(abs(p2), abs(p0)), abs(p1)), params.exposure_boost);
    } else if (m == 4u) {
        let sum = ieee_add(ieee_add(ieee_mul(p2, p2), ieee_mul(p0, p0)), ieee_mul(p1, p1));
        raw = ieee_mul(ieee_sqrt(sum), params.exposure_boost);
    } else if (m == 5u) {
        let a0 = abs(p0);
        let a1 = abs(p1);
        let a2 = abs(p2);
        let p0s = ieee_mul(p0, p0);
        let p1s = ieee_mul(p1, p1);
        let p2s = ieee_mul(p2, p2);
        let numerator = ieee_add(ieee_add(ieee_mul(a2, p2s), ieee_mul(a0, p0s)), ieee_mul(a1, p1s));
        let denominator = ieee_add(ieee_add(p0s, p2s), p1s);
        raw = hdiv(ieee_mul(params.exposure_boost, numerator), denominator);
    } else if (m == 6u) {
        let lumv = ieee_mul(ieee_mul(abs(p2), abs(p0)), abs(p1));
        raw = ieee_mul(cbrt_ucrt(lumv), params.exposure_boost);
    } else {
        return;
    }
    let shaped = max(ieee_add(ieee_mul(ieee_sub(raw, params.fulcrum), params.contrast), params.fulcrum), params.min_float);
    dst[gid.y * params.width + gid.x] = shaped;
}

@compute @workgroup_size(16, 16, 1)
fn apply(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let lumv = extra[gid.y * params.width + gid.x];
    var idx = params.lut_last;
    if (lumv >= 0.0 && lumv < 1.0) {
        let e = max(log2_f(max(lumv, params.min_float)), params.min_ev);
        let scaled = ieee_mul(ieee_sub(e, params.min_ev), params.lut_res);
        idx = min(u32(round_half_away(scaled)), params.lut_last);
        let edges = params.lut_last + 1u;
        while (idx > 0u && lumv < lut[edges + idx]) { idx -= 1u; }
        while (idx < params.lut_last && lumv >= lut[edges + idx + 1u]) { idx += 1u; }
    }
    let g = lut[idx];
    let base = (gid.y * params.stride + gid.x) * 4u;
    dst[base] = ieee_mul(g, src[base]);
    dst[base + 1u] = ieee_mul(g, src[base + 1u]);
    dst[base + 2u] = ieee_mul(g, src[base + 2u]);
    dst[base + 3u] = ieee_mul(g, src[base + 3u]);
}

@compute @workgroup_size(16, 16, 1)
fn bilinear(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width_out || gid.y >= params.height_out) { return; }
    let width_in = params.width;
    let height_in = params.height;
    if (width_in == 0u || height_in == 0u) { return; }
    let x_in = ieee_mul(f32(gid.x), params.scale_x);
    let y_in = ieee_mul(f32(gid.y), params.scale_y);
    var x_prev = u32(floor(x_in));
    var y_prev = u32(floor(y_in));
    var x_next = x_prev + 1u;
    var y_next = y_prev + 1u;
    if (x_prev >= width_in) { x_prev = width_in - 1u; }
    if (x_next >= width_in) { x_next = width_in - 1u; }
    if (y_prev >= height_in) { y_prev = height_in - 1u; }
    if (y_next >= height_in) { y_next = height_in - 1u; }
    let ch = params.ch;
    let dy_next = ieee_sub(f32(y_next), y_in);
    let dy_prev = ieee_sub(ieee_add(y_in, 1.0), f32(y_next));
    let dx_next = ieee_sub(f32(x_next), x_in);
    let dx_prev = ieee_sub(ieee_add(x_in, 1.0), f32(x_next));
    let out_i = (gid.y * params.width_out + gid.x) * ch;
    for (var c = 0u; c < ch; c = c + 1u) {
        let nw = src[(y_prev * width_in + x_prev) * ch + c];
        let ne = src[(y_prev * width_in + x_next) * ch + c];
        let se = src[(y_next * width_in + x_next) * ch + c];
        let sw = src[(y_next * width_in + x_prev) * ch + c];
        dst[out_i + c] = ieee_add(
            ieee_mul(dy_prev, ieee_add(ieee_mul(sw, dx_next), ieee_mul(se, dx_prev))),
            ieee_mul(dy_next, ieee_add(ieee_mul(nw, dx_next), ieee_mul(ne, dx_prev))),
        );
    }
}

@compute @workgroup_size(16, 16, 1)
fn pack(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.width + gid.x;
    if (params.flags == 1u) {
        let p = src[i];
        let p2 = ieee_mul(p, p);
        let base = i * params.ch;
        dst[base] = p;
        dst[base + 1u] = p2;
        extend_bounds(0u, p);
        extend_bounds(1u, p2);
        if (params.ch == 4u) {
            let m = extra[i];
            let pm = ieee_mul(p, m);
            dst[base + 2u] = m;
            dst[base + 3u] = pm;
            extend_bounds(2u, m);
            extend_bounds(3u, pm);
        }
    } else {
        let g = src[i];
        let m = extra[i];
        dst[i * 4u] = g;
        dst[i * 4u + 1u] = m;
        dst[i * 4u + 2u] = ieee_mul(g, g);
        dst[i * 4u + 3u] = ieee_mul(g, m);
    }
}

@compute @workgroup_size(1, 1, 1)
fn mm_init(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x != 0u) { return; }
    let bits = bitcast<u32>(params.gmin);
    atomicStore(&mm[0], bits);
    atomicStore(&mm[1], 0u);
    atomicStore(&mm[2], bits);
    atomicStore(&mm[3], 0u);
    atomicStore(&mm[4], bits);
    atomicStore(&mm[5], 0u);
    atomicStore(&mm[6], bits);
    atomicStore(&mm[7], 0u);
}

@compute @workgroup_size(64, 1, 1)
fn box_row(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    let row = gid.x;
    if (row >= params.height || params.width == 0u) { return; }
    let width = params.width;
    let ch = params.ch;
    let radius = params.radius;
    let row_base = row * width * ch;
    var l = vec4<f32>(0.0);
    var hits = 0u;
    let wide = min(radius, width);
    for (var x = 0u; x < wide; x = x + 1u) {
        hits = hits + 1u;
        let v = load4(0u, row_base + x * ch, ch);
        store_scratch(row_base + x * ch, v, ch);
        l = acc_add(l, v);
    }
    var x = 0u;
    loop {
        if (!(x <= radius && (x + radius) < width)) { break; }
        let np = x + radius;
        hits = hits + 1u;
        let v = load4(0u, row_base + np * ch, ch);
        store_scratch(row_base + np * ch, v, ch);
        l = acc_add(l, v);
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
    loop {
        if (!(x <= radius && x < width)) { break; }
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
    loop {
        if (!(x + radius < width)) { break; }
        let op = x - radius - 1u;
        let np = x + radius;
        let old = load4(1u, row_base + op * ch, ch);
        l = acc_sub(l, old);
        let v = load4(0u, row_base + np * ch, ch);
        store_scratch(row_base + np * ch, v, ch);
        l = acc_add(l, v);
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
    loop {
        if (!(x < width)) { break; }
        let op = x - radius - 1u;
        hits = hits - 1u;
        let old = load4(1u, row_base + op * ch, ch);
        l = acc_sub(l, old);
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
}

@compute @workgroup_size(16, 16, 1)
fn transpose(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let ch = params.ch;
    let sbase = (gid.y * params.width + gid.x) * ch;
    let dbase = (gid.x * params.height + gid.y) * ch;
    for (var c = 0u; c < ch; c = c + 1u) {
        dst[dbase + c] = src[sbase + c];
    }
}

@compute @workgroup_size(16, 16, 1)
fn var_ab(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.width + gid.x;
    let b = i * 4u;
    let i0 = src[b];
    let i1 = src[b + 1u];
    let i2 = src[b + 2u];
    let i3 = src[b + 3u];
    let d = max(ieee_sub(ieee_add(i2, params.feathering), ieee_mul(i0, i0)), 1e-15);
    let a = div_cpu(ieee_sub(i3, ieee_mul(i0, i1)), d, packed_lane(i, params.width * params.height));
    let bb = ieee_sub(i1, ieee_mul(a, i0));
    dst[i * 2u] = a;
    dst[i * 2u + 1u] = bb;
}

@compute @workgroup_size(16, 16, 1)
fn blend(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let k = gid.y * params.width + gid.x;
    let image = dst[k];
    let packed = packed_lane(k, params.width * params.height);
    let base = k * select(2u, params.ch, params.flags == 1u);
    let s0 = src[base];
    let s1 = src[base + 1u];
    var a: f32;
    var b: f32;
    var mixed: f32;
    if ((params.flags & 1u) != 0u) {
        let norm = max(ieee_mul(s0, image), 1e-6);
        let nvar = div_cpu(s1, norm, packed);
        if (params.ch == 4u) {
            let avg_m = src[base + 2u];
            let norm_m = max(ieee_mul(avg_m, extra[k]), 1e-6);
            a = div_cpu(src[base + 3u], ieee_mul(sqrt_cpu(ieee_mul(norm, norm_m), packed), ieee_add(nvar, params.feathering)), packed);
            mixed = ieee_sub(ieee_add(ieee_mul(image, a), avg_m), ieee_mul(s0, a));
        } else {
            a = div_cpu(nvar, ieee_add(nvar, params.feathering), packed);
            mixed = ieee_add(ieee_mul(s0, ieee_sub(1.0, a)), ieee_mul(image, a));
        }
    } else {
        a = s0;
        b = s1;
        mixed = ieee_add(ieee_mul(image, a), b);
    }
    if (params.blend == 0u) {
        dst[k] = select(params.min_float, mixed, mixed >= params.min_float);
    } else {
        dst[k] = sqrt_cpu(ieee_mul(image, select(params.min_float, mixed, mixed >= params.min_float)), packed);
    }
}

@compute @workgroup_size(16, 16, 1)
fn var_finish(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = (gid.y * params.width + gid.x) * params.ch;
    let avg = dst[i];
    dst[i + 1u] = ieee_sub(dst[i + 1u], ieee_mul(avg, avg));
    if (params.ch == 4u) {
        dst[i + 3u] = ieee_sub(dst[i + 3u], ieee_mul(avg, dst[i + 2u]));
    }
}

fn gauss_line(line: u32, vertical: bool) {
    let width = params.width;
    let height = params.height;
    let ch = params.ch;
    if (ch == 0u || ch > 4u) { return; }
    var xp: array<f32, 4>;
    var yb: array<f32, 4>;
    var yp: array<f32, 4>;
    var lower: array<f32, 4>;
    var upper: array<f32, 4>;
    for (var k = 0u; k < ch; k = k + 1u) {
        lower[k] = bk_min(k);
        upper[k] = bk_max(k);
        var sidx = line * ch + k;
        if (!vertical) { sidx = line * width * ch + k; }
        let s = clampf(src[sidx], lower[k], upper[k]);
        xp[k] = s;
        yb[k] = ieee_mul(s, params.coefp);
        yp[k] = yb[k];
    }
    let inner = select(width, height, vertical);
    for (var j = 0u; j < inner; j = j + 1u) {
        var offset = (j * width + line) * ch;
        if (!vertical) { offset = (line * width + j) * ch; }
        for (var k = 0u; k < ch; k = k + 1u) {
            let xc = clampf(src[offset + k], lower[k], upper[k]);
            let yc = select(
                ieee_sub(ieee_add(ieee_mul(params.a0, xc), ieee_mul(params.a1, xp[k])), ieee_add(ieee_mul(params.b1, yp[k]), ieee_mul(params.b2, yb[k]))),
                ieee_add(ieee_sub(ieee_mul(params.a0, xc), ieee_mul(params.b1, yp[k])), ieee_sub(ieee_mul(params.a1, xp[k]), ieee_mul(params.b2, yb[k]))),
                ch == 4u || k == 0u);
            dst[offset + k] = yc;
            xp[k] = xc;
            yb[k] = yp[k];
            yp[k] = yc;
        }
    }
    var xn: array<f32, 4>;
    var xa: array<f32, 4>;
    var yn: array<f32, 4>;
    var ya: array<f32, 4>;
    for (var k = 0u; k < ch; k = k + 1u) {
        var sidx = ((height - 1u) * width + line) * ch + k;
        if (!vertical) { sidx = ((line + 1u) * width - 1u) * ch + k; }
        let s = clampf(src[sidx], lower[k], upper[k]);
        xn[k] = s;
        xa[k] = s;
        yn[k] = ieee_mul(s, params.coefn);
        ya[k] = yn[k];
    }
    var j = inner - 1u;
    loop {
        var offset = (j * width + line) * ch;
        if (!vertical) { offset = (line * width + j) * ch; }
        for (var k = 0u; k < ch; k = k + 1u) {
            let xc = clampf(src[offset + k], lower[k], upper[k]);
            let yc = select(
                ieee_sub(ieee_add(ieee_mul(params.a2, xn[k]), ieee_mul(params.a3, xa[k])), ieee_add(ieee_mul(params.b1, yn[k]), ieee_mul(params.b2, ya[k]))),
                ieee_add(ieee_sub(ieee_mul(params.a2, xn[k]), ieee_mul(params.b1, yn[k])), ieee_sub(ieee_mul(params.a3, xa[k]), ieee_mul(params.b2, ya[k]))),
                ch == 4u || k == 0u);
            xa[k] = xn[k];
            xn[k] = xc;
            ya[k] = yn[k];
            yn[k] = yc;
            dst[offset + k] = ieee_add(dst[offset + k], yc);
        }
        if (j == 0u) { break; }
        j = j - 1u;
    }
}

@compute @workgroup_size(64, 1, 1)
fn gauss_col(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || params.height == 0u) { return; }
    gauss_line(gid.x, true);
}

@compute @workgroup_size(64, 1, 1)
fn gauss_row(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.height || params.width == 0u) { return; }
    gauss_line(gid.x, false);
}

@compute @workgroup_size(16, 16, 1)
fn quant(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.width + gid.x;
    if (params.sampling == 0.0) {
        dst[i] = src[i];
        return;
    }
    if (params.op > 0u) {
        let offset = 2u * (params.lut_last + 1u) + 6144u;
        var lo = 0u;
        var hi = params.op;
        while (lo + 1u < hi) {
            let mid = (lo + hi) / 2u;
            if (src[i] >= lut[offset + 2u * mid]) { lo = mid; }
            else { hi = mid; }
        }
        dst[i] = lut[offset + 2u * lo + 1u];
        return;
    }
    var q: f32;
    if (params.sampling == 1.0) {
        q = exp2(floor(log2_f(src[i])));
    } else {
        q = exp2(ieee_mul(floor(ieee_mul(log2_f(src[i]), params.quant_reciprocal)), params.sampling));
    }
    dst[i] = max(min(q, params.quant_max), params.quant_min);
}


