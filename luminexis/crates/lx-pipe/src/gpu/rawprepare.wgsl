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

// rawprepare twin. `(sample - sub[id]) / div[id]`, then one bilinear gain.
// Sites use the global output pixel plus the crop, never the workgroup-local id.
// Workgroup height is 1, so a local row id cannot impersonate the sensor row.

struct RpParams {
    width: u32,
    height: u32,
    in_stride: u32,
    out_stride: u32,
    read_x: u32,
    read_y: u32,
    crop_x: u32,
    crop_y: u32,
    out_x: u32,
    out_y: u32,
    site_x: u32,
    site_y: u32,
    channels: u32,
    mosaic: u32,
    apply_gain: u32,
    map_h: u32,
    map_w: u32,
    sub0: f32,
    sub1: f32,
    sub2: f32,
    sub3: f32,
    div0: f32,
    div1: f32,
    div2: f32,
    div3: f32,
    im_to_rel_x: f32,
    im_to_rel_y: f32,
    rel_to_map_x: f32,
    rel_to_map_y: f32,
    origin_h: f32,
    origin_v: f32,
    off0: u32,
    off1: u32,
    off2: u32,
    off3: u32,
    mw0: u32,
    mw1: u32,
    mw2: u32,
    mw3: u32,
    gain_len: u32,
    packed_u16: u32,
    pad_g1: u32,
    pad_g2: u32,
    pad_g3: u32,
}

@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> params: RpParams;
@group(0) @binding(3) var<storage, read> gain: array<f32>;

fn hsub(a: f32, b: f32) -> f32 { return ieee_sub(a, b); }
// This GPU's f32 division is not divss (it sits 1 ulp high). The f64 quotient
// rounded back matches the CPU on the values rawprepare actually divides.
fn hdiv(a: f32, b: f32) -> f32 { return ieee_div(a, b); }

fn read_sample(index: u32) -> f32 {
    if (params.packed_u16 != 0u) {
        let word = src[index >> 1u];
        return f32((word >> ((index & 1u) * 16u)) & 0xffffu);
    }
    return bitcast<f32>(src[index]);
}

fn sub_at(id: u32) -> f32 {
    if (id == 0u) { return params.sub0; }
    if (id == 1u) { return params.sub1; }
    if (id == 2u) { return params.sub2; }
    return params.sub3;
}

fn div_at(id: u32) -> f32 {
    if (id == 0u) { return params.div0; }
    if (id == 1u) { return params.div1; }
    if (id == 2u) { return params.div2; }
    return params.div3;
}

fn off_at(id: u32) -> u32 {
    if (id == 0u) { return params.off0; }
    if (id == 1u) { return params.off1; }
    if (id == 2u) { return params.off2; }
    return params.off3;
}

fn mw_at(id: u32) -> u32 {
    if (id == 0u) { return params.mw0; }
    if (id == 1u) { return params.mw1; }
    if (id == 2u) { return params.mw2; }
    return params.mw3;
}

fn site_of(row: u32, col: u32) -> u32 {
    let sy = (row + params.out_y + params.site_y) & 1u;
    let sx = (col + params.out_x + params.site_x) & 1u;
    return (sy << 1u) + sx;
}

fn gain_of(id: u32, row: u32, col: u32) -> f32 {
    let map_h = params.map_h;
    let map_w = params.map_w;
    if (map_h == 0u || map_w == 0u) { return 1.0; }
    let y_map = clamp(
        (f32(params.out_y + params.crop_y + row) * params.im_to_rel_y - params.origin_v) * params.rel_to_map_y,
        0.0,
        f32(map_h),
    );
    let x_map = clamp(
        (f32(params.out_x + params.crop_x + col) * params.im_to_rel_x - params.origin_h) * params.rel_to_map_x,
        0.0,
        f32(map_w),
    );
    let y_i0 = min(u32(y_map), map_h - 1u);
    let y_i1 = min(y_i0 + 1u, map_h - 1u);
    let x_i0 = min(u32(x_map), map_w - 1u);
    let x_i1 = min(x_i0 + 1u, map_w - 1u);
    let y_frac = y_map - f32(y_i0);
    let x_frac = x_map - f32(x_i0);
    let mw = mw_at(id);
    let off = off_at(id);
    if (mw == 0u) { return 1.0; }
    let i00 = y_i0 * mw + x_i0;
    let i01 = y_i0 * mw + x_i1;
    let i10 = y_i1 * mw + x_i0;
    let i11 = y_i1 * mw + x_i1;
    if (off + i11 >= params.gain_len) { return 1.0; }
    let top = (1.0 - x_frac) * gain[off + i00] + x_frac * gain[off + i01];
    let bot = (1.0 - x_frac) * gain[off + i10] + x_frac * gain[off + i11];
    return (1.0 - y_frac) * top + y_frac * bot;
}

@compute @workgroup_size(32, 1, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let row = gid.y;
    let col = gid.x;
    let ch = params.channels;
    let pin_px = params.in_stride * (row + params.read_y) + params.read_x + col;
    let out_px = row * params.out_stride + col;
    for (var c = 0u; c < ch; c = c + 1u) {
        var id = c;
        if (params.mosaic == 1u) { id = site_of(row, col); }
        let sample = read_sample(pin_px * ch + c);
        let diff = hsub(sample, sub_at(id));
        var v = hdiv(diff, div_at(id));
        if (params.apply_gain == 1u) {
            v = v * gain_of(id, row, col);
        }
        dst[out_px * ch + c] = v;
    }
}
