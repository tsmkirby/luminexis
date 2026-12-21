// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blend.c and develop/blends/blendif_lab.c.
// Copyright (C) 2011-2024 darktable developers.

//! Prepared coefficients for the four-point parametric mask ranges.

use crate::ColorSpace;

/// Each parametric mask has sixteen serialized channel slots.
pub const CHANNELS: usize = 16;

const DEFAULT_POINTS: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// Four breakpoints followed by the two ramp slopes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range([f32; 6]);

impl Range {
    const INACTIVE: Self = Self([-f32::MAX, -f32::MAX, f32::MAX, f32::MAX, 0.0, 0.0]);

    pub fn coefficients(self) -> [f32; 6] {
        self.0
    }

    /// Evaluate this range at an already normalized channel value.
    pub fn factor(self, value: f32, invert: bool) -> f32 {
        let [start, low, high, end, rise, fall] = self.0;
        let factor = if value <= start {
            0.0
        } else if value < low {
            (value - start) * rise
        } else if value <= high {
            1.0
        } else if value < end {
            1.0 - (value - high) * fall
        } else {
            0.0
        };
        if invert { 1.0 - factor } else { factor }
    }
}

/// Unprepared parametric ranges and their serialized channel flags.
/// The low 16 bits activate ranges and the high 16 bits encode channel polarity.
#[derive(Clone, Debug, PartialEq)]
pub struct Parameters {
    pub flags: u32,
    pub points: [[f32; 4]; CHANNELS],
    pub boosts: [f32; CHANNELS],
}

impl Parameters {
    pub fn for_space(space: ColorSpace) -> Self {
        let mut boosts = [0.0; CHANNELS];
        if matches!(space, ColorSpace::SceneRgb) {
            for channel in [8, 9, 12, 13] {
                boosts[channel] = -6.64385619;
            }
        }
        Self {
            flags: 0,
            points: [DEFAULT_POINTS; CHANNELS],
            boosts,
        }
    }

    /// Prepare all slots, including inactive slots and open interval endpoints.
    pub fn prepare(&self, space: ColorSpace) -> [Range; CHANNELS] {
        std::array::from_fn(|channel| {
            if self.flags & (1 << channel) == 0 {
                return Range::INACTIVE;
            }
            let offset = if matches!(space, ColorSpace::Lab) && matches!(channel, 1 | 2 | 5 | 6) {
                0.5
            } else {
                0.0
            };
            let [start, low, high, end] = self.points[channel];
            let boost = self.boosts[channel].exp2();
            let [mut a, mut b, mut c, mut d] =
                self.points[channel].map(|point| (point - offset) * boost);
            let rise = 1.0 / (b - a).max(0.001);
            let fall = 1.0 / (d - c).max(0.001);
            if start <= 0.0 && low <= 0.0 {
                a = -f32::MAX;
                b = -f32::MAX;
            }
            if high >= 1.0 && end >= 1.0 {
                c = f32::MAX;
                d = f32::MAX;
            }
            Range([a, b, c, d, rise, fall])
        })
    }
}
