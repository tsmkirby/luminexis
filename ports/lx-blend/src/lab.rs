// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blends/blendif_lab.c and common/colorspaces_inline_conversions.h.
// Copyright (C) 2011-2024 darktable developers.

//! Lab blend modes for four-channel buffers.

use crate::{BlendError, BlendMode, MaskPlane, Roi};

/// Blend registered CIE Lab channels in place and write the mask alpha.
pub fn blend(
    input: &[f32],
    input_roi: Roi,
    output: &mut [f32],
    output_roi: Roi,
    mask: MaskPlane<'_>,
    mode: BlendMode,
    inherit_mask_display: bool,
) -> Result<(), BlendError> {
    let operator = mode.bits() & 0xff;
    crate::color::blend_rows(
        input,
        input_roi,
        output,
        output_roi,
        mask,
        mode,
        inherit_mask_display,
        |out, a, b, weight, _| {
            let a = [a[0] * 0.01, a[1] * (1.0 / 128.0), a[2] * (1.0 / 128.0)];
            let b = [b[0] * 0.01, b[1] * (1.0 / 128.0), b[2] * (1.0 / 128.0)];
            let [l, a, b] = blend_pixel(a, b, weight, operator);
            out[..3].copy_from_slice(&[l * 100.0, a * 128.0, b * 128.0]);
        },
    )
}

fn mix(a: f32, b: f32, weight: f32) -> f32 {
    a * (1.0 - weight) + b * weight
}

fn clip(value: f32, minimum: f32) -> f32 {
    value.max(minimum).min(1.0)
}

fn clip_lab([l, a, b]: [f32; 3]) -> [f32; 3] {
    [clip(l, 0.0), clip(a, -1.0), clip(b, -1.0)]
}

pub(crate) fn lab_to_lch([l, a, b]: [f32; 3]) -> [f32; 3] {
    let angle = b.atan2(a);
    let hue = if angle > 0.0 {
        angle * (1.0 / std::f32::consts::TAU)
    } else {
        1.0 - angle.abs() * (1.0 / std::f32::consts::TAU)
    };
    [l, a.hypot(b), hue]
}

fn blend_lch(a: [f32; 3], b: [f32; 3], w: f32, mode: u32) -> [f32; 3] {
    let [al, ac, ah] = lab_to_lch(clip_lab(a));
    let [bl, bc, bh] = lab_to_lch(clip_lab(b));
    let l = if mode == 0x16 { bl } else { al };
    let c = if mode == 0x12 { ac } else { mix(ac, bc, w) };
    let h = if mode == 0x11 {
        ah
    } else {
        let distance = (ah - bh).abs();
        let hue_weight = if distance > 0.5 {
            (distance - 1.0) * w / distance
        } else {
            w
        };
        let mixed = if mode == 0x12 {
            ah * (1.0 - hue_weight) + (bh * hue_weight + 1.0)
        } else {
            mix(ah, bh, hue_weight) + 1.0
        };
        mixed % 1.0
    };
    let (sine, cosine) = (std::f32::consts::TAU * h).sin_cos();
    clip_lab([l, cosine * c, sine * c])
}

