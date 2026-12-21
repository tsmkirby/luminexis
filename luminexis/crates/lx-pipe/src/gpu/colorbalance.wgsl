// colorbalancergb twin. Matrices, grading vectors and the gamut LUT are the CPU commit.
// The midtone power uses the shipped polynomial log2/exp2.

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
    pad1: f32,
    pad2: f32,
    input_t: array<vec4<f32>, 4>,
    output_t: array<vec4<f32>, 4>,
    gamut_soft_floor: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> lut: array<f32>;
@group(0) @binding(3) var<storage, read> params: CbrParams;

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
fn sq(x: f32) -> f32 { return x * x; }

fn apply_t_params(m: array<vec4<f32>, 4>, inp: vec4<f32>) -> vec4<f32> {
    return (m[0] * inp.x + m[1] * inp.y) + m[2] * inp.z;
}

fn apply_const(m00: f32, m01: f32, m02: f32, m10: f32, m11: f32, m12: f32, m20: f32, m21: f32, m22: f32, inp: vec4<f32>) -> vec4<f32> {
    // Rows of the transposed-application: out[r] uses column r of each row, i.e. m[k][r].
    let x0 = m00 * inp.x; let x1 = m10 * inp.y + x0; let ox = m20 * inp.z + x1;
    let y0 = m01 * inp.x; let y1 = m11 * inp.y + y0; let oy = m21 * inp.z + y1;
    let z0 = m02 * inp.x; let z1 = m12 * inp.y + z0; let oz = m22 * inp.z + z1;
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
    let y = 0.68990272 * lms.x + 0.34832189 * lms.y;
    let a = lms.x + lms.y + lms.z;
    var n = vec4<f32>(0.0);
    if (a != 0.0) { n = lms * ucs_div(1.0, a); }
    let rgb = lms_to_film(n);
    return vec4<f32>(y, rgb.x, rgb.y, 0.0);
}
fn yrg_to_lms(yrg: vec4<f32>) -> vec4<f32> {
    let b = 1.0 - (yrg.y + yrg.z);
    let rgb = vec4<f32>(yrg.y, yrg.z, b, 0.0);
    let lms = film_to_lms(rgb);
    let denom = 0.68990272 * lms.x + 0.34832189 * lms.y;
    var a = 0.0;
    if (denom != 0.0) { a = ucs_div(yrg.x, denom); }
    return lms * a;
}
fn yrg_to_ych(yrg: vec4<f32>) -> vec4<f32> {
    let r = yrg.y - D65_R;
    let g = yrg.z - D65_G;
    let c = ucs_hypot(g, r);
    var cos_h = 1.0;
    var sin_h = 0.0;
    if (c != 0.0) { cos_h = ucs_div(r, c); sin_h = ucs_div(g, c); }
    return vec4<f32>(yrg.x, c, cos_h, sin_h);
}
fn ych_to_yrg(ych: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(ych.x, ych.y * ych.z + D65_R, ych.y * ych.w + D65_G, 0.0);
}

fn gamut_check(ych: ptr<function, vec4<f32>>) {
    var max_c = (*ych).y;
    let cos_h = (*ych).z;
    let sin_h = (*ych).w;
    let r = cos_h * max_c;
    let g = sin_h * max_c;
    let b_limit = 0.23726457357406616;
    if (r < -D65_R) { max_c = fminf(ucs_div(-D65_R, cos_h), max_c); }
    if (g < -D65_G) { max_c = fminf(ucs_div(-D65_G, sin_h), max_c); }
    if (r + g > b_limit) { max_c = fminf(ucs_div(b_limit, cos_h + sin_h), max_c); }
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
    let frac = x - f;
    if (frac > 0.5) { return f + 1.0; }
    if (frac < 0.5) { return f; }
    let bits = i32(f);
    if ((bits & 1) == 0) { return f; }
    return f + 1.0;
}

