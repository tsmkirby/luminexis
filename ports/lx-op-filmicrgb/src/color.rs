//! Colour plumbing: profile matrices, RGB<->Ych, gamut mapping.
//!
//! Every matrix in this file is a `dt_colormatrix_t`: `float[4][4]`, row-major,
//! only `[0..3][0..3]` meaningful, rows as stored.

use crate::crt;
use crate::{mn, mx};

pub type Mat = [[f32; 4]; 4];

const fn fb(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// `dt_colormatrix_mul` (dttypes.h:205-217): `dst[k][i] = ((m1[k][0]*m2[0][i] +
/// m1[k][1]*m2[1][i]) + m1[k][2]*m2[2][i])`, the accumulator starting at 0 and
/// the `+0` dropped by `-ffast-math`. `prepare_RGB_Yrg_matrices` confirms the
/// association (`mulps`/`addps` pairs at RVA 0x5630+0x58..+0x90).
pub fn mat_mul(m1: &Mat, m2: &Mat) -> Mat {
    let mut d = [[0.0f32; 4]; 4];
    for k in 0..3 {
        for i in 0..4 {
            let t0 = m1[k][0] * m2[0][i];
            let t1 = m1[k][1] * m2[1][i];
            let t2 = m1[k][2] * m2[2][i];
            d[k][i] = (t0 + t1) + t2;
        }
    }
    d
}

/// `dt_colormatrix_transpose` (dttypes.h:219-229). Copies the fourth lane.
pub fn transpose(src: &Mat) -> Mat {
    let mut d = [[0.0f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            d[r][c] = src[c][r];
        }
    }
    d
}

/// `dt_apply_transposed_color_matrix` (colorspaces_inline_conversions.h:121-127):
/// `out[r] = (m[0][r]*in[0] + m[1][r]*in[1]) + m[2][r]*in[2]`
/// (`gamut_check_RGB+0x189` `addps`).
#[inline]
pub fn apply(m: &Mat, inp: &[f32]) -> [f32; 4] {
    let mut o = [0.0f32; 4];
    for r in 0..4 {
        let a = m[0][r] * inp[0];
        let b = m[1][r] * inp[1];
        let c = m[2][r] * inp[2];
        o[r] = (a + b) + c;
    }
    o
}

/// `XYZ_D50_to_D65_CAT16` (chromatic_adaptation.h:375-378).
const D50_TO_D65_CAT16: Mat = [
    [9.89466254e-01, -4.00304626e-02, 4.40530317e-02, 0.0],
    [-5.40518733e-03, 1.00666069e+00, -1.75551955e-03, 0.0],
    [-4.03920992e-04, 1.50768030e-02, 1.30210211e+00, 0.0],
    [0.0; 4],
];
/// `XYZ_D65_to_D50_CAT16` (chromatic_adaptation.h:390-393).
const D65_TO_D50_CAT16: Mat = [
    [1.01085433e+00, 4.07086103e-02, -3.41445825e-02, 0.0],
    [5.42814201e-03, 9.93581926e-01, 1.15592039e-03, 0.0],
    [2.50722468e-04, -1.14918759e-02, 7.67964947e-01, 0.0],
    [0.0; 4],
];
/// `XYZ_D65_to_LMS_2006_D65` (colorspaces_inline_conversions.h:984-987).
///
/// This is the *stored* matrix — `prepare_RGB_Yrg_matrices` multiplies by
/// `XYZ_D65_to_LMS_2006_D65` and not by its `_trans` copy
/// (gamut_mapping.h:164), which is what makes a neutral land exactly on the
/// `Yrg_to_Ych` pole (0.21902143, 0.54371398); see
/// `neutral_lands_on_zero_chroma`.
const XYZ_TO_LMS: Mat = [
    [0.257085, 0.859943, -0.031061, 0.0],
    [-0.394427, 1.175800, 0.106423, 0.0],
    [0.064856, -0.076250, 0.559067, 0.0],
    [0.0; 4],
];
/// `LMS_2006_D65_to_XYZ_D65` (colorspaces_inline_conversions.h:994-997).
const LMS_TO_XYZ: Mat = [
    [1.80794659, -1.29971660, 0.34785879, 0.0],
    [0.61783960, 0.39595453, -0.04104687, 0.0],
    [-0.12546960, 0.20478038, 1.74274183, 0.0],
    [0.0; 4],
];
/// `filmlightRGB_D65_to_LMS_D65_trans` (colorspaces_inline_conversions.h:1024-1027).
const GRADING_TO_LMS_TRANS: Mat = [
    [0.95, 0.05, 0.00, 0.0],
    [0.38, 0.62, 0.00, 0.0],
    [0.00, 0.03, 0.97, 0.0],
    [0.0; 4],
];
/// `LMS_D65_to_filmlightRGB_D65_trans` (colorspaces_inline_conversions.h:1029-1033).
const LMS_TO_GRADING_TRANS: Mat = [
    [1.08771930, -0.0877193, 0.0, 0.0],
    [-0.66666667, 1.66666667, 0.0, 0.0],
    [0.02061856, -0.05154639, 1.03092784, 0.0],
    [0.0; 4],
];

/// An `dt_iop_order_iccprofile_info_t` as far as filmic reads it. The matrices
/// are the values captured in `ports/fixtures/work_profile_rec2020.json`.
#[derive(Clone)]
pub struct Profile {
    pub matrix_in: Mat,
    pub matrix_out: Mat,
    /// `nonlinearlut`: 0 for the linear profiles, 3 for sRGB.
    pub nonlinearlut: i32,
    /// `lut_in` with `unbounded_coeffs_in`, present iff `nonlinearlut > 0`.
    pub trc: Option<Trc>,
}

/// A per-channel input TRC: the 65536-entry `lut_in` plus the exponential
/// extrapolation above 1.0 built by `_init_unbounded_coeffs`.
#[derive(Clone)]
pub struct Trc {
    pub lutsize: usize,
    /// `lut_in[0]` for the three channels; negative marks a linear channel.
    pub lut: [Vec<f32>; 3],
    pub coeffs: [[f32; 3]; 3],
}

/// `extrapolate_lut` (iop_profile.h:269-280). The clamp is `CLAMPS(v *
/// (lutsize-1), 0, lutsize-1)`; `t` is a truncation of `ft` and `f = ft - t`.
#[inline]
pub fn extrapolate_lut(lut: &[f32], v: f32, lutsize: usize) -> f32 {
    let hi = (lutsize - 1) as f32;
    let ft = if v * hi > hi {
        hi
    } else if v * hi < 0.0 {
        0.0
    } else {
        v * hi
    };
    let t = if ft < (lutsize - 2) as f32 {
        ft
    } else {
        (lutsize - 2) as f32
    };
    let ti = t as usize;
    let f = ft - ti as f32;
    let l1 = lut[ti];
    let l2 = lut[ti + 1];
    l1 * (ti as f32 + (1.0 - ft)) + l2 * f
}

/// `eval_exp` (iop_profile.h:284-288).
#[inline]
pub fn eval_exp(coeff: &[f32; 3], x: f32) -> f32 {
    coeff[1] * crt::pow(x * coeff[0], coeff[2])
}

impl Trc {
    /// `dt_ioppr_apply_trc` (iop_profile.h:295-309).
    #[inline]
    pub fn apply(&self, rgb: &[f32], out: &mut [f32; 4]) {
        for c in 0..3 {
            out[c] = if self.lut[c][0] >= 0.0 {
                if rgb[c] < 1.0 {
                    extrapolate_lut(&self.lut[c], rgb[c], self.lutsize)
                } else {
                    eval_exp(&self.coeffs[c], rgb[c])
                }
            } else {
                rgb[c]
            };
        }
        out[3] = 0.0;
    }
}

/// `dt_ioppr_get_rgb_matrix_luminance` (iop_profile.h:315-338).
#[inline]
pub fn matrix_luminance(profile: Option<&Profile>, rgb: &[f32]) -> f32 {
    match profile {
        Some(p) if p.nonlinearlut != 0 && p.trc.is_some() => {
            let mut lin = [0.0f32; 4];
            p.trc.as_ref().unwrap().apply(rgb, &mut lin);
            let m = &p.matrix_in[1];
            m[0] * lin[0] + m[1] * lin[1] + m[2] * lin[2]
        }
        Some(p) => {
            let m = &p.matrix_in[1];
            m[0] * rgb[0] + m[1] * rgb[1] + m[2] * rgb[2]
        }
        None => camera_rgb_luminance(rgb),
    }
}

/// `dt_camera_rgb_luminance` (colorspaces_inline_conversions.h:806-809).
#[inline]
pub fn camera_rgb_luminance(rgb: &[f32]) -> f32 {
    rgb[0] * 0.2225045 + rgb[1] * 0.7168786 + rgb[2] * 0.0606169
}

/// `prepare_RGB_Yrg_matrices` (gamut_mapping.h:157-169).
fn prepare_rgb_yrg(profile: &Profile) -> (Mat, Mat) {
    let t = mat_mul(&D50_TO_D65_CAT16, &profile.matrix_in);
    let input_matrix = mat_mul(&XYZ_TO_LMS, &t);
    let t2 = mat_mul(&D65_TO_D50_CAT16, &LMS_TO_XYZ);
    let output_matrix = mat_mul(&profile.matrix_out, &t2);
    (input_matrix, output_matrix)
}

/// `filmic_v4_prepare_matrices` (filmicrgb.c:1747-1772), returning the six
/// matrices in source order plus `use_output_profile`.
pub struct GamutMatrices {
    pub input_matrix_trans: Mat,
    pub output_matrix: Mat,
    pub output_matrix_trans: Mat,
    pub export_input_matrix_trans: Mat,
    pub export_output_matrix: Mat,
    pub export_output_matrix_trans: Mat,
    pub use_output_profile: bool,
}

pub fn prepare_matrices(work: Option<&Profile>, export: Option<&Profile>) -> GamutMatrices {
    let mut g = GamutMatrices {
        input_matrix_trans: [[0.0; 4]; 4],
        output_matrix: [[0.0; 4]; 4],
        output_matrix_trans: [[0.0; 4]; 4],
        export_input_matrix_trans: [[0.0; 4]; 4],
        export_output_matrix: [[0.0; 4]; 4],
        export_output_matrix_trans: [[0.0; 4]; 4],
        use_output_profile: false,
    };
    // A NULL work profile cannot be dereferenced by the v6/v7 path; the fixtures
    // only pair it with the old sciences, which never build these matrices.
    if let Some(w) = work {
        let (inp, out) = prepare_rgb_yrg(w);
        g.input_matrix_trans = transpose(&inp);
        g.output_matrix = out;
        g.output_matrix_trans = transpose(&out);
    }
    if let Some(e) = export {
        let (inp, out) = prepare_rgb_yrg(e);
        g.export_input_matrix_trans = transpose(&inp);
        g.export_output_matrix = out;
        g.export_output_matrix_trans = transpose(&out);
        g.use_output_profile = true;
    }
    g
}

// --- Kirk/Filmlight Yrg <-> Ych (colorspaces_inline_conversions.h:1052-1133) ---

/// `LMS_to_Yrg`: `Y = 0.68990272*L[0] + 0.34832189*L[1]`, then the LMS are
/// divided by their sum and re-expressed in grading RGB. `-ffast-math` turns
/// the three divisions into one reciprocal plus three multiplies
/// (`gamut_check_RGB+0x10A` `divss` then `+0x11E` `mulps`).
#[inline]
fn lms_to_yrg(lms: &[f32]) -> [f32; 4] {
    let y = 0.68990272 * lms[0] + 0.34832189 * lms[1];
    let a = lms[0] + lms[1] + lms[2];
    let mut n = [0.0f32; 4];
    // Shipped COMISS followed by JE also takes the zero branch for unordered sums.
    if a != 0.0 && !a.is_nan() {
        let inv = 1.0 / a;
        for c in 0..4 {
            n[c] = lms[c] * inv;
        }
    }
    let rgb = apply(&LMS_TO_GRADING_TRANS, &n);
    [y, rgb[0], rgb[1], 0.0]
}

/// `Yrg_to_LMS`: rebuild the normalized grading RGB, convert back, rescale by
/// the same Y weights.
#[inline]
fn yrg_to_lms(yrg: &[f32; 4]) -> [f32; 4] {
    let y = yrg[0];
    let r = yrg[1];
    let g = yrg[2];
    // Shipped GIMPLE 12255-12256 and 13465-13466 group r+g first.
    let b = 1.0 - (r + g);
    let rgb = [r, g, b, 0.0];
    let lms = apply(&GRADING_TO_LMS_TRANS, &rgb);
    let denom = 0.68990272 * lms[0] + 0.34832189 * lms[1];
    let a = if denom == 0.0 { 0.0 } else { y / denom };
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        out[c] = lms[c] * a;
    }
    out
}

