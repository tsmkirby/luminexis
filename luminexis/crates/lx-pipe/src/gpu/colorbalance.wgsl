// colorbalancergb twin. Matrices, grading vectors and the gamut LUT are the CPU commit.
// The midtone power uses the shipped polynomial log2/exp2.
// DX12 has no SPIR-V NoContraction, so every f32 mul/add/sub that must match the
// CPU is forced through pin() to stop DXC from contracting or reassociating.

struct CbrParams {
    width: u32,
    height: u32,
    stride: u32,
    formula: u32,
    g0: f32, g1: f32, g2: f32, g3: f32,
    s0: f32, s1: f32, s2: f32, s3: f32,
    h0: f32, h1: f32, h2: f32, h3: f32,
    m0: f32, m1: f32, m2: f32, m3: f32,
    c0: f32, c1: f32, c2: f32, c3: f32,
    sat0: f32, sat1: f32, sat2: f32, sat3: f32,
    b0: f32, b1: f32, b2: f32, b3: f32,
    chroma_global: f32,
    saturation_global: f32,
    brilliance_global: f32,
    vibrance: f32,
    contrast: f32,
    midtones_y: f32,
    white_fulcrum: f32,
    grey_fulcrum: f32,
    shadows_weight: f32,
    highlights_weight: f32,
    midtones_weight: f32,
    mask_grey_fulcrum: f32,
    hue_r00: f32,
    hue_r01: f32,
    hue_r10: f32,
    hue_r11: f32,
    l_white: f32,
    use_opacity_masks: u32,
    own_vibrance: f32,
    own_saturation: f32,
    input_t: array<vec4<f32>, 4>,
    output_t: array<vec4<f32>, 4>,
    gamut_soft_floor: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> lut: array<f32>;
@group(0) @binding(3) var<storage, read> params: CbrParams;

const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;
fn pin(v: f32) -> f32 {
    if (native_rounding) { return v; }
    atomicStore(&rounded[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[rounding_lane]));
}
fn padd(a: f32, b: f32) -> f32 { return pin(a + b); }
fn psub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn pmul(a: f32, b: f32) -> f32 { return pin(a * b); }

const FLT_MIN: f32 = 1.1754943508222875e-38;
const MASK_GAMMA: f32 = 0.4101205819200422;
const D65_R: f32 = 0.21902143;
const D65_G: f32 = 0.54371398;
const D65_X: f32 = 0.31271;
const D65_Y: f32 = 0.32902;
const M_PI: f32 = 3.141592653589793;
const M_PI_2: f32 = 1.5707963267948966;
const HK: f32 = 1.33654221029386;
const CHROMA_SCALE: f32 = 15.932993652962535;
const L_EXP: f32 = 0.6523997524738018;
const M_EXP: f32 = 0.6007557017508491;
const M_INV: f32 = 0.8322850678616855;
const L_RANGE: f32 = 2.098883786377;
const L_LIMIT: f32 = 2.09885;
const Y_EXP: f32 = 0.631651345306265;
const Y_OFF: f32 = 1.12426773749357;
const Y_INV: f32 = 1.5831518565279648;

fn maxf(a: f32, b: f32) -> f32 { if (a > b) { return a; } return b; }
fn minf(a: f32, b: f32) -> f32 { if (a < b) { return a; } return b; }
fn fmaxf(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a > b) { return a; }
    return b;
}
fn fminf(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a < b) { return a; }
    return b;
}
fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if (a >= mn) { if (a <= mx) { return a; } return mx; }
    return mn;
}
fn sq(x: f32) -> f32 { return pmul(x, x); }

fn apply_t_params(m: array<vec4<f32>, 4>, inp: vec4<f32>) -> vec4<f32> {
    // CPU `apply_transposed`: (M[1]*v[1] + M[0]*v[0]) + M[2]*v[2].
    return vec4<f32>(
        padd(padd(pmul(m[1].x, inp.y), pmul(m[0].x, inp.x)), pmul(m[2].x, inp.z)),
        padd(padd(pmul(m[1].y, inp.y), pmul(m[0].y, inp.x)), pmul(m[2].y, inp.z)),
        padd(padd(pmul(m[1].z, inp.y), pmul(m[0].z, inp.x)), pmul(m[2].z, inp.z)),
        0.0,
    );
}

fn apply_const(m00: f32, m01: f32, m02: f32, m10: f32, m11: f32, m12: f32, m20: f32, m21: f32, m22: f32, inp: vec4<f32>) -> vec4<f32> {
    return apply_transposed(m00, m01, m02, m10, m11, m12, m20, m21, m22, inp);
}