fn vlog2(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let mant = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    let e = i32((bits & 0x7f800000u) >> 23u) - 127;
    var logmant = 0.0596515482674574969533 * mant + -0.465725644288844778798;
    logmant = logmant * mant + 1.48116647521213171641;
    logmant = logmant * mant + -2.52074962577807006663;
    logmant = logmant * mant + 2.8882704548164776201;
    return logmant * (mant - 1.0) + f32(e);
}

fn vexp2(x_in: f32) -> f32 {
    var x = min(x_in, 129.0);
    x = max(x, -126.99999);
    let ipart = round_ties_even(x - 0.5);
    let fpart = x - ipart;
    let ip = i32(ipart);
    let bits = (u32(127 + ip)) << 23u;
    let expipart = bitcast<f32>(bits);
    var expf = 1.3534167e-2 * fpart + 5.2011464e-2;
    expf = expf * fpart + 2.4144275e-1;
    expf = expf * fpart + 6.9300383e-1;
    expf = expf * fpart + 1.0000026;
    return expipart * expf;
}

fn vpow(x: f32, p: f32) -> f32 { return vexp2(vlog2(x) * p); }

fn dot3(a: vec4<f32>, b0: f32, b1: f32, b2: f32) -> f32 {
    return (a.x * b0 + a.z * b2) + a.y * b1;
}

fn opacity(x: f32) -> vec4<f32> {
    let x_off = x - params.mask_grey_fulcrum;
    let x_norm = ucs_div(x_off, params.mask_grey_fulcrum);
    let alpha = ucs_div(1.0, 1.0 + exp(x_norm * params.shadows_weight));
    let beta = ucs_div(1.0, 1.0 + exp(-x_norm * params.highlights_weight));
    let alpha_c = 1.0 - alpha;
    let beta_c = 1.0 - beta;
    let gamma_exp = exp(x_off * (params.mask_grey_fulcrum - x) * (params.midtones_weight * 0.25)) * 8.0;
    let gamma = sq(alpha_c * beta_c) * gamma_exp;
    return vec4<f32>(alpha, gamma, beta, 0.0);
}

fn lookup_gamut(hue: f32) -> f32 {
    let x_test = (hue + M_PI) * 81.4873275756836;
    let x_prev = floor(x_test);
    let x_next = ceil(x_test);
    let xi = i32(x_prev) & 511;
    let xii = i32(x_next) & 511;
    let y_prev = lut[u32(xi)];
    if (xi != xii) {
        return y_prev + (x_test - x_prev) * (lut[u32(xii)] - y_prev);
    }
    return y_prev;
}

fn soft_clip(x: f32, soft: f32, hard: f32) -> f32 {
    let norm = hard - soft;
    if (x > soft) {
        return soft + (1.0 - ucs_exp(ucs_div(-(x - soft), norm))) * norm;
    }
    return x;
}

fn y_to_l(y: f32) -> f32 {
    let y_hat = ucs_pow(y, Y_EXP);
    return ucs_div(L_RANGE * y_hat, y_hat + Y_OFF);
}
fn l_to_y(l: f32) -> f32 {
    return ucs_pow(ucs_div(Y_OFF * l, L_RANGE - l), Y_INV);
}

fn xyz_to_xyy(xyz_in: vec4<f32>) -> vec4<f32> {
    var xyz = xyz_in;
    clipneg(&xyz);
    let sum = xyz.x + xyz.y + xyz.z;
    var x = D65_X;
    var y = D65_Y;
    if (sum > 0.0) { x = ucs_div(xyz.x, sum); y = ucs_div(xyz.y, sum); }
    return vec4<f32>(x, y, xyz.y, 0.0);
}
fn xyy_to_uv(xyy: vec4<f32>) -> vec2<f32> {
    let u0 = (-0.783941002840055 * xyy.x + 0.277512987809202 * xyy.y) + 0.153836578598858;
    let u1 = (0.745273540913283 * xyy.x + -0.205375866083878 * xyy.y) + -0.165478376301988;
    let u2 = (0.318707282433486 * xyy.x + 2.16743692732158 * xyy.y) + 0.291320554395942;
    var div = u2;
    if (div >= 0.0) { div = maxf(FLT_MIN, div); } else { div = minf(-FLT_MIN, div); }
    let a = ucs_div(u0, div);
    let b = ucs_div(u1, div);
    let s0 = ucs_div(1.39656225667 * a, abs(a) + 1.49217352929);
    let s1 = ucs_div(1.4513954287 * b, abs(b) + 1.52488637914);
    return vec2<f32>(
        -1.124983854323892 * s0 - 0.980483721769325 * s1,
        1.86323315098672 * s0 + 1.971853092390862 * s1,
    );
}

