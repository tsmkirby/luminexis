// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blends/blendif_raw.c.
// Copyright (C) 2011-2024 darktable developers.

//! One-channel RAW operators and mask preparation.

use crate::{BlendError, BlendMode, MaskPlane, Roi};

const MIN_PARALLEL_PIXELS: usize = 16_384;

fn clip(value: f32) -> f32 {
    value.max(0.0).min(1.0)
}

/// Apply the RAW mask complement and global opacity to a per-module plane.
/// Mutate a copy when the unscaled plane is shared by several module instances.
pub fn prepare_mask(weights: &mut [f32], opacity_percent: f32, invert: bool) {
    // The shipped GCC build lowers division by 100 to a reciprocal multiply.
    let opacity = clip(opacity_percent * 0.01);
    lx_par::par_bands_mut(weights, 1, MIN_PARALLEL_PIXELS, |_, band| {
        if invert {
            for weight in band {
                *weight = opacity * (1.0 - *weight);
            }
        } else {
            for weight in band {
                *weight *= opacity;
            }
        }
    });
}

/// Blend a contained output ROI in place using registered, prepared weights.
/// The input and output are tightly packed, single-channel RAW planes.
pub fn blend(
    input: &[f32],
    input_roi: Roi,
    output: &mut [f32],
    output_roi: Roi,
    mask: MaskPlane<'_>,
    mode: BlendMode,
    display_mask: bool,
) -> Result<(), BlendError> {
    if input_roi.area() != Some(input.len()) || output_roi.area() != Some(output.len()) {
        return Err(BlendError::BufferSize);
    }
    let (x_offset, y_offset) = input_roi
        .offset_of(output_roi)
        .filter(|_| output_roi == mask.roi)
        .ok_or(BlendError::IncompatibleRoi)?;
    if display_mask {
        output.fill(0.0);
        return Ok(());
    }
    let width = output_roi.width;
    let operator = mode.bits() & 0xff;
    let reverse = mode.reversed();
    lx_par::par_bands_mut(
        output,
        width,
        MIN_PARALLEL_PIXELS / width.max(1),
        |start, rows| {
            for (row, out) in rows.chunks_exact_mut(width).enumerate() {
                let y = start + row;
                let source = (y + y_offset) * input_roi.width + x_offset;
                let input_row = &input[source..source + width];
                let weights = &mask.weights[y * width..(y + 1) * width];
                if !matches!(operator, 0x02..=0x0f | 0x17 | 0x19) {
                    blend_normal_row(input_row, out, weights, reverse);
                    continue;
                }
                for (x, ((result, &original), &weight)) in
                    out.iter_mut().zip(input_row).zip(weights).enumerate()
                {
                    let (a, b) = if reverse {
                        (*result, original)
                    } else {
                        (original, *result)
                    };
                    let packed = x < (width & !1);
                    let short_vector = packed && x >= (width & !3);
                    *result = blend_sample(a, b, weight, operator, packed, short_vector);
                }
            }
        },
    );
    Ok(())
}

// Dispatch the direction before the normal row loop so LLVM can vectorize
// the common path without running the nonlinear operators' selector per lane.
fn blend_normal_row(input: &[f32], output: &mut [f32], mask: &[f32], reverse: bool) {
    let pixels = output.iter_mut().zip(input).zip(mask);
    if reverse {
        for ((result, &original), &weight) in pixels {
            *result = mix(*result, original, weight);
        }
    } else {
        for ((result, &original), &weight) in pixels {
            *result = mix(original, *result, weight);
        }
    }
}

fn mix(a: f32, b: f32, weight: f32) -> f32 {
    a * (1.0 - weight) + b * weight
}

