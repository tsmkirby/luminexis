// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared host-side parameter preparation for the GPU operator.

use crate::{
    Committed, Geometry, NLM, NLM_AUTO, Pixel, WAVELETS, WAVELETS_AUTO,
    spatial::{band_adjustment, band_variance, levels, nlm_search},
    vst::{Matrix, Transform, Vst},
};

pub enum Filter {
    Copy,
    Nlm {
        radius: i32,
        offsets: Vec<[i32; 2]>,
        center: f32,
        center_norm: f32,
        sharpness: f32,
    },
    Wavelets(Vec<Band>),
}

pub struct Band {
    pub variance: f32,
    pub inv_variance: f32,
    pub adjustment: Pixel,
}

pub struct TransformConstants {
    pub kind: u32,
    pub exponent: Pixel,
    pub inverse_exponent: Pixel,
    pub forward_scale: Pixel,
    pub inverse_scale: Pixel,
    pub white_balance: Pixel,
    pub to_yuv: [Pixel; 3],
    pub to_rgb: [Pixel; 3],
    pub bias: Pixel,
    pub b: f32,
}

impl Default for TransformConstants {
    fn default() -> Self {
        Self {
            kind: 0,
            exponent: [0.0; 4],
            inverse_exponent: [0.0; 4],
            forward_scale: [0.0; 4],
            inverse_scale: [0.0; 4],
            white_balance: [0.0; 4],
            to_yuv: [[0.0; 4]; 3],
            to_rgb: [[0.0; 4]; 3],
            bias: [0.0; 4],
            b: 0.0,
        }
    }
}

pub fn prepare(d: &Committed, g: Geometry) -> (Filter, TransformConstants) {
    let (filter, scale, wavelets) = match d.mode {
        NLM | NLM_AUTO => {
            let search = nlm_search(d, g);
            (
                Filter::Nlm {
                    radius: search.radius,
                    offsets: search.offsets,
                    center: search.center,
                    center_norm: search.center_norm,
                    sharpness: search.sharpness,
                },
                search.scale,
                false,
            )
        }
        WAVELETS | WAVELETS_AUTO => {
            let bands = levels(g);
            if bands == 0 || g.width.min(g.height) < (1 << bands) {
                return (Filter::Copy, TransformConstants::default());
            }
            let bands = (0..bands)
                .map(|band| {
                    let (variance, inv_variance) = band_variance(band);
                    Band {
                        variance,
                        inv_variance,
                        adjustment: band_adjustment(d, bands - band - 1),
                    }
                })
                .collect();
            (
                Filter::Wavelets(bands),
                (g.roi_scale / g.input_scale).min(1.0),
                true,
            )
        }
        _ => return (Filter::Copy, TransformConstants::default()),
    };

    let vst = Vst::new(d, scale, g.temperature, g.processed_maximum, wavelets);
    let mut constants = TransformConstants {
        exponent: vst.exponent,
        inverse_exponent: vst.inverse_exponent,
        bias: [vst.bias; 4],
        b: vst.b,
        ..TransformConstants::default()
    };
    let padded_transpose = |m: Matrix| std::array::from_fn(|c| [m[0][c], m[1][c], m[2][c], 0.0]);
    match vst.transform {
        Transform::Legacy {
            a,
            forward_offset,
            inverse_offset,
        } => {
            constants.forward_scale = forward_offset;
            constants.inverse_scale = inverse_offset;
            constants.white_balance = a;
        }
        Transform::Rgb {
            wb,
            forward_denom,
            inverse_denom,
        } => {
            constants.kind = 1;
            constants.white_balance = wb;
            constants.forward_scale = forward_denom;
            constants.inverse_scale = inverse_denom.map(|v| 1.0 / v);
        }
        Transform::Yuv {
            wb,
            to_yuv,
            to_rgb,
            forward_scale,
            inverse_scale,
        } => {
            constants.kind = 2;
            constants.to_yuv = padded_transpose(to_yuv);
            constants.to_rgb = padded_transpose(to_rgb);
            constants.forward_scale = forward_scale;
            constants.inverse_scale = inverse_scale;
            constants.bias = wb.map(|v| vst.bias * v);
            constants.bias[3] = 0.0;
        }
    }
    (filter, constants)
}