fn blend_pixel(a: [f32; 3], b: [f32; 3], w: f32, mode: u32) -> [f32; 3] {
    let [al, aa, ab] = a;
    let [bl, ba, bb] = b;
    match mode {
        0x02 | 0x03 => {
            let applied = if mode == 0x02 { al.max(bl) } else { al.min(bl) };
            let l = clip(mix(al, applied, w), 0.0);
            let change = (l - al).abs();
            clip_lab([
                l,
                mix(aa, (aa + ba) * 0.5, change),
                mix(ab, (ab + bb) * 0.5, change),
            ])
        }
        0x04 | 0x09..=0x0f => {
            let l = if mode == 0x04 {
                let lightness = al * ((1.0 - w) + bl * w);
                if lightness < 0.0 {
                    0.0
                } else {
                    lightness.min(1.0)
                }
            } else {
                let a = clip(al + 0.0, 0.0);
                let b = clip(bl + 0.0, 0.0);
                let applied = match mode {
                    0x09 => 1.0 + (1.0 - a) * (b - 1.0),
                    0x0a if a > 0.5 => 1.0 + (1.0 + 2.0 * (0.5 - a)) * (b - 1.0),
                    0x0b if b > 0.5 => 1.0 + (1.0 - a) * (b - 1.5),
                    0x0b => a * (b + 0.5),
                    0x0c if b > 0.5 => 1.0 + (1.0 + 2.0 * (0.5 - a)) * (b - 1.0),
                    0x0a | 0x0c => 2.0 * (a * b),
                    0x0d if b >= 1.0 => 1.0,
                    0x0d if b > 0.5 => a / (2.0 * (1.0 - b)),
                    0x0d if b > 0.0 => 1.0 + (a - 1.0) / (2.0 * b),
                    0x0d => 0.0,
                    0x0e => 2.0 * b + (a - 1.0),
                    _ if b > 0.5 => a.max(2.0 * (b - 0.5)),
                    _ => a.min(2.0 * b),
                };
                clip(mix(a, applied, if mode == 0x09 { w } else { w * w }), 0.0)
            };
            if mode == 0x0f {
                return clip_lab([l, aa, ab]);
            }
            let weight = if mode >= 0x0a { w * w } else { w };
            let chroma = |a, b| {
                let sum = a + b;
                let sum = if mode == 0x09 { sum * 0.5 } else { sum };
                a * (1.0 - weight) + ((l * sum) / al.max(0.01)) * weight
            };
            clip_lab([l, chroma(aa, ba), chroma(ab, bb)])
        }
        0x05 => clip_lab(std::array::from_fn(|k| {
            a[k] * (1.0 - w) + (a[k] + b[k]) * (0.5 * w)
        })),
        0x06 => clip_lab(std::array::from_fn(|k| mix(a[k], a[k] + b[k], w))),
        0x07 => clip_lab([
            mix(al, al + bl - 1.0, w),
            mix(aa, aa + ba, w),
            mix(ab, ab + bb, w),
        ]),
        0x08 => std::array::from_fn(|k| {
            let offset = if k == 0 { 0.0 } else { 1.0 };
            let max = 1.0 + offset;
            let a = (a[k] + offset).max(0.0).min(max);
            let b = (b[k] + offset).max(0.0).min(max);
            mix(a, (a - b).abs(), w).max(0.0).min(max) - offset
        }),
        0x10 => {
            let l = mix(al, bl, w);
            [
                if l < 0.0 { 0.0 } else { l.min(1.0) },
                clip(aa, -1.0),
                clip(ab, -1.0),
            ]
        }
        0x11..=0x13 | 0x16 => blend_lch(a, b, w, mode),
        0x17 => {
            let reciprocal =
                |value| crate::reciprocal::newton(value, crate::reciprocal::rcpss(value));
            let difference = ((al - bl).abs() * reciprocal(1.0))
                .max((aa - ba).abs() * reciprocal(2.0))
                .max((ab - bb).abs() * reciprocal(2.0));
            [clip(mix(al, difference, w), 0.0), 0.0, 0.0]
        }
        0x19 => clip_lab([mix(al, bl, w), mix(aa, ba, w), mix(ab, bb, w)]),
        0x1a | 0x1e => [mix(al, bl, w), aa, ab],
        0x1b => [al, mix(aa, ba, w), mix(ab, bb, w)],
        0x1f => [al, mix(aa, ba, w), ab],
        0x20 => [al, aa, mix(ab, bb, w)],
        _ => [mix(al, bl, w), mix(aa, ba, w), mix(ab, bb, w)],
    }
}

const LAB_CHANNELS: u32 = 0x3377;

