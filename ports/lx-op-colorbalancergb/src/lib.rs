//! CPU port of darktable 5.6.2 `iop/colorbalancergb.c` (`opacity_masks`, `process`,
//! `commit_params`) and the helpers that path calls: Filmlight Yrg/Ych, JzAzBz,
//! darktable UCS 22, `gamut_check_Yrg`, `lookup_gamut`, `soft_clip`.
//! OpenCL, the GTK interface, mask preview and the colour picker are not included.
//!
//! darktable is GPL-3.0-or-later. This port keeps the C f32 operations, including
//! `dt_vector_powf`'s polynomial `log2`/`exp2` (used for the mid-tone power) and
//! libm `hypotf` (`__FAST_MATH__` is off in that Release build).
//!
//! Pixels do not depend on each other. `lx_par` splits the frame after
//! `commit_params` has built the gamut LUT once. The UCS LUT sum stays a
//! sequential loop: darktable's OpenMP `reduction(+:)` would add those terms
//! in a tree and move a few ulps. `LX_THREADS=1` runs the pixel loop on the caller.

pub use lx_par::threads as kernel_threads;

use rayon::prelude::*;
use std::time::Instant;

mod color;
mod math;
#[cfg(target_arch = "x86_64")]
mod wide;

pub use color::{pipe_matrices, y_to_dt_ucs_l_star};
use color::*;
use math::*;

pub const MODULE_VERSION: u32 = 5;

/// `dt_iop_colorbalancrgb_saturation_t`. Introspection default is 1 (darktable UCS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum SaturationFormula {
    JzAzBz = 0,
    DtUcs = 1,
}

/// `dt_iop_colorbalancergb_params_t`, module version 5.
/// `Params::default` matches the introspection defaults (not the "basic colorfulness" presets).
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(non_snake_case)]
pub struct Params {
    pub shadows_Y: f32,
    pub shadows_C: f32,
    pub shadows_H: f32,
    pub midtones_Y: f32,
    pub midtones_C: f32,
    pub midtones_H: f32,
    pub highlights_Y: f32,
    pub highlights_C: f32,
    pub highlights_H: f32,
    pub global_Y: f32,
    pub global_C: f32,
    pub global_H: f32,
    pub shadows_weight: f32,
    pub white_fulcrum: f32,
    pub highlights_weight: f32,
    pub chroma_shadows: f32,
    pub chroma_highlights: f32,
    pub chroma_global: f32,
    pub chroma_midtones: f32,
    pub saturation_global: f32,
    pub saturation_highlights: f32,
    pub saturation_midtones: f32,
    pub saturation_shadows: f32,
    pub hue_angle: f32,
    pub brilliance_global: f32,
    pub brilliance_highlights: f32,
    pub brilliance_midtones: f32,
    pub brilliance_shadows: f32,
    pub mask_grey_fulcrum: f32,
    pub vibrance: f32,
    pub grey_fulcrum: f32,
    pub contrast: f32,
    pub saturation_formula: SaturationFormula,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            shadows_Y: 0.0,
            shadows_C: 0.0,
            shadows_H: 0.0,
            midtones_Y: 0.0,
            midtones_C: 0.0,
            midtones_H: 0.0,
            highlights_Y: 0.0,
            highlights_C: 0.0,
            highlights_H: 0.0,
            global_Y: 0.0,
            global_C: 0.0,
            global_H: 0.0,
            shadows_weight: 1.0,
            white_fulcrum: 0.0,
            highlights_weight: 1.0,
            chroma_shadows: 0.0,
            chroma_highlights: 0.0,
            chroma_global: 0.0,
            chroma_midtones: 0.0,
            saturation_global: 0.0,
            saturation_highlights: 0.0,
            saturation_midtones: 0.0,
            saturation_shadows: 0.0,
            hue_angle: 0.0,
            brilliance_global: 0.0,
            brilliance_highlights: 0.0,
            brilliance_midtones: 0.0,
            brilliance_shadows: 0.0,
            mask_grey_fulcrum: 0.1845,
            vibrance: 0.0,
            grey_fulcrum: 0.1845,
            contrast: 0.0,
            saturation_formula: SaturationFormula::DtUcs,
        }
    }
}