fn jch_to_xyz(j: f32, c: f32, h: f32) -> vec4<f32> {
    let l_star = clampf(j * params.l_white, 0.0, L_LIMIT);
    var m = 0.0;
    if (l_star != 0.0) {
        m = ucs_pow((c * (params.l_white * 0.06276284158229828)) * ucs_pow(l_star, -L_EXP), M_INV);
    }
    let direction = ucs_direction(h);
    let u = m * direction.x;
    let v = m * direction.y;
    let s0 = -5.037522385190711 * u - 2.504856328185843 * v;
    let s1 = 4.760029407436461 * u + 2.874012963239247 * v;
    let uv0 = ucs_div(-1.49217352929 * s0, abs(s0) - 1.39656225667);
    let uv1 = ucs_div(-1.52488637914 * s1, abs(s1) - 1.4513954287);
    let x0 = (0.167171472114775 * uv0 + 0.141299802443708 * uv1) + -0.00801531300850582;
    let x1 = (-0.150959086409163 * uv0 + -0.155185060382272 * uv1) + -0.00843312433578007;
    let x2 = (0.940254742367256 * uv0 + 1.0 * uv1) + -0.0256325967652889;
    var div = x2;
    if (div >= 0.0) { div = maxf(FLT_MIN, div); } else { div = minf(-FLT_MIN, div); }
    let x = ucs_div(x0, div);
    let y = ucs_div(x1, div);
    if (y == 0.0) { return vec4<f32>(0.0); }
    let luminance = l_to_y(l_star);
    let z = 1.0 - ucs_div(x0 + x1, div);
    return vec4<f32>(ucs_div(luminance * x, y), luminance, ucs_div(luminance * z, y), 0.0);
}

