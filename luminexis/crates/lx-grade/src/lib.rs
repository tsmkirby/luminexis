//! LUMINEXIS Live grading v1, forked from the P4-62 exact CPU port.
//! Source: darktable colorbalancergb (GPL-3.0-or-later).
pub use lx_par::threads as kernel_threads;

use std::sync::OnceLock;
mod profile;
use profile::smoothstep;
pub use profile::{Crossovers, GradeV1, Handle};

mod color;
mod math;

use color::*;
use math::*;

pub use lx_op_colorbalancergb::{Committed, Params, SaturationFormula, WorkProfile};
pub const MODULE_VERSION: u32 = 1;

const ANGLE_SHIFT: f32 = -30.0;
/// Middle-grey centering exponent used by the mask and by `mask_grey_fulcrum`.
const MASK_GAMMA: f32 = 0.4101205819200422;

/// `opacity_masks`. Returns `(output, output_comp)`.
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
    (
        [alpha, gamma, beta, 0.0],
        [alpha_comp, gamma_comp, beta_comp, 0.0],
    )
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
        SaturationFormula::DtUcs => ucs_22_build_gamut_lut(input_matrix),
    };
    Committed {
        global,
        shadows,
        highlights,
        midtones,
        midtones_y: 1.0 / (1.0 + p.midtones_Y),
        chroma_global: p.chroma_global,
        chroma: [
            p.chroma_shadows,
            p.chroma_midtones,
            p.chroma_highlights,
            0.0,
        ],
        vibrance: p.vibrance,
        contrast: 1.0 + p.contrast,
        saturation_global: p.saturation_global,
        saturation: [
            p.saturation_shadows,
            p.saturation_midtones,
            p.saturation_highlights,
            0.0,
        ],
        brilliance_global: p.brilliance_global,
        brilliance: [
            p.brilliance_shadows,
            p.brilliance_midtones,
            p.brilliance_highlights,
            0.0,
        ],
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
    grade: Option<&'a GradeV1>,
    input_t: Mat,
    output_t: Mat,
    hue_r00: f32,
    hue_r01: f32,
    hue_r10: f32,
    hue_r11: f32,
    l_white: f32,
}

struct Front {
    xyz: Pix,
    opacities: Pix,
}

fn pipe_from<'a>(committed: &'a Committed, profile: &WorkProfile) -> Pipe<'a> {
    let (input_t, output_t) = pipe_matrices(profile.matrix_in, profile.matrix_out);
    Pipe {
        d: committed,
        grade: None,
        input_t,
        output_t,
        hue_r00: committed.hue_angle.cos(),
        hue_r01: -committed.hue_angle.sin(),
        hue_r10: committed.hue_angle.sin(),
        hue_r11: committed.hue_angle.cos(),
        l_white: y_to_dt_ucs_l_star(committed.white_fulcrum),
    }
}