/// Row-major 3×3 RGB↔XYZ D50 matrices, as stored in darktable's pipe profile
/// (`matrix_in` is RGB→XYZ, `matrix_out` is XYZ→RGB).
#[derive(Clone, Copy, Debug)]
pub struct WorkProfile {
    pub matrix_in: [[f32; 3]; 3],
    pub matrix_out: [[f32; 3]; 3],
}

impl WorkProfile {
    /// Linear Rec.2020 as darktable's working profile.
    ///
    /// `matrix_in` is the Little CMS colorant tag of
    /// `_colorspaces_create_linear_rec2020_rgb_profile` (D65 primaries adapted
    /// to D50 and stored as f32). `matrix_out` is `mat3SSEinv` of that matrix.
    pub fn linear_rec2020() -> Self {
        const fn b(u: u32) -> f32 {
            f32::from_bits(u)
        }
        Self {
            matrix_in: [
                [b(0x3f2c68d8), b(0x3e29a6d4), b(0x3e000d09)],
                [b(0x3e8ede67), b(0x3f2ce390), b(0x3d3ad3c1)],
                [b(0xbafd52fa), b(0x3cf59ba4), b(0x3f4bfe72)],
            ],
            matrix_out: [
                [b(0x3fd2d919), b(0xbec98954), b(0xbe71a27b)],
                [b(0xbf2ebff7), b(0x3fd2e4df), b(0x3c51edd2)],
                [b(0x3cf320b1), b(0xbd80e9c0), b(0x3fa07f4d)],
            ],
        }
    }
}

/// Precomputed module data from `commit_params` (GUI checkerboard fields omitted).
#[derive(Clone, Debug)]
pub struct Committed {
    pub global: Pix,
    pub shadows: Pix,
    pub highlights: Pix,
    pub midtones: Pix,
    pub midtones_y: f32,
    pub chroma_global: f32,
    pub chroma: Pix,
    pub vibrance: f32,
    pub contrast: f32,
    pub saturation_global: f32,
    pub saturation: Pix,
    pub brilliance_global: f32,
    pub brilliance: Pix,
    pub hue_angle: f32,
    pub shadows_weight: f32,
    pub highlights_weight: f32,
    pub midtones_weight: f32,
    pub mask_grey_fulcrum: f32,
    pub white_fulcrum: f32,
    pub grey_fulcrum: f32,
    pub saturation_formula: SaturationFormula,
    pub gamut_lut: Vec<f32>,
}

const ANGLE_SHIFT: f32 = -30.0;
/// Middle-grey centering exponent used by the mask and by `mask_grey_fulcrum`.
const MASK_GAMMA: f32 = 0.4101205819200422;

/// `opacity_masks`. Returns `(output, output_comp)`.
#[inline]
pub fn opacity_masks(
    x: f32,
    shadows_weight: f32,
    highlights_weight: f32,
    midtones_weight: f32,
    mask_grey_fulcrum: f32,
) -> (Pix, Pix) {
    let x_offset = x - mask_grey_fulcrum;
    let x_offset_norm = x_offset / mask_grey_fulcrum;
    let alpha = 1.0 / (1.0 + (x_offset_norm * shadows_weight).exp());
    let beta = 1.0 / (1.0 + (-x_offset_norm * highlights_weight).exp());
    let alpha_comp = 1.0 - alpha;
    let beta_comp = 1.0 - beta;
    // Match the shipped process GIMPLE: exp((x - fulcrum) * (fulcrum - x) * (weight * .25)) * 8,
    // then multiply by the square of the already-multiplied opacity complements.
    let gamma_exp = (x_offset * (mask_grey_fulcrum - x) * (midtones_weight * 0.25)).exp() * 8.0;
    let alpha_beta_comp = alpha_comp * beta_comp;
    let gamma = alpha_beta_comp * alpha_beta_comp * gamma_exp;
    let gamma_comp = 1.0 - gamma;
    ([alpha, gamma, beta, 0.0], [alpha_comp, gamma_comp, beta_comp, 0.0])
}