// CPU `apply_transposed`: (M[1]*v[1] + M[0]*v[0]) + M[2]*v[2].
fn apply_transposed(m00: f32, m01: f32, m02: f32, m10: f32, m11: f32, m12: f32, m20: f32, m21: f32, m22: f32, inp: vec4<f32>) -> vec4<f32> {
    let ox = padd(padd(pmul(m10, inp.y), pmul(m00, inp.x)), pmul(m20, inp.z));
    let oy = padd(padd(pmul(m11, inp.y), pmul(m01, inp.x)), pmul(m21, inp.z));
    let oz = padd(padd(pmul(m12, inp.y), pmul(m02, inp.x)), pmul(m22, inp.z));
    return vec4<f32>(ox, oy, oz, 0.0);
}

fn film_to_lms(v: vec4<f32>) -> vec4<f32> {
    return apply_const(0.95, 0.05, 0.0, 0.38, 0.62, 0.0, 0.0, 0.03, 0.97, v);
}
fn lms_to_film(v: vec4<f32>) -> vec4<f32> {
    return apply_const(1.08771930, -0.0877193, 0.0, -0.66666667, 1.66666667, 0.0, 0.02061856, -0.05154639, 1.03092784, v);
}
fn lms_to_xyz(v: vec4<f32>) -> vec4<f32> {
    return apply_const(1.80794659, 0.61783960, -0.12546960, -1.29971660, 0.39595453, 0.20478038, 0.34785879, -0.04104687, 1.74274183, v);
}

fn lms_to_yrg(lms: vec4<f32>) -> vec4<f32> {
    let y = padd(pmul(0.68990272, lms.x), pmul(0.34832189, lms.y));
    let a = padd(padd(lms.x, lms.y), lms.z);
    var n = vec4<f32>(0.0);
    if (a != 0.0) {
        let rec = ucs_div(1.0, a);
        n = vec4<f32>(pmul(lms.x, rec), pmul(lms.y, rec), pmul(lms.z, rec), 0.0);
    }
    let rgb = lms_to_film(n);
    return vec4<f32>(y, rgb.x, rgb.y, 0.0);
}
fn yrg_to_lms(yrg: vec4<f32>) -> vec4<f32> {
    let b = psub(1.0, padd(yrg.y, yrg.z));
    let rgb = vec4<f32>(yrg.y, yrg.z, b, 0.0);
    let lms = film_to_lms(rgb);
    let denom = padd(pmul(0.68990272, lms.x), pmul(0.34832189, lms.y));
    var a = 0.0;
    if (denom != 0.0) { a = ucs_div(yrg.x, denom); }
    return vec4<f32>(pmul(lms.x, a), pmul(lms.y, a), pmul(lms.z, a), 0.0);
}
fn yrg_to_ych(yrg: vec4<f32>) -> vec4<f32> {
    let r = psub(yrg.y, D65_R);
    let g = psub(yrg.z, D65_G);
    let c = ucs_hypot(g, r);
    var cos_h = 1.0;
    var sin_h = 0.0;
    if (c != 0.0) { cos_h = ucs_div(r, c); sin_h = ucs_div(g, c); }
    return vec4<f32>(yrg.x, c, cos_h, sin_h);
}
fn ych_to_yrg(ych: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(ych.x, padd(pmul(ych.y, ych.z), D65_R), padd(pmul(ych.y, ych.w), D65_G), 0.0);
}

fn gamut_check(ych: ptr<function, vec4<f32>>) {
    var max_c = (*ych).y;
    let cos_h = (*ych).z;
    let sin_h = (*ych).w;
    let r = pmul(cos_h, max_c);
    let g = pmul(sin_h, max_c);
    let b_limit = 0.23726457357406616;
    if (r < -D65_R) { max_c = fminf(ucs_div(-D65_R, cos_h), max_c); }
    if (g < -D65_G) { max_c = fminf(ucs_div(-D65_G, sin_h), max_c); }
    if (padd(r, g) > b_limit) { max_c = fminf(ucs_div(b_limit, padd(cos_h, sin_h)), max_c); }
    (*ych).y = max_c;
}

fn clipneg(v: ptr<function, vec4<f32>>) {
    (*v).x = maxf((*v).x, 0.0);
    (*v).y = maxf((*v).y, 0.0);
    (*v).z = maxf((*v).z, 0.0);
    (*v).w = maxf((*v).w, 0.0);
}

fn round_ties_even(x: f32) -> f32 {
    let f = floor(x);
    let frac = psub(x, f);
    if (frac > 0.5) { return padd(f, 1.0); }
    if (frac < 0.5) { return f; }
    let bits = i32(f);
    if ((bits & 1) == 0) { return f; }
    return padd(f, 1.0);
}