/// `Yrg_to_Ych`: polar around the D65 white point, `(cos,sin)=(1,0)` at zero
/// chroma; `dt_fast_hypotf(g, r)` is `sqrtf(g*g + r*r)`.
#[inline]
fn yrg_to_ych(yrg: &[f32; 4]) -> ([f32; 4], [f32; 2]) {
    let y = yrg[0];
    let r = yrg[1] - 0.21902143;
    let g = yrg[2] - 0.54371398;
    let c = (g * g + r * r).sqrt();
    // COMISS/JE at real.asm c416-c422 takes the zero-hue branch for
    // unordered chroma too. The other branch stores the packed hue division
    // (c435-c46b).
    let (cos_h, sin_h) = if c != 0.0 && !c.is_nan() {
        let reciprocal = crate::rcp_newton(c);
        (r * reciprocal, g * reciprocal)
    } else {
        (1.0, 0.0)
    };
    let scalar_hue = if c != 0.0 && !c.is_nan() {
        [r / c, g / c]
    } else {
        [1.0, 0.0]
    };
    ([y, c, cos_h, sin_h], scalar_hue)
}

/// `Ych_to_Yrg`.
#[inline]
fn ych_to_yrg(ych: &[f32; 4]) -> [f32; 4] {
    let c = ych[1];
    let r = c * ych[2] + 0.21902143;
    let g = c * ych[3] + 0.54371398;
    [ych[0], r, g, 0.0]
}