fn grading_from_ych(y_slider: f32, chroma: f32, hue_deg: f32, rgb_norm: Pix, kind: u8) -> Pix {
    let ych = make_ych(1.0, chroma, deg2radf(hue_deg + ANGLE_SHIFT));
    let rgb = ych_to_grading_rgb(ych);
    let mut out = [0.0; 4];
    // GIMPLE 10178-10739 folds the neutral RGB offsets into the grade.
    for c in 0..4 {
        out[c] = match kind {
            0 => rgb[c] + (rgb_norm[c] * y_slider - rgb_norm[c]),
            1 => rgb[c] + ((y_slider + 1.0) - rgb_norm[c]),
            _ => 1.0 / (rgb[c] + (1.0 - rgb_norm[c])),
        };
    }
    out
}

/// Numeric part of `commit_params`, including the profile-dependent gamut LUT.
/// Checkerboard colours and the GUI config keys are not read.
pub fn commit_params(p: &Params, profile: &WorkProfile) -> Committed {
    let rgb_norm = ych_to_grading_rgb([1.0, 0.0, 1.0, 0.0]);
    let global = grading_from_ych(p.global_Y, p.global_C, p.global_H, rgb_norm, 0);
    let shadows = grading_from_ych(p.shadows_Y, p.shadows_C, p.shadows_H, rgb_norm, 1);
    let highlights = grading_from_ych(p.highlights_Y, p.highlights_C, p.highlights_H, rgb_norm, 1);
    let midtones = grading_from_ych(p.midtones_Y, p.midtones_C, p.midtones_H, rgb_norm, 2);
    let shadows_weight = 2.0 + p.shadows_weight * 2.0;
    let highlights_weight = 2.0 + p.highlights_weight * 2.0;
    let midtones_weight = sqf(shadows_weight) * sqf(highlights_weight)
        / (sqf(shadows_weight) + sqf(highlights_weight));
    let input_matrix = gamut_input_matrix(profile.matrix_in);
    let gamut_lut = match p.saturation_formula {
        SaturationFormula::JzAzBz => jzazbz_build_gamut_lut(input_matrix),
        SaturationFormula::DtUcs => {
            // The 25,600 samples depend on the input matrix alone. Retain
            // only the shipped profile and leave custom matrices uncached.
            static REC2020: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
            let standard = WorkProfile::linear_rec2020().matrix_in;
            if profile.matrix_in.iter().flatten().zip(standard.iter().flatten())
                .all(|(x, y)| x.to_bits() == y.to_bits())
            {
                REC2020.get_or_init(|| ucs_22_build_gamut_lut(input_matrix)).clone()
            } else {
                ucs_22_build_gamut_lut(input_matrix)
            }
        },
    };
    Committed {
        global,
        shadows,
        highlights,
        midtones,
        midtones_y: 1.0 / (1.0 + p.midtones_Y),
        chroma_global: p.chroma_global,
        chroma: [p.chroma_shadows, p.chroma_midtones, p.chroma_highlights, 0.0],
        vibrance: p.vibrance,
        contrast: 1.0 + p.contrast,
        saturation_global: p.saturation_global,
        saturation: [p.saturation_shadows, p.saturation_midtones, p.saturation_highlights, 0.0],
        brilliance_global: p.brilliance_global,
        brilliance: [p.brilliance_shadows, p.brilliance_midtones, p.brilliance_highlights, 0.0],
        hue_angle: deg2radf(p.hue_angle),
        shadows_weight,
        highlights_weight,
        midtones_weight,
        mask_grey_fulcrum: p.mask_grey_fulcrum.powf(MASK_GAMMA),
        white_fulcrum: p.white_fulcrum.exp2(),
        grey_fulcrum: p.grey_fulcrum,
        saturation_formula: p.saturation_formula,
        gamut_lut,
    }
}