/// Policy for combining a parametric Lab selection with an existing form plane.
#[derive(Clone, Copy, Debug)]
pub struct MaskSettings {
    pub opacity_percent: f32,
    pub conditional: bool,
    pub inclusive: bool,
    pub invert: bool,
}

/// Refine a registered form plane using Lab input and processed output ranges.
pub fn make_parametric_mask(
    input: &[f32],
    input_roi: Roi,
    processed: &[f32],
    output_roi: Roi,
    form: &mut [f32],
    params: &crate::ranges::Parameters,
    settings: MaskSettings,
) -> Result<(), BlendError> {
    if output_roi.area() != Some(form.len()) {
        return Err(BlendError::BufferSize);
    }
    let (x_offset, y_offset) =
        crate::color::registered_crop(input.len(), input_roi, processed.len(), output_roi)?;
    let active = params.flags & LAB_CHANNELS;
    let polarities = (params.flags >> 16) ^ if settings.inclusive { LAB_CHANNELS } else { 0 };
    let cancels = polarities & !active & LAB_CHANNELS != 0;
    if !settings.conditional || (active == 0 && !cancels) {
        crate::raw::prepare_mask(form, settings.opacity_percent, settings.invert);
        return Ok(());
    }
    let opacity = (settings.opacity_percent * 0.01).clamp(0.0, 1.0);
    if cancels || active == 0 {
        form.fill(if settings.inclusive ^ settings.invert {
            opacity
        } else {
            0.0
        });
        return Ok(());
    }

    let ranges = params.prepare(crate::ColorSpace::Lab);
    let width = output_roi.width;
    lx_par::par_bands_mut(form, width, 16_384 / width.max(1), |first_row, band| {
        for (row, weights) in band.chunks_exact_mut(width).enumerate() {
            let row = row + first_row;
            let input_start = ((row + y_offset) * input_roi.width + x_offset) * 4;
            let output_start = row * width * 4;
            for (x, weight) in weights.iter_mut().enumerate() {
                let src = input_start + x * 4;
                let dst = output_start + x * 4;
                let selected = accumulate(&input[src..src + 3], active, polarities, &ranges, 1.0);
                let selected = accumulate(
                    &processed[dst..dst + 3],
                    active >> 4,
                    polarities >> 4,
                    &ranges[4..],
                    selected,
                );
                let complement = settings.inclusive ^ settings.invert;
                let form = if settings.inclusive {
                    1.0 - *weight
                } else {
                    *weight
                };
                if settings.inclusive && settings.invert {
                    *weight = flush(flush(opacity * selected) * form);
                    continue;
                }
                let combined = flush(form * selected);
                *weight = flush(opacity * if complement { 1.0 - combined } else { combined });
            }
        }
    });
    Ok(())
}

fn flush(value: f32) -> f32 {
    if value.is_subnormal() {
        0.0f32.copysign(value)
    } else {
        value
    }
}

fn accumulate(
    channels: &[f32],
    active: u32,
    polarities: u32,
    ranges: &[crate::ranges::Range],
    mut weight: f32,
) -> f32 {
    let factor = |index: usize, value: f32| {
        ranges[index].factor(flush(value), polarities & (1 << index) != 0)
    };
    for (i, scale) in [0.01, 1.0 / 256.0, 1.0 / 256.0].into_iter().enumerate() {
        if active & (1 << i) != 0 {
            weight = flush(weight * factor(i, channels[i] * scale));
        }
    }
    if active & 0x300 != 0 {
        let [_, chroma, hue] = lab_to_lch(channels.try_into().unwrap());
        let chroma = factor(8, chroma * (1.0 / (128.0 * std::f32::consts::SQRT_2)));
        let hue = factor(9, hue);
        // The shipped object multiplies the incoming weight before the hue.
        weight = flush(flush(weight * chroma) * hue);
    }
    weight
}