/// `RGB_to_Ych` (gamut_mapping.h:119-134).
#[inline]
pub fn rgb_to_ych(inp: &[f32], matrix_trans: &Mat) -> [f32; 4] {
    let lms = apply(matrix_trans, inp);
    yrg_to_ych(&lms_to_yrg(&lms)).0
}

pub(crate) fn rgb_to_ych_with_scalar_hue(inp: &[f32], matrix_trans: &Mat) -> ([f32; 4], [f32; 2]) {
    yrg_to_ych(&lms_to_yrg(&apply(matrix_trans, inp)))
}

/// `Ych_to_RGB` (gamut_mapping.h:137-153).
#[inline]
pub fn ych_to_rgb(ych: &[f32; 4], matrix_out_trans: &Mat) -> [f32; 4] {
    let lms = yrg_to_lms(&ych_to_yrg(ych));
    apply(matrix_out_trans, &lms)
}

/// `gamut_check_Yrg` (colorspaces_inline_conversions.h:1200-1234). Chroma is
/// clipped at constant hue and luminance by the Yrg triangle.
#[inline]
fn gamut_check_yrg(ych: &mut [f32; 4], scalar_hue: [f32; 2]) {
    const D65_R: f32 = 0.21902143;
    const D65_G: f32 = 0.54371398;
    const REMAINING: f32 = 0.23726457357406616;
    let mut max_c = ych[1];
    // GIMPLE 29742-29798: scalar hue products select the triangle bounds;
    // the first two divisions use the packed hue and the third uses scalar hue.
    let r = scalar_hue[0] * max_c;
    let g = scalar_hue[1] * max_c;
    if r < -D65_R {
        max_c = mn(-D65_R / ych[2], max_c);
    }
    if g < -D65_G {
        max_c = mn(-D65_G / ych[3], max_c);
    }
    if r + g > REMAINING {
        max_c = mn(REMAINING / (scalar_hue[0] + scalar_hue[1]), max_c);
    }
    ych[1] = max_c;
}