struct Pipe<'a> {
    d: &'a Committed,
    input_t: Mat,
    output_t: Mat,
    hue_r00: f32,
    hue_r01: f32,
    hue_r10: f32,
    hue_r11: f32,
    l_white: f32,
    /// Copied once per `process` so the pixel loop indexes a fixed 512-bin ring
    /// instead of chasing the committed `Vec`.
    gamut: [f32; LUT_ELEM],
    /// Default Develop drags leave vibrance at 0 and, off the contrast slider,
    /// leave contrast and midtone Y at 1. Those `powf` calls are identities on
    /// this CRT (`powf(x, 1) == x`, `powf(x, 0) == 1` for finite `x > 0`).
    masks_idle: bool,
    vibrance_idle: bool,
    contrast_one: bool,
    midtones_y_one: bool,
}

struct Front {
    xyz: Pix,
    opacities: Pix,
}

fn pipe_from<'a>(committed: &'a Committed, profile: &WorkProfile) -> Pipe<'a> {
    let (input_t, output_t) = pipe_matrices(profile.matrix_in, profile.matrix_out);
    let mut gamut = [0.0; LUT_ELEM];
    let n = committed.gamut_lut.len().min(LUT_ELEM);
    gamut[..n].copy_from_slice(&committed.gamut_lut[..n]);
    Pipe {
        d: committed,
        input_t,
        output_t,
        hue_r00: committed.hue_angle.cos(),
        hue_r01: -committed.hue_angle.sin(),
        hue_r10: committed.hue_angle.sin(),
        hue_r11: committed.hue_angle.cos(),
        l_white: y_to_dt_ucs_l_star(committed.white_fulcrum),
        gamut,
        masks_idle: committed.shadows[..3] == [1.0; 3]
            && committed.highlights[..3] == [1.0; 3]
            && committed.chroma == [0.0; 4] && committed.saturation == [0.0; 4]
            && committed.brilliance == [0.0; 4],
        vibrance_idle: committed.vibrance == 0.0,
        contrast_one: committed.contrast == 1.0,
        midtones_y_one: committed.midtones_y == 1.0,
    }
}

/// Scene-referred grade, through the Y fulcrum contrast. Returns D65 XYZ and the luma masks.
#[inline(always)]
fn pixel_front(px: Pix, pipe: &Pipe<'_>) -> Front {
    let d = pipe.d;
    let mut rgb = px;
    clipneg(&mut rgb);

    let mut lms = apply_transposed(rgb, pipe.input_t);
    let mut yrg = lms_to_yrg(lms);
    let mut ych = yrg_to_ych(yrg);
    ych[0] = maxf(ych[0], 0.0);

    // A global-only edit has no zone-weighted terms. For alpha and
    // beta in [0,1], (1-a)+a rounds to 1 at the neutral gains.
    let (opacities, opacities_comp) = if pipe.masks_idle {
        ([0.0; 4], [1.0; 4])
    } else {
        opacity_masks(ych[0].powf(MASK_GAMMA), d.shadows_weight, d.highlights_weight,
            d.midtones_weight, d.mask_grey_fulcrum)
    };

    let cos_h = ych[2];
    let sin_h = ych[3];
    ych[2] = pipe.hue_r00 * cos_h + pipe.hue_r01 * sin_h;
    ych[3] = pipe.hue_r10 * cos_h + pipe.hue_r11 * sin_h;

    let chroma_boost = d.chroma_global
        + ((opacities[0] * d.chroma[0] + opacities[2] * d.chroma[2]) + opacities[1] * d.chroma[1]);
    let vibrance = if pipe.vibrance_idle {
        0.0
    } else {
        d.vibrance * (1.0 - ych[1].powf(d.vibrance.abs()))
    };
    let chroma_factor = maxf(1.0 + (vibrance + chroma_boost), 0.0);
    ych[1] *= chroma_factor;
    gamut_check_yrg(&mut ych);

    yrg = ych_to_yrg(ych);
    lms = yrg_to_lms(yrg);
    rgb = lms_to_grading_rgb(lms);

    for c in 0..4 {
        rgb[c] += d.global[c];
    }
    for c in 0..4 {
        rgb[c] *= opacities_comp[2] * (opacities_comp[0] + opacities[0] * d.shadows[c])
            + opacities[2] * d.highlights[c];
    }
    let mut sign = [0.0; 4];
    let mut abs_rgb = [0.0; 4];
    let mut scaled = [0.0; 4];
    for c in 0..4 {
        sign[c] = if rgb[c] < 0.0 { -1.0 } else { 1.0 };
        abs_rgb[c] = rgb[c].abs();
        scaled[c] = abs_rgb[c] / d.white_fulcrum;
    }
    rgb = vector_powf(scaled, d.midtones);
    for c in 0..4 {
        rgb[c] = rgb[c] * sign[c] * d.white_fulcrum;
    }

    lms = grading_rgb_to_lms(rgb);
    yrg = lms_to_yrg(lms);
    let y_mid = maxf(yrg[0] / d.white_fulcrum, 0.0);
    yrg[0] = if pipe.midtones_y_one { y_mid } else { y_mid.powf(d.midtones_y) } * d.white_fulcrum;
    let y_contrast = yrg[0] / d.grey_fulcrum;
    yrg[0] = d.grey_fulcrum * if pipe.contrast_one { y_contrast } else { y_contrast.powf(d.contrast) };
    lms = yrg_to_lms(yrg);
    Front { xyz: lms_to_xyz(lms), opacities }
}