fn vlog2(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let mant = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    let e = i32((bits & 0x7f800000u) >> 23u) - 127;
    var logmant = padd(pmul(0.0596515482674574969533, mant), -0.465725644288844778798);
    logmant = padd(pmul(logmant, mant), 1.48116647521213171641);
    logmant = padd(pmul(logmant, mant), -2.52074962577807006663);
    logmant = padd(pmul(logmant, mant), 2.8882704548164776201);
    return padd(pmul(logmant, psub(mant, 1.0)), f32(e));
}

fn vexp2(x_in: f32) -> f32 {
    var x = min(x_in, 129.0);
    x = max(x, -126.99999);
    let ipart = round_ties_even(psub(x, 0.5));
    let fpart = psub(x, ipart);
    let ip = i32(ipart);
    let bits = (u32(127 + ip)) << 23u;
    let expipart = bitcast<f32>(bits);
    var expf = padd(pmul(1.3534167e-2, fpart), 5.2011464e-2);
    expf = padd(pmul(expf, fpart), 2.4144275e-1);
    expf = padd(pmul(expf, fpart), 6.9300383e-1);
    expf = padd(pmul(expf, fpart), 1.0000026);
    return pmul(expipart, expf);
}

fn vpow(x: f32, p: f32) -> f32 { return vexp2(pmul(vlog2(x), p)); }

fn dot3(a: vec4<f32>, b0: f32, b1: f32, b2: f32) -> f32 {
    return padd(padd(pmul(a.x, b0), pmul(a.z, b2)), pmul(a.y, b1));
}

fn opacity(x: f32) -> vec4<f32> {
    let x_off = psub(x, params.mask_grey_fulcrum);
    let x_norm = ucs_div(x_off, params.mask_grey_fulcrum);
    let alpha = ucs_div(1.0, padd(1.0, ucrt_exp(pmul(x_norm, params.shadows_weight))));
    let beta = ucs_div(1.0, padd(1.0, ucrt_exp(pmul(-x_norm, params.highlights_weight))));
    let alpha_c = psub(1.0, alpha);
    let beta_c = psub(1.0, beta);
    let gamma_exp = pmul(ucrt_exp(pmul(pmul(x_off, psub(params.mask_grey_fulcrum, x)), pmul(params.midtones_weight, 0.25))), 8.0);
    let gamma = pmul(sq(pmul(alpha_c, beta_c)), gamma_exp);
    return vec4<f32>(alpha, gamma, beta, 0.0);
}

fn lookup_gamut(hue: f32) -> f32 {
    let x_test = pmul(padd(hue, M_PI), 81.4873275756836);
    let x_prev = floor(x_test);
    let x_next = ceil(x_test);
    let xi = i32(x_prev) & 511;
    let xii = i32(x_next) & 511;
    let y_prev = lut[u32(xi)];
    if (xi != xii) {
        return padd(y_prev, pmul(psub(x_test, x_prev), psub(lut[u32(xii)], y_prev)));
    }
    return y_prev;
}

fn soft_clip(x: f32, soft: f32, hard: f32) -> f32 {
    let norm = psub(hard, soft);
    if (x > soft) {
        return padd(soft, pmul(psub(1.0, ucrt_exp(ucs_div(-psub(x, soft), norm))), norm));
    }
    return x;
}

fn y_to_l(y: f32) -> f32 {
    let y_hat = ucrt_pow(y, Y_EXP);
    return ucs_div(pmul(L_RANGE, y_hat), padd(y_hat, Y_OFF));
}
fn l_to_y(l: f32) -> f32 {
    return ucrt_pow(ucs_div(pmul(Y_OFF, l), psub(L_RANGE, l)), Y_INV);
}