fn perceptual_ucs(xyz: vec4<f32>, op: vec4<f32>) -> vec4<f32> {
    let xyy = xyz_to_xyy(xyz);
    let uv = xyy_to_uv(xyy);
    let l_star = y_to_l(xyy.z);
    let m2 = uv.x * uv.x + uv.y * uv.y;
    let white_recip = ucs_div(1.0, params.l_white);
    let chroma_scale = white_recip * CHROMA_SCALE;
    let chroma = chroma_scale * (ucs_pow(l_star, L_EXP) * ucs_pow(m2, M_EXP));
    let h = ucs_atan2(uv.y, uv.x);
    let hcb_b = l_star * ((ucs_pow(chroma, HK) + 1.0) * white_recip);
    let radius = ucs_hypot(chroma, hcb_b);
    var sin_t = 0.0;
    var cos_t = 0.0;
    if (radius > 0.0) { sin_t = ucs_div(chroma, radius); cos_t = ucs_div(hcb_b, radius); }
    let p = maxf(FLT_MIN, chroma);
    let w = sin_t * chroma + cos_t * hcb_b;
    let saturation = dot3(op, params.sat0, params.sat1, params.sat2);
    var a = select(0.0, (1.0 + params.saturation_global) + saturation, params.saturation_global + saturation > -1.0);
    let b = maxf(1.0 + params.brilliance_global + dot3(op, params.b0, params.b1, params.b2), 0.0);
    let max_a = ucs_div(ucs_hypot(p, w), p);
    a = soft_clip(a, 0.5 * max_a, max_a);
    let p_p = (a - 1.0) * p;
    var magnitude = abs(w);
    // sqrt(round(w*w)) rounds back to |w| when the square is normal.
    if (a != 1.0 || magnitude < 1.0842021724855044e-19 || magnitude >= 1.8446744073709552e19) {
        magnitude = ucs_sqrt(sq(p) * (1.0 - sq(a)) + sq(w));
    }
    let w_p = magnitude * b;
    let c1 = maxf(cos_t * p_p + sin_t * w_p, 0.0);
    let b1 = maxf((-sin_t) * p_p + cos_t * w_p, 0.0);
    let j1 = ucs_div(b1, ucs_pow(c1, HK) + 1.0);
    var sat = 0.0;
    if (b1 > 0.0) { sat = ucs_div(c1, b1); }
    if (sat > ucs_soft_floor(j1, params.gamut_soft_floor)) {
        let max_color = lookup_gamut(h);
        let max_chroma = chroma_scale * (ucs_pow(j1 * params.l_white, L_EXP) * ucs_pow(max_color, M_EXP));
        let boundary_b = j1 * (ucs_pow(max_chroma, HK) + 1.0);
        var boundary_s = 0.0;
        if (boundary_b > 0.0) { boundary_s = ucs_div(max_chroma, boundary_b); }
        sat = soft_clip(sat, 0.8 * boundary_s, boundary_s);
    }
    let c_out = sat * b1;
    var j_out = j1;
    if (c_out != c1) { j_out = ucs_div(b1, ucs_pow(c_out, HK) + 1.0); }
    return jch_to_xyz(j_out, c_out, h);
}

fn jz_pow_lms(v: f32) -> f32 {
    let n = maxf(v * 9.9999997473787516e-5, 0.0);
    let p = ucs_pow(n, 0.159301758);
    return ucs_pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 134.034375);
}

