// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable amaze.cc, Copyright (C) 2011-2024 darktable developers.

use super::{
    fc, half, rb_sites, scale_exponent, square, tile_sites, CardinalDifferences, DiagonalGradients,
    DiagonalInterpolation, TilePrefix, EPS, EPS_SQUARED, HALF_TILE, PADDED_HALF_TILE,
    RATIO_THRESHOLD, TILE,
};

const V: isize = TILE as isize;

pub(super) struct GreenReconstruction {
    pub(super) weight: Vec<f32>,
    pub(super) scores: Vec<f32>,
    pub(super) majority: Vec<u8>,
}

impl GreenReconstruction {
    pub(super) fn new() -> Self {
        Self {
            weight: vec![0.0; HALF_TILE],
            scores: vec![0.0; HALF_TILE],
            majority: vec![0; HALF_TILE],
        }
    }

    pub(super) fn reset(&mut self) {
        self.weight.fill(0.0);
        self.scores.fill(0.0);
        self.majority.fill(0);
    }

    // amaze.cc:637–688. GCC uses the sum of the first three taps for
    // the last squared term, and it reassociates the variance denominators.
    pub(super) fn cardinal_weights(
        &mut self,
        tile: &TilePrefix,
        cardinal: &CardinalDifferences,
        size: [usize; 2],
        filters: u32,
    ) {
        for i in tile_sites(size, 6, filters) {
            let variance = |plane: &[f32], axis: isize| {
                let at = |step| plane[i.wrapping_add_signed(step * axis)];
                let (a, b, c, d) = (at(0), at(1), at(2), at(3));
                let partial = (a + b) + c;
                let sum = partial + d;
                (square(a - sum) + square(b - sum)) + (square(c - sum) + square(partial))
            };
            let fluctuation = |plane: &[f32], axis: isize| {
                (plane[i] + plane[i.wrapping_add_signed(axis)])
                    + plane[i.wrapping_add_signed(2 * axis)]
            };
            let vw = tile.vertical_weight[i - TILE]
                / (tile.vertical_weight[i - TILE] + tile.vertical_weight[i + TILE]);
            let hw = tile.horizontal_weight[i - 1]
                / (tile.horizontal_weight[i - 1] + tile.horizontal_weight[i + 1]);
            let vertical = vw * variance(&cardinal.vertical, V)
                + (1.0 - vw) * variance(&cardinal.vertical, -V);
            let horizontal = (hw * variance(&cardinal.horizontal, 1) + EPS_SQUARED)
                + (1.0 - hw) * variance(&cardinal.horizontal, -1);
            let var = horizontal / ((horizontal + EPS_SQUARED) + vertical);
            let down = vw * fluctuation(&cardinal.vertical_fluctuation, V) + EPS_SQUARED;
            let up = (1.0 - vw) * fluctuation(&cardinal.vertical_fluctuation, -V);
            let horizontal = (hw * fluctuation(&cardinal.horizontal_fluctuation, 1) + EPS_SQUARED)
                + (1.0 - hw) * fluctuation(&cardinal.horizontal_fluctuation, -1);
            let diff = horizontal / (down + (horizontal + up));
            self.weight[i / 2] = if (0.5 - f64::from(var)) * (0.5 - f64::from(diff)) > 0.0
                && (0.5 - diff).abs() < (0.5 - var).abs()
            {
                var
            } else {
                diff
            };
        }
    }