/// Scene-referred grade, through the Y fulcrum contrast. Returns D65 XYZ and the luma masks.
#[inline]
fn pixel_front(px: &[f32], pipe: &Pipe<'_>) -> Option<Front> {
    let d = pipe.d;
    let mut rgb = [px[0], px[1], px[2], px[3]];
    clipneg(&mut rgb);

    let mut lms = apply_transposed(rgb, pipe.input_t);
    let mut yrg = lms_to_yrg(lms);
    let mut ych = yrg_to_ych(yrg);
    ych[0] = maxf(ych[0], 0.0);

    let (opacities, opacities_comp) = opacity_masks(
        ych[0].powf(MASK_GAMMA),
        d.shadows_weight,
        d.highlights_weight,
        d.midtones_weight,
        d.mask_grey_fulcrum,
    );

    let cos_h = ych[2];
    let sin_h = ych[3];
    ych[2] = pipe.hue_r00 * cos_h + pipe.hue_r01 * sin_h;
    ych[3] = pipe.hue_r10 * cos_h + pipe.hue_r11 * sin_h;

    let chroma_boost = d.chroma_global
        + ((opacities[0] * d.chroma[0] + opacities[2] * d.chroma[2]) + opacities[1] * d.chroma[1]);
    let vibrance = d.vibrance * (1.0 - ych[1].powf(d.vibrance.abs()));
    let chroma_factor = maxf(1.0 + (vibrance + chroma_boost), 0.0);
    ych[1] *= chroma_factor;
    gamut_check_yrg(&mut ych);

    yrg = ych_to_yrg(ych);
    lms = yrg_to_lms(yrg);
    rgb = lms_to_grading_rgb(lms);

    let mut exponent = d.midtones;
    let mut y_exponent = d.midtones_y;
    if let Some(grade) = pipe.grade {
        let [shadow, middle, highlight] = grade.crossovers.weights(ych[0]);
        let fade = smoothstep(0.0, 0.003, ych[0]) * (1.0 - smoothstep(0.7, 1.0, ych[0]));
        if [shadow, middle, highlight]
            .into_iter()
            .zip(grade.handles)
            .all(|(weight, handle)| {
                weight == 0.0 || (fade * handle.radius == 0.0 && handle.luminance == 0.0)
            })
        {
            return None;
        }
        for c in 0..4 {
            rgb[c] += d.global[c];
            rgb[c] *= 1.0
                + shadow * (fade * (d.shadows[c] - 1.0) + grade.handles[0].luminance)
                + highlight * (fade * (d.highlights[c] - 1.0) + grade.handles[2].luminance);
        }
        exponent = d.midtones.map(|p| 1.0 + middle * fade * (p - 1.0));
        y_exponent = 1.0 + middle * (d.midtones_y - 1.0);
    } else {
        for c in 0..4 {
            rgb[c] += d.global[c];
        }
        for c in 0..4 {
            rgb[c] *= opacities_comp[2] * (opacities_comp[0] + opacities[0] * d.shadows[c])
                + opacities[2] * d.highlights[c];
        }
    }
    let mut sign = [0.0; 4];
    let mut abs_rgb = [0.0; 4];
    let mut scaled = [0.0; 4];
    for c in 0..4 {
        sign[c] = if rgb[c] < 0.0 { -1.0 } else { 1.0 };
        abs_rgb[c] = rgb[c].abs();
        scaled[c] = abs_rgb[c] / d.white_fulcrum;
    }
    rgb = vector_powf(scaled, exponent);
    for c in 0..4 {
        rgb[c] = rgb[c] * sign[c] * d.white_fulcrum;
    }

    lms = grading_rgb_to_lms(rgb);
    yrg = lms_to_yrg(lms);
    yrg[0] = maxf(yrg[0] / d.white_fulcrum, 0.0).powf(y_exponent) * d.white_fulcrum;
    yrg[0] = d.grey_fulcrum * (yrg[0] / d.grey_fulcrum).powf(d.contrast);
    lms = yrg_to_lms(yrg);
    Some(Front {
        xyz: lms_to_xyz(lms),
        opacities,
    })
}

#[inline]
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

        let out_max_sat_h = lookup_gamut(&d.gamut_lut, h);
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
            max_c = minf(
                -iz / (JZ_AI_TRANS[1][0] * cos_hh + JZ_AI_TRANS[2][0] * sin_hh),
                max_c,
            );
        }
        if lms_test[1] < 0.0 {
            max_c = minf(
                -iz / (JZ_AI_TRANS[1][1] * cos_hh + JZ_AI_TRANS[2][1] * sin_hh),
                max_c,
            );
        }
        if lms_test[2] < 0.0 {
            max_c = minf(
                -iz / (JZ_AI_TRANS[1][2] * cos_hh + JZ_AI_TRANS[2][2] * sin_hh),
                max_c,
            );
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
        } else {
            0.0
        };
        let b = maxf(
            (1.0 + d.brilliance_global) + scalar_product(opacities, d.brilliance),
            0.0,
        );
        let max_a = fast_hypot(p, w) / p;
        a = soft_clip(a, 0.5 * max_a, max_a);
        let p_prime = (a - 1.0) * p;
        let w_prime = (sqf(p) * (1.0 - sqf(a)) + sqf(w)).sqrt() * b;
        hcb[1] = maxf(cos_t * p_prime + sin_t * w_prime, 0.0);
        hcb[2] = maxf((-sin_t) * p_prime + cos_t * w_prime, 0.0);
        let mut jch = dt_ucs_hcb_to_jch(hcb);

        let max_colorfulness = lookup_gamut(&d.gamut_lut, jch[2]);
        let max_chroma = ((1.0 / pipe.l_white) * 15.93299388885498)
            * ((jch[0] * pipe.l_white).powf(0.6523997524738018)
                * max_colorfulness.powf(0.6007556915283203));
        let boundary = dt_ucs_jch_to_hsb([jch[0], max_chroma, jch[2], 0.0]);
        let mut hsb = [
            hcb[0],
            if hcb[2] > 0.0 { hcb[1] / hcb[2] } else { 0.0 },
            hcb[2],
            0.0,
        ];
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
fn process_pixel(px: &[f32], pipe: &Pipe<'_>) -> [f32; 4] {
    let Some(front) = pixel_front(px, pipe) else {
        return [px[0], px[1], px[2], px[3]];
    };
    let xyz = pixel_perceptual(front.xyz, front.opacities, pipe);
    let mut output = pixel_project(xyz, pipe);
    if pipe.grade.is_some() {
        output[3] = px[3];
    }
    output
}