fn xyz_to_xyy(xyz_in: vec4<f32>) -> vec4<f32> {
    var xyz = xyz_in;
    clipneg(&xyz);
    let sum = padd(padd(xyz.x, xyz.y), xyz.z);
    var x = D65_X;
    var y = D65_Y;
    if (sum > 0.0) { x = ucs_div(xyz.x, sum); y = ucs_div(xyz.y, sum); }
    return vec4<f32>(x, y, xyz.y, 0.0);
}
fn xyy_to_uv(xyy: vec4<f32>) -> vec2<f32> {
    let u0 = padd(padd(pmul(-0.783941002840055, xyy.x), pmul(0.277512987809202, xyy.y)), 0.153836578598858);
    let u1 = padd(padd(pmul(0.745273540913283, xyy.x), pmul(-0.205375866083878, xyy.y)), -0.165478376301988);
    let u2 = padd(padd(pmul(0.318707282433486, xyy.x), pmul(2.16743692732158, xyy.y)), 0.291320554395942);
    var div = u2;
    if (div >= 0.0) { div = maxf(FLT_MIN, div); } else { div = minf(-FLT_MIN, div); }
    let a = ucs_div(u0, div);
    let b = ucs_div(u1, div);
    let s0 = ucs_div(pmul(1.39656225667, a), padd(abs(a), 1.49217352929));
    let s1 = ucs_div(pmul(1.4513954287, b), padd(abs(b), 1.52488637914));
    return vec2<f32>(
        psub(pmul(-1.124983854323892, s0), pmul(0.980483721769325, s1)),
        padd(pmul(1.86323315098672, s0), pmul(1.971853092390862, s1)),
    );
}

fn jch_to_xyz(j: f32, c: f32, h: f32) -> vec4<f32> {
    let l_star = clampf(pmul(j, params.l_white), 0.0, L_LIMIT);
    var m = 0.0;
    if (l_star != 0.0) {
        m = ucrt_pow(pmul(pmul(c, pmul(params.l_white, 0.06276284158229828)), ucrt_pow(l_star, -L_EXP)), M_INV);
    }
    let direction = ucs_direction(h);
    let u = pmul(m, direction.x);
    let v = pmul(m, direction.y);
    let s0 = psub(pmul(-5.037522385190711, u), pmul(2.504856328185843, v));
    let s1 = padd(pmul(4.760029407436461, u), pmul(2.874012963239247, v));
    let uv0 = ucs_div(pmul(-1.49217352929, s0), psub(abs(s0), 1.39656225667));
    let uv1 = ucs_div(pmul(-1.52488637914, s1), psub(abs(s1), 1.4513954287));
    let x0 = padd(padd(pmul(0.167171472114775, uv0), pmul(0.141299802443708, uv1)), -0.00801531300850582);
    let x1 = padd(padd(pmul(-0.150959086409163, uv0), pmul(-0.155185060382272, uv1)), -0.00843312433578007);
    let x2 = padd(padd(pmul(0.940254742367256, uv0), pmul(1.0, uv1)), -0.0256325967652889);
    var div = x2;
    if (div >= 0.0) { div = maxf(FLT_MIN, div); } else { div = minf(-FLT_MIN, div); }
    let x = ucs_div(x0, div);
    let y = ucs_div(x1, div);
    if (y == 0.0) { return vec4<f32>(0.0); }
    let luminance = l_to_y(l_star);
    let z = psub(1.0, ucs_div(padd(x0, x1), div));
    return vec4<f32>(ucs_div(pmul(luminance, x), y), luminance, ucs_div(pmul(luminance, z), y), 0.0);
}

fn perceptual_ucs(xyz: vec4<f32>, op: vec4<f32>) -> vec4<f32> {
    let xyy = xyz_to_xyy(xyz);
    let uv = xyy_to_uv(xyy);
    let l_star = y_to_l(xyy.z);
    let m2 = padd(pmul(uv.x, uv.x), pmul(uv.y, uv.y));
    let white_recip = ucs_div(1.0, params.l_white);
    let chroma_scale = pmul(white_recip, CHROMA_SCALE);
    let chroma = pmul(chroma_scale, pmul(ucrt_pow(l_star, L_EXP), ucrt_pow(m2, M_EXP)));
    let h = ucs_atan2(uv.y, uv.x);
    let hcb_b = pmul(l_star, pmul(padd(ucrt_pow(chroma, HK), 1.0), white_recip));
    let radius = ucs_hypot(chroma, hcb_b);
    var sin_t = 0.0;
    var cos_t = 0.0;
    if (radius > 0.0) { sin_t = ucs_div(chroma, radius); cos_t = ucs_div(hcb_b, radius); }
    let p = maxf(FLT_MIN, chroma);
    let w = padd(pmul(sin_t, chroma), pmul(cos_t, hcb_b));
    let saturation = dot3(op, params.sat0, params.sat1, params.sat2);
    var a = select(0.0, padd(padd(1.0, params.saturation_global), saturation), padd(params.saturation_global, saturation) > -1.0);
    let b = maxf(padd(padd(1.0, params.brilliance_global), dot3(op, params.b0, params.b1, params.b2)), 0.0);
    let max_a = ucs_div(ucs_hypot(p, w), p);
    a = soft_clip(a, pmul(0.5, max_a), max_a);
    let p_p = pmul(psub(a, 1.0), p);
    var magnitude = abs(w);
    // sqrt(round(w*w)) rounds back to |w| when the square is normal.
    if (a != 1.0 || magnitude < 1.0842021724855044e-19 || magnitude >= 1.8446744073709552e19) {
        magnitude = ucs_sqrt(padd(pmul(sq(p), psub(1.0, sq(a))), sq(w)));
    }
    let w_p = pmul(magnitude, b);
    let c1 = maxf(padd(pmul(cos_t, p_p), pmul(sin_t, w_p)), 0.0);
    let b1 = maxf(padd(pmul(-sin_t, p_p), pmul(cos_t, w_p)), 0.0);
    let j1 = ucs_div(b1, padd(ucrt_pow(c1, HK), 1.0));
    var sat = 0.0;
    if (b1 > 0.0) { sat = ucs_div(c1, b1); }
    if (sat > ucs_soft_floor(j1, params.gamut_soft_floor)) {
        let max_color = lookup_gamut(h);
        let max_chroma = pmul(chroma_scale, pmul(ucrt_pow(pmul(j1, params.l_white), L_EXP), ucrt_pow(max_color, M_EXP)));
        let boundary_b = pmul(j1, padd(ucrt_pow(max_chroma, HK), 1.0));
        var boundary_s = 0.0;
        if (boundary_b > 0.0) { boundary_s = ucs_div(max_chroma, boundary_b); }
        sat = soft_clip(sat, pmul(0.8, boundary_s), boundary_s);
    }
    let c_out = pmul(sat, b1);
    var j_out = j1;
    if (c_out != c1) { j_out = ucs_div(b1, padd(ucrt_pow(c_out, HK), 1.0)); }
    return jch_to_xyz(j_out, c_out, h);
}

