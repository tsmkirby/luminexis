// SPDX-License-Identifier: GPL-3.0-or-later
//! Channel previews for the three color blend spaces.

use crate::mask_profile::MaskProfile;
use crate::{BlendError, BlendMode, ColorSpace, MaskPlane, Roi, color, display, lab};

/// Render a serialized darktable channel display request to the module output.
/// Bit 2 selects the processed pixel. The other channel bits select the preview.
/// Call this for channel display requests when there is no work profile.
pub fn render_without_profile(
    input: &[f32],
    input_roi: Roi,
    output: &mut [f32],
    output_roi: Roi,
    mask: MaskPlane<'_>,
    space: ColorSpace,
    request: u32,
    boosts: &[f32; 16],
    inherit_mask_display: bool,
) -> Result<(), BlendError> {
    render(
        input,
        input_roi,
        output,
        output_roi,
        mask,
        space,
        request,
        boosts,
        inherit_mask_display,
        None,
    )
}

/// Render a channel preview with the matrix profile selected for this stage.
pub fn render(
    input: &[f32],
    input_roi: Roi,
    output: &mut [f32],
    output_roi: Roi,
    mask: MaskPlane<'_>,
    space: ColorSpace,
    request: u32,
    boosts: &[f32; 16],
    inherit_mask_display: bool,
    profile: Option<&MaskProfile<'_>>,
) -> Result<(), BlendError> {
    let request = request & 0x3fc;
    let use_output = request & 4 != 0;
    let channel = request >> 3;
    let boost_offset = if use_output { 4 } else { 0 };
    let factor = |index: usize| (-boosts[index + boost_offset]).exp2();
    let scale = match (space, channel) {
        (ColorSpace::Lab, 1) => 0.01 * factor(0),
        (ColorSpace::Lab, 2..=3) => (1.0 / 256.0) * factor(channel as usize - 1),
        (ColorSpace::Lab, 8) => (1.0 / (128.0 * std::f32::consts::SQRT_2)) * factor(8),
        (ColorSpace::SceneRgb, 13..=14) => factor(channel as usize - 5),
        (ColorSpace::SceneRgb | ColorSpace::DisplayRgb, 4..=6) => factor(channel as usize - 3),
        (ColorSpace::SceneRgb | ColorSpace::DisplayRgb, 7) => factor(0),
        _ => 1.0,
    };
    color::blend_rows(
        input,
        input_roi,
        output,
        output_roi,
        mask,
        BlendMode::NORMAL,
        inherit_mask_display,
        |out, original, processed, _, column| {
            let [r, g, b, _] = if use_output { processed } else { original };
            let value = match (space, channel) {
                (ColorSpace::Lab, 1) => r * scale,
                (ColorSpace::Lab, 2) => g * scale + 0.5,
                (ColorSpace::Lab, 3) => b * scale + 0.5,
                (ColorSpace::Lab, 8) => g.hypot(b) * scale,
                (ColorSpace::Lab, 9) => lab::lab_to_lch([r, g, b])[2],
                (ColorSpace::SceneRgb | ColorSpace::DisplayRgb, 4) => r * scale,
                (ColorSpace::SceneRgb | ColorSpace::DisplayRgb, 5) => g * scale,
                (ColorSpace::SceneRgb | ColorSpace::DisplayRgb, 6) => b * scale,
                (ColorSpace::SceneRgb | ColorSpace::DisplayRgb, 7) if profile.is_some() => {
                    profile.unwrap().luminance([r, g, b]) * scale
                }
                (ColorSpace::SceneRgb | ColorSpace::DisplayRgb, 7) => {
                    let (r, g, b) = (0.3 * r, 0.59 * g, 0.11 * b);
                    // GCC groups the green and blue products in its packed loops.
                    let gray = if column < (output_roi.width & !1) {
                        r + (g + b)
                    } else {
                        (r + g) + b
                    };
                    gray * scale
                }
                (ColorSpace::DisplayRgb, 11) => {
                    hsl_saturation([r, g, b], column < (output_roi.width & !1))
                }
                (ColorSpace::DisplayRgb, 10 | 12) => {
                    let [h, s, sum] = display::rgb_to_hue_space([r, g, b], true);
                    [h, s, sum * 0.5][channel as usize - 10]
                }
                (ColorSpace::SceneRgb, 13..=15) => {
                    let rgb = [r, g, b];
                    let xyz = profile.map_or(rgb, |p| p.xyz_d65(rgb));
                    xyz_to_jzczhz(xyz)[channel as usize - 13] * scale
                }
                _ => 0.0,
            };
            let gray = value.max(0.0).min(1.0);
            if matches!(space, ColorSpace::Lab) {
                out[..3].copy_from_slice(&rec709_gray_to_lab(gray));
            } else {
                out[..3].fill(gray);
            }
        },
    )
}

fn rec709_gray_to_lab(gray: f32) -> [f32; 3] {
    let xyz = [
        (0.4360747 * gray + 0.3850649 * gray) + 0.1430804 * gray,
        (0.2225045 * gray + 0.7168786 * gray) + 0.0606169 * gray,
        (0.0139322 * gray + 0.0971045 * gray) + 0.7141733 * gray,
    ];
    let inv_d50 = [1.0 / 0.9642, 1.0, 1.0 / 0.8249];
    let [x, y, z] = std::array::from_fn(|i| {
        let normalized: f32 = xyz[i] * inv_d50[i];
        if normalized > 216.0 / 24389.0 {
            normalized.cbrt()
        } else {
            ((24389.0 / 27.0) * normalized + 16.0) * (1.0 / 116.0)
        }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), -200.0 * (z - y)]
}

pub(crate) fn xyz_to_jzczhz([x, y, z]: [f32; 3]) -> [f32; 3] {
    let x1 = 1.15 * x - (1.15 - 1.0) * z;
    let y1 = 0.66 * y - (0.66 - 1.0) * x;
    let pow = |v: f32| {
        let v = (v * 0.0001).max(0.0).powf(0.159301758);
        ((0.8359375 + 18.8515625 * v) / (1.0 + 18.6875 * v)).powf(134.034375)
    };
    let l = pow(0.41478972 * x1 + 0.57999900 * y1 + 0.01464800 * z);
    let m = pow(-0.2015100 * x1 + 1.1206490 * y1 + 0.0531008 * z);
    let s = pow(-0.0166008 * x1 + 0.2648000 * y1 + 0.6684799 * z);
    let i = 0.5 * l + 0.5 * m;
    let a = 3.524000 * l - 4.066708 * m + 0.542708 * s;
    let b = 0.199076 * l + 1.096799 * m - 1.295875 * s;
    let j = (((1.0 - 0.56) * i) / (1.0 - 0.56 * i) - 1.6295499532821566e-11).max(0.0);
    let hue = b.atan2(a) * (1.0 / std::f32::consts::TAU);
    [j, a.hypot(b), if hue < 0.0 { hue + 1.0 } else { hue }]
}

fn hsl_saturation([r, g, b]: [f32; 3], packed: bool) -> f32 {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if max.abs() <= 1e-6 || delta.abs() <= 1e-6 {
        return 0.0;
    }
    let sum = max + min;
    let divisor = if sum < 1.0 { sum } else { 2.0 - sum };
    // SSE uses RCPPS with one Newton step before the remaining scalar tail.
    if packed {
        delta * crate::reciprocal::newton(divisor, crate::reciprocal::rcpss(divisor))
    } else {
        delta / divisor
    }
}