    pub(super) fn interpolate(
        &mut self,
        tile: &mut TilePrefix,
        cardinal: &mut CardinalDifferences,
        size: [usize; 2],
        filters: u32,
    ) -> Option<[usize; 4]> {
        // nyquist2 is a byte view of cddiffsq, including on tiles where
        // the Nyquist branch does not clear it.
        for (bytes, value) in self
            .majority
            .chunks_exact_mut(4)
            .zip(&cardinal.squared_difference)
        {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        let bounds = tile.detect_nyquist(
            cardinal,
            size,
            filters,
            &mut self.scores,
            &mut self.majority,
        );
        if let Some(bounds) = bounds {
            for (value, bytes) in cardinal
                .squared_difference
                .iter_mut()
                .zip(self.majority.chunks_exact(4))
            {
                *value = f32::from_le_bytes(bytes.try_into().unwrap());
            }
            self.area_weights(tile, bounds, filters);
        }

        for i in tile_sites(size, 8, filters) {
            let j = i / 2;
            let at = |offset| self.weight[i.wrapping_add_signed(offset) / 2];
            let preferred = scale_exponent((at(-V - 1) + at(-V + 1)) + (at(V - 1) + at(V + 1)), -2);
            let mut weight = self.weight[j];
            if (0.5 - weight).abs() < (0.5 - preferred).abs() {
                weight = preferred;
            }
            self.weight[j] = weight;
            let h = cardinal.horizontal[i];
            let difference = h + weight * (cardinal.vertical[i] - h);
            cardinal.vertical_alternative[j] = difference;
            let green = tile.cfa[i] + difference;
            tile.green[i] = green;
            let curvature = |stride| {
                if self.majority[j] != 0 {
                    square(green - half(tile.green[i - stride] + tile.green[i + stride]))
                } else {
                    0.0
                }
            };
            // Dgrb2 reuses the vertical fluctuation plane.
            cardinal.vertical_fluctuation[2 * j] = curvature(1);
            cardinal.vertical_fluctuation[2 * j + 1] = curvature(TILE);
        }

        if let Some(bounds) = bounds {
            for i in rb_sites(bounds, filters).filter(|i| self.majority[i / 2] != 0) {
                let curvature = |direction| {
                    let at = |offset| {
                        cardinal.vertical_fluctuation
                            [2 * (i.wrapping_add_signed(offset) / 2) + direction]
                    };
                    let cross = (at(-2 * V) + at(-2)) + (at(2) + at(2 * V));
                    let diagonals = (at(-V - 1) + at(-V + 1)) + (at(V - 1) + at(V + 1));
                    let corners =
                        (at(-2 * V - 2) + at(-2 * V + 2)) + (at(2 * V - 2) + at(2 * V + 2));
                    ((cross * 0.069855 + diagonals * 0.108947)
                        + (corners * 0.0287182 + at(0) * 0.169917))
                        + EPS_SQUARED
                };
                let h = curvature(0);
                let v = curvature(1);
                let difference = (cardinal.horizontal[i] * v + cardinal.vertical[i] * h) / (v + h);
                cardinal.vertical_alternative[i / 2] = difference;
                tile.green[i] = tile.cfa[i] + difference;
            }
        }
        bounds
    }

    fn area_weights(&mut self, tile: &TilePrefix, bounds: [usize; 4], filters: u32) {
        for i in rb_sites(bounds, filters).filter(|i| self.majority[i / 2] != 0) {
            let (mut cfa, mut h, mut v, mut hh, mut vv, mut count) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
            for row in (-6..=6).step_by(2) {
                for col in (-6..=6).step_by(2) {
                    let j = i.wrapping_add_signed(row * V + col);
                    if self.majority[j / 2] != 0 {
                        let center = tile.cfa[j];
                        let [left, right, up, down] = [
                            tile.cfa[j - 1],
                            tile.cfa[j + 1],
                            tile.cfa[j - TILE],
                            tile.cfa[j + TILE],
                        ];
                        cfa += center;
                        h += left + right;
                        v += up + down;
                        hh += square(center - left) + square(center - right);
                        vv += square(center - up) + square(center - down);
                        count += 1.0;
                    }
                }
            }
            let horizontal = (half(count) * hh - square(cfa - half(h))).abs() + EPS_SQUARED;
            let vertical = (half(count) * vv - square(cfa - half(v))).abs() + EPS_SQUARED;
            self.weight[i / 2] = horizontal / (vertical + horizontal);
        }
    }

    pub(super) fn correct(
        &self,
        tile: &mut TilePrefix,
        cardinal: &mut CardinalDifferences,
        diagonal: &DiagonalInterpolation,
        size: [usize; 2],
        filters: u32,
        clip: f32,
    ) {
        for i in tile_sites(size, 12, filters) {
            let j = i / 2;
            let weight = self.weight[j];
            if (0.5 - diagonal.weight[j]).abs() < (0.5 - weight).abs() {
                continue;
            }
            let center = diagonal.red_blue[j];
            let interpolate = |stride: isize, weights: &[f32]| {
                let cfa = |offset| tile.cfa[i.wrapping_add_signed(offset)];
                let directional = |offset| {
                    let sample = cfa(offset);
                    let outer = diagonal.red_blue[j.wrapping_add_signed(offset)];
                    let ratio = double_ratio(sample, (center + EPS) + outer);
                    if (1.0 - ratio).abs() < RATIO_THRESHOLD {
                        center * ratio
                    } else {
                        sample + half(center - outer)
                    }
                };
                let before = weights[i.wrapping_add_signed(-stride)];
                let after = weights[i.wrapping_add_signed(stride)];
                let mut value = (before * directional(stride) + after * directional(-stride))
                    / (before + after);
                let low = cfa(-stride).min(cfa(stride));
                let high = cfa(-stride).max(cfa(stride));
                if value < center {
                    let limited = value.clamp(low, high);
                    if 2.0 * value < center {
                        value = limited;
                    } else {
                        let weight = double_ratio(center - value, (center + EPS) + value);
                        value = weight * value + (1.0 - weight) * limited;
                    }
                }
                if value > clip {
                    value = value.clamp(low, high);
                }
                value
            };
            let h = interpolate(1, &tile.horizontal_weight);
            let v = interpolate(V, &tile.vertical_weight);
            let green = h * (1.0 - weight) + v * weight;
            tile.green[i] = green;
            cardinal.vertical_alternative[j] = green - tile.cfa[i];
        }
    }
}

fn double_ratio(numerator: f32, denominator: f32) -> f32 {
    (2.0 * f64::from(numerator) / f64::from(denominator)) as f32
}

pub(super) fn diagonal_aliases(
    tile: &mut TilePrefix,
    cardinal: &mut CardinalDifferences,
    gradients: &DiagonalGradients,
    diagonal: &DiagonalInterpolation,
    size: [usize; 2],
    filters: u32,
) {
    let [rows, cols] = size;
    // delp/delm reuse cddiffsq (delm starts after the 128-byte padding).
    for row in 6..rows - 6 {
        for j in (row * TILE / 2 + 3)..(row * TILE / 2 + (cols - 5) / 2) {
            cardinal.squared_difference[j] = gradients.plus[j];
            cardinal.squared_difference[PADDED_HALF_TILE + j] = gradients.minus[j];
        }
    }
    // The two diagonal estimates overwrite vcd, and their combined
    // estimate overwrites delm. Only the written slots change.
    for i in tile_sites(size, 8, filters) {
        let j = i / 2;
        cardinal.vertical[j] = diagonal.minus[j];
        cardinal.vertical[PADDED_HALF_TILE + j] = diagonal.plus[j];
        // pmwt reuses the squared-gradient plane. The combined pass
        // updates some of these weights before we copy the written lanes.
        tile.gradient_squared[j] = diagonal.weight[j];
    }
    for i in tile_sites(size, 10, filters) {
        let j = i / 2;
        cardinal.squared_difference[PADDED_HALF_TILE + j] = diagonal.red_blue[j];
    }
}

pub(super) fn chroma(cardinal: &mut CardinalDifferences, [rows, cols]: [usize; 2], filters: u32) {
    let (red_row, red_col) = match (fc(filters, 0, 0), fc(filters, 0, 1)) {
        (0, _) => (0, 0),
        (_, 0) => (0, 1),
        (2, _) => (1, 1),
        _ => (1, 0),
    };
    // Dgrb[0] and Dgrb[1] are consecutive half-planes in vcdalt.
    let chroma = &mut cardinal.vertical_alternative;
    for row in (13 - red_row..rows - 12).step_by(2) {
        for j in (row * TILE + 13 - red_col) / 2..(row * TILE + cols - 12) / 2 {
            chroma[HALF_TILE + j] = chroma[j];
            chroma[j] = 0.0;
        }
    }
    for i in tile_sites([rows, cols], 14, filters) {
        let color = 1 - fc(filters, (i / TILE) as i64, (i % TILE) as i64) / 2;
        let base = color * HALF_TILE;
        let sample = |offset| chroma[base + i.wrapping_add_signed(offset) / 2];
        let estimate = |near, far, weight_far, side, down| {
            let a = sample(near);
            let b = sample(-near);
            let c = sample(far);
            let weight =
                1.0 / (((a - b).abs() + (a - sample(weight_far)).abs()) + ((b - c).abs() + EPS));
            let value = (1.325 * a - 0.075 * sample(down)) - (0.175 * c + 0.075 * sample(side));
            (weight * value, weight)
        };
        let (nw, wnw) = estimate(-V - 1, -3 * V - 3, -3 * V - 3, -V - 3, -3 * V - 1);
        let (ne, wne) = estimate(-V + 1, -3 * V + 3, -3 * V + 3, -V + 3, V + 1);
        let (sw, wsw) = estimate(V - 1, 3 * V - 3, 3 * V + 3, V - 3, -V - 1);
        let (se, wse) = estimate(V + 1, 3 * V + 3, 3 * V - 3, V + 3, 3 * V + 1);
        chroma[base + i / 2] = ((se + nw) + (sw + ne)) / ((wse + wnw) + (wsw + wne));
    }
}

fn clip_output(value: f32) -> f32 {
    if value.is_infinite() {
        value.clamp(0.0, 1.0)
    } else if value.is_nan() {
        0.5
    } else {
        value
    }
}

#[allow(unsafe_code)]
pub(super) fn output(
    out: *mut f32,
    out_len: usize,
    width: usize,
    [left, top]: [isize; 2],
    [rows, cols]: [usize; 2],
    filters: u32,
    tile: &TilePrefix,
    cardinal: &CardinalDifferences,
    green: &GreenReconstruction,
) {
    for row in 16..rows - 16 {
        let green_first = fc(filters, row as i64, 2) & 1;
        for col in 16..cols - 16 {
            let i = row * TILE + col;
            let dst = ((top + row as isize) as usize * width + (left + col as isize) as usize) * 4;
            debug_assert!(dst + 4 <= out_len);
            let sample = tile.green[i];
            let red_blue = |plane: &[f32]| {
                if col & 1 == green_first {
                    return sample - plane[i / 2];
                }
                let [up, down, left, right] = [i - TILE, i + TILE, i - 1, i + 1].map(|j| j / 2);
                let [u, d, l, r] = [up, down, left, right].map(|j| green.weight[j]);
                let vertical = u * plane[up] + d * plane[down];
                let horizontal = (l - 1.0) * plane[left] + (r - 1.0) * plane[right];
                let denom = if green_first == 1 {
                    ((u + d) + 2.0) - (r + l)
                } else {
                    (u + d) + ((2.0 - l) - r)
                };
                sample + (horizontal - vertical) * (1.0 / denom)
            };
            let (r, b) = cardinal.vertical_alternative.split_at(HALF_TILE);
            let pixel = [
                clip_output(red_blue(r)),
                clip_output(sample),
                clip_output(red_blue(b)),
                0.0,
            ];
            // Virtual workers write disjoint tile interiors. Raw stores keep
            // those writes defined when several workers share the output.
            unsafe {
                std::ptr::copy_nonoverlapping(pixel.as_ptr(), out.add(dst), 4);
            }
        }
    }
}
