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

// LCh and directional inpaint. Each dispatch covers a bounded tile.
// Workgroup X is 32 and Y is 1, so a local row id is not a sensor row.

struct HlParams {
    op: u32,
    linear: u32,
    width: u32,
    height: u32,
    stride: u32,
    out_w: u32,
    out_h: u32,
    out_stride: u32,
    filters: u32,
    mwidth: u32,
    mheight: u32,
    msize: u32,
    bands: u32,
    per: u32,
    in_x: i32,
    in_y: i32,
    out_x: i32,
    out_y: i32,
    clear_n: u32,
    clear_span: u32,
    passthru: u32,
    pad_u: u32,
    clip0: f32,
    clip1: f32,
    clip2: f32,
    clip3: f32,
    corr0: f32,
    corr1: f32,
    corr2: f32,
    corr3: f32,
    lo0: f32,
    lo1: f32,
    lo2: f32,
    lo3: f32,
    gate: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
    pad3: f32,
    pad4: f32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> params: HlParams;
@group(0) @binding(3) var<storage, read> xt: array<u32>;
@group(0) @binding(4) var<storage, read_write> scan_state: array<vec4<f32>>;

fn component(v: vec3<f32>, c: u32) -> f32 {
    if c == 0u { return v.r; }
    if c == 1u { return v.g; }
    if c == 2u { return v.b; }
    return 0.0;
}

fn hadd(a: f32, b: f32) -> f32 { return ieee_add(a, b); }
fn hsub(a: f32, b: f32) -> f32 { return ieee_sub(a, b); }
fn hmul(a: f32, b: f32) -> f32 { return ieee_mul(a, b); }

fn clip_at(c: u32) -> f32 {
    if (c == 0u) { return params.clip0; }
    if (c == 1u) { return params.clip1; }
    if (c == 2u) { return params.clip2; }
    return params.clip3;
}

fn fcol(row: u32, col: u32) -> u32 {
    if (params.filters == 9u) {
        let irow = (row + 600u) % 6u;
        let icol = (col + 600u) % 6u;
        return xt[irow * 6u + icol];
    }
    let r = (row << 1u) & 14u;
    let c = col & 1u;
    return (params.filters >> ((r + c) << 1u)) & 3u;
}

fn lch_reconstruct(rgb: vec3<f32>, original: vec3<f32>) -> vec3<f32> {
    let l = hmul(hadd(hadd(rgb.r, rgb.g), rgb.b), 0.3333333333333333);
    var c = ieee_mul(hsub(rgb.r, rgb.g), 1.7320508075688772935);
    var h = hsub(hsub(hmul(2.0, rgb.b), rgb.g), rgb.r);
    if rgb.r != rgb.g && rgb.g != rgb.b {
        let co = ieee_mul(hsub(original.r, original.g), 1.7320508075688772935);
        let ho = hsub(hsub(hmul(2.0, original.b), original.g), original.r);
        let ratio = sqrt(hadd(hmul(ho, ho), hmul(co, co)) / hadd(hmul(h, h), hmul(c, c)));
        c = hmul(c, ratio);
        h = hmul(h, ratio);
    }
    let base = hsub(l, hmul(h, 0.1666666666666667));
    let chroma = ieee_mul(c, 0.28867513459481288225);
    return vec3<f32>(ieee_add(base, chroma), ieee_sub(base, chroma), hadd(l, hmul(h, 0.3333333333333333)));
}

fn lch_at(x: u32, y: u32) {
    if x >= params.out_w || y >= params.out_h { return; }
    let xt_sensor = params.filters == 9u;
    let stride = select(params.out_w, params.stride, xt_sensor);
    let k = y * stride + x;
    let val = src[k];
    let clip = params.clip0;
    let o = y * params.out_stride + x;
    if !xt_sensor {
        if x + 1u == params.out_w || y + 1u == params.out_h {
            dst[o] = min(val, clip);
            return;
        }
        var rgb = vec3<f32>(0.0, -3.402823466e38, 0.0);
        var gmin = 3.402823466e38;
        var clipped = false;
        for (var dy = 0u; dy < 2u; dy++) {
            let j = y + dy;
            for (var dx = 0u; dx < 2u; dx++) {
                let i = x + dx;
                let v = src[j * stride + i];
                clipped = clipped || v > clip;
                let c = fcol(j, i);
                if c == 1u {
                    gmin = min(gmin, v);
                    rgb.g = max(rgb.g, v);
                } else if c == 0u { rgb.r = v; }
                else if c == 2u { rgb.b = v; }
            }
        }
        dst[o] = val;
        if clipped {
            let color = fcol(y, x);
            dst[o] = 0.0;
            if color < 3u {
                dst[o] = component(lch_reconstruct(rgb, min(vec3<f32>(rgb.r, gmin, rgb.b), vec3<f32>(clip))), color);
            }
        }
        return;
    }
    if x < 2u || y < 2u || x + 2u >= params.out_w || y + 2u >= params.out_h {
        dst[o] = min(val, clip);
        return;
    }
    var ring = false;
    for (var dy = 0u; dy < 3u; dy++) {
        let j = y - 1u + dy;
        for (var dx = 0u; dx < 3u; dx++) {
            let i = x - 2u + dx;
            ring = ring || src[j * stride + i] > clip;
        }
    }
    var clipped = ring;
    if val <= clip && ring {
        for (var dy = 0u; dy < 3u; dy++) {
            let top = y - 2u + dy;
            for (var dx = 0u; dx < 3u; dx++) {
                let left = x - 2u + dx;
                var any_clip = false;
                for (var ky = 0u; ky < 3u; ky++) {
                    let j = top + ky;
                    for (var kx = 0u; kx < 3u; kx++) {
                        let i = left + kx;
                        any_clip = any_clip || src[j * stride + i] > clip;
                    }
                }
                clipped = clipped && any_clip;
            }
        }
    }
    if val <= clip && !clipped { dst[o] = val; return; }
    var mean = array<f32, 3>(0.0, 0.0, 0.0);
    var maximum = array<f32, 3>(-3.402823466e38, -3.402823466e38, -3.402823466e38);
    var count = array<f32, 3>(0.0, 0.0, 0.0);
    for (var dy = 0u; dy < 3u; dy++) {
        let j = y - 1u + dy;
        for (var dx = 0u; dx < 3u; dx++) {
            let i = x - 1u + dx;
            let c = fcol(j, i);
            let v = src[j * stride + i];
            if c >= 3u { return; }
            mean[c] = hadd(mean[c], v);
            maximum[c] = max(maximum[c], v);
            count[c] += 1.0;
        }
    }
    let rgb = vec3<f32>(maximum[0], maximum[1], maximum[2]);
    let avg = vec3<f32>(mean[0], mean[1], mean[2]) / vec3<f32>(count[0], count[1], count[2]);
    dst[o] = component(lch_reconstruct(rgb, min(avg, vec3<f32>(clip))), fcol(y,x));
}

// Explicit scalar selection avoids the NVIDIA Vulkan compiler crash from
// dynamically indexing the scan ratio arrays in the bounded inpaint loop.
fn ratio_offset(a: u32, b: u32) -> i32 {
    if a == b { return 0; }
    let magnitude = i32(a + b);
    return select(magnitude, -magnitude, a < b);
}

fn ratio_at(v: vec4<f32>, i: u32) -> f32 {
    if i == 0u { return v.x; }
    if i == 1u { return v.y; }
    if i == 2u { return v.z; }
    return v.w;
}

fn inpaint_line(line: u32, vertical: bool) {
    let lines = select(params.out_h, params.out_w, vertical);
    let length = select(params.out_w, params.out_h, vertical);
    if line >= lines { return; }
    let w = i32(params.out_w);
    let h = i32(params.out_h);
    let xt_sensor = params.filters == 9u;
    let stride = select(w, i32(params.stride), xt_sensor);
    let clip_max = max(max(params.clip0, params.clip1), params.clip2);

    {
        let reverse = params.pad_u;
        let scan_pass = select(0u, 2u, vertical) + reverse;
        let dir = select(1, -1, reverse == 1u);
        let offset = select(dir, dir * w, vertical);
        let cross = select(w, 1, vertical);
        var ratio = 1.0;
        var ratios = vec4<f32>(1.0);
        if params.clear_span != 0u {
            let saved = scan_state[line];
            ratio = saved.x;
            ratios = saved;
        }
        for (var local = 0u; local < 64u; local++) {
            let step = params.clear_span + local;
            if step >= length { break; }
            let k = select(step, length - 1u - step, reverse == 1u);
            let j = i32(select(line, k, vertical));
            let i = i32(select(k, line, vertical));
            let p = j * stride + i;
            let o = u32(j * w + i);
            let value = src[u32(p)];
            if i == 0 || j == 0 || i == w - 1 || j == h - 1 {
                if scan_pass == 3u { dst[o] = select(value, min(value, clip_max), xt_sensor); }
                continue;
            }
            let f0 = fcol(u32(j), u32(i));
            let nd = select(1, dir, xt_sensor);
            let f1 = fcol(u32(j + select(0, nd, vertical)), u32(i + select(nd, 0, vertical)));
            let c0 = clip_at(f0);
            let c1 = clip_at(f1);
            let next = src[u32(p + offset)];
            let unclipped = value < c0 && value > 1e-5 && next < c1 && next > 1e-5;
            var add = 0.0;
            if xt_sensor {
                if f0 >= 3u || f1 >= 3u { return; }
                if f0 != f1 && unclipped {
                    let r = ratio_offset(f0, f1);
                    let idx = u32(abs(r));
                    let sample = select(value / next, next / value, r > 0);
                    let updated = hmul(hadd(hmul(3.0, ratio_at(ratios, idx)), sample), 0.25);
                    if idx == 1u { ratios.y = updated; }
                    else if idx == 2u { ratios.z = updated; }
                    else if idx == 3u { ratios.w = updated; }
                }
                if value >= c0 - 1e-5 {
                    var neighbour = next;
                    var f = f1;
                    if f0 == f1 {
                        let lj = j + select(-1, dir, vertical);
                        let li = i + select(dir, -1, vertical);
                        let fl = fcol(u32(lj), u32(li));
                        if fl != f0 {
                            neighbour = src[u32(p + offset - cross)];
                            f = fl;
                        } else {
                            neighbour = src[u32(p + offset + cross)];
                            f = fcol(u32(j + select(1, dir, vertical)), u32(i + select(dir, 1, vertical)));
                        }
                    }
                    let limit = max(c0, clip_at(f));
                    if f >= 3u { return; }
                    let r = ratio_offset(f0, f);
                    add = limit;
                    if neighbour < clip_at(f) - 1e-5 {
                        if r > 0 { add = min(neighbour / ratio_at(ratios, u32(r)), limit); }
                        else { add = min(hmul(neighbour, ratio_at(ratios, u32(-r))), limit); }
                    }
                }
            } else {
                if unclipped {
                    let sample = select(next / value, value / next, (k & 1u) != 0u);
                    ratio = hmul(hadd(hmul(3.0, ratio), sample), 0.25);
                }
                if value >= c0 - 1e-5 {
                    add = select(next / ratio, hmul(next, ratio), (k & 1u) != 0u);
                    if next >= c1 - 1e-5 { add = max(c0, c1); }
                }
            }
            if value >= c0 - 1e-5 {
                if scan_pass == 0u { dst[o] = add; }
                else if scan_pass == 3u {
                    let avg = hmul(hadd(dst[o], add), 0.25);
                    dst[o] = select(avg, min(avg, clip_max), xt_sensor);
                } else { dst[o] = hadd(dst[o], add); }
            } else if scan_pass == 3u { dst[o] = value; }
        }
        if xt_sensor { scan_state[line] = ratios; }
        else { scan_state[line] = vec4<f32>(ratio); }
    }
}
@compute @workgroup_size(32, 1, 1)
fn lch(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    lch_at(gid.x + params.clear_n, gid.y + params.clear_span);
}

@compute @workgroup_size(32, 1, 1)
fn inpaint(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    inpaint_line(gid.x + params.clear_n, params.op == 11u);
}
