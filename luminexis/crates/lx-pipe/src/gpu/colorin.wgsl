// colorin twin. Matrix sums follow the port's association, with no fused
// multiply-add. The cube root is the UCRT `cbrtf` polynomial (range-reduce,
// one rational step, exponent restore), not a correctly rounded f64 cbrt.
// The unbounded shaper uses a Cody-Waite f64 log/exp cast back to f32, which
// matches UCRT `powf` on the sRGB fit. `mode` is chosen once per frame:
// 0 copy, 1 matrix, 2 LUT then matrix.

struct CinParams {
    width: u32,
    height: u32,
    stride: u32,
    mode: u32,
    blue: u32,
    clip: u32,
    sum_n: u32,
    sum_l: u32,
    corr0: f32,
    corr1: f32,
    corr2: f32,
    corr3: f32,
    d50_0: f32,
    d50_1: f32,
    d50_2: f32,
    epsilon: f32,
    kappa: f32,
    inv_116: f32,
    blue_gain: f32,
    rec2020: u32,
    cm: array<f32, 16>,
    nm: array<f32, 16>,
    lm: array<f32, 16>,
    unb: array<f32, 12>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> params: CinParams;
@group(0) @binding(3) var<storage, read> lut: array<f32>;

fn hadd(a: f32, b: f32) -> f32 { return f32(f64(a) + f64(b)); }
fn hsub(a: f32, b: f32) -> f32 { return f32(f64(a) - f64(b)); }
fn hmul(a: f32, b: f32) -> f32 { return f32(f64(a) * f64(b)); }
fn hdiv(a: f32, b: f32) -> f32 { return f32(f64(a) / f64(b)); }

fn ucrt_poly(m: f32) -> f32 {
    let c1 = bitcast<f32>(0x3e79a416u);
    let c3 = bitcast<f32>(0x3f754413u);
    let c4 = bitcast<f32>(0x3e8f2a5au);
    let c6 = bitcast<f32>(0x3da1a0cfu);
    let t2a = hmul(m, c1);
    let t3 = hmul(m, 1.5);
    let t2b = hadd(t2a, c3);
    let t0 = hadd(m, c4);
    let t2c = hmul(t2b, m);
    let half_m = hmul(m, 0.5);
    let t2d = hadd(t2c, c6);
    let t2 = hdiv(t2d, t0);
    let sq = hmul(t2, t2);
    let t4 = hadd(hdiv(half_m, t2), sq);
    let t3b = hadd(hdiv(t3, t4), t2);
    return hmul(t3b, 0.5);
}

fn cbrt_ucrt(x: f32) -> f32 {
    let u = bitcast<u32>(x);
    let exp = (u >> 23u) & 0xffu;
    if (exp == 0u || exp == 0xffu) { return x; }
    let mant = u & 0x7fffffu;
    var m = bitcast<f32>((0x7eu << 23u) | mant);
    var bx = i32(exp) - 126;
    var edi = 0;
    // A multiple of 3 is at most two increments away. Unrolled so the SPIR-V
    // has no data-dependent loop; this driver's compiler faults on one here.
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

fn lab_f(x: f32) -> f32 {
    if (x > params.epsilon) { return cbrt_ucrt(x); }
    return hmul(hadd(hmul(params.kappa, x), 16.0), params.inv_116);
}

fn sum3(a: f32, b: f32, c: f32, sum: u32) -> f32 {
    if (sum == 1u) { return hadd(hadd(c, b), a); }
    if (sum == 2u) { return hadd(a, hadd(c, b)); }
    return hadd(hadd(b, a), c);
}

fn mat_at(which: u32, i: u32) -> f32 {
    if (which == 0u) { return params.cm[i]; }
    if (which == 1u) { return params.nm[i]; }
    return params.lm[i];
}

fn row_of(which: u32, r: u32, cam0: f32, cam1: f32, cam2: f32, sum: u32) -> f32 {
    let a = hmul(mat_at(which, r * 4u), cam0);
    let b = hmul(mat_at(which, r * 4u + 1u), cam1);
    let c = hmul(mat_at(which, r * 4u + 2u), cam2);
    return sum3(a, b, c, sum);
}

fn f64c(x: f32) -> f64 { return f64(x); }

fn nearby_i(v: f64) -> i32 {
    // 2^52. Adding it rounds a finite value to an integer, ties to even.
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
    // Cody-Waite ln2 split. The series is artanh on the reduced significand.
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
    if (!(base > 0.0)) { return 0.0; }
    return f32(exp_cw(f64c(expn) * ln_cw(f64c(base))));
}

fn shaped(c: u32, v: f32) -> f32 {
    let base = c * 65536u;
    if (lut[base] < 0.0) { return v; }
    if (v < 1.0) {
        var z = v;
        if (z < 0.0) { z = 0.0; }
        let ft = hmul(z, 65535.0);
        let t = u32(ft);
        let f = hsub(ft, f32(t));
        let l1 = lut[base + t];
        let l2 = lut[base + t + 1u];
        return hadd(hmul(l1, hsub(1.0, f)), hmul(l2, f));
    }
    let a = params.unb[c * 4u];
    let b = params.unb[c * 4u + 1u];
    let g = params.unb[c * 4u + 2u];
    return hmul(b, pow_ucrt(hmul(v, a), g));
}

fn clip01(v: f32) -> f32 {
    var x = v;
    if (x < 0.0) { x = 0.0; }
    if (x > 1.0) { x = 1.0; }
    return x;
}

fn to_lab(x0: f32, x1: f32, x2: f32) -> vec4<f32> {
    let f0 = lab_f(hmul(x0, params.d50_0));
    let f1 = lab_f(hmul(x1, params.d50_1));
    let f2 = lab_f(hmul(x2, params.d50_2));
    let l = hsub(hmul(116.0, f1), 16.0);
    let a = hmul(500.0, hsub(f0, f1));
    let b = hmul(-200.0, hsub(f2, f1));
    return vec4<f32>(l, a, b, 0.0);
}

// The export-type history pipe converts the Lab colorin result to the
// LCMS-built linear Rec.2020 working profile before channelmixerrgb.
fn lab_inverse(x: f32) -> f32 {
    if (x > 6.0 / 29.0) { return hmul(hmul(x, x), x); }
    return hmul(hadd(hmul(116.0, x), -16.0), 1.0 / (24389.0 / 27.0));
}

fn rec2020_dot(xyz: vec3<f32>, row: vec3<u32>) -> f32 {
    return hadd(hadd(hmul(xyz.x, bitcast<f32>(row.x)), hmul(xyz.y, bitcast<f32>(row.y))),
        hmul(xyz.z, bitcast<f32>(row.z)));
}

fn lab_to_rec2020(lab: vec4<f32>) -> vec4<f32> {
    let fy = hmul(hadd(lab.x, 16.0), 1.0 / 116.0);
    let fx = hadd(hmul(lab.y, 1.0 / 500.0), fy);
    let fz = hadd(hmul(lab.z, -1.0 / 200.0), fy);
    let xyz = vec3<f32>(hmul(0.9642, lab_inverse(fx)), lab_inverse(fy), hmul(0.8249, lab_inverse(fz)));
    return vec4<f32>(
        rec2020_dot(xyz, vec3<u32>(0x3fd2d919u, 0xbec98954u, 0xbe71a27bu)),
        rec2020_dot(xyz, vec3<u32>(0xbf2ebff7u, 0x3fd2e4dfu, 0x3c51edd2u)),
        rec2020_dot(xyz, vec3<u32>(0x3cf320b1u, 0xbd80e9c0u, 0x3fa07f4du)),
        0.0);
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.stride + gid.x;
    if (params.mode == 3u) {
        dst[i] = vec4<f32>(0.0, 0.0, 0.0, 0.0);
        return;
    }
    let p = src[i];
    if (params.mode == 0u) {
        dst[i] = p;
        return;
    }
    var cam0 = p.x;
    var cam1 = p.y;
    var cam2 = p.z;
    if (params.blue == 0u) {
        cam0 = hmul(p.x, params.corr0);
        cam1 = hmul(p.y, params.corr1);
        cam2 = hmul(p.z, params.corr2);
    }
    if (params.mode == 2u) {
        cam0 = shaped(0u, cam0);
        cam1 = shaped(1u, cam1);
        cam2 = shaped(2u, cam2);
    }
    if (params.blue == 1u) {
        let yy = hadd(hadd(cam0, cam1), cam2);
        if (yy > 0.0) {
            let zz = hdiv(cam2, yy);
            if (zz > 0.5) {
                var lim = hadd(yy, yy);
                if (lim > 1.0) { lim = 1.0; }
                let t = hmul(hmul(hsub(zz, 0.5), params.blue_gain), lim);
                cam1 = hadd(cam1, t);
                cam2 = hsub(cam2, t);
            }
        }
    }
    var x0: f32;
    var x1: f32;
    var x2: f32;
    if (params.clip == 0u) {
        x0 = row_of(0u, 0u, cam0, cam1, cam2, params.sum_n);
        x1 = row_of(0u, 1u, cam0, cam1, cam2, params.sum_n);
        x2 = row_of(0u, 2u, cam0, cam1, cam2, params.sum_n);
    } else {
        let n0 = clip01(row_of(1u, 0u, cam0, cam1, cam2, params.sum_n));
        let n1 = clip01(row_of(1u, 1u, cam0, cam1, cam2, params.sum_n));
        let n2 = clip01(row_of(1u, 2u, cam0, cam1, cam2, params.sum_n));
        x0 = row_of(2u, 0u, n0, n1, n2, params.sum_l);
        x1 = row_of(2u, 1u, n0, n1, n2, params.sum_l);
        x2 = row_of(2u, 2u, n0, n1, n2, params.sum_l);
    }
    let lab = to_lab(x0, x1, x2);
    if (params.rec2020 != 0u) {
        dst[i] = lab_to_rec2020(lab);
    } else {
        dst[i] = lab;
    }
}