#[inline(always)]
fn pixel_perceptual(mut xyz_d65: Pix, opacities: Pix, pipe: &Pipe<'_>) -> Pix {
    let d = pipe.d;
    if d.saturation_formula == SaturationFormula::JzAzBz {
        let jab = xyz_to_jzazbz(xyz_d65);
        let mut jc = [jab[0], fast_hypot(jab[1], jab[2])];
        let h = jab[2].atan2(jab[1]);
        let t = jc[1].atan2(jc[0]);
        let sin_t = t.sin();
        let cos_t = t.cos();
        let boosts = [
            (1.0 + d.brilliance_global) + scalar_product(opacities, d.brilliance),
            d.saturation_global + scalar_product(opacities, d.saturation),
        ];
        let mut so0 = jc[0] * cos_t + jc[1] * sin_t;
        let so1 = so0 * minf(maxf(t * boosts[1], -t), M_PI_2_F - t);
        so0 = maxf(so0 * boosts[0], 0.0);
        jc[0] = maxf(so0 * cos_t + so1 * (-sin_t), 0.0);
        jc[1] = maxf(so0 * sin_t + so1 * cos_t, 0.0);

        let out_max_sat_h = lookup_gamut(&pipe.gamut, h);
        let sat = if jc[0] > 0.0 {
            soft_clip(jc[1] / jc[0], 0.8 * out_max_sat_h, out_max_sat_h)
        } else {
            out_max_sat_h
        };
        let max_c_at_sat = jc[0] * sat;
        let max_j_at_sat = if sat > 0.0 { jc[1] / sat } else { jc[0] };
        jc[0] = (jc[0] + max_j_at_sat) / 2.0;
        jc[1] = (jc[1] + max_c_at_sat) / 2.0;

        let cos_hh = h.cos();
        let sin_hh = h.sin();
        // Same constants as `dt_JzAzBz_2_XYZ` (`d0`, `d = -0.56`).
        const D0: f32 = 1.6295499532821566e-11;
        const DD: f32 = -0.56;
        let mut iz = jc[0] + D0;
        iz /= 1.0 + DD - DD * iz;
        iz = maxf(iz, 0.0);
        let izazbz = [iz, jc[1] * cos_hh, jc[1] * sin_hh, 0.0];
        let mut lms_test = [0.0; 4];
        for i in 0..3 {
            lms_test[i] = iz + (izazbz[1] * JZ_AI_TRANS[1][i] + izazbz[2] * JZ_AI_TRANS[2][i]);
        }
        let mut max_c = jc[1];
        if lms_test[0] < 0.0 {
            max_c = minf(-iz / (JZ_AI_TRANS[1][0] * cos_hh + JZ_AI_TRANS[2][0] * sin_hh), max_c);
        }
        if lms_test[1] < 0.0 {
            max_c = minf(-iz / (JZ_AI_TRANS[1][1] * cos_hh + JZ_AI_TRANS[2][1] * sin_hh), max_c);
        }
        if lms_test[2] < 0.0 {
            max_c = minf(-iz / (JZ_AI_TRANS[1][2] * cos_hh + JZ_AI_TRANS[2][2] * sin_hh), max_c);
        }
        let jab_out = [jc[0], max_c * cos_hh, max_c * sin_hh, 0.0];
        xyz_d65 = jzazbz_to_xyz(jab_out);
    } else {
        let xyy = d65_xyz_to_xyy(xyz_d65);
        let mut hcb = xyy_to_dt_ucs_hcb(xyy, pipe.l_white);
        let radius = fast_hypot(hcb[1], hcb[2]);
        let sin_t = if radius > 0.0 { hcb[1] / radius } else { 0.0 };
        let cos_t = if radius > 0.0 { hcb[2] / radius } else { 0.0 };
        let p = maxf(FLT_MIN, hcb[1]);
        let w = sin_t * hcb[1] + cos_t * hcb[2];
        let saturation = scalar_product(opacities, d.saturation);
        let mut a = if d.saturation_global + saturation > -1.0 {
            (1.0 + d.saturation_global) + saturation
        } else { 0.0 };
        let b = maxf((1.0 + d.brilliance_global) + scalar_product(opacities, d.brilliance), 0.0);
        let max_a = fast_hypot(p, w) / p;
        a = soft_clip(a, 0.5 * max_a, max_a);
        let p_prime = (a - 1.0) * p;
        let w_prime = (sqf(p) * (1.0 - sqf(a)) + sqf(w)).sqrt() * b;
        hcb[1] = maxf(cos_t * p_prime + sin_t * w_prime, 0.0);
        hcb[2] = maxf((-sin_t) * p_prime + cos_t * w_prime, 0.0);
        let mut jch = dt_ucs_hcb_to_jch(hcb);

        let max_colorfulness = lookup_gamut(&pipe.gamut, jch[2]);
        let max_chroma = ((1.0 / pipe.l_white) * 15.93299388885498)
            * ((jch[0] * pipe.l_white).powf(0.6523997524738018)
                * max_colorfulness.powf(0.6007556915283203));
        let boundary = dt_ucs_jch_to_hsb([jch[0], max_chroma, jch[2], 0.0]);
        let mut hsb = [hcb[0], if hcb[2] > 0.0 { hcb[1] / hcb[2] } else { 0.0 }, hcb[2], 0.0];
        hsb[1] = soft_clip(hsb[1], 0.8 * boundary[1], boundary[1]);
        jch = dt_ucs_hsb_to_jch(hsb);
        xyz_d65 = dt_ucs_jch_to_xyz(jch, pipe.l_white);
    }
    xyz_d65
}