/// `CIE_Y_1931_to_CIE_Y_2006` (gamut_mapping.h:31).
#[inline]
fn cie_y_2006(x: f32) -> f32 {
    1.05785528 * x
}

/// `_clip_chroma_white_raw` (gamut_mapping.h:34-61).
fn clip_chroma_white_raw(
    coeffs: &[f32; 4],
    target_white: f32,
    y: f32,
    cos_h: f32,
    sin_h: f32,
) -> f32 {
    let denominator_y_coeff = coeffs[0] * (0.979381443298969 * cos_h + 0.391752577319588 * sin_h)
        + coeffs[1] * (0.0206185567010309 * cos_h + 0.608247422680412 * sin_h)
        - coeffs[2] * (cos_h + sin_h);
    let denominator_target_term =
        target_white * (0.68285981628866 * cos_h + 0.482137060515464 * sin_h);
    if denominator_y_coeff == 0.0 {
        return crate::FLT_MAX;
    }
    let y_asymptote = denominator_target_term / denominator_y_coeff;
    if y <= y_asymptote {
        return crate::FLT_MAX;
    }
    let denominator = y * denominator_y_coeff - denominator_target_term;
    let numerator = -0.427506877216495
        * (y * ((0.856492345150334 * coeffs[1] + 0.554995960637719 * coeffs[2]) + coeffs[0])
            - 0.988237752433297 * target_white);
    numerator / denominator
}