fn render_pixels(input: &[f32], out: &mut [f32], pipe: &Pipe<'_>) {
    lx_par::par_bands_mut(out, 4, 1_024, |i0, band| {
        for (i, dst) in band.chunks_exact_mut(4).enumerate() {
            let s = (i0 + i) * 4;
            dst.copy_from_slice(&process_pixel(&input[s..s + 4], pipe));
        }
    });
}

/// Per-pixel CPU `process`. `input` is tightly packed RGBA f32, length `w * h * 4`.
/// Mask preview is off, matching a pipeline render with no GUI attached.
///
/// `commit_params` (the gamut LUT) runs once per call, then the pixels. The LUT
/// is not rebuilt per pixel, and the pixel loop does not allocate.
pub fn process_stock(
    input: &[f32],
    w: usize,
    h: usize,
    params: &Params,
    profile: &WorkProfile,
) -> Vec<f32> {
    assert_eq!(
        input.len(),
        w * h * 4,
        "RGBA buffer length must equal w*h*4"
    );
    let committed = commit_params(params, profile);
    let pipe = pipe_from(&committed, profile);
    let mut out = Vec::with_capacity(input.len());
    // Every lane is written by `render_pixels` before the buffer is read.
    unsafe {
        out.set_len(input.len());
    }
    render_pixels(input, &mut out, &pipe);
    out
}

/// Cumulative calibration stages for the headless measurement harness.
/// The persisted operator always selects V1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CalibrationStep {
    Stock,
    Hue,
    HueGain,
    V1,
}

/// Live commit shares the exact stock gamut table and grading-vector ordering.
pub fn commit(grade: &GradeV1) -> Committed {
    commit_for_step(grade, CalibrationStep::V1)
}

fn commit_for_step(grade: &GradeV1, step: CalibrationStep) -> Committed {
    static DEFAULTS: OnceLock<Committed> = OnceLock::new();
    let mut d = DEFAULTS
        .get_or_init(|| commit_params(&Params::default(), &WorkProfile::linear_rec2020()))
        .clone();
    let neutral = ych_to_grading_rgb([1.0, 0.0, 1.0, 0.0]);
    let vectors: [Pix; 3] = std::array::from_fn(|zone| {
        let (angle, chroma) = profile::ych(zone, grade.handles[zone], step);
        ych_to_grading_rgb(make_ych(1.0, chroma, angle))
    });
    let sh_luma = if step == CalibrationStep::V1 {
        0.0
    } else {
        grade.handles[0].luminance
    };
    let hi_luma = if step == CalibrationStep::V1 {
        0.0
    } else {
        grade.handles[2].luminance
    };
    d.shadows = std::array::from_fn(|c| vectors[0][c] + ((1.0 + sh_luma) - neutral[c]));
    d.midtones = std::array::from_fn(|c| 1.0 / (vectors[1][c] + (1.0 - neutral[c])));
    d.highlights = std::array::from_fn(|c| vectors[2][c] + ((1.0 + hi_luma) - neutral[c]));
    let mid_luma = grade.handles[1].luminance;
    d.midtones_y = 1.0
        / (1.0
            + if step == CalibrationStep::V1 {
                mid_luma.max(-0.99)
            } else {
                mid_luma
            });
    d
}

pub fn process(input: &[f32], output: &mut [f32], grade: &GradeV1) {
    process_calibration(input, output, grade, CalibrationStep::V1);
}