fn jz_pq(p: f32) -> f32 {
    let num = padd(pmul(18.8515625, p), 0.8359375);
    let den = padd(pmul(18.6875, p), 1.0);
    return ucs_div(num, den);
}

fn jz_pow_lms(v: f32) -> f32 {
    let n = maxf(pmul(v, 9.9999997473787516e-5), 0.0);
    let p = ucrt_pow(n, 0.159301758);
    return ucrt_pow(jz_pq(p), 134.034375);
}

fn perceptual_jz(xyz_in: vec4<f32>, op: vec4<f32>) -> vec4<f32> {
    let x = psub(pmul(1.15, xyz_in.x), pmul(0.1499999761581421, xyz_in.z));
    let y = psub(pmul(0.66, xyz_in.y), pmul(-0.3399999737739563, xyz_in.x));
    let z = xyz_in.z;
    let lms_in = vec4<f32>(x, y, z, 0.0);
    let lms = apply_transposed(0.41478972, -0.2015100, -0.0166008, 0.57999900, 1.1206490, 0.2648000, 0.01464800, 0.0531008, 0.6684799, lms_in);
    let lp = jz_pow_lms(lms.x);
    let mp = jz_pow_lms(lms.y);
    let sp = jz_pow_lms(lms.z);
    let jab = apply_transposed(0.5, 3.524000, 0.199076, 0.5, -4.066708, 1.096799, 0.0, 0.542708, -1.295875, vec4<f32>(lp, mp, sp, 0.0));
    var jz = maxf(psub(ucs_div(pmul(padd(1.0, -0.56), jab.x), padd(1.0, pmul(-0.56, jab.x))), 1.6295499532821566e-11), 0.0);
    let az = jab.y;
    let bz = jab.z;
    var jc0 = jz;
    var jc1 = ucs_hypot(az, bz);
    let h = ucs_atan2(bz, az);
    let t = ucs_atan2(jc1, jc0);
    let dir_t = ucs_direction(t);
    let sin_t = dir_t.y;
    let cos_t = dir_t.x;
    let boost0 = padd(padd(1.0, params.brilliance_global), dot3(op, params.b0, params.b1, params.b2));
    let boost1 = padd(params.saturation_global, dot3(op, params.sat0, params.sat1, params.sat2));
    var so0 = padd(pmul(jc0, cos_t), pmul(jc1, sin_t));
    let so1 = pmul(so0, minf(maxf(pmul(t, boost1), -t), psub(M_PI_2, t)));
    so0 = maxf(pmul(so0, boost0), 0.0);
    jc0 = maxf(padd(pmul(so0, cos_t), pmul(so1, -sin_t)), 0.0);
    jc1 = maxf(padd(pmul(so0, sin_t), pmul(so1, cos_t)), 0.0);
    let out_max = lookup_gamut(h);
    var sat = out_max;
    if (jc0 > 0.0) { sat = soft_clip(ucs_div(jc1, jc0), pmul(0.8, out_max), out_max); }
    let max_c_at = pmul(jc0, sat);
    var max_j_at = jc0;
    if (sat > 0.0) { max_j_at = ucs_div(jc1, sat); }
    jc0 = pmul(padd(jc0, max_j_at), 0.5);
    jc1 = pmul(padd(jc1, max_c_at), 0.5);
    let dir_h = ucs_direction(h);
    let cos_h = dir_h.x;
    let sin_h = dir_h.y;
    var iz = padd(jc0, 1.6295499532821566e-11);
    iz = ucs_div(iz, psub(padd(1.0, -0.56), pmul(-0.56, iz)));
    iz = maxf(iz, 0.0);
    let izaz = vec4<f32>(iz, pmul(jc1, cos_h), pmul(jc1, sin_h), 0.0);
    let lms_test = vec4<f32>(
        padd(iz, padd(pmul(izaz.y, 0.1386050432715393), pmul(izaz.z, 0.0580473161561189))),
        padd(iz, padd(pmul(izaz.y, -0.1386050432715393), pmul(izaz.z, -0.0580473161561189))),
        padd(iz, padd(pmul(izaz.y, -0.0960192420263190), pmul(izaz.z, -0.8118918960560390))),
        0.0,
    );
    var max_c = jc1;
    if (lms_test.x < 0.0) { max_c = minf(ucs_div(-iz, padd(pmul(0.1386050432715393, cos_h), pmul(0.0580473161561189, sin_h))), max_c); }
    if (lms_test.y < 0.0) { max_c = minf(ucs_div(-iz, padd(pmul(-0.1386050432715393, cos_h), pmul(-0.0580473161561189, sin_h))), max_c); }
    if (lms_test.z < 0.0) { max_c = minf(ucs_div(-iz, padd(pmul(-0.0960192420263190, cos_h), pmul(-0.8118918960560390, sin_h))), max_c); }
    let jab_out = vec4<f32>(jc0, pmul(max_c, cos_h), pmul(max_c, sin_h), 0.0);
    // Inverse JzAzBz. Channel 3 of the port's pow loop is 0.
    var izv = padd(jab_out.x, 1.6295499532821566e-11);
    izv = maxf(ucs_div(izv, psub(padd(1.0, -0.56), pmul(-0.56, izv))), 0.0);
    var lms_o = vec4<f32>(
        padd(izv, padd(pmul(jab_out.y, 0.1386050432715393), pmul(jab_out.z, 0.0580473161561189))),
        padd(izv, padd(pmul(jab_out.y, -0.1386050432715393), pmul(jab_out.z, -0.0580473161561189))),
        padd(izv, padd(pmul(jab_out.y, -0.0960192420263190), pmul(jab_out.z, -0.8118918960560390))),
        0.0,
    );
    clipneg(&lms_o);
    // The port uses p_inv = 1/JZ_P and n_inv = 1/JZ_N. JZ_P is 134.034375, JZ_N is 0.159301758.
    let p_inv_p = 1.0 / 134.034375;
    let n_inv_n = 1.0 / 0.159301758;
    lms_o.x = ucrt_pow(lms_o.x, p_inv_p);
    lms_o.y = ucrt_pow(lms_o.y, p_inv_p);
    lms_o.z = ucrt_pow(lms_o.z, p_inv_p);
    lms_o.w = ucrt_pow(lms_o.w, p_inv_p);
    lms_o.x = ucs_div(psub(0.8359375, lms_o.x), psub(pmul(18.6875, lms_o.x), 18.8515625));
    lms_o.y = ucs_div(psub(0.8359375, lms_o.y), psub(pmul(18.6875, lms_o.y), 18.8515625));
    lms_o.z = ucs_div(psub(0.8359375, lms_o.z), psub(pmul(18.6875, lms_o.z), 18.8515625));
    clipneg(&lms_o);
    lms_o.x = pmul(10000.0, ucrt_pow(lms_o.x, n_inv_n));
    lms_o.y = pmul(10000.0, ucrt_pow(lms_o.y, n_inv_n));
    lms_o.z = pmul(10000.0, ucrt_pow(lms_o.z, n_inv_n));
    lms_o.w = pmul(10000.0, ucrt_pow(lms_o.w, n_inv_n));
    let xyz_p = apply_transposed(1.9242264357876067, 0.3503167620949991, -0.0909828109828475, -1.0047923125953657, 0.7264811939316552, -0.3127282905230739, 0.0376514040306180, -0.0653844229480850, 1.5227665613052603, lms_o);
    let xo = pmul(padd(xyz_p.x, pmul(0.1499999761581421, xyz_p.z)), 0.8695652484893799);
    let yo = pmul(padd(xyz_p.y, pmul(-0.3399999737739563, xo)), 1.5151515007019043);
    return vec4<f32>(xo, yo, xyz_p.z, 0.0);
}