fn perceptual_jz(xyz_in: vec4<f32>, op: vec4<f32>) -> vec4<f32> {
    let x = 1.15 * xyz_in.x - 0.1499999761581421 * xyz_in.z;
    let y = 0.66 * xyz_in.y - (-0.3399999737739563) * xyz_in.x;
    let z = xyz_in.z;
    let lms_in = vec4<f32>(x, y, z, 0.0);
    let lms = apply_const(0.41478972, -0.2015100, -0.0166008, 0.57999900, 1.1206490, 0.2648000, 0.01464800, 0.0531008, 0.6684799, lms_in);
    let lp = jz_pow_lms(lms.x);
    let mp = jz_pow_lms(lms.y);
    let sp = jz_pow_lms(lms.z);
    let jab = apply_const(0.5, 3.524000, 0.199076, 0.5, -4.066708, 1.096799, 0.0, 0.542708, -1.295875, vec4<f32>(lp, mp, sp, 0.0));
    var jz = maxf(((1.0 + -0.56) * jab.x) / (1.0 + -0.56 * jab.x) - 1.6295499532821566e-11, 0.0);
    let az = jab.y;
    let bz = jab.z;
    var jc0 = jz;
    var jc1 = sqrt(az * az + bz * bz);
    let h = atan2(bz, az);
    let t = atan2(jc1, jc0);
    let sin_t = sin(t);
    let cos_t = cos(t);
    let boost0 = 1.0 + params.brilliance_global + dot3(op, params.b0, params.b1, params.b2);
    let boost1 = params.saturation_global + dot3(op, params.sat0, params.sat1, params.sat2);
    var so0 = jc0 * cos_t + jc1 * sin_t;
    let so1 = so0 * minf(maxf(t * boost1, -t), M_PI_2 - t);
    so0 = maxf(so0 * boost0, 0.0);
    jc0 = maxf(so0 * cos_t + so1 * (-sin_t), 0.0);
    jc1 = maxf(so0 * sin_t + so1 * cos_t, 0.0);
    let out_max = lookup_gamut(h);
    var sat = out_max;
    if (jc0 > 0.0) { sat = soft_clip(jc1 / jc0, 0.8 * out_max, out_max); }
    let max_c_at = jc0 * sat;
    var max_j_at = jc0;
    if (sat > 0.0) { max_j_at = jc1 / sat; }
    jc0 = (jc0 + max_j_at) / 2.0;
    jc1 = (jc1 + max_c_at) / 2.0;
    let cos_h = cos(h);
    let sin_h = sin(h);
    var iz = jc0 + 1.6295499532821566e-11;
    iz = iz / (1.0 + -0.56 - -0.56 * iz);
    iz = maxf(iz, 0.0);
    let izaz = vec4<f32>(iz, jc1 * cos_h, jc1 * sin_h, 0.0);
    let lms_test = apply_const(1.0, 1.0, 1.0, 0.1386050432715393, -0.1386050432715393, -0.0960192420263190, 0.0580473161561189, -0.0580473161561189, -0.8118918960560390, izaz);
    var max_c = jc1;
    if (lms_test.x < 0.0) { max_c = minf(-iz / (0.1386050432715393 * cos_h + 0.0580473161561189 * sin_h), max_c); }
    if (lms_test.y < 0.0) { max_c = minf(-iz / (-0.1386050432715393 * cos_h + -0.0580473161561189 * sin_h), max_c); }
    if (lms_test.z < 0.0) { max_c = minf(-iz / (-0.0960192420263190 * cos_h + -0.8118918960560390 * sin_h), max_c); }
    let jab_out = vec4<f32>(jc0, max_c * cos_h, max_c * sin_h, 0.0);
    // Inverse JzAzBz. Channel 3 of the port's pow loop is 0.
    var izv = jab_out.x + 1.6295499532821566e-11;
    izv = maxf(izv / (1.0 + -0.56 - -0.56 * izv), 0.0);
    var lms_o = apply_const(1.0, 1.0, 1.0, 0.1386050432715393, -0.1386050432715393, -0.0960192420263190, 0.0580473161561189, -0.0580473161561189, -0.8118918960560390, vec4<f32>(izv, jab_out.y, jab_out.z, 0.0));
    clipneg(&lms_o);
    // The port uses p_inv = 1/JZ_P and n_inv = 1/JZ_N. JZ_P is 134.034375, JZ_N is 0.159301758.
    let p_inv_p = 1.0 / 134.034375;
    let n_inv_n = 1.0 / 0.159301758;
    lms_o.x = ucs_pow(lms_o.x, p_inv_p);
    lms_o.y = ucs_pow(lms_o.y, p_inv_p);
    lms_o.z = ucs_pow(lms_o.z, p_inv_p);
    lms_o.w = ucs_pow(lms_o.w, p_inv_p);
    lms_o.x = (0.8359375 - lms_o.x) / (18.6875 * lms_o.x - 18.8515625);
    lms_o.y = (0.8359375 - lms_o.y) / (18.6875 * lms_o.y - 18.8515625);
    lms_o.z = (0.8359375 - lms_o.z) / (18.6875 * lms_o.z - 18.8515625);
    clipneg(&lms_o);
    lms_o.x = 10000.0 * ucs_pow(lms_o.x, n_inv_n);
    lms_o.y = 10000.0 * ucs_pow(lms_o.y, n_inv_n);
    lms_o.z = 10000.0 * ucs_pow(lms_o.z, n_inv_n);
    lms_o.w = 10000.0 * ucs_pow(lms_o.w, n_inv_n);
    let xyz_p = apply_const(1.9242264357876067, 0.3503167620949991, -0.0909828109828475, -1.0047923125953657, 0.7264811939316552, -0.3127282905230739, 0.0376514040306180, -0.0653844229480850, 1.5227665613052603, lms_o);
    let xo = (xyz_p.x + 0.1499999761581421 * xyz_p.z) * 0.8695652484893799;
    let yo = (xyz_p.y + (-0.3399999737739563) * xo) * 1.5151515007019043;
    return vec4<f32>(xo, yo, xyz_p.z, 0.0);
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
        op = opacity(ucs_pow(ych.x, MASK_GAMMA));
    }
    let op_c = vec4<f32>(1.0 - op.x, 1.0 - op.y, 1.0 - op.z, 0.0);
    let cos_h = ych.z;
    let sin_h = ych.w;
    ych.z = params.hue_r00 * cos_h + params.hue_r01 * sin_h;
    ych.w = params.hue_r10 * cos_h + params.hue_r11 * sin_h;
    let chroma_boost = params.chroma_global + dot3(op, params.c0, params.c1, params.c2);
    var vib = 0.0;
    if (params.vibrance != 0.0) { vib = params.vibrance * (1.0 - ucs_pow(ych.y, abs(params.vibrance))); }
    let chroma_factor = maxf(1.0 + (vib + chroma_boost), 0.0);
    ych.y = ych.y * chroma_factor;
    gamut_check(&ych);
    yrg = ych_to_yrg(ych);
    lms = yrg_to_lms(yrg);
    rgb = lms_to_film(lms);
    rgb = rgb + vec4<f32>(params.g0, params.g1, params.g2, params.g3);
    let sh = vec4<f32>(params.s0, params.s1, params.s2, params.s3);
    let hi = vec4<f32>(params.h0, params.h1, params.h2, params.h3);
    rgb.x = rgb.x * (op_c.z * (op_c.x + op.x * sh.x) + op.z * hi.x);
    rgb.y = rgb.y * (op_c.z * (op_c.x + op.x * sh.y) + op.z * hi.y);
    rgb.z = rgb.z * (op_c.z * (op_c.x + op.x * sh.z) + op.z * hi.z);
    rgb.w = rgb.w * (op_c.z * (op_c.x + op.x * sh.w) + op.z * hi.w);
    let sign = vec4<f32>(
        select(-1.0, 1.0, rgb.x >= 0.0),
        select(-1.0, 1.0, rgb.y >= 0.0),
        select(-1.0, 1.0, rgb.z >= 0.0),
        select(-1.0, 1.0, rgb.w >= 0.0),
    );
    let mid = vec4<f32>(params.m0, params.m1, params.m2, params.m3);
    rgb.x = vpow(ucs_div(abs(rgb.x), params.white_fulcrum), mid.x) * sign.x * params.white_fulcrum;
    rgb.y = vpow(ucs_div(abs(rgb.y), params.white_fulcrum), mid.y) * sign.y * params.white_fulcrum;
    rgb.z = vpow(ucs_div(abs(rgb.z), params.white_fulcrum), mid.z) * sign.z * params.white_fulcrum;
    rgb.w = vpow(ucs_div(abs(rgb.w), params.white_fulcrum), mid.w) * sign.w * params.white_fulcrum;
    lms = film_to_lms(rgb);
    yrg = lms_to_yrg(lms);
    yrg.x = ucs_pow(maxf(ucs_div(yrg.x, params.white_fulcrum), 0.0), params.midtones_y) * params.white_fulcrum;
    yrg.x = params.grey_fulcrum * ucs_pow(ucs_div(yrg.x, params.grey_fulcrum), params.contrast);
    lms = yrg_to_lms(yrg);
    var xyz = lms_to_xyz(lms);
    if (jzazbz) {
        xyz = perceptual_jz(xyz, op);
    } else {
        xyz = perceptual_ucs(xyz, op);
    }
    var outp = apply_t_params(params.output_t, xyz);
    clipneg(&outp);
    dst[i] = outp;
}

@compute @workgroup_size(16, 16, 1)
fn cs_ucs(@builtin(global_invocation_id) gid: vec3<u32>) {
    grade_pixel(gid, false);
}

@compute @workgroup_size(16, 16, 1)
fn cs_jz(@builtin(global_invocation_id) gid: vec3<u32>) {
    grade_pixel(gid, true);
}
