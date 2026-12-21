// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blends/blendif_rgb_hsl.c and
// common/colorspaces_inline_conversions.h.
// Copyright (C) 2011-2024 darktable developers.

//! Display RGB blend modes for four-channel buffers.

use crate::{BlendError, BlendMode, MaskPlane, Roi};

/// Blend registered display RGB channels in place.
/// The fourth channel carries the weight or the input mask display alpha.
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
        |out, a, b, weight, _| blend_pixel(out, a, b, weight, operator),
    )
}

fn blend_pixel(out: &mut [f32], a: [f32; 4], b: [f32; 4], w: f32, mode: u32) {
    match mode {
        0x10..=0x13 | 0x16 => {
            let [ah, asat, a_sum] = rgb_to_hue_space([clip(a[0]), clip(a[1]), clip(a[2])], true);
            let [bh, bsat, b_sum] = rgb_to_hue_space([clip(b[0]), clip(b[1]), clip(b[2])], true);
            let hsl = match mode {
                0x10 => [ah, asat, mix(a_sum, b_sum, w) * 0.5],
                0x11 => [ah, mix(asat, bsat, w), a_sum * 0.5],
                0x12 => [mix_hue(ah, bh, w, true), asat, a_sum * 0.5],
                0x13 => [mix_hue(ah, bh, w, false), mix(asat, bsat, w), a_sum * 0.5],
                _ => [mix_hue(ah, bh, w, false), mix(asat, bsat, w), b_sum * 0.5],
            };
            out[..3].copy_from_slice(&hsl_to_rgb(hsl).map(clip));
        }
        0x1c | 0x1d => {
            let [ah, asat, av] = rgb_to_hue_space([a[0], a[1], a[2]], false);
            let [bh, bsat, bv] = rgb_to_hue_space([b[0], b[1], b[2]], false);
            let hsv = if mode == 0x1c {
                [ah, asat, mix(av, bv, w)]
            } else {
                let (sa, ca) = (std::f32::consts::TAU * ah).sin_cos();
                let (sb, cb) = (std::f32::consts::TAU * bh).sin_cos();
                let wa = asat * (1.0 - w);
                let wb = bsat * w;
                let x = wa * ca + wb * cb;
                let y = wa * sa + wb * sb;
                let hue = y.atan2(x) * (1.0 / std::f32::consts::TAU);
                let hue = if hue < 0.0 { hue + 1.0 } else { hue };
                [hue, (x * x + y * y).sqrt(), av]
            };
            if mode == 0x1c && asat == 0.0 {
                out[..3].fill(hsv[2]);
                return;
            }
            let chroma = hsv[1] * hsv[2];
            out[..3].copy_from_slice(&hue_to_rgb(hsv[0], chroma, hsv[2] - chroma, hsv[2]));
        }
        0x21..=0x23 => {
            let k = (mode - 0x21) as usize;
            out[..3].copy_from_slice(&a[..3]);
            out[k] = mix(a[k], b[k], w);
        }
        _ => {
            for k in 0..3 {
                out[k] = blend_sample(a[k], b[k], w, mode);
            }
        }
    }
}

fn clip(value: f32) -> f32 {
    value.max(0.0).min(1.0)
}

fn mix(a: f32, b: f32, weight: f32) -> f32 {
    a * (1.0 - weight) + b * weight
}

fn hard_edge(a: f32, b: f32, pivot: f32) -> f32 {
    if pivot > 0.5 {
        1.0 - (1.0 - 2.0 * (a - 0.5)) * (1.0 - b)
    } else {
        (a * b) * 2.0
    }
}

fn vivid(a: f32, b: f32) -> f32 {
    if b >= 1.0 {
        1.0
    } else if b > 0.5 {
        (0.5 * a) / (1.0 - b)
    } else if b <= 0.0 {
        0.0
    } else {
        1.0 + ((a - 1.0) * 0.5) / b
    }
}

fn blend_sample(a: f32, b: f32, w: f32, mode: u32) -> f32 {
    match mode {
        0x02 => clip(mix(a, a.max(b), w)),
        0x03 => clip(mix(a, a.min(b), w)),
        0x04 => clip(a * ((1.0 - w) + b * w)),
        0x05 => clip(a * (1.0 - w) + (a + b) * (0.5 * w)),
        0x06 => clip(mix(a, a + b, w)),
        0x07 => clip(mix(a, a + b - 1.0, w)),
        0x08 | 0x17 => clip(mix(a, (a - b).abs(), w)),
        0x09 => {
            let (a, b) = (clip(a), clip(b));
            clip(mix(a, 1.0 - (1.0 - a) * (1.0 - b), w))
        }
        0x0a..=0x0f => {
            let (a, b) = (clip(a), clip(b));
            let applied = match mode {
                0x0a => hard_edge(a, b, a),
                0x0b if b > 0.5 => 1.0 - (1.0 - a) * (1.0 - (b - 0.5)),
                0x0b => a * (b + 0.5),
                0x0c => hard_edge(a, b, b),
                0x0d => vivid(a, b),
                0x0e => (a - 1.0) + 2.0 * b,
                _ if b > 0.5 => a.max(2.0 * (b - 0.5)),
                _ => a.min(2.0 * b),
            };
            clip(mix(a, applied, w * w))
        }
        0x19 => clip(mix(a, b, w)),
        _ => mix(a, b, w),
    }
}

pub(crate) fn rgb_to_hue_space([r, g, b]: [f32; 3], hsl: bool) -> [f32; 3] {
    let min = r.min(g).min(b);
    let max = r.max(g).max(b);
    let delta = max - min;
    let level = if hsl { (max + min) * 0.5 } else { max };
    if max.abs() <= 1e-6 || delta.abs() <= 1e-6 {
        return [0.0, 0.0, if hsl { max + min } else { level }];
    }
    let saturation = delta
        / if !hsl {
            max
        } else if level < 0.5 {
            max + min
        } else {
            2.0 - (max + min)
        };
    let hue = if r == max {
        (g - b) / delta
    } else if g == max {
        2.0 + (b - r) / delta
    } else {
        4.0 + (r - g) / delta
    } * (1.0 / 6.0);
    [
        hue - hue.floor(),
        saturation,
        if hsl { max + min } else { level },
    ]
}

fn hsl_to_rgb([hue, saturation, lightness]: [f32; 3]) -> [f32; 3] {
    let chroma = if lightness < 0.5 {
        lightness
    } else {
        1.0 - lightness
    } * saturation;
    hue_to_rgb(
        hue,
        2.0 * chroma,
        lightness - chroma,
        2.0 * chroma + (lightness - chroma),
    )
}

fn hue_to_rgb(hue: f32, chroma: f32, min: f32, top: f32) -> [f32; 3] {
    let position = hue * 6.0;
    let sector = position.floor();
    let offset = (position - sector) * chroma;
    let rising = min + offset;
    let falling = top - offset;
    match sector as i32 {
        0 => [top, rising, min],
        1 => [falling, top, min],
        2 => [min, top, rising],
        3 => [min, falling, top],
        4 => [rising, min, top],
        _ => [top, min, falling],
    }
}

fn mix_hue(a: f32, b: f32, weight: f32, hue_only: bool) -> f32 {
    let distance = (a - b).abs();
    let weight = if distance > 0.5 {
        -weight * (1.0 - distance) / distance
    } else {
        weight
    };
    let mixed = if hue_only {
        a * (1.0 - weight) + (b * weight + 1.0)
    } else {
        mix(a, b, weight) + 1.0
    };
    mixed % 1.0
}
