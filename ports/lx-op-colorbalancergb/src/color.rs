//! Colour conversions used by colorbalancergb's CPU path.
//! Matrices and formulas are the darktable 5.6.2 constants
//! (`colorspaces_inline_conversions.h`, `chromatic_adaptation.h`,
//! `darktable_ucs_22_helpers.h`). Operations stay in f32 except where the
//! C code calls the double `floor`/`ceil`.

use crate::math::*;

pub const STEPS: usize = 92;

// CIE 1931 2° D65 xy from `colorspaces.h`, stored as double and narrowed
// the way the float pixel initializers do.
pub fn d65_x() -> f32 {
    0.31271_f64 as f32
}
pub fn d65_y() -> f32 {
    0.32902_f64 as f32
}

const XYZ_D50_TO_D65_CAT16: Mat = [
    [9.89466254e-01, -4.00304626e-02, 4.40530317e-02, 0.0],
    [-5.40518733e-03, 1.00666069e+00, -1.75551955e-03, 0.0],
    [-4.03920992e-04, 1.50768030e-02, 1.30210211e+00, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const XYZ_D65_TO_D50_CAT16: Mat = [
    [1.01085433e+00, 4.07086103e-02, -3.41445825e-02, 0.0],
    [5.42814201e-03, 9.93581926e-01, 1.15592039e-03, 0.0],
    [2.50722468e-04, -1.14918759e-02, 7.67964947e-01, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const XYZ_D65_TO_LMS_2006_D65: Mat = [
    [0.257085, 0.859943, -0.031061, 0.0],
    [-0.394427, 1.175800, 0.106423, 0.0],
    [0.064856, -0.076250, 0.559067, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const LMS_2006_D65_TO_XYZ_D65_TRANS: Mat = [
    [1.80794659, 0.61783960, -0.12546960, 0.0],
    [-1.29971660, 0.39595453, 0.20478038, 0.0],
    [0.34785879, -0.04104687, 1.74274183, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const FILMLIGHT_RGB_TO_LMS_TRANS: Mat = [
    [0.95, 0.05, 0.00, 0.0],
    [0.38, 0.62, 0.00, 0.0],
    [0.00, 0.03, 0.97, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const LMS_TO_FILMLIGHT_RGB_TRANS: Mat = [
    [1.08771930, -0.0877193, 0.0, 0.0],
    [-0.66666667, 1.66666667, 0.0, 0.0],
    [0.02061856, -0.05154639, 1.03092784, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const D65_R: f32 = 0.21902143;
const D65_G: f32 = 0.54371398;

/// Pipeline RGB (D50 matrix) → LMS, and D65 XYZ → pipeline RGB.
/// Same products as `process()`: CAT16 then LMS, and `matrix_out * CAT16`.
pub fn pipe_matrices(matrix_in: [[f32; 3]; 3], matrix_out: [[f32; 3]; 3]) -> (Mat, Mat) {
    let rgb_to_xyz = expand3(matrix_in);
    let xyz_to_rgb = expand3(matrix_out);
    let to_d65 = colormatrix_mul(XYZ_D50_TO_D65_CAT16, rgb_to_xyz);
    let to_lms = colormatrix_mul(XYZ_D65_TO_LMS_2006_D65, to_d65);
    let from_d65 = colormatrix_mul(xyz_to_rgb, XYZ_D65_TO_D50_CAT16);
    (colormatrix_transpose(to_lms), colormatrix_transpose(from_d65))
}

/// RGB→XYZ D65 matrix used to build the gamut LUT (`CAT16 * matrix_in`).
pub fn gamut_input_matrix(matrix_in: [[f32; 3]; 3]) -> Mat {
    colormatrix_mul(XYZ_D50_TO_D65_CAT16, expand3(matrix_in))
}

#[inline]
pub fn grading_rgb_to_lms(rgb: Pix) -> Pix {
    apply_transposed(rgb, FILMLIGHT_RGB_TO_LMS_TRANS)
}

#[inline]
pub fn lms_to_grading_rgb(lms: Pix) -> Pix {
    apply_transposed(lms, LMS_TO_FILMLIGHT_RGB_TRANS)
}

#[inline]
pub fn lms_to_xyz(lms: Pix) -> Pix {
    apply_transposed(lms, LMS_2006_D65_TO_XYZ_D65_TRANS)
}

#[inline]
pub fn lms_to_yrg(lms: Pix) -> Pix {
    let y = 0.68990272 * lms[0] + 0.34832189 * lms[1];
    let a = lms[0] + lms[1] + lms[2];
    // Shipped process._omp_fn.0 computes one reciprocal, then multiplies all lanes.
    let reciprocal = if a == 0.0 { 0.0 } else { 1.0 / a };
    let mut lms_n = [0.0; 4];
    for c in 0..4 {
        lms_n[c] = if a == 0.0 { 0.0 } else { lms[c] * reciprocal };
    }
    let rgb = lms_to_grading_rgb(lms_n);
    [y, rgb[0], rgb[1], 0.0]
}

#[inline]
pub fn yrg_to_lms(yrg: Pix) -> Pix {
    let y = yrg[0];
    let r = yrg[1];
    let g = yrg[2];
    // Shipped process._omp_fn.0 reassociates this to one subtraction.
    let b = 1.0 - (r + g);
    let rgb = [r, g, b, 0.0];
    let lms = grading_rgb_to_lms(rgb);
    let denom = 0.68990272 * lms[0] + 0.34832189 * lms[1];
    let a = if denom == 0.0 { 0.0 } else { y / denom };
    let mut out = [0.0; 4];
    for c in 0..4 {
        out[c] = lms[c] * a;
    }
    out
}

#[inline]
pub fn yrg_to_ych(yrg: Pix) -> Pix {
    let y = yrg[0];
    let r = yrg[1] - D65_R;
    let g = yrg[2] - D65_G;
    let c = fast_hypot(g, r);
    let cos_h = if c != 0.0 { r / c } else { 1.0 };
    let sin_h = if c != 0.0 { g / c } else { 0.0 };
    [y, c, cos_h, sin_h]
}

#[inline]
pub fn ych_to_yrg(ych: Pix) -> Pix {
    let r = ych[1] * ych[2] + D65_R;
    let g = ych[1] * ych[3] + D65_G;
    [ych[0], r, g, 0.0]
}

pub fn make_ych(y: f32, c: f32, h: f32) -> Pix {
    [y, c, h.cos(), h.sin()]
}

pub fn ych_to_grading_rgb(ych: Pix) -> Pix {
    lms_to_grading_rgb(yrg_to_lms(ych_to_yrg(ych)))
}

/// `gamut_check_Yrg`: clip chroma in place at constant Y and hue.
#[inline]
pub fn gamut_check_yrg(ych: &mut Pix) {
    let mut max_c = ych[1];
    let cos_h = ych[2];
    let sin_h = ych[3];
    let r_offset = cos_h * max_c;
    let g_offset = sin_h * max_c;
    if r_offset < -D65_R {
        max_c = fminf(-D65_R / cos_h, max_c);
    }
    if g_offset < -D65_G {
        max_c = fminf(-D65_G / sin_h, max_c);
    }
    if r_offset + g_offset > 2.37264573574066162109375e-1 {
        max_c = fminf(2.37264573574066162109375e-1 / (cos_h + sin_h), max_c);
    }
    ych[1] = max_c;
}

const JZ_B: f32 = 1.15;
const JZ_G: f32 = 0.66;
const JZ_C1: f32 = 0.8359375;
const JZ_C2: f32 = 18.8515625;
const JZ_C3: f32 = 18.6875;
const JZ_N: f32 = 0.159301758;
const JZ_P: f32 = 134.034375;
const JZ_D: f32 = -0.56;
const JZ_D0: f32 = 1.6295499532821566e-11;

const JZ_M_TRANS: Mat = [
    [0.41478972, -0.2015100, -0.0166008, 0.0],
    [0.57999900, 1.1206490, 0.2648000, 0.0],
    [0.01464800, 0.0531008, 0.6684799, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const JZ_A_TRANS: Mat = [
    [0.5, 3.524000, 0.199076, 0.0],
    [0.5, -4.066708, 1.096799, 0.0],
    [0.0, 0.542708, -1.295875, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

/// Rows of `AI_trans` as stored in `dt_JzAzBz_2_XYZ` and in the process-path clip.
pub const JZ_AI_TRANS: Mat = [
    [1.0, 1.0, 1.0, 0.0],
    [0.1386050432715393, -0.1386050432715393, -0.0960192420263190, 0.0],
    [0.0580473161561189, -0.0580473161561189, -0.8118918960560390, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

const JZ_MI_TRANS: Mat = [
    [1.9242264357876067, 0.3503167620949991, -0.0909828109828475, 0.0],
    [-1.0047923125953657, 0.7264811939316552, -0.3127282905230739, 0.0],
    [0.0376514040306180, -0.0653844229480850, 1.5227665613052603, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

#[inline]
pub fn xyz_to_jzazbz(xyz_d65: Pix) -> Pix {
    let mut xyz = [0.0; 4];
    xyz[0] = JZ_B * xyz_d65[0] - (JZ_B - 1.0) * xyz_d65[2];
    xyz[1] = JZ_G * xyz_d65[1] - (JZ_G - 1.0) * xyz_d65[0];
    xyz[2] = xyz_d65[2];
    let mut lms = apply_transposed(xyz, JZ_M_TRANS);
    for i in 0..3 {
        lms[i] = fmaxf(lms[i] * 9.9999997473787516e-5, 0.0).powf(JZ_N);
        lms[i] = ((JZ_C1 + JZ_C2 * lms[i]) / (1.0 + JZ_C3 * lms[i])).powf(JZ_P);
    }
    let mut jz = apply_transposed(lms, JZ_A_TRANS);
    jz[0] = maxf(((1.0 + JZ_D) * jz[0]) / (1.0 + JZ_D * jz[0]) - JZ_D0, 0.0);
    jz
}

#[inline]
pub fn jzazbz_to_xyz(jz: Pix) -> Pix {
    let n_inv = 1.0 / JZ_N;
    let p_inv = 1.0 / JZ_P;
    let mut iz = [0.0; 4];
    iz[0] = jz[0] + JZ_D0;
    iz[0] = maxf(iz[0] / (1.0 + JZ_D - JZ_D * iz[0]), 0.0);
    iz[1] = jz[1];
    iz[2] = jz[2];
    let mut lms = [0.0; 4];
    for i in 0..3 {
        lms[i] = iz[0] + (iz[1] * JZ_AI_TRANS[1][i] + iz[2] * JZ_AI_TRANS[2][i]);
    }
    clipneg(&mut lms);
    // `for_each_channel` is 4 on the vectorized x86_64 build.
    for i in 0..4 {
        lms[i] = lms[i].powf(p_inv);
    }
    // Scalar division, deliberately not a reciprocal approximation.
    for i in 0..3 {
        lms[i] = (JZ_C1 - lms[i]) / (JZ_C3 * lms[i] - JZ_C2);
    }
    clipneg(&mut lms);
    for i in 0..4 {
        lms[i] = 10000.0 * lms[i].powf(n_inv);
    }
    let xyz_p = apply_transposed(lms, JZ_MI_TRANS);
    let mut xyz = [0.0; 4];
    xyz[0] = (xyz_p[0] + (JZ_B - 1.0) * xyz_p[2]) * 8.695652484893799e-1;
    xyz[1] = (xyz_p[1] + (JZ_G - 1.0) * xyz[0]) * 1.5151515007019043;
    xyz[2] = xyz_p[2];
    xyz[3] = jz[3];
    xyz
}

#[inline]
pub fn d65_xyz_to_xyy(sxyz: Pix) -> Pix {
    let mut xyz = sxyz;
    clipneg(&mut xyz);
    let sum = xyz[0] + xyz[1] + xyz[2];
    let mut xyy = [0.0; 4];
    xyy[0] = if sum > 0.0 { xyz[0] / sum } else { d65_x() };
    xyy[1] = if sum > 0.0 { xyz[1] / sum } else { d65_y() };
    xyy[2] = xyz[1];
    xyy
}

#[inline]
fn xyy_to_xyz(xyy: Pix, xy_sum: f32) -> Pix {
    let bad = xyy[1] == 0.0;
    let mut xyz = [0.0; 4];
    xyz[0] = if bad { 0.0 } else { xyy[2] * xyy[0] / xyy[1] };
    xyz[1] = if bad { 0.0 } else { xyy[2] };
    xyz[2] = if bad { 0.0 } else { xyy[2] * (1.0 - xy_sum) / xyy[1] };
    xyz
}

const UCS_L_STAR_RANGE: f32 = 2.098883786377;
const UCS_L_STAR_UPPER: f32 = 2.09885;

#[inline]
pub fn y_to_dt_ucs_l_star(y: f32) -> f32 {
    let y_hat = y.powf(0.631651345306265);
    UCS_L_STAR_RANGE * y_hat / (y_hat + 1.12426773749357)
}

#[inline]
pub fn dt_ucs_l_star_to_y(l_star: f32) -> f32 {
    (1.12426773749357 * l_star / (UCS_L_STAR_RANGE - l_star)).powf(1.5831518565279648)
}

#[inline]
pub fn xyy_to_dt_ucs_uv(xyy: Pix) -> [f32; 2] {
    const X_FACTORS: Pix = [-0.783941002840055, 0.745273540913283, 0.318707282433486, 0.0];
    const Y_FACTORS: Pix = [0.277512987809202, -0.205375866083878, 2.16743692732158, 0.0];
    const OFFSETS: Pix = [0.153836578598858, -0.165478376301988, 0.291320554395942, 0.0];
    let mut uvd = [0.0; 4];
    for c in 0..4 {
        uvd[c] = X_FACTORS[c] * xyy[0] + Y_FACTORS[c] * xyy[1] + OFFSETS[c];
    }
    let div = if uvd[2] >= 0.0 { maxf(FLT_MIN, uvd[2]) } else { minf(-FLT_MIN, uvd[2]) };
    uvd[0] /= div;
    uvd[1] /= div;
    const FACTORS: [f32; 2] = [1.39656225667, 1.4513954287];
    const HALF: [f32; 2] = [1.49217352929, 1.52488637914];
    let mut uv_star = [0.0; 2];
    for c in 0..2 {
        uv_star[c] = FACTORS[c] * uvd[c] / (uvd[c].abs() + HALF[c]);
    }
    [
        -1.124983854323892 * uv_star[0] - 0.980483721769325 * uv_star[1],
        1.86323315098672 * uv_star[0] + 1.971853092390862 * uv_star[1],
    ]
}

// Shipped process GIMPLE 6174-6201 keeps the white reciprocal in
// both chroma and brightness, before rounding the latter at L*.
#[inline]
pub fn xyy_to_dt_ucs_hcb(xyy: Pix, l_white: f32) -> Pix {
    let uv = xyy_to_dt_ucs_uv(xyy);
    let l_star = y_to_dt_ucs_l_star(xyy[2]);
    let m2 = uv[1] * uv[1] + uv[0] * uv[0];
    let reciprocal = 1.0 / l_white;
    let chroma = (reciprocal * 15.93299388885498)
        * (l_star.powf(0.6523997783660889) * m2.powf(0.6007556915283203));
    let brightness = l_star * ((chroma.powf(1.3365422487258911) + 1.0) * reciprocal);
    [uv[1].atan2(uv[0]), chroma, brightness, 0.0]
}

#[inline]
pub fn dt_ucs_jch_to_xyz(jch: Pix, l_white: f32) -> Pix {
    let l_star = clampf(jch[0] * l_white, 0.0, UCS_L_STAR_UPPER);
    let m = if l_star != 0.0 {
        ((jch[1] * (l_white * 0.06276284158229828)) * l_star.powf(-0.6523997783660889)).powf(0.8322850678616855)
    } else {
        0.0
    };
    let u_star_prime = m * jch[2].cos();
    let v_star_prime = m * jch[2].sin();
    let uv_star = [
        -5.037522385190711 * u_star_prime - 2.504856328185843 * v_star_prime,
        4.760029407436461 * u_star_prime + 2.874012963239247 * v_star_prime,
    ];
    const FACTORS: [f32; 2] = [1.39656225667, 1.4513954287];
    const HALF: [f32; 2] = [1.49217352929, 1.52488637914];
    let mut uv = [0.0; 2];
    for c in 0..2 {
        uv[c] = -HALF[c] * uv_star[c] / (uv_star[c].abs() - FACTORS[c]);
    }
    const U_FACTORS: Pix = [0.167171472114775, -0.150959086409163, 0.940254742367256, 0.0];
    const V_FACTORS: Pix = [0.141299802443708, -0.155185060382272, 1.000000000000000, 0.0];
    const OFFSETS: Pix = [-0.00801531300850582, -0.00843312433578007, -0.0256325967652889, 0.0];
    let mut xyd = [0.0; 4];
    for c in 0..4 {
        xyd[c] = U_FACTORS[c] * uv[0] + V_FACTORS[c] * uv[1] + OFFSETS[c];
    }
    let div = if xyd[2] >= 0.0 { maxf(FLT_MIN, xyd[2]) } else { minf(-FLT_MIN, xyd[2]) };
    // GIMPLE 6700-6712 sums the numerators before dividing for Z.
    xyy_to_xyz([xyd[0] / div, xyd[1] / div, dt_ucs_l_star_to_y(l_star), 0.0], (xyd[0] + xyd[1]) / div)
}

#[inline]
pub fn dt_ucs_jch_to_hsb(jch: Pix) -> Pix {
    let mut hsb = [0.0; 4];
    hsb[2] = jch[0] * (jch[1].powf(1.33654221029386) + 1.0);
    hsb[1] = if hsb[2] > 0.0 { jch[1] / hsb[2] } else { 0.0 };
    hsb[0] = jch[2];
    hsb
}

#[inline]
pub fn dt_ucs_hsb_to_jch(hsb: Pix) -> Pix {
    let mut jch = [0.0; 4];
    jch[2] = hsb[0];
    jch[1] = hsb[1] * hsb[2];
    jch[0] = hsb[2] / (jch[1].powf(1.33654221029386) + 1.0);
    jch
}

#[inline]
pub fn dt_ucs_hcb_to_jch(hcb: Pix) -> Pix {
    let mut jch = [0.0; 4];
    jch[2] = hcb[0];
    jch[1] = hcb[1];
    jch[0] = hcb[2] / (hcb[1].powf(1.33654221029386) + 1.0);
    jch
}

fn delta_h(h1: f32, h2: f32) -> f32 {
    let mut diff = h1 - h2;
    if diff < -M_PI_F {
        diff += DT_2PI_F;
    }
    if diff > M_PI_F {
        diff -= DT_2PI_F;
    }
    diff
}

fn clamp01_eq(t: f32) -> bool {
    // `t == CLAMP(t, 0, 1)` with the GLib CLAMP macro.
    let clamped = if t > 1.0 { 1.0 } else if t < 0.0 { 0.0 } else { t };
    t == clamped
}

/// `dt_UCS_22_build_gamut_LUT`. Stores M². Summation is sequential; OpenMP
/// would add the same terms in a tree, which can differ by a few ulps.
pub fn ucs_22_build_gamut_lut(input_matrix: Mat) -> Vec<f32> {
    let mut gamut = vec![0.0_f32; LUT_ELEM];
    let mut sampler = vec![0.0_f32; LUT_ELEM];
    let d65 = [d65_x(), d65_y(), 1.0, 0.0];
    let xyz_red = dot_product([1.0, 0.0, 0.0, 0.0], input_matrix);
    let xyz_green = dot_product([0.0, 1.0, 0.0, 0.0], input_matrix);
    let xyz_blue = dot_product([0.0, 0.0, 1.0, 0.0], input_matrix);
    let xyy_red = d65_xyz_to_xyy(xyz_red);
    let xyy_green = d65_xyz_to_xyy(xyz_green);
    let xyy_blue = d65_xyz_to_xyy(xyz_blue);
    let h_red = (xyy_red[1] - d65[1]).atan2(xyy_red[0] - d65[0]);
    let h_green = (xyy_green[1] - d65[1]).atan2(xyy_green[0] - d65[0]);
    let h_blue = (xyy_blue[1] - d65[1]).atan2(xyy_blue[0] - d65[0]);
    let n = 50 * LUT_ELEM;
    for i in 0..n {
        let angle = (i as f32) * 2.4543693871237338e-4 - M_PI_F;
        let tan_angle = angle.tan();
        let t_1 = delta_h(angle, h_blue) / delta_h(h_red, h_blue);
        let t_2 = delta_h(angle, h_red) / delta_h(h_green, h_red);
        let t_3 = delta_h(angle, h_green) / delta_h(h_blue, h_green);
        let (mut x_t, mut y_t) = (0.0, 0.0);
        if clamp01_eq(t_1) {
            let t = (d65[1] - xyy_blue[1] + tan_angle * (xyy_blue[0] - d65[0]))
                / (xyy_red[1] - xyy_blue[1] + tan_angle * (xyy_blue[0] - xyy_red[0]));
            x_t = xyy_blue[0] + t * (xyy_red[0] - xyy_blue[0]);
            y_t = xyy_blue[1] + t * (xyy_red[1] - xyy_blue[1]);
        } else if clamp01_eq(t_2) {
            let t = (d65[1] - xyy_red[1] + tan_angle * (xyy_red[0] - d65[0]))
                / (xyy_green[1] - xyy_red[1] + tan_angle * (xyy_red[0] - xyy_green[0]));
            x_t = xyy_red[0] + t * (xyy_green[0] - xyy_red[0]);
            y_t = xyy_red[1] + t * (xyy_green[1] - xyy_red[1]);
        } else if clamp01_eq(t_3) {
            let t = (d65[1] - xyy_green[1] + tan_angle * (xyy_green[0] - d65[0]))
                / (xyy_blue[1] - xyy_green[1] + tan_angle * (xyy_green[0] - xyy_blue[0]));
            x_t = xyy_green[0] + t * (xyy_blue[0] - xyy_green[0]);
            y_t = xyy_green[1] + t * (xyy_blue[1] - xyy_green[1]);
        }
        let xyy = [x_t, y_t, 1.0, 0.0];
        let uv = xyy_to_dt_ucs_uv(xyy);
        let hue = uv[1].atan2(uv[0]);
        let mut index = roundf_i32((hue + M_PI_F) * 81.3281707763671875);
        if index < 0 {
            index += LUT_ELEM as i32;
        }
        if index >= LUT_ELEM as i32 {
            index -= LUT_ELEM as i32;
        }
        let index = index as usize;
        gamut[index] += uv[0] * uv[0] + uv[1] * uv[1];
        sampler[index] += 1.0;
    }
    for k in 0..LUT_ELEM {
        gamut[k] /= fmaxf(1.0, sampler[k]);
    }
    gamut
}

/// JzAzBz gamut LUT from `commit_params`: max saturation on a 92³ RGB grid,
/// then a 5-tap circular box average. Max-reduction is order-independent.
pub fn jzazbz_build_gamut_lut(input_matrix: Mat) -> Vec<f32> {
    let mut sampler = vec![0.0_f32; LUT_ELEM];
    let reciprocal = 1.0989011265337467e-2_f32;
    for r in 0..STEPS {
        for g in 0..STEPS {
            for b in 0..STEPS {
                let rgb = [r as f32 * reciprocal, g as f32 * reciprocal, b as f32 * reciprocal, 0.0];
                let mut xyz = [0.0; 4];
                for i in 0..3 {
                    xyz[i] = rgb[1] * input_matrix[i][1]
                        + (rgb[2] * input_matrix[i][2] + rgb[0] * input_matrix[i][0]);
                }
                let jab = xyz_to_jzazbz(xyz);
                let j = jab[0];
                let c = fast_hypot(jab[2], jab[1]);
                let hue = jab[2].atan2(jab[1]);
                let saturation = if j > 0.0 { c / j } else { 0.0 };
                let mut index = roundf_i32((hue + M_PI_F) * 81.3281707763671875);
                if index < 0 {
                    index += LUT_ELEM as i32;
                }
                if index >= LUT_ELEM as i32 {
                    index -= LUT_ELEM as i32;
                }
                let index = index as usize;
                sampler[index] = fmaxf(sampler[index], saturation);
            }
        }
    }
    let mut lut = vec![0.0_f32; LUT_ELEM];
    for k in 2..LUT_ELEM - 2 {
        lut[k] = ((sampler[k] + sampler[k + 1]) + ((sampler[k - 2] + sampler[k - 1]) + sampler[k + 2])) * 0.2;
    }
    lut[0] = ((sampler[0] + sampler[1]) + (sampler[2] + (sampler[LUT_ELEM - 2] + sampler[LUT_ELEM - 1]))) * 0.2;
    lut[1] = ((sampler[1] + sampler[2]) + (sampler[3] + (sampler[LUT_ELEM - 1] + sampler[0]))) * 0.2;
    lut[LUT_ELEM - 1] =
        ((sampler[LUT_ELEM - 1] + sampler[0]) + (sampler[1] + (sampler[LUT_ELEM - 3] + sampler[LUT_ELEM - 2]))) * 0.2;
    lut[LUT_ELEM - 2] =
        ((sampler[LUT_ELEM - 2] + sampler[LUT_ELEM - 1]) + (sampler[0] + (sampler[LUT_ELEM - 4] + sampler[LUT_ELEM - 3]))) * 0.2;
    lut
}

/// `lookup_gamut`. `floor`/`ceil` are the C double functions.
#[inline]
pub fn lookup_gamut(lut: &[f32], hue: f32) -> f32 {
    let x_test = (hue + M_PI_F) * 81.4873275756836;
    let x_prev = (x_test as f64).floor() as f32;
    let x_next = (x_test as f64).ceil() as f32;
    let xi = (x_prev as i32) & (LUT_ELEM as i32 - 1);
    let xii = (x_next as i32) & (LUT_ELEM as i32 - 1);
    let y_prev = lut[xi as usize];
    if xi != xii {
        y_prev + (x_test - x_prev) * (lut[xii as usize] - y_prev)
    } else {
        y_prev
    }
}

/// `soft_clip`.
#[inline]
pub fn soft_clip(x: f32, soft_threshold: f32, hard_threshold: f32) -> f32 {
    let norm = hard_threshold - soft_threshold;
    if x > soft_threshold {
        soft_threshold + (1.0 - (-(x - soft_threshold) / norm).exp()) * norm
    } else {
        x
    }
}