/// `_clip_chroma_white` (gamut_mapping.h:63-84).
fn clip_chroma_white(coeffs: &[f32; 4], target_white: f32, y: f32, cos_h: f32, sin_h: f32) -> f32 {
    let eps = 1e-3f32;
    let max_y = cie_y_2006(target_white);
    let delta_y = mx(max_y - y, 0.0);
    let max_chroma = if delta_y < eps {
        (delta_y * 999.99993896484375 / max_y)
            * clip_chroma_white_raw(coeffs, target_white, (1.0 - eps) * max_y, cos_h, sin_h)
    } else {
        clip_chroma_white_raw(coeffs, target_white, y, cos_h, sin_h)
    };
    if max_chroma >= 0.0 {
        max_chroma
    } else {
        crate::FLT_MAX
    }
}

/// `_clip_chroma_black` (gamut_mapping.h:87-106).
fn clip_chroma_black(coeffs: &[f32; 4], cos_h: f32, sin_h: f32) -> f32 {
    let denominator = coeffs[0] * (0.979381443298969 * cos_h + 0.391752577319588 * sin_h)
        + coeffs[1] * (0.0206185567010309 * cos_h + 0.608247422680412 * sin_h)
        - coeffs[2] * (cos_h + sin_h);
    if denominator == 0.0 {
        return crate::FLT_MAX;
    }
    let numerator = -0.427506877216495
        * ((0.856492345150334 * coeffs[1] + 0.554995960637719 * coeffs[2]) + coeffs[0]);
    let max_chroma = numerator / denominator;
    if max_chroma >= 0.0 {
        max_chroma
    } else {
        crate::FLT_MAX
    }
}

/// `Ych_max_chroma_without_negatives` (gamut_mapping.h:108-116).
fn ych_max_chroma_without_negatives(matrix_out: &Mat, cos_h: f32, sin_h: f32) -> f32 {
    let r = clip_chroma_black(&matrix_out[0], cos_h, sin_h);
    let g = clip_chroma_black(&matrix_out[1], cos_h, sin_h);
    let b = clip_chroma_black(&matrix_out[2], cos_h, sin_h);
    mn(mn(r, g), b)
}