fn blend_sample(a: f32, b: f32, opacity: f32, mode: u32, packed: bool, short_vector: bool) -> f32 {
    // MAXPS uses the computed sample as its source in these two-lane tails.
    // It keeps the sample for an equal or unordered comparison against zero.
    let clip_signed = |value: f32| {
        if short_vector {
            (if value < 0.0 { 0.0 } else { value }).min(1.0)
        } else {
            clip(value)
        }
    };
    match mode {
        0x02 => clip_signed(mix(a, if b > a { b } else { a }, opacity)),
        0x03 => clip_signed(mix(a, if b < a { b } else { a }, opacity)),
        // The shipped object factors a out of the sum.
        0x04 => clip_signed(a * ((b - 1.0) * opacity + 1.0)),
        0x05 => clip_signed(a * (1.0 - opacity) + (a + b) * (opacity * 0.5)),
        0x06 => clip_signed(mix(a, a + b, opacity)),
        0x07 => clip_signed(mix(a, (b + a) - 1.0, opacity)),
        0x08 | 0x17 => clip_signed(mix(a, (a - b).abs(), opacity)),
        0x09 => {
            let (a, b) = (clip(a), clip(b));
            clip(mix(a, 1.0 - (1.0 - a) * (1.0 - b), opacity))
        }
        0x0a..=0x0f => {
            let (a, b) = (clip(a), clip(b));
            let applied = match mode {
                0x0a => hard_edge(a, b, a),
                0x0b => {
                    if b > 0.5 {
                        1.0 - (1.0 - a) * (1.0 - (b - 0.5))
                    } else {
                        a * (b + 0.5)
                    }
                }
                0x0c => hard_edge(a, b, b),
                0x0d => {
                    if b > 0.5 {
                        if b >= 1.0 {
                            1.0
                        } else {
                            vivid_divide(a * 0.5, 1.0 - b, packed)
                        }
                    } else if b <= 0.0 {
                        0.0
                    } else {
                        1.0 + vivid_divide((a - 1.0) * 0.5, b, packed)
                    }
                }
                0x0e => (a - 1.0) + 2.0 * b,
                _ => {
                    if b > 0.5 {
                        a.max(2.0 * (b - 0.5))
                    } else {
                        a.min(2.0 * b)
                    }
                }
            };
            let value = mix(a, applied, opacity * opacity);
            if mode == 0x0d {
                clip_signed(value)
            } else {
                clip(value)
            }
        }
        0x19 => clip_signed(mix(a, b, opacity)),
        _ => mix(a, b, opacity),
    }
}

fn hard_edge(a: f32, b: f32, pivot: f32) -> f32 {
    if pivot > 0.5 {
        (2.0 * (0.5 - a) + 1.0) * (b - 1.0) + 1.0
    } else {
        (a * b) * 2.0
    }
}

fn vivid_divide(numerator: f32, denominator: f32, packed: bool) -> f32 {
    if packed {
        let estimate = crate::reciprocal::rcpss(denominator);
        numerator * crate::reciprocal::newton(denominator, estimate)
    } else {
        numerator / denominator
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT: Roi = Roi {
        x: -1,
        y: 2,
        width: 3,
        height: 2,
        scale: 1.0,
    };
    const OUTPUT: Roi = Roi {
        x: 0,
        y: 3,
        width: 2,
        height: 1,
        scale: 1.0,
    };

    #[test]
    fn rejects_incompatible_registration_before_writing() {
        let input = [0.25; 6];
        let mut output = [0.5; 2];
        let weights = [1.0; 2];
        let mask = MaskPlane::new(OUTPUT, &weights).unwrap();
        let moved = Roi {
            x: OUTPUT.x + 1,
            ..OUTPUT
        };
        let scaled = Roi {
            scale: 0.5,
            ..INPUT
        };
        for (input_roi, output_roi) in [(INPUT, moved), (scaled, OUTPUT)] {
            assert_eq!(
                blend(
                    &input,
                    input_roi,
                    &mut output,
                    output_roi,
                    mask,
                    BlendMode::NORMAL,
                    false
                ),
                Err(BlendError::IncompatibleRoi)
            );
        }
        assert_eq!(output, [0.5; 2]);
    }

    #[test]
    fn rejects_mismatched_lengths_and_accepts_empty_output() {
        let input = [0.25; 6];
        let mask = MaskPlane::new(OUTPUT, &[1.0, 1.0]).unwrap();
        assert_eq!(
            MaskPlane::new(OUTPUT, &[1.0]).unwrap_err(),
            BlendError::BufferSize
        );
        assert_eq!(
            blend(
                &input,
                INPUT,
                &mut [0.5],
                OUTPUT,
                mask,
                BlendMode::NORMAL,
                false
            ),
            Err(BlendError::BufferSize)
        );
        let empty_roi = Roi { width: 0, ..OUTPUT };
        let empty_mask = MaskPlane::new(empty_roi, &[]).unwrap();
        blend(
            &input,
            INPUT,
            &mut [],
            empty_roi,
            empty_mask,
            BlendMode::NORMAL,
            false,
        )
        .unwrap();
    }
}
