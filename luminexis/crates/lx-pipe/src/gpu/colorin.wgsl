// colorin twin. Matrix sums follow the port's association, with no fused
// multiply-add. The cube root is the UCRT `cbrtf` polynomial (range-reduce,
// one rational step, exponent restore), not a correctly rounded f64 cbrt.
// `mode` is chosen once per frame: 0 copy, 1 matrix, 2 LUT then matrix.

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
    pad0: f32,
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
    return hmul(b, pow(hmul(v, a), g));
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
    dst[i] = to_lab(x0, x1, x2);
}