/// `Ych_max_chroma` (gamut_mapping.h:172-189).
fn ych_max_chroma(matrix_out: &Mat, target_white: f32, y: f32, cos_h: f32, sin_h: f32) -> f32 {
    let r = clip_chroma_white(&matrix_out[0], target_white, y, cos_h, sin_h);
    let g = clip_chroma_white(&matrix_out[1], target_white, y, cos_h, sin_h);
    let b = clip_chroma_white(&matrix_out[2], target_white, y, cos_h, sin_h);
    let max_white = mn(mn(r, g), b);
    let max_black = ych_max_chroma_without_negatives(matrix_out, cos_h, sin_h);
    mn(max_black, max_white)
}

/// `filmic_desaturate_v4` (filmicrgb.c:1614-1649).
fn filmic_desaturate_v4(orig: &[f32; 4], fin: &mut [f32; 4], saturation: f32) {
    let chroma_original = orig[1] * orig[0];
    let mut chroma_final = fin[1] * fin[0];
    let delta_chroma = saturation * (chroma_original - chroma_final);
    let filmic_brightens = fin[0] > orig[0];
    let filmic_resat = chroma_original < chroma_final;
    let filmic_desat = chroma_original > chroma_final;
    let user_resat = saturation > 0.0;
    let user_desat = saturation < 0.0;
    chroma_final = if filmic_brightens && filmic_resat {
        (chroma_original + chroma_final) * 0.5
    } else if (user_resat && filmic_desat) || user_desat {
        chroma_final + delta_chroma
    } else {
        chroma_final
    };
    fin[1] = mx(chroma_final / fin[0], 0.0);
}

/// `gamut_check_RGB` (filmicrgb.c:1652-1689), RVA 0x5ab0.
fn gamut_check_rgb(
    matrix_in_trans: &Mat,
    matrix_out: &Mat,
    matrix_out_trans: &Mat,
    display_black: f32,
    display_white: f32,
    ych_in: &[f32; 4],
    rgb_out: &mut [f32; 4],
) {
    let mut brightened = ych_to_rgb(ych_in, matrix_out_trans);
    let min_pix = mn(mn(brightened[0], brightened[1]), brightened[2]);
    let black_offset = mx(-min_pix, 0.0);
    for c in 0..4 {
        brightened[c] += black_offset;
    }
    let ych_brightened = rgb_to_ych(&brightened, matrix_in_trans);
    let y = crate::clamp_glib(
        (ych_in[0] + ych_brightened[0]) * 0.5,
        cie_y_2006(display_black),
        cie_y_2006(display_white),
    );
    let cos_h = ych_in[2];
    let sin_h = ych_in[3];
    let new_chroma = mn(
        ych_in[1],
        ych_max_chroma(matrix_out, display_white, y, cos_h, sin_h),
    );
    let ych = [y, new_chroma, cos_h, sin_h];
    *rgb_out = ych_to_rgb(&ych, matrix_out_trans);
    for c in 0..3 {
        // real.asm 60f4-6101: compare white < RGB, otherwise MAXPS(RGB, zero).
        rgb_out[c] = if rgb_out[c] > display_white {
            display_white
        } else {
            mx(rgb_out[c], 0.0)
        };
    }
}

/// `gamut_mapping` (filmicrgb.c:1692-1744).
#[allow(clippy::too_many_arguments)]
pub fn gamut_mapping(
    ych_final: &mut [f32; 4],
    ych_original: &[f32; 4],
    pix_out: &mut [f32; 4],
    m: &GamutMatrices,
    display_black: f32,
    display_white: f32,
    saturation: f32,
) {
    gamut_mapping_with_scalar_hue(
        ych_final,
        ych_original,
        pix_out,
        m,
        display_black,
        display_white,
        saturation,
        [ych_original[2], ych_original[3]],
    );
}