pub fn process_calibration(
    input: &[f32],
    output: &mut [f32],
    grade: &GradeV1,
    step: CalibrationStep,
) {
    assert_eq!(input.len(), output.len());
    assert_eq!(input.len() % 4, 0);
    if grade.is_identity() {
        output.copy_from_slice(input);
        return;
    }
    let d = commit_for_step(grade, step);
    let mut pipe = pipe_from(&d, &WorkProfile::linear_rec2020());
    if step == CalibrationStep::V1 {
        pipe.grade = Some(grade);
    }
    render_pixels(input, output, &pipe);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_fork_matches_exact_port_bit_for_bit() {
        let profile = WorkProfile::linear_rec2020();
        let input: Vec<f32> = (0..2048)
            .flat_map(|i| {
                let r = (i % 31) as f32 / 17.0;
                let g = (i % 43) as f32 / 29.0;
                let b = (i % 53) as f32 / 37.0;
                [r, g, b, 1.0]
            })
            .collect();
        for saturation_formula in [SaturationFormula::DtUcs, SaturationFormula::JzAzBz] {
            for params in [
                Params {
                    saturation_formula,
                    ..Default::default()
                },
                Params {
                    shadows_C: 0.13,
                    shadows_H: 30.0,
                    midtones_C: 0.3,
                    midtones_H: 140.0,
                    highlights_C: 0.15,
                    highlights_H: 280.0,
                    global_C: 0.04,
                    shadows_Y: -0.1,
                    midtones_Y: 0.2,
                    highlights_Y: 0.1,
                    contrast: 0.2,
                    vibrance: 0.1,
                    saturation_global: 0.2,
                    saturation_formula,
                    ..Default::default()
                },
            ] {
                let actual = process_stock(&input, 2048, 1, &params, &profile);
                let expected = lx_op_colorbalancergb::process(&input, 2048, 1, &params, &profile);
                for (a, b) in actual.iter().zip(expected) {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
            }
        }
    }

    #[test]
    fn stock_calibration_handles_use_exact_native_commit() {
        let grade = GradeV1 {
            handles: [
                Handle {
                    hue: 23.0,
                    radius: 0.22,
                    luminance: -0.1,
                },
                Handle {
                    hue: 142.0,
                    radius: 0.17,
                    luminance: 0.2,
                },
                Handle {
                    hue: 270.0,
                    radius: 0.08,
                    luminance: 0.15,
                },
            ],
            ..Default::default()
        };
        let params = Params {
            shadows_H: 23.0,
            shadows_C: 0.22,
            shadows_Y: -0.1,
            midtones_H: 142.0,
            midtones_C: 0.17,
            midtones_Y: 0.2,
            highlights_H: 270.0,
            highlights_C: 0.08,
            highlights_Y: 0.15,
            ..Default::default()
        };
        let input = [0.01, 0.02, 0.03, 1.0, 0.21, 0.33, 0.52, 1.0];
        let mut actual = [0.0; 8];
        process_calibration(&input, &mut actual, &grade, CalibrationStep::Stock);
        let expected =
            lx_op_colorbalancergb::process(&input, 2, 1, &params, &WorkProfile::linear_rec2020());
        for (a, b) in actual.iter().zip(expected) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn zero_handles_preserve_every_bit() {
        let input = [-0.0, -1.0, 12.0, f32::from_bits(0x7fc0_002a)];
        let mut output = [0.0; 4];
        process(&input, &mut output, &GradeV1::default());
        assert_eq!(input.map(f32::to_bits), output.map(f32::to_bits));
    }

    #[test]
    fn bright_pixel_at_neutral_fade_rounds_to_identity() {
        // Worst input from the Fit GPU parity capture.
        let input = [0.98828757, 0.9837985, 0.35056093, 0.0];
        let grade = GradeV1 {
            handles: [120.0, 240.0, 30.0].map(|hue| Handle {
                hue,
                radius: 0.5,
                luminance: 0.0,
            }),
            ..Default::default()
        };
        let profile = WorkProfile::linear_rec2020();
        let (input_t, _) = pipe_matrices(profile.matrix_in, profile.matrix_out);
        let y = lms_to_yrg(apply_transposed(input, input_t))[0];
        // Y is just below white, but the f32 smoothstep rounds to one.
        assert!(y < 1.0 && y > 0.9999, "scene Y = {y}");
        assert_eq!(smoothstep(0.7, 1.0, y), 1.0);
        let mut output = [0.0; 4];
        process(&input, &mut output, &grade);
        assert_eq!(input.map(f32::to_bits), output.map(f32::to_bits));
    }

    #[test]
    fn masks_partition_unity_and_do_not_overlap_outside_crossovers() {
        let pivots = Crossovers::default();
        assert_eq!(pivots.weights(0.01), [1.0, 0.0, 0.0]);
        assert_eq!(pivots.weights(0.18), [0.0, 1.0, 0.0]);
        assert_eq!(pivots.weights(1.0), [0.0, 0.0, 1.0]);
        for i in 0..=2000 {
            let [s, m, h] = pivots.weights(i as f32 / 1000.0);
            assert!((s + m + h - 1.0).abs() <= f32::EPSILON);
            assert!(s >= 0.0 && m >= 0.0 && h >= 0.0 && s * h == 0.0);
        }
    }
}
