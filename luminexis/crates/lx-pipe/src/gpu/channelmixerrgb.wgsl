// channelmixerrgb twin of the P4-36 port.
// Forward mixes are `(M[1]·v[1] + M[0]·v[0]) + M[2]·v[2]`. The final XYZ→RGB
// site is `M[0]·v[0] + (M[1]·v[1] + M[2]·v[2])`. Divisions that are divss on
// the CPU go through f64 and back, because this GPU's f32 division is 1 ulp
// high. Widen the add/subtract after each f32 product to prevent contraction,
// then round at the original f32 boundary. Exponent 1 is identity; 0 skips pow.
// Any other gamut exponent uses the Cody-Waite pow on the precise entry.

struct CmParams {
    width: u32,
    height: u32,
    stride: u32,
    kind: u32,
    version: u32,
    clip: u32,
    grey: u32,
    pow_mode: u32,
    gamut: f32,
    p: f32,
    floorv: f32,
    norm_min: f32,
    one_third: f32,
    sqrt3: f32,
    inv_sqrt3: f32,
    pad0: f32,
    ill0: f32,
    ill1: f32,
    ill2: f32,
    ill3: f32,
    sat0: f32,
    sat1: f32,
    sat2: f32,
    sat3: f32,
    lit0: f32,
    lit1: f32,
    lit2: f32,
    lit3: f32,
    gry0: f32,
    gry1: f32,
    gry2: f32,
    gry3: f32,
    d50_0: f32,
    d50_1: f32,
    d50_2: f32,
    d50_3: f32,
    uv0: f32,
    uv1: f32,
    xy0: f32,
    xy1: f32,
    mats: array<f32, 96>,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> params: CmParams;

fn hdiv(a: f32, b: f32) -> f32 { return f32(f64(a) / f64(b)); }
fn hsqrt(x: f32) -> f32 { return f32(sqrt(f64(x))); }
fn hmul(a: f32, b: f32) -> f32 { return a * b; }
fn hadd(a: f32, b: f32) -> f32 { return f32(f64(a) + f64(b)); }
fn hsub(a: f32, b: f32) -> f32 { return f32(f64(a) - f64(b)); }

fn f64c(x: f32) -> f64 { return f64(x); }

fn nearby_i(v: f64) -> i32 {
    let two52 = f64(65536.0) * f64(65536.0) * f64(65536.0) * f64(16.0);
    let s = select(-two52, two52, v >= 0.0);
    return i32((v + s) - s);
}

fn pow2_i(n: i32) -> f64 {
    if (n >= 1023) { return f64(1e300) * f64(1e300); }
    if (n <= -1022) { return f64(0.0); }
    var e = n;
    var neg = false;
    if (e < 0) {
        neg = true;
        e = -e;
    }
    var s = f64(1.0);
    var p = f64(2.0);
    for (var i = 0u; i < 10u; i = i + 1u) {
        if ((e & 1) != 0) { s = s * p; }
        e = e >> 1;
        p = p * p;
    }
    if (neg) { s = f64(1.0) / s; }
    return s;
}

fn ln_cw(x: f64) -> f64 {
    let ln2_hi = f64(0.69314718036912382);
    let ln2_lo = f64(1.9082149292705877e-10);
    let p64 = f64(65536.0) * f64(65536.0) * f64(65536.0) * f64(65536.0);
    let p32 = f64(65536.0) * f64(65536.0);
    let p16 = f64(65536.0);
    var f = x;
    var e: i32 = 0;
    if (f >= p64) { f = f / p64; e = e + 64; }
    if (f >= p32) { f = f / p32; e = e + 32; }
    if (f >= p16) { f = f / p16; e = e + 16; }
    if (f >= 256.0) { f = f / 256.0; e = e + 8; }
    if (f >= 16.0) { f = f / 16.0; e = e + 4; }
    if (f >= 4.0) { f = f / 4.0; e = e + 2; }
    if (f >= 2.0) { f = f * 0.5; e = e + 1; }
    if (f < 1.0) {
        if (f < f64(1.0) / p64) { f = f * p64; e = e - 64; }
        if (f < f64(1.0) / p32) { f = f * p32; e = e - 32; }
        if (f < f64(1.0) / p16) { f = f * p16; e = e - 16; }
        if (f < f64(1.0) / 256.0) { f = f * 256.0; e = e - 8; }
        if (f < f64(1.0) / 16.0) { f = f * 16.0; e = e - 4; }
        if (f < 0.25) { f = f * 4.0; e = e - 2; }
        if (f < 1.0) { f = f * 2.0; e = e - 1; }
    }
    if (f > f64(1.4142135623730951)) { f = f * 0.5; e = e + 1; }
    let s = (f - 1.0) / (f + 1.0);
    let s2 = s * s;
    var term = s;
    var acc = f64(0.0);
    for (var n = 0; n < 20; n = n + 1) {
        acc = acc + term / f64(2 * n + 1);
        term = term * s2;
    }
    let ee = f64(e);
    return (f64(2.0) * acc + ee * ln2_hi) + ee * ln2_lo;
}

fn exp_cw(a: f64) -> f64 {
    let ln2_hi = f64(0.69314718036912382);
    let ln2_lo = f64(1.9082149292705877e-10);
    let inv_ln2 = f64(1.4426950408889634);
    let n = nearby_i(a * inv_ln2);
    let nf = f64(n);
    let r = (a - nf * ln2_hi) - nf * ln2_lo;
    var term = f64(1.0);
    var acc = f64(1.0);
    for (var k = 1; k < 20; k = k + 1) {
        term = term * r / f64(k);
        acc = acc + term;
    }
    return acc * pow2_i(n);
}

fn pow_ucrt(base: f32, expn: f32) -> f32 {
    if (base > 0.0) { return f32(exp_cw(f64c(expn) * ln_cw(f64c(base)))); }
    if (base == 0.0) { return 0.0; }
    return bitcast<f32>(0x7fc00000u);
}

fn mat(which: u32, c: u32, r: u32) -> f32 {
    return params.mats[which * 16u + c * 4u + r];
}

fn apply_row(which: u32, r: u32, v0: f32, v1: f32, v2: f32, back: bool) -> f32 {
    let a = hmul(mat(which, 0u, r), v0);
    let b = hmul(mat(which, 1u, r), v1);
    let c = hmul(mat(which, 2u, r), v2);
    if (back) { return hadd(a, hadd(b, c)); }
    return hadd(hadd(b, a), c);
}

fn apply4(which: u32, v: vec4<f32>, back: bool) -> vec4<f32> {
    return vec4<f32>(
        apply_row(which, 0u, v.x, v.y, v.z, back),
        apply_row(which, 1u, v.x, v.y, v.z, back),
        apply_row(which, 2u, v.x, v.y, v.z, back),
        apply_row(which, 3u, v.x, v.y, v.z, back),
    );
}

fn illum(c: u32) -> f32 {
    if (c == 0u) { return params.ill0; }
    if (c == 1u) { return params.ill1; }
    return params.ill2;
}

fn d50(c: u32) -> f32 {
    if (c == 0u) { return params.d50_0; }
    if (c == 1u) { return params.d50_1; }
    return params.d50_2;
}

fn sat(c: u32) -> f32 {
    if (c == 0u) { return params.sat0; }
    if (c == 1u) { return params.sat1; }
    if (c == 2u) { return params.sat2; }
    return params.sat3;
}

fn lit(c: u32) -> f32 {
    if (c == 0u) { return params.lit0; }
    if (c == 1u) { return params.lit1; }
    if (c == 2u) { return params.lit2; }
    return params.lit3;
}

fn gry(c: u32) -> f32 {
    if (c == 0u) { return params.gry0; }
    if (c == 1u) { return params.gry1; }
    return params.gry2;
}

fn adapt_lane(v: f32, c: u32, mul_first: bool) -> f32 {
    let ill = illum(c);
    let d = d50(c);
    if (mul_first) { return hdiv(hmul(v, d), ill); }
    return hmul(d, hdiv(v, ill));
}

fn adapt3(v: vec4<f32>, mul_first: bool) -> vec4<f32> {
    return vec4<f32>(
        adapt_lane(v.x, 0u, mul_first),
        adapt_lane(v.y, 1u, mul_first),
        adapt_lane(v.z, 2u, mul_first),
        v.w,
    );
}

fn floor4(v: vec4<f32>) -> vec4<f32> {
    let f = params.floorv;
    return vec4<f32>(max(v.x, f), max(v.y, f), max(v.z, f), max(v.w, f));
}

fn clip0(v: vec4<f32>) -> vec4<f32> {
    if (params.clip == 0u) { return v; }
    return vec4<f32>(max(v.x, 0.0), max(v.y, 0.0), max(v.z, 0.0), max(v.w, 0.0));
}

fn dot3(a0: f32, a1: f32, a2: f32, b0: f32, b1: f32, b2: f32) -> f32 {
    let p0 = hmul(a0, b0);
    let p1 = hmul(a1, b1);
    let p2 = hmul(a2, b2);
    return hadd(hadd(p2, p0), p1);
}

fn gamut_of(x: f32, y: f32, z: f32, use_pow: bool) -> vec3<f32> {
    let sum = hadd(hadd(x, y), z);
    var cx: f32;
    var cy: f32;
    if (sum > 0.0) {
        cx = hdiv(x, sum);
        cy = hdiv(y, sum);
    } else {
        cx = params.xy0;
        cy = params.xy1;
    }
    let cz = y;
    let den_uv = hadd(hadd(hmul(-2.0, cx), hmul(12.0, cy)), 3.0);
    let u = hdiv(hmul(4.0, cx), den_uv);
    let v = hdiv(hmul(9.0, cy), den_uv);
    let du = hsub(params.uv0, u);
    let dv = hsub(params.uv1, v);
    let big = hmul(hadd(hmul(du, du), hmul(dv, dv)), cz);
    let compression = params.gamut;
    var corr = 0.0;
    if (compression == 0.0) {
        corr = 0.0;
    } else if (compression == 1.0) {
        corr = big;
    } else if (use_pow) {
        corr = pow_ucrt(big, compression);
    } else {
        corr = pow(big, compression);
    }
    let tmp_u = hadd(hmul(corr, du), u);
    let tmp_v = hadd(hmul(corr, dv), v);
    var ou: f32;
    var ov: f32;
    if (u > params.uv0) { ou = max(tmp_u, params.uv0); } else { ou = min(tmp_u, params.uv0); }
    if (v > params.uv1) { ov = max(tmp_v, params.uv1); } else { ov = min(tmp_v, params.uv1); }
    let den_xy = hsub(hadd(hmul(6.0, ou), 12.0), hmul(16.0, ov));
    var ox = hdiv(hmul(9.0, ou), den_xy);
    var oy = hdiv(hmul(4.0, ov), den_xy);
    let oz = cz;
    if (params.clip != 0u) {
        ox = max(ox, 0.0);
        oy = max(oy, 0.0);
    }
    oy = max(oy, params.norm_min);
    let scale = hadd(ox, oy);
    if (scale >= 1.0) {
        ox = hdiv(ox, scale);
        oy = hdiv(oy, scale);
    }
    if (oy == 0.0) { return vec3<f32>(0.0, 0.0, 0.0); }
    let xx = hdiv(hmul(ox, oz), oy);
    let zz = hdiv(hmul(hsub(1.0, hadd(ox, oy)), oz), oy);
    return vec3<f32>(xx, oz, zz);
}

fn luma_of(v: vec4<f32>) -> vec4<f32> {
    let r2 = hmul(v.x, v.x);
    let g2 = hmul(v.y, v.y);
    let b2 = hmul(v.z, v.z);
    var norm = max(hsqrt(hadd(hadd(b2, g2), r2)), params.norm_min);
    let avg = max(hmul(hadd(hadd(v.y, v.z), v.x), params.one_third), params.norm_min);
    if (!(norm > 0.0) || !(avg > 0.0)) { return v; }
    let mix = dot3(v.x, v.y, v.z, params.lit0, params.lit1, params.lit2);
    var o0: f32;
    var o1: f32;
    var o2: f32;
    if (params.version == 2u) {
        let scale = hdiv(params.sqrt3, norm);
        o0 = hmul(v.x, scale);
        o1 = hmul(v.y, scale);
        o2 = hmul(v.z, scale);
        norm = hmul(norm, params.inv_sqrt3);
    } else {
        let inv = hdiv(1.0, norm);
        o0 = hmul(v.x, inv);
        o1 = hmul(v.y, inv);
        o2 = hmul(v.z, inv);
    }
    var coeff: f32;
    if (params.version == 0u) {
        let d0 = hsub(1.0, o0);
        let d1 = hsub(1.0, o1);
        let d2 = hsub(1.0, o2);
        coeff = hadd(hadd(hmul(hmul(d0, d0), sat(0u)), hmul(hmul(d1, d1), sat(1u))), hmul(hmul(d2, d2), sat(2u)));
    } else {
        coeff = hmul(dot3(o0, o1, o2, params.sat0, params.sat1, params.sat2), params.one_third);
    }
    let m0 = select(0.0, o0, o0 < 0.0);
    let m1 = select(0.0, o1, o1 < 0.0);
    let m2 = select(0.0, o2, o2 < 0.0);
    o0 = max(hadd(hmul(hsub(1.0, o0), coeff), o0), m0);
    o1 = max(hadd(hmul(hsub(1.0, o1), coeff), o1), m1);
    o2 = max(hadd(hmul(hsub(1.0, o2), coeff), o2), m2);
    if (params.version == 2u) {
        let rr = hmul(o0, o0);
        let gg = hmul(o1, o1);
        let bb = hmul(o2, o2);
        let euc = max(hsqrt(hadd(bb, hadd(gg, rr))), params.norm_min);
        norm = hdiv(hmul(norm, params.sqrt3), euc);
    }
    norm = hmul(norm, max(hadd(1.0, hdiv(mix, avg)), 0.0));
    return vec4<f32>(hmul(o0, norm), hmul(o1, norm), hmul(o2, norm), v.w);
}

fn shade(px: vec4<f32>, use_pow: bool) -> vec4<f32> {
    let orig_a = px.w;
    var v = floor4(px);
    let kind = params.kind;
    if (kind == 0u) {
        v = adapt3(apply4(1u, v, false), false);
    } else if (kind == 1u) {
        v = adapt3(apply4(1u, v, false), true);
    } else if (kind == 3u) {
        v = adapt3(apply4(0u, v, false), true);
    }
    v = clip0(apply4(2u, v, false));
    let g = gamut_of(v.x, v.y, v.z, use_pow);
    var basis = vec4<f32>(g.x, g.y, g.z, v.w);
    if (kind == 0u || kind == 1u) {
        basis = apply4(4u, basis, false);
        basis.w = v.w;
    } else if (kind == 4u) {
        basis = apply4(3u, basis, false);
    }
    basis = clip0(basis);
    var mixed = clip0(luma_of(basis));
    var out: vec4<f32>;
    if (params.grey != 0u) {
        let gmix = max(dot3(mixed.x, mixed.y, mixed.z, params.gry0, params.gry1, params.gry2), 0.0);
        out = vec4<f32>(gmix, gmix, gmix, mixed.w);
    } else {
        var xyz = mixed;
        if (kind == 0u || kind == 1u) {
            xyz = apply4(5u, mixed, false);
            xyz.w = mixed.w;
        } else if (kind == 4u) {
            xyz = apply4(0u, mixed, false);
        }
        xyz = clip0(xyz);
        out = apply4(3u, xyz, true);
        out = clip0(out);
    }
    out.w = orig_a;
    return out;
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let base = (gid.y * params.stride + gid.x) * 4u;
    let px = vec4<f32>(src[base], src[base + 1u], src[base + 2u], src[base + 3u]);
    let out = shade(px, false);
    dst[base] = out.x;
    dst[base + 1u] = out.y;
    dst[base + 2u] = out.z;
    dst[base + 3u] = out.w;
}

@compute @workgroup_size(16, 16, 1)
fn cs_precise(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let base = (gid.y * params.stride + gid.x) * 4u;
    let px = vec4<f32>(src[base], src[base + 1u], src[base + 2u], src[base + 3u]);
    let out = shade(px, true);
    dst[base] = out.x;
    dst[base + 1u] = out.y;
    dst[base + 2u] = out.z;
    dst[base + 3u] = out.w;
}