pub(crate) fn gamut_mapping_with_scalar_hue(
    ych_final: &mut [f32; 4],
    ych_original: &[f32; 4],
    pix_out: &mut [f32; 4],
    m: &GamutMatrices,
    display_black: f32,
    display_white: f32,
    saturation: f32,
    scalar_hue: [f32; 2],
) {
    ych_final[2] = ych_original[2];
    ych_final[3] = ych_original[3];
    ych_final[0] = crate::clamp_glib(
        ych_final[0],
        cie_y_2006(display_black),
        cie_y_2006(display_white),
    );
    filmic_desaturate_v4(ych_original, ych_final, saturation);
    gamut_check_yrg(ych_final, scalar_hue);
    if !m.use_output_profile {
        gamut_check_rgb(
            &m.input_matrix_trans,
            &m.output_matrix,
            &m.output_matrix_trans,
            display_black,
            display_white,
            ych_final,
            pix_out,
        );
    } else {
        gamut_check_rgb(
            &m.export_input_matrix_trans,
            &m.export_output_matrix,
            &m.export_output_matrix_trans,
            display_black,
            display_white,
            ych_final,
            pix_out,
        );
        // Export RGB -> CIE LMS 2006 D65 -> pipeline RGB D50.
        let lms = apply(&m.export_input_matrix_trans, pix_out);
        *pix_out = apply(&m.output_matrix_trans, &lms);
    }
}

// --- the built-in profile table (ports/fixtures/work_profile_rec2020.json) ---

const fn m(rows: [[u32; 3]; 3]) -> Mat {
    let mut o = [[0.0f32; 4]; 4];
    let mut r = 0;
    while r < 3 {
        let mut c = 0;
        while c < 3 {
            o[r][c] = fb(rows[r][c]);
            c += 1;
        }
        r += 1;
    }
    o
}

pub static LIN_REC2020: Profile = Profile {
    matrix_in: m([
        [0x3f2c68d8, 0x3e29a6d4, 0x3e000d09],
        [0x3e8ede67, 0x3f2ce390, 0x3d3ad3c1],
        [0xbafd52fa, 0x3cf59ba4, 0x3f4bfe72],
    ]),
    matrix_out: m([
        [0x3fd2d919, 0xbec98954, 0xbe71a27b],
        [0xbf2ebff7, 0x3fd2e4df, 0x3c51edd2],
        [0x3cf320b1, 0xbd80e9c0, 0x3fa07f4d],
    ]),
    nonlinearlut: 0,
    trc: None,
};

pub static LIN_REC709: Profile = Profile {
    matrix_in: m([
        [0x3edf4039, 0x3ec52eee, 0x3e1278f1],
        [0x3e63d244, 0x3f378798, 0x3d783d6e],
        [0x3c641a8c, 0x3dc6d0ee, 0x3f36c21e],
    ]),
    matrix_out: m([
        [0x4048974e, 0xbfcf024d, 0xbefb3bf8],
        [0xbf7a8ec5, 0x3ff54363, 0x3d08f639],
        [0x3d936463, 0xbe6a8441, 0x3fb3f097],
    ]),
    nonlinearlut: 0,
    trc: None,
};

pub static ADOBE_RGB: Profile = Profile {
    matrix_in: m([
        [0x3f1c17ea, 0x3e5234a4, 0x3e18c2f3],
        [0x3e9f49fd, 0x3f202ca0, 0x3d817307],
        [0x3c9f7c87, 0x3d795c81, 0x3f3e9af9],
    ]),
    matrix_out: m([
        [0x3ffb341f, 0xbf1c54b1, 0xbeaec90a],
        [0xbf7a8ec5, 0x3ff54365, 0x3d08f636],
        [0x3ceb34f2, 0xbe101545, 0x3facb541],
    ]),
    nonlinearlut: 3,
    // The Adobe RGB 2.19921875 gamma LUT is not modelled: no fixture uses this
    // profile as a work profile, and the export-profile path only reads the two
    // matrices. See the "open items" in the result file.
    trc: None,
};

pub static DISPLAY_P3: Profile = Profile {
    matrix_in: m([
        [0x3f03dea1, 0x3e957f14, 0x3e20de92],
        [0x3e76f9e1, 0x3f31374b, 0x3d8851e6],
        [0xba89a3b2, 0x3d2b8ac6, 0x3f48b8cb],
    ]),
    matrix_out: m([
        [0x4019db40, 0xbf7d6c42, 0xbecb9706],
        [0xbf579b99, 0x3fe64038, 0x3c836714],
        [0x3d4573ad, 0xbdc77e5e, 0x3fa312ad],
    ]),
    nonlinearlut: 3,
    // Same as Adobe RGB above: the TRC is not modelled because no fixture
    // reaches it.
    trc: None,
};

