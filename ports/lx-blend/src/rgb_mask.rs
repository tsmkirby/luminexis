// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blends/blendif_rgb_hsl.c and blendif_rgb_jzczhz.c.

pub use crate::parametric::MaskSettings;
use crate::{
    BlendError, ColorSpace, Roi,
    channel_display::xyz_to_jzczhz,
    display::rgb_to_hue_space,
    mask_profile::{MaskProfile, lab_to_xyz_d65},
    parametric,
    parametric::flush,
    ranges::{Parameters, Range},
};

/// The RGB channel layout, with the stage's selected profile when available.
#[derive(Clone, Copy, Debug)]
pub enum RgbMaskSpace<'a> {
    Scene(Option<&'a MaskProfile<'a>>),
    Display(Option<&'a MaskProfile<'a>>),
    /// Matrix-less scene profile. Its original Y row still supplies gray.
    SceneIcc {
        profile: &'a MaskProfile<'a>,
        rgb_to_lab: &'a lx_cms::Transform,
    },
}

/// Combine a registered form plane with scene RGB or display RGB channel ranges.
/// Scene RGB with no profile leaves an active, non-canceling conditional form unchanged.
pub fn make_parametric_mask(
    input: &[f32],
    input_roi: Roi,
    processed: &[f32],
    output_roi: Roi,
    form: &mut [f32],
    params: &Parameters,
    settings: MaskSettings,
    space: RgbMaskSpace<'_>,
) -> Result<(), BlendError> {
    let color_space = match space {
        RgbMaskSpace::Scene(_) | RgbMaskSpace::SceneIcc { .. } => ColorSpace::SceneRgb,
        RgbMaskSpace::Display(_) => ColorSpace::DisplayRgb,
    };
    let evaluator = |rgb: &[f32], active, polarities, ranges: &[Range], weight| {
        accumulate(
            rgb.try_into().unwrap(),
            active,
            polarities,
            ranges,
            weight,
            space,
        )
    };
    parametric::make_mask(
        input,
        input_roi,
        processed,
        output_roi,
        form,
        params,
        settings,
        color_space,
        0x77ff,
        (!matches!(space, RgbMaskSpace::Scene(None))).then_some(evaluator),
    )
}

fn accumulate(
    rgb: [f32; 3],
    active: u32,
    polarities: u32,
    ranges: &[Range],
    mut weight: f32,
    space: RgbMaskSpace<'_>,
) -> f32 {
    let factor = |i: usize, value| ranges[i].factor(value, polarities & (1 << i) != 0);
    if active & 1 != 0 {
        let profile = match space {
            RgbMaskSpace::Scene(profile) | RgbMaskSpace::Display(profile) => profile,
            RgbMaskSpace::SceneIcc { profile, .. } => Some(profile),
        };
        let [r, g, b] = rgb;
        let gray = profile.map_or_else(|| (0.3 * r + 0.59 * g) + 0.11 * b, |p| p.luminance(rgb));
        weight = flush(weight * factor(0, flush(gray)));
    }
    for (index, value) in rgb.into_iter().enumerate() {
        let channel = index + 1;
        if active & (1 << channel) != 0 {
            weight = flush(weight * factor(channel, value));
        }
    }
    if active & 0x700 != 0 {
        let [first, second, third] = match space {
            RgbMaskSpace::Scene(profile) => xyz_to_jzczhz(profile.unwrap().xyz_d65(rgb)),
            RgbMaskSpace::SceneIcc { rgb_to_lab, .. } => {
                let [r, g, b] = rgb;
                let mut lab = [0.0; 4];
                rgb_to_lab
                    .apply_serial(&[r, g, b, 0.0], &mut lab)
                    .expect("one RGBA pixel");
                xyz_to_jzczhz(lab_to_xyz_d65([lab[0], lab[1], lab[2]]))
            }
            RgbMaskSpace::Display(_) => {
                let [hue, saturation, sum] = rgb_to_hue_space(rgb, true);
                [hue, saturation, sum * 0.5]
            }
        };
        let a = factor(8, first);
        let b = factor(9, second);
        let c = factor(10, third);
        weight = flush(flush(weight * a) * flush(b * c));
    }
    weight
}
