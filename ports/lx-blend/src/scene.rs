// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blends/blendif_rgb_jzczhz.c.
// Copyright (C) 2011-2024 darktable developers.

//! Scene RGB blend modes for four-channel buffers.

use crate::{BlendError, BlendMode, MaskPlane, Roi, reciprocal, rsqrt_table};

/// Scene RGB blending controls. Exposure is darktable's blend parameter in EV.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub mode: BlendMode,
    pub exposure: f32,
    /// Carry the input mask alpha from an earlier module.
    pub inherit_mask_display: bool,
}

/// Blend three scene RGB channels in place and write the mask to the fourth.
/// The input, processed output and weights are registered to the supplied ROIs.
pub fn blend(
    input: &[f32],
    input_roi: Roi,
    output: &mut [f32],
    output_roi: Roi,
    mask: MaskPlane<'_>,
    settings: Settings,
) -> Result<(), BlendError> {
    let mode = settings.mode.bits() & 0xff;
    let parameter = settings.exposure.exp2();
    // The shipped row loop can pack forward luminance and red because only
    // their first operand needs a disjoint output. Reverse aliases that operand.
    let packed_end = if settings.mode.reversed() || output_roi.width < 5 {
        0
    } else {
        (output_roi.width - 1) & !3
    };
    crate::color::blend_rows(
        input,
        input_roi,
        output,
        output_roi,
        mask,
        settings.mode,
        settings.inherit_mask_display,
        |out, a, b, weight, x| {
            let position = if x < packed_end {
                RowPosition::Packed
            } else if packed_end != 0 {
                RowPosition::Tail(x - packed_end)
            } else {
                RowPosition::Scalar
            };
            blend_pixel(out, a, b, weight, parameter, mode, position);
        },
    )
}

#[derive(Clone, Copy)]
enum RowPosition {
    Packed,
    Tail(usize),
    Scalar,
}

fn squared_norm(pixel: [f32; 4], last: usize) -> f32 {
    let [r, g, b, _] = pixel;
    let (r, g, b) = (r * r, g * g, b * b);
    match last {
        0 => (g + b) + r,
        1 => (r + b) + g,
        _ => (r + g) + b,
    }
}

fn norm(pixel: [f32; 4], last: usize, packed: bool) -> f32 {
    let squared = squared_norm(pixel, last);
    let length = if packed {
        let estimate = rsqrt_table::estimate(squared);
        let root = squared * estimate;
        (root * -0.5) * (estimate * root - 3.0)
    } else {
        squared.sqrt()
    };
    length.max(1e-6)
}

fn blend_pixel(
    out: &mut [f32],
    a: [f32; 4],
    b: [f32; 4],
    weight: f32,
    p: f32,
    mode: u32,
    position: RowPosition,
) {
    let inverse_weight = 1.0 - weight;
    match mode {
        0x10 if matches!(position, RowPosition::Packed) => {
            // The packed loop computes red and the green/blue pair with different sums.
            let red_a = norm(a, 0, true);
            let red_b = norm(b, 1, true);
            let other_a = norm(a, 2, true);
            let other_b = norm(b, 2, true);
            let red_inverse = reciprocal::newton(red_a, reciprocal::rcpss(red_a));
            let other_inverse = reciprocal::newton(other_a, reciprocal::rcpss(other_a));
            out[0] = a[0] * inverse_weight + ((a[0] * red_b) * red_inverse) * weight;
            for k in 1..3 {
                out[k] = a[k] * inverse_weight + ((a[k] * other_b) * other_inverse) * weight;
            }
        }
        0x10 => {
            let weighted = if matches!(position, RowPosition::Tail(0)) {
                (norm(b, 0, false) * weight) / norm(a, 0, false)
            } else {
                (1.0 / norm(a, 2, false)) * (norm(b, 2, false) * weight)
            };
            let scale = inverse_weight + weighted;
            for k in 0..3 {
                out[k] = a[k] * scale;
            }
        }
        0x11 => {
            let scale = norm(a, 2, false) * (1.0 / norm(b, 2, false));
            for k in 0..3 {
                out[k] = a[k] * inverse_weight + (b[k] * weight) * scale;
            }
        }
        0x21..=0x23 => {
            let k = (mode - 0x21) as usize;
            out[..3].copy_from_slice(&a[..3]);
            let weighted = match (mode, position) {
                (0x21, RowPosition::Packed | RowPosition::Tail(1..)) => b[k] * (p * weight),
                (0x21, RowPosition::Tail(0)) => (b[k] * p) * weight,
                _ => (b[k] * weight) * p,
            };
            out[k] = a[k] * inverse_weight + weighted;
        }
        _ => {
            for k in 0..3 {
                let (a, b) = (a[k], b[k]);
                let base = a * inverse_weight;
                out[k] = match mode {
                    0x04 => a * (inverse_weight + (p * weight) * b),
                    0x05 => base + (a + b) * (0.5 * weight),
                    0x06 => base + (a + p * b) * weight,
                    0x07 => base + (a - p * b).max(0.0) * weight,
                    0x08 | 0x17 => base + (a - b).abs() * weight,
                    0x25 => base + (b - p * a).max(0.0) * weight,
                    0x26 => base + (a / (p * b).max(1e-6)) * weight,
                    0x27 => base + (b / (p * a).max(1e-6)) * weight,
                    0x28 => base + (a * b).max(0.0).sqrt() * weight,
                    0x29 => base + ((a * b) * 2.0 / (a.max(5e-7) + b.max(5e-7))) * weight,
                    _ => base + b * weight,
                };
            }
        }
    }
}
