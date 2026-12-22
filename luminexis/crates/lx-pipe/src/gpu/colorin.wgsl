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

fn pow_ucrt(base: f32, expn: f32) -> f32 {
    if (!(base > 0.0)) { return 0.0; }
    return df_pow_cw(base, expn);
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
    // The shipped reciprocal uses kappa rounded to float before division.
    return hmul(hadd(hmul(116.0, x), -16.0), bitcast<f32>(0x3a911aa6u));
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
fn cs(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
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