#[inline(always)]
fn pixel_project(xyz_d65: Pix, pipe: &Pipe<'_>) -> [f32; 4] {
    let mut pix_out = apply_transposed(xyz_d65, pipe.output_t);
    clipneg(&mut pix_out);
    pix_out
}

#[inline(always)]
fn process_pixel(px: Pix, pipe: &Pipe<'_>) -> Pix {
    let front = pixel_front(px, pipe);
    let xyz = pixel_perceptual(front.xyz, front.opacities, pipe);
    pixel_project(xyz, pipe)
}

#[inline(always)]
fn load_pixel(src: &[f32]) -> Pix {
    [src[0], src[1], src[2], src[3]]
}

#[inline(always)]
fn store_pixel(dst: &mut [f32], px: Pix) {
    dst[0] = px[0];
    dst[1] = px[1];
    dst[2] = px[2];
    dst[3] = px[3];
}

fn render_row(src: &[f32], dst: &mut [f32], pipe: &Pipe<'_>) {
    #[cfg(target_arch = "x86_64")]
    let done = if wide::covers(pipe) {
        // SAFETY: `covers` includes the check for AVX2 and FMA.
        unsafe { wide::render(src, dst, pipe) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let done = 0;
    render_scalar(&src[done..], &mut dst[done..], pipe);
}

fn render_scalar(src: &[f32], dst: &mut [f32], pipe: &Pipe<'_>) {
    for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        store_pixel(dst, process_pixel(load_pixel(src), pipe));
    }
}

fn render_span(src: &[f32], dst: &mut [f32], row: usize, pipe: &Pipe<'_>) {
    let rows = src.len() / row;
    for y in 0..rows {
        let start = y * row;
        render_row(&src[start..start + row], &mut dst[start..start + row], pipe);
    }
    let tail = rows * row;
    if tail < src.len() {
        render_row(&src[tail..], &mut dst[tail..], pipe);
    }
}

fn render_pixels(input: &[f32], out: &mut [f32], width: usize, pipe: &Pipe<'_>) {
    let row = width.saturating_mul(4);
    if row == 0 || out.is_empty() {
        return;
    }
    let height = out.len() / row;
    // `lx_par::threads` also builds the shared pool at `LX_THREADS`.
    let workers = lx_par::threads();
    if workers <= 1 || height <= 1 {
        render_span(input, out, row, pipe);
        return;
    }
    // Sixteen row groups per worker. UCS cost varies by pixel, so the old
    // four-bands-per-worker split left a straggler on large Fit frames.
    let rows_per = (height / (workers * 16)).max(1);
    let chunk = rows_per * row;
    out.par_chunks_mut(chunk)
        .zip(input.par_chunks(chunk))
        .for_each(|(dst, src)| render_span(src, dst, row, pipe));
}

/// Per-pixel CPU `process`. `input` is tightly packed RGBA f32, length `w * h * 4`.
/// Mask preview is off, matching a pipeline render with no GUI attached.
///
/// `commit_params` (the gamut LUT) runs once per call, then the pixels. The LUT
/// is not rebuilt per pixel, and the pixel loop does not allocate.
pub fn process(input: &[f32], w: usize, h: usize, params: &Params, profile: &WorkProfile) -> Vec<f32> {
    assert_eq!(input.len(), w * h * 4, "RGBA buffer length must equal w*h*4");
    let mut out = vec![0.0; input.len()];
    process_into(input, &mut out, w, h, params, profile);
    out
}

/// Same maths as [`process`], writing into a caller-owned buffer so the pipe
/// can reuse the suffix allocation across stages.
pub fn process_into(
    input: &[f32],
    out: &mut [f32],
    w: usize,
    h: usize,
    params: &Params,
    profile: &WorkProfile,
) {
    assert_eq!(input.len(), w * h * 4, "RGBA buffer length must equal w*h*4");
    assert_eq!(out.len(), input.len(), "RGBA output length must equal input");
    let committed = commit_params(params, profile);
    let pipe = pipe_from(&committed, profile);
    render_pixels(input, out, w, &pipe);
}

/// Prepare the same pixel kernel once for an outer parallel strip walk.
/// Each call consumes a packed run of independent RGBA pixels.
pub fn strip_processor<'a>(
    committed: &'a Committed, profile: &WorkProfile,
) -> impl Fn(&[f32], &mut [f32]) + Sync + 'a + use<'a> {
    let pipe = pipe_from(committed, profile);
    move |input, output| {
        assert_eq!(input.len(), output.len());
        assert_eq!(input.len() % 4, 0);
        render_row(input, output, &pipe);
    }
}