/// `cmsBuildParametricToneCurve(NULL, 4, srgb_parameters)` with
/// `{2.4, 1/1.055, 0.055/1.055, 1/12.92, 0.04045}` (colorspaces.c:405-407),
/// evaluated the way `cmsEvalToneCurveFloat` does for a parametric curve: the
/// comparison and the power are double.
fn srgb_trc_table(lutsize: usize) -> Vec<f32> {
    let g = 2.4f64;
    let a = 1.0f64 / 1.055;
    let b = 0.055f64 / 1.055;
    let c = 1.0f64 / 12.92;
    let d = 0.04045f64;
    let denom = (lutsize - 1) as f32;
    (0..lutsize)
        .map(|k| {
            let x = (k as f32) * (1.0 / denom);
            let v = x as f64;
            let y = if v >= d { (a * v + b).powf(g) } else { v * c };
            if y > 1.0 {
                1.0f32
            } else {
                y as f32
            }
        })
        .collect()
}

/// `_init_unbounded_coeffs` (iop_profile.c:330-361) + `dt_iop_estimate_exp`
/// (imageop_math.h:98-127), for one channel's LUT.
fn estimate_exp(lut: &[f32], lutsize: usize) -> [f32; 3] {
    let xs = [0.7f32, 0.8, 0.9, 1.0];
    let ys = [
        extrapolate_lut(lut, xs[0], lutsize),
        extrapolate_lut(lut, xs[1], lutsize),
        extrapolate_lut(lut, xs[2], lutsize),
        extrapolate_lut(lut, xs[3], lutsize),
    ];
    let x0 = xs[3];
    let y0 = ys[3];
    let mut g = 0.0f32;
    let mut cnt = 0;
    for k in 0..3 {
        let yy = ys[k] / y0;
        let xx = xs[k] / x0;
        if yy > 0.0 && xx > 0.0 {
            let gg = crt::log(ys[k] / y0) / crt::log(xs[k] / x0);
            g += gg;
            cnt += 1;
        }
    }
    if cnt != 0 {
        g *= 1.0 / (cnt as f32);
    } else {
        g = 1.0;
    }
    [1.0 / x0, y0, g]
}

/// Builds the sRGB (v2, matrix-shaper) profile's input TRC exactly as
/// `_colorspaces_get_matrix_from_profile` does: 65536 LUT samples of the shared
/// transfer function, and the exponential fit above 1.0.
pub fn srgb_profile() -> Profile {
    const LUTSIZE: usize = 65536;
    let table = srgb_trc_table(LUTSIZE);
    let coeff = estimate_exp(&table, LUTSIZE);
    // sRGB and linear Rec.709 share the same lcms matrix (D65 primaries), which
    // is what `ports/fixtures/work_profile_rec2020.json` records for both.
    Profile {
        matrix_in: LIN_REC709.matrix_in,
        matrix_out: LIN_REC709.matrix_out,
        // `nonlinearlut` counts the channels whose LUT is not marked linear.
        nonlinearlut: 3,
        trc: Some(Trc {
            lutsize: LUTSIZE,
            lut: [table.clone(), table.clone(), table],
            coeffs: [coeff, coeff, coeff],
        }),
    }
}

/// The pipe profile for a captured `working_profile_enum` / `output_profile_enum`.
/// `-1` is "the export pipe's own" (linear Rec.2020 in every capture), `-2` is
/// no profile at all, and `>= 0` is the darktable profile type.
pub fn profile_for(enum_value: i64) -> Option<Profile> {
    match enum_value {
        -2 => None,
        1 => Some(srgb_profile()),
        2 => Some(ADOBE_RGB.clone()),
        3 => Some(LIN_REC709.clone()),
        4 => Some(LIN_REC2020.clone()),
        26 => Some(DISPLAY_P3.clone()),
        _ => Some(LIN_REC2020.clone()),
    }
}