// Our own Vibrance and Saturation: the twin of crates/lx-vibrance, which explains the steps.
const WIDE_LUMA = vec3<f32>(0.28803704, 0.7118773, 0.00008563272);

fn chroma_smoothstep(x: f32) -> f32 {
    let t = clamp(x, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn chroma_skin_weight(p: vec3<f32>, value: f32, spread: f32) -> f32 {
    if (!(spread > 0.0)) { return 1.0; }
    var hue = 0.0;
    if (p.x >= value) {
        hue = (p.y - p.z) / spread;
    } else if (p.y >= value) {
        hue = 2.0 + (p.z - p.x) / spread;
    } else {
        hue = 4.0 + (p.x - p.y) / spread;
        if (hue > 3.0) { hue -= 6.0; }
    }
    hue *= 60.0;
    let away = select(chroma_smoothstep(-hue / 55.0), chroma_smoothstep((hue - 30.0) / 20.0), hue >= 0.0);
    return 0.27 + 0.73 * away;
}

fn chroma_vibrance_gain(wide: vec3<f32>, fullness: f32, amount: f32) -> f32 {
    let p = max(wide, vec3<f32>(0.0));
    let value = max(p.x, max(p.y, p.z));
    let spread = value - min(p.x, min(p.y, p.z));
    let saturation = spread / value;
    if (amount < 0.0) {
        let keep = max(1.0 + 0.95 * amount, 0.0);
        return exp((1.244 - 0.423 * saturation) * log(keep));
    }
    let pale = 1.0 - saturation;
    let room = 1.4 * pale * (0.45 + 0.55 * pale);
    let bright = value / 0.6;
    let weight = value * value / (value * value + 0.0004) / (0.896 * (1.0 + bright * sqrt(bright)));
    let gain = 1.0 + amount * room * weight * chroma_skin_weight(p, value, spread);
    let knee = max(fullness, 0.85);
    let aim = fullness * gain;
    let left = 1.0 - knee;
    if (aim <= knee) { return gain; }
    if (left < 1.0e-6) { return 1.0; }
    return (knee + left * (1.0 - exp(-(aim - knee) / left))) / fullness;
}

fn chroma_controls(rgb: vec3<f32>) -> vec3<f32> {
    var wide = vec3<f32>(
        dot(vec3<f32>(0.8352421, 0.048834067, 0.11592386), rgb),
        dot(vec3<f32>(0.05402629, 0.9289216, 0.017052118), rgb),
        dot(vec3<f32>(-0.0023429624, 0.036345545, 0.9659974), rgb));
    let y = dot(WIDE_LUMA, wide);
    if (!(y > 0.0) || y > 3.4e38) { return rgb; }
    if (params.own_vibrance != 0.0) {
        let lowest = min(rgb.x, min(rgb.y, rgb.z));
        let gain = chroma_vibrance_gain(wide, (y - lowest) / y, params.own_vibrance);
        wide = y + gain * (wide - y);
    }
    if (params.own_saturation != 0.0) {
        let amount = params.own_saturation;
        let inside = max(wide, vec3<f32>(0.0));
        let grey = dot(WIDE_LUMA, inside);
        let limit = max(1.0, max(inside.x, max(inside.y, inside.z))) * (1.0 - WIDE_LUMA);
        let moved = max(grey + clamp((1.0 + amount) * (inside - grey), -limit, limit), vec3<f32>(0.0));
        wide = moved + (wide - inside) * (1.0 + min(amount, 0.0));
    }
    return max(vec3<f32>(
        dot(vec3<f32>(1.2005768, -0.05751776, -0.14305907), wide),
        dot(vec3<f32>(-0.06992757, 1.0806112, -0.010683711), wide),
        dot(vec3<f32>(0.0055429363, -0.040797386, 1.0352545), wide)), vec3<f32>(0.0));
}

fn grade_pixel(gid: vec3<u32>, jzazbz: bool) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.stride + gid.x;
    let p = src[i];
    var rgb = vec4<f32>(p.x, p.y, p.z, p.w);
    clipneg(&rgb);
    var lms = apply_t_params(params.input_t, rgb);
    var yrg = lms_to_yrg(lms);
    var ych = yrg_to_ych(yrg);
    ych.x = maxf(ych.x, 0.0);
    var op = vec4<f32>(0.0);
    if (params.use_opacity_masks != 0u) {
        op = opacity(ucrt_pow(ych.x, MASK_GAMMA));
    }
    let op_c = vec4<f32>(psub(1.0, op.x), psub(1.0, op.y), psub(1.0, op.z), 0.0);
    let cos_h = ych.z;
    let sin_h = ych.w;
    ych.z = padd(pmul(params.hue_r00, cos_h), pmul(params.hue_r01, sin_h));
    ych.w = padd(pmul(params.hue_r10, cos_h), pmul(params.hue_r11, sin_h));
    let chroma_boost = padd(params.chroma_global, dot3(op, params.c0, params.c1, params.c2));
    var vib = 0.0;
    if (params.vibrance != 0.0) { vib = pmul(params.vibrance, psub(1.0, ucrt_pow(ych.y, abs(params.vibrance)))); }
    let chroma_factor = maxf(padd(1.0, padd(vib, chroma_boost)), 0.0);
    ych.y = pmul(ych.y, chroma_factor);
    gamut_check(&ych);
    yrg = ych_to_yrg(ych);
    lms = yrg_to_lms(yrg);
    rgb = lms_to_film(lms);
    rgb = vec4<f32>(padd(rgb.x, params.g0), padd(rgb.y, params.g1), padd(rgb.z, params.g2), padd(rgb.w, params.g3));
    let sh = vec4<f32>(params.s0, params.s1, params.s2, params.s3);
    let hi = vec4<f32>(params.h0, params.h1, params.h2, params.h3);
    rgb.x = pmul(rgb.x, padd(pmul(op_c.z, padd(op_c.x, pmul(op.x, sh.x))), pmul(op.z, hi.x)));
    rgb.y = pmul(rgb.y, padd(pmul(op_c.z, padd(op_c.x, pmul(op.x, sh.y))), pmul(op.z, hi.y)));
    rgb.z = pmul(rgb.z, padd(pmul(op_c.z, padd(op_c.x, pmul(op.x, sh.z))), pmul(op.z, hi.z)));
    rgb.w = pmul(rgb.w, padd(pmul(op_c.z, padd(op_c.x, pmul(op.x, sh.w))), pmul(op.z, hi.w)));
    let sign = vec4<f32>(
        select(-1.0, 1.0, rgb.x >= 0.0),
        select(-1.0, 1.0, rgb.y >= 0.0),
        select(-1.0, 1.0, rgb.z >= 0.0),
        select(-1.0, 1.0, rgb.w >= 0.0),
    );
    let mid = vec4<f32>(params.m0, params.m1, params.m2, params.m3);
    rgb.x = pmul(pmul(vpow(ucs_div(abs(rgb.x), params.white_fulcrum), mid.x), sign.x), params.white_fulcrum);
    rgb.y = pmul(pmul(vpow(ucs_div(abs(rgb.y), params.white_fulcrum), mid.y), sign.y), params.white_fulcrum);
    rgb.z = pmul(pmul(vpow(ucs_div(abs(rgb.z), params.white_fulcrum), mid.z), sign.z), params.white_fulcrum);
    rgb.w = pmul(pmul(vpow(ucs_div(abs(rgb.w), params.white_fulcrum), mid.w), sign.w), params.white_fulcrum);
    lms = film_to_lms(rgb);
    yrg = lms_to_yrg(lms);
    yrg.x = pmul(ucrt_pow(maxf(ucs_div(yrg.x, params.white_fulcrum), 0.0), params.midtones_y), params.white_fulcrum);
    yrg.x = pmul(params.grey_fulcrum, ucrt_pow(ucs_div(yrg.x, params.grey_fulcrum), params.contrast));
    lms = yrg_to_lms(yrg);
    var xyz = lms_to_xyz(lms);
    if (jzazbz) {
        xyz = perceptual_jz(xyz, op);
    } else {
        xyz = perceptual_ucs(xyz, op);
    }
    var outp = apply_t_params(params.output_t, xyz);
    clipneg(&outp);
    if (params.own_vibrance != 0.0 || params.own_saturation != 0.0) {
        outp = vec4<f32>(chroma_controls(outp.xyz), outp.w);
    }
    dst[i] = outp;
}

@compute @workgroup_size(16, 16, 1)
fn cs_ucs(@builtin(global_invocation_id) gid: vec3<u32>,
          @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    grade_pixel(gid, false);
}

@compute @workgroup_size(16, 16, 1)
fn cs_jz(@builtin(global_invocation_id) gid: vec3<u32>,
         @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    grade_pixel(gid, true);
}