/// One-thread stage times for the bench. Not the shipped `process` path:
/// each stage is timed over the whole frame, serially, so the three pixel
/// figures add up to one pass and the LUT build is separate.
pub struct StageProfile {
    pub commit_ms: f64,
    pub yrg_grade_ms: f64,
    pub perceptual_ms: f64,
    pub project_ms: f64,
}

pub fn profile_stages(input: &[f32], w: usize, h: usize, params: &Params, profile: &WorkProfile) -> StageProfile {
    assert_eq!(input.len(), w * h * 4, "RGBA buffer length must equal w*h*4");
    let t = Instant::now();
    let committed = commit_params(params, profile);
    let commit_ms = t.elapsed().as_secs_f64() * 1e3;
    let pipe = pipe_from(&committed, profile);
    let mut yrg = 0.0;
    let mut perceptual = 0.0;
    let mut project = 0.0;
    // Reused so the timers are the arithmetic, not a fresh allocation per chunk.
    let mut fronts: Vec<Front> = Vec::with_capacity(4_096);
    let mut xyzs: Vec<Pix> = Vec::with_capacity(4_096);
    for chunk in input.chunks(4_096 * 4) {
        fronts.clear();
        let t = Instant::now();
        for px in chunk.chunks_exact(4) {
            fronts.push(pixel_front(load_pixel(px), &pipe));
        }
        yrg += t.elapsed().as_secs_f64();
        xyzs.clear();
        let t = Instant::now();
        for front in &fronts {
            xyzs.push(pixel_perceptual(front.xyz, front.opacities, &pipe));
        }
        perceptual += t.elapsed().as_secs_f64();
        let t = Instant::now();
        for xyz in &xyzs {
            std::hint::black_box(pixel_project(*xyz, &pipe));
        }
        project += t.elapsed().as_secs_f64();
    }
    StageProfile {
        commit_ms,
        yrg_grade_ms: yrg * 1e3,
        perceptual_ms: perceptual * 1e3,
        project_ms: project * 1e3,
    }
}

#[test]
fn global_sliders_match_explicit_zone_masks() {
    let profile = WorkProfile::linear_rec2020();
    for (contrast, saturation_global) in [(0.2, 0.0), (0.0, -0.35)] {
        let params = Params { contrast, saturation_global, ..Default::default() };
        let committed = commit_params(&params, &profile);
        let fast = pipe_from(&committed, &profile);
        let mut reference = pipe_from(&committed, &profile);
        reference.masks_idle = false;
        for i in 0..1024 {
            let x = i as f32 / 511.0;
            let px = [x, 1.0 - x, x * x, 1.0];
            assert_eq!(process_pixel(px, &fast).map(f32::to_bits),
                       process_pixel(px, &reference).map(f32::to_bits));
        }
    }
}

/// Every lane of the eight-pixel path must return the scalar path's bits, on
/// ordinary colours, on extreme and special values, and on every control.
#[test]
fn eight_pixels_match_one_by_one() {
    let profile = WorkProfile::linear_rec2020();
    let mut random = lx_vmath::testing::Random::new(3);
    for case in 0..48 {
        let mut p = Params::default();
        let mut unit = || random.unit() * 2.0 - 1.0;
        if case >= 2 {
            let k = if case % 3 == 0 { 1.0 } else { 0.3 };
            for v in [&mut p.shadows_Y, &mut p.midtones_Y, &mut p.highlights_Y, &mut p.global_Y,
                &mut p.chroma_shadows, &mut p.chroma_midtones, &mut p.chroma_highlights, &mut p.chroma_global,
                &mut p.saturation_shadows, &mut p.saturation_midtones, &mut p.saturation_highlights,
                &mut p.saturation_global, &mut p.brilliance_shadows, &mut p.brilliance_midtones,
                &mut p.brilliance_highlights, &mut p.brilliance_global, &mut p.vibrance, &mut p.contrast] {
                *v = unit() * k;
            }
            for v in [&mut p.shadows_C, &mut p.midtones_C, &mut p.highlights_C, &mut p.global_C] { *v = unit().abs() * k; }
            for v in [&mut p.shadows_H, &mut p.midtones_H, &mut p.highlights_H, &mut p.global_H, &mut p.hue_angle] {
                *v = unit() * 180.0;
            }
            p.white_fulcrum = unit() * 2.0;
            p.shadows_weight = 1.0 + unit();
            p.highlights_weight = 1.0 + unit();
        }
        match case % 4 {
            1 => p = Params { contrast: p.contrast, saturation_global: p.saturation_global, ..Params::default() },
            2 => p = Params { vibrance: p.vibrance, chroma_global: p.chroma_global, ..Params::default() },
            _ => {}
        }
        let input = random.pixels(1 << 16);
        let committed = commit_params(&p, &profile);
        let pipe = pipe_from(&committed, &profile);
        let (mut fast, mut reference) = (vec![1.0; input.len()], vec![2.0; input.len()]);
        render_row(&input, &mut fast, &pipe);
        render_scalar(&input, &mut reference, &pipe);
        lx_vmath::testing::assert_same(&input, &fast, &reference, &format!("{p:?}"));
    }
}
