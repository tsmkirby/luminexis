// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable amaze.cc, Copyright (C) 2011-2024 darktable developers.

//! AMaZE tile initialization, directional gradients and color differences.
//! The parity test feeds these planes in the shipped single-worker tile order.

const TILE: usize = 160;
const HALO: isize = 16;
const STEP: isize = TILE as isize - 2 * HALO;
const SAMPLES: usize = TILE * TILE;
const EPS: f32 = 1e-5;
const RATIO_THRESHOLD: f32 = 0.75;

use crate::fc;

fn square(value: f32) -> f32 {
    value * value
}

fn half(value: f32) -> f32 {
    scale_exponent(value, -1)
}

fn scale_exponent(value: f32, exponent: i32) -> f32 {
    let bits = value.to_bits();
    if bits & 0x7fff_ffff == 0 {
        value
    } else {
        f32::from_bits(bits.wrapping_add_signed(exponent << 23))
    }
}

struct TilePrefix {
    cfa: Vec<f32>,
    green: Vec<f32>,
    gradient_squared: Vec<f32>,
    vertical_weight: Vec<f32>,
    horizontal_weight: Vec<f32>,
    nyquist: Vec<u8>,
}

impl TilePrefix {
    fn new() -> Self {
        Self {
            cfa: vec![0.0; SAMPLES],
            green: vec![0.0; SAMPLES],
            gradient_squared: vec![0.0; SAMPLES],
            vertical_weight: vec![0.0; SAMPLES],
            horizontal_weight: vec![0.0; SAMPLES],
            nyquist: vec![0; SAMPLES / 2],
        }
    }

    fn populate(&mut self, input: &[f32], [width, height]: [isize; 2], [left, top]: [isize; 2]) {
        // The corner loads in the shipped source reach coordinate 32.
        assert!(width > 32 && height > 32);
        let rows = (height + HALO - top).min(TILE as isize) as usize;
        let cols = (width + HALO - left).min(TILE as isize) as usize;
        self.nyquist[3 * TILE / 2..(TILE - 3) * TILE / 2].fill(0);
        self.populate_nyquist_alias(input, [width, height], [left, top], [rows, cols]);
        for row in 0..rows {
            let y = top + row as isize;
            for col in 0..cols {
                let x = left + col as isize;
                let y_outside = !(0..height).contains(&y);
                let x_outside = !(0..width).contains(&x);
                // Top and left corners add another halo to the reflection
                // used along those sides. Bottom and right use the same
                // reflection with or without a corner.
                let source_y = if y < 0 {
                    -y + if x_outside { HALO } else { 0 }
                } else if y >= height {
                    height - 2 - (y - height)
                } else {
                    y
                };
                let source_x = if x < 0 {
                    -x + if y_outside { HALO } else { 0 }
                } else if x >= width {
                    width - 2 - (x - width)
                } else {
                    x
                };
                let i = row * TILE + col;
                let value = input[(source_y * width + source_x) as usize];
                self.cfa[i] = value;
                self.green[i] = value;
            }
        }

        for row in 2..rows - 2 {
            for col in 2..cols - 2 {
                let i = row * TILE + col;
                let cfa = &self.cfa;
                let gradient = |stride: usize| (cfa[i + stride] - cfa[i - stride]).abs();
                let weight = |stride: usize, first_difference: f32| {
                    let next = (cfa[i + 2 * stride] - cfa[i]).abs();
                    let previous = (cfa[i] - cfa[i - 2 * stride]).abs();
                    // Both packed and scalar paths of the shipped object use
                    // this grouping of the three absolute differences and eps.
                    (next + first_difference) + (previous + EPS)
                };
                let h = gradient(1);
                let v = gradient(TILE);
                self.horizontal_weight[i] = weight(1, h);
                self.vertical_weight[i] = weight(TILE, v);
                self.gradient_squared[i] = h * h + v * v;
            }
        }
    }

    fn populate_nyquist_alias(
        &mut self,
        input: &[f32],
        [width, height]: [isize; 2],
        [left, top]: [isize; 2],
        [rows, cols]: [usize; 2],
    ) {
        let image_rows = (height - top).min(rows as isize) as usize;
        let image_cols = (width - left).min(cols as isize) as usize;
        let right = if image_cols < cols {
            image_cols + HALO as usize
        } else {
            image_cols
        };
        let first_col = if left < 0 { HALO as usize } else { 0 };
        // The shipped border loops always write all 16 reflected sites.
        // A bottom or right halo can extend past the 160-by-160 CFA plane.
        // The next allocation region is 128 bytes of padding, then Nyquist.
        if image_rows < rows {
            // The lower interior, lower-right and lower-left are separate
            // loops. Keep their order when their linear stores overlap.
            for section in [first_col..image_cols, image_cols..right, 0..first_col] {
                for row in image_rows.max(TILE)..image_rows + HALO as usize {
                    let start = section.start.max((SAMPLES + 32).saturating_sub(row * TILE));
                    for col in start..section.end {
                        let byte = (row * TILE + col - SAMPLES - 32) * 4;
                        let x = left + col as isize;
                        let source_x = if x < 0 {
                            HALO - x
                        } else if x >= width {
                            width - 2 - (x - width)
                        } else {
                            x
                        };
                        let source_y = height - 2 - (row - image_rows) as isize;
                        let bits = input[(source_y * width + source_x) as usize].to_le_bytes();
                        self.nyquist[byte..byte + 4].copy_from_slice(&bits);
                    }
                }
            }
        }
    }

    fn planes(&self) -> [&[f32]; 5] {
        [
            &self.cfa,
            &self.green,
            &self.gradient_squared,
            &self.vertical_weight,
            &self.horizontal_weight,
        ]
    }

    fn detect_nyquist(
        &mut self,
        cardinal: &CardinalDifferences,
        [rows, cols]: [usize; 2],
        filters: u32,
        scores: &mut [f32],
        majority: &mut [u8],
    ) -> bool {
        let (mut first_row, mut last_row) = (0, 0);
        let (mut first_col, mut last_col) = (TILE + 1, 0);
        for row in 6..rows - 6 {
            let start = 6 + (fc(filters, row as i64, 2) & 1);
            for col in (start..cols - 6).step_by(2) {
                let i = row * TILE + col;
                let score = nyquist_score(self, cardinal, i);
                scores[i / 2] = score;
                if score > 0.0 {
                    self.nyquist[i / 2] = 1;
                    if first_row == 0 {
                        first_row = row;
                    }
                    last_row = row;
                    first_col = first_col.min(col);
                    last_col = last_col.max(col);
                }
            }
        }
        if first_row == last_row || first_col == last_col {
            return false;
        }
        majority[4 * TILE / 2..(TILE - 4) * TILE / 2].fill(0);
        // amaze.cc:749–777. The column bound is rounded down to a pair
        // boundary before applying the Bayer phase for each row.
        for row in first_row.max(8)..(last_row + 1).min(rows - 8) {
            let start = (first_col & !1).max(8) + (fc(filters, row as i64, 2) & 1);
            for col in (start..(last_col + 1).min(cols - 8)).step_by(2) {
                let i = row * TILE + col;
                let neighbors = [
                    i - 2 * TILE,
                    i - TILE - 1,
                    i - TILE + 1,
                    i - 2,
                    i + 2,
                    i + TILE - 1,
                    i + TILE + 1,
                    i + 2 * TILE,
                ];
                let count: u32 = neighbors
                    .into_iter()
                    .map(|j| u32::from(self.nyquist[j / 2]))
                    .sum();
                majority[i / 2] = if count == 4 {
                    self.nyquist[i / 2]
                } else {
                    u8::from(count > 4)
                };
            }
        }
        true
    }
}

struct CardinalDifferences {
    vertical: Vec<f32>,
    horizontal: Vec<f32>,
    vertical_alternative: Vec<f32>,
    horizontal_alternative: Vec<f32>,
    vertical_fluctuation: Vec<f32>,
    horizontal_fluctuation: Vec<f32>,
    squared_difference: Vec<f32>,
}

impl CardinalDifferences {
    fn new() -> Self {
        Self {
            vertical: vec![0.0; SAMPLES],
            horizontal: vec![0.0; SAMPLES],
            vertical_alternative: vec![0.0; SAMPLES],
            horizontal_alternative: vec![0.0; SAMPLES],
            vertical_fluctuation: vec![0.0; SAMPLES],
            horizontal_fluctuation: vec![0.0; SAMPLES],
            squared_difference: vec![0.0; SAMPLES],
        }
    }

    // amaze.cc:408–511. The optimized worker uses separate division and
    // multiplication for the CFA ratios and the directional blends.
    fn interpolate(
        &mut self,
        tile: &TilePrefix,
        [rows, cols]: [usize; 2],
        filters: u32,
        clip: f32,
    ) {
        let cfa = &tile.cfa;
        let near_clip = 0.8 * clip;
        for row in 4..rows - 4 {
            for col in 4..cols - 4 {
                let i = row * TILE + col;
                let center = cfa[i];
                let green = fc(filters, row as i64, col as i64) & 1 != 0;
                let evaluate = |stride, weights: &[f32]| {
                    let before = cfa[i - stride];
                    let after = cfa[i + stride];
                    let before_two = cfa[i - 2 * stride];
                    let after_two = cfa[i + 2 * stride];
                    let w = weights[i];
                    let w_before = weights[i - 2 * stride];
                    let w_after = weights[i + 2 * stride];
                    let ratio = |sample, outer, outer_weight| {
                        sample * (outer_weight + w)
                            / ((center + EPS) * outer_weight + (outer + EPS) * w)
                    };
                    let ha_before = before + half(center - before_two);
                    let ha_after = after + half(center - after_two);
                    let adaptive = |ratio: f32, fallback| {
                        if (1.0 - ratio).abs() < RATIO_THRESHOLD {
                            center * ratio
                        } else {
                            fallback
                        }
                    };
                    let ar_before = adaptive(ratio(before, before_two, w_before), ha_before);
                    let ar_after = adaptive(ratio(after, after_two, w_after), ha_after);
                    let weight = weights[i - stride] / (weights[i - stride] + weights[i + stride]);
                    let blend = |before, after| weight * after + (1.0 - weight) * before;
                    let alternative = blend(ha_before, ha_after);
                    let weighted_after = weight * ar_after;
                    let difference = if green {
                        (center + ar_before * (weight - 1.0)) - weighted_after
                    } else {
                        (ar_before * (1.0 - weight) - center) + weighted_after
                    };
                    (
                        alternative,
                        difference,
                        square(ha_before - ha_after),
                        square(ar_before - ar_after),
                    )
                };
                let vertical = evaluate(TILE, &tile.vertical_weight);
                let horizontal = evaluate(1, &tile.horizontal_weight);
                let highlights =
                    center > near_clip || vertical.0 > near_clip || horizontal.0 > near_clip;
                let difference = |estimate| {
                    if green {
                        center - estimate
                    } else {
                        estimate - center
                    }
                };
                let fluctuation = |ha, adaptive| {
                    if highlights || ha < adaptive {
                        ha
                    } else {
                        adaptive
                    }
                };
                self.vertical_alternative[i] = difference(vertical.0);
                self.horizontal_alternative[i] = difference(horizontal.0);
                self.vertical[i] = if highlights {
                    self.vertical_alternative[i]
                } else {
                    vertical.1
                };
                self.horizontal[i] = if highlights {
                    self.horizontal_alternative[i]
                } else {
                    horizontal.1
                };
                self.vertical_fluctuation[i] = fluctuation(vertical.2, vertical.3);
                self.horizontal_fluctuation[i] = fluctuation(horizontal.2, horizontal.3);
            }
        }
    }

    // amaze.cc:514–633. The variance reads the already updated left/upper
    // samples during this row-major pass.
    fn bound(&mut self, tile: &TilePrefix, [rows, cols]: [usize; 2], filters: u32, clip: f32) {
        let cfa = &tile.cfa;
        for row in 4..rows - 4 {
            for col in 4..cols - 4 {
                let i = row * TILE + col;
                let center = cfa[i];
                let green = fc(filters, row as i64, col as i64) & 1 != 0;
                let bound = |stride: usize, primary: &[f32], alternative: &[f32]| {
                    let variance = |plane: &[f32]| {
                        let [a, b, c] = [plane[i - stride * 2], plane[i], plane[i + stride * 2]];
                        3.0 * ((square(a) + square(b)) + square(c)) - square((a + b) + c)
                    };
                    let value = if variance(alternative) < variance(primary) {
                        alternative[i]
                    } else {
                        primary[i]
                    };
                    let estimate = if green {
                        center - value
                    } else {
                        value + center
                    };
                    let before = cfa[i - stride];
                    let after = cfa[i + stride];
                    let low = before.min(after);
                    let high = before.max(after);
                    let limited = estimate.clamp(low, high);
                    let sum = estimate + center;
                    let triple = 3.0 * value;
                    let green_correction = || {
                        if estimate < low || estimate >= high {
                            center - limited
                        } else if stride == TILE {
                            (value - center) + center
                        } else {
                            value
                        }
                    };
                    if green && value > 0.0 {
                        let correction = green_correction();
                        if triple > sum || estimate > clip {
                            correction
                        } else {
                            let ratio = triple / (sum + EPS);
                            (1.0 - ratio) * value + ratio * correction
                        }
                    } else if !green && value < 0.0 {
                        if estimate > clip {
                            limited - center
                        } else if triple < -sum {
                            if stride == 1 && estimate >= low && estimate < high {
                                value
                            } else {
                                limited - center
                            }
                        } else {
                            let ratio = triple / (sum + EPS);
                            (1.0 + ratio) * value + ratio * (center - limited)
                        }
                    } else if estimate > clip {
                        if green {
                            green_correction()
                        } else {
                            limited - center
                        }
                    } else {
                        value
                    }
                };
                self.horizontal[i] = bound(1, &self.horizontal, &self.horizontal_alternative);
                self.vertical[i] = bound(TILE, &self.vertical, &self.vertical_alternative);
                if !green {
                    self.squared_difference[i] = square(self.vertical[i] - self.horizontal[i]);
                }
            }
        }
    }
}

struct DiagonalGradients {
    plus: Vec<f32>,
    minus: Vec<f32>,
    plus_squared: Vec<f32>,
    minus_squared: Vec<f32>,
}

struct DiagonalInterpolation {
    plus: Vec<f32>,
    minus: Vec<f32>,
    weight: Vec<f32>,
    red_blue: Vec<f32>,
}

impl DiagonalInterpolation {
    fn new() -> Self {
        Self {
            plus: vec![0.0; SAMPLES / 2],
            minus: vec![0.0; SAMPLES / 2],
            weight: vec![0.0; SAMPLES / 2],
            red_blue: vec![0.0; SAMPLES / 2],
        }
    }

    // amaze.cc:914–1031. Opposite-diagonal gradients weight the
    // interpolated red or blue at the other color's photosite.
    fn interpolate(
        &mut self,
        tile: &TilePrefix,
        gradients: &DiagonalGradients,
        [rows, cols]: [usize; 2],
        filters: u32,
        clip: f32,
    ) {
        const V: isize = TILE as isize;
        let cfa = &tile.cfa;
        for row in 8..rows - 8 {
            let start = 8 + (fc(filters, row as i64, 2) & 1);
            for col in (start..cols - 8).step_by(2) {
                let i = row * TILE + col;
                let center = cfa[i];
                let blend = |step: isize, gradients: &[f32]| {
                    let sample = |shift| cfa[i.wrapping_add_signed(shift)];
                    let gradient = |shift| gradients[i.wrapping_add_signed(shift) / 2];
                    let estimate = |step| {
                        let adjacent = sample(step);
                        let outer = sample(2 * step);
                        let ratio = scale_exponent(adjacent, 1) / ((center + EPS) + outer);
                        if (1.0 - ratio).abs() < RATIO_THRESHOLD {
                            center * ratio
                        } else {
                            adjacent + half(center - outer)
                        }
                    };
                    let weight = |step| (gradient(2 * step) + (gradient(0) + EPS)) + gradient(step);
                    let before = weight(-step);
                    let after = weight(step);
                    let mut value =
                        (before * estimate(step) + after * estimate(-step)) / (before + after);
                    let a = sample(-step);
                    let b = sample(step);
                    let limit = |value: f32| value.clamp(a.min(b), a.max(b));
                    if value < center {
                        let bounded = limit(value);
                        if scale_exponent(value, 1) < center {
                            value = bounded;
                        } else {
                            let sum = if step == V - 1 {
                                (center + value) + EPS
                            } else {
                                (value + EPS) + center
                            };
                            let weight = scale_exponent(center - value, 1) / sum;
                            value = weight * value + (1.0 - weight) * bounded;
                        }
                    }
                    if value > clip {
                        limit(value)
                    } else {
                        value
                    }
                };
                let variance = |plane: &[f32]| {
                    let at = |shift| plane[i.wrapping_add_signed(shift) / 2];
                    let cross = (at(-V) + at(V)) + (at(-1) + at(1));
                    let corners =
                        (at(-2 * V - 1) + at(-2 * V + 1)) + (at(2 * V - 1) + at(2 * V + 1));
                    let sides = (at(-V - 2) + at(-V + 2)) + (at(V - 2) + at(V + 2));
                    (
                        cross * 0.137_194_95 + 1e-10,
                        (sides + corners) * 0.056_402_527,
                    )
                };
                self.plus[i / 2] = blend(V - 1, &gradients.plus);
                self.minus[i / 2] = blend(V + 1, &gradients.minus);
                let (minus_near, minus_far) = variance(&gradients.minus_squared);
                let (plus_near, plus_far) = variance(&gradients.plus_squared);
                let minus_variance = minus_near + minus_far;
                self.weight[i / 2] = minus_variance / (plus_near + (plus_far + minus_variance));
            }
        }
    }

    // amaze.cc:1033–1050. The preference reads already updated weights
    // on the row above, so keep the shipped row-major order.
    fn combine(&mut self, tile: &TilePrefix, [rows, cols]: [usize; 2], filters: u32) {
        for row in 10..rows - 10 {
            let start = 10 + (fc(filters, row as i64, 2) & 1);
            for col in (start..cols - 10).step_by(2) {
                let i = row * TILE + col;
                let j = i / 2;
                let tl = self.weight[(i - TILE - 1) / 2];
                let tr = self.weight[(i - TILE + 1) / 2];
                let bl = self.weight[(i + TILE - 1) / 2];
                let br = self.weight[(i + TILE + 1) / 2];
                let preferred = scale_exponent((bl + tr) + (br + tl), -2);
                let weight = if (0.5 - self.weight[j]).abs() < (0.5 - preferred).abs() {
                    preferred
                } else {
                    self.weight[j]
                };
                self.weight[j] = weight;
                self.red_blue[j] =
                    half((tile.cfa[i] + self.plus[j] * weight) + self.minus[j] * (1.0 - weight));
            }
        }
    }
}

impl DiagonalGradients {
    fn new() -> Self {
        Self {
            plus: vec![0.0; SAMPLES / 2],
            minus: vec![0.0; SAMPLES / 2],
            plus_squared: vec![0.0; SAMPLES / 2],
            minus_squared: vec![0.0; SAMPLES / 2],
        }
    }

    // amaze.cc:887–911. Each pair shares one slot per plane. The absolute
    // differences belong to the red/blue site and the squared sums to green.
    fn compute(&mut self, tile: &TilePrefix, [rows, cols]: [usize; 2], filters: u32) {
        let cfa = &tile.cfa;
        for row in 6..rows - 6 {
            let green_first = fc(filters, row as i64, 2) & 1;
            for col in (6..cols - 6).step_by(2) {
                let i = row * TILE + col;
                let color = i + green_first;
                let green = i + 1 - green_first;
                let gradient = |step: usize| (cfa[color + step] - cfa[color - step]).abs();
                let squared = |step: usize| {
                    square(cfa[green] - cfa[green - step]) + square(cfa[green] - cfa[green + step])
                };
                self.plus[i / 2] = gradient(TILE - 1);
                self.minus[i / 2] = gradient(TILE + 1);
                self.plus_squared[i / 2] = squared(TILE - 1);
                self.minus_squared[i / 2] = squared(TILE + 1);
            }
        }
    }
}

// amaze.cc:693–745. Keep the pairwise Gaussian tap sums and the interleaved
// subtraction of weighted gradients from the shipped worker's optimized dump.
fn nyquist_score(tile: &TilePrefix, cardinal: &CardinalDifferences, i: usize) -> f32 {
    const V: usize = TILE;
    const COLOR: [f32; 4] = [0.146_597_28, 0.103_592_716, 0.073_203_616, 0.036_554_355];
    const GRADIENT: [f32; 6] = [
        0.036_922_06,
        0.031_037_56,
        0.026_090_91,
        0.018_437_097,
        0.015_498_661,
        0.009_206_597,
    ];
    let c = &cardinal.squared_difference;
    let g = &tile.gradient_squared;
    let diagonal = |plane: &[f32], radius| {
        (plane[i - V * radius - radius] + plane[i - V * radius + radius])
            + (plane[i + V * radius - radius] + plane[i + V * radius + radius])
    };
    let cardinal = |plane: &[f32], radius| {
        (plane[i - V * radius] + plane[i - radius]) + (plane[i + radius] + plane[i + V * radius])
    };
    let near_gradient = (g[i - V] + g[i + 1]) + (g[i - 1] + g[i + V]);
    let outer_gradient = ((g[i - 2 * V - 1] + g[i - 2 * V + 1]) + (g[i - V - 2] + g[i - V + 2]))
        + ((g[i + V - 2] + g[i + V + 2]) + (g[i + 2 * V - 1] + g[i + 2 * V + 1]));
    let center = COLOR[0] * c[i] - GRADIENT[0] * g[i];
    let middle =
        (COLOR[1] * diagonal(c, 1) + COLOR[2] * cardinal(c, 2)) - GRADIENT[3] * cardinal(g, 2);
    let outer =
        COLOR[3] * diagonal(c, 2) - (GRADIENT[1] * near_gradient + GRADIENT[2] * diagonal(g, 1));
    ((center - GRADIENT[5] * diagonal(g, 2)) - GRADIENT[4] * outer_gradient) + (middle + outer)
}

#[test]
fn tile_prefix_matches_single_worker_darktable() {
    let cases = [
        ([33, 35], 0xb27789814e08fb52),
        ([289, 257], 0xcf02110ba7b2f5f4),
    ];
    let mut total_lanes = 0;
    for (case, ([width, height], digest)) in cases.into_iter().enumerate() {
        let input: Vec<_> = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| ((17 * x + 31 * y + 7 * x * y) % 173 - 42) as f32 / 128.0)
            })
            .collect();
        let bytes = std::env::var_os("LX_BAYER_ORACLE_BITS").map(|dir| {
            let path = std::path::Path::new(&dir)
                .join("advanced")
                .join(format!("amaze-prefix-{case}.f32"));
            std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
        });
        let mut scratch = TilePrefix::new();
        let mut hash = 0xcbf29ce484222325u64;
        let mut plane_start = 0;
        for top in (-HALO..height).step_by(STEP as usize) {
            for left in (-HALO..width).step_by(STEP as usize) {
                scratch.populate(&input, [width, height], [left, top]);
                let rows = (height + HALO - top).min(TILE as isize) as usize;
                let cols = (width + HALO - left).min(TILE as isize) as usize;
                for (plane, values) in scratch.planes().into_iter().enumerate() {
                    let edge = if plane < 2 { 0 } else { 2 };
                    for row in edge..rows - edge {
                        let start = row * TILE + edge;
                        let end = row * TILE + cols - edge;
                        for (local, actual) in (start..end).zip(&values[start..end]) {
                            let bits = actual.to_bits();
                            if let Some(bytes) = &bytes {
                                let offset = (plane_start + local) * 4;
                                let expected = u32::from_le_bytes(
                                    bytes[offset..offset + 4].try_into().unwrap(),
                                );
                                assert_eq!(bits, expected, "case {case}, tile ({left}, {top}), plane {plane}, lane {local}");
                            }
                            hash = (hash ^ u64::from(bits)).wrapping_mul(0x100000001b3);
                        }
                        total_lanes += end - start;
                    }
                    plane_start += SAMPLES;
                }
            }
        }
        if let Some(bytes) = &bytes {
            assert_eq!(plane_start * 4, bytes.len(), "case {case}");
        }
        assert_eq!(hash, digest, "case {case}");
    }
    println!("{total_lanes} AMaZE tile prefix lanes match");
}

#[test]
fn directional_scratch_matches_single_worker_darktable() {
    let cases = [
        (
            [33, 35],
            0x94949494,
            1.0,
            [
                0x8b4423295bee8c25,
                0x9bb049a7f8a4e1b5,
                0x3b496fa64685b208,
                0xefb637529e23e0fb,
                0x36985c6766667ba2,
            ],
        ),
        (
            [289, 257],
            0x61616161,
            0.625,
            [
                0xba2cd23c8dade383,
                0xf0302dc0325f8095,
                0x0ace161b2d05f0e4,
                0x112a7048300cd58f,
                0x437c5db24ab9a1dc,
            ],
        ),
        (
            [119, 95],
            0x49494949,
            1.5,
            [
                0x547ab4672106257c,
                0x7094c205ecd86465,
                0x371ac363fb992ae5,
                0xd5606fdb766f3676,
                0x3d7445fd8f78469b,
            ],
        ),
        (
            [37, 36],
            0x16161616,
            1.0,
            [
                0xaa3f01c324dc4a97,
                0x6d3d5168809c72a5,
                0xf8f6ef741b83f058,
                0xaf4bcbab141aaeaa,
                0xb153aaf23ff43f6c,
            ],
        ),
    ];
    let names = [
        "cardinal-differences",
        "diagonal-gradients",
        "bounded-differences",
        "diagonal-interpolation",
        "diagonal-combined",
    ];
    let first_bounded = [
        0x3b496fa64685b208,
        0x606be80717901339,
        0xcc9d37f23066ece2,
        0xf8f6ef741b83f058,
    ];
    let first_nyquist = [
        0x6ad63273e1520e16,
        0x8e0ef7f4ba488999,
        0x4e968a79258e729c,
        0x2bde2ec5ce697cc1,
    ];
    let full_nyquist = [
        0x6ad63273e1520e16,
        0x5a905196a9094939,
        0x10a09dfc2e7978b7,
        0x2bde2ec5ce697cc1,
    ];
    let first_majority = [
        0x721c7368f0794e98,
        0x0c6885edaae1552d,
        0x6d62133f18dbe23c,
        0x4ed47d01e89cde6b,
    ];
    let full_majority = [
        0x721c7368f0794e98,
        0x17a46df6c1e0c098,
        0xe86de34f06dbf837,
        0x4ed47d01e89cde6b,
    ];
    let mut total_lanes = [0; 5];
    let mut total_nyquist = 0;
    let mut total_majority = 0;
    for (case, ([width, height], filters, clip, digests)) in cases.into_iter().enumerate() {
        let input: Vec<_> = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| ((17 * x + 31 * y + 7 * x * y) % 173 - 42) as f32 / 128.0)
            })
            .collect();
        let read_oracle = |file: &str| {
            std::env::var_os("LX_BAYER_ORACLE_BITS").map(|dir| {
                let path = std::path::Path::new(&dir).join("advanced").join(file);
                std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
            })
        };
        let oracle = names.map(|name| read_oracle(&format!("amaze-{name}-{case}.f32")));
        let halo = read_oracle(&format!("amaze-cardinal-halo-{case}.f32"));
        let scores = read_oracle(&format!("amaze-nyquist-scores-{case}.f32"));
        let flags = read_oracle(&format!("amaze-nyquist-flags-{case}.u8"));
        let oracle_majority = read_oracle(&format!("amaze-nyquist-majority-{case}.u8"));
        let mut halo_words = halo.as_deref().unwrap_or_default().chunks_exact(4);
        let mut nyquist_digest = 0xcbf29ce484222325u64;
        let mut nyquist_lanes = 0;
        let mut majority_lanes = 0;
        let mut majority_digest = 0xcbf29ce484222325u64;
        let mut tile_scores = vec![0.0; SAMPLES / 2];
        let mut majority = vec![0; SAMPLES / 2];
        let mut hashes = [0xcbf29ce484222325u64; 5];
        let mut offsets = [0; 5];
        let mut tile = TilePrefix::new();
        let mut cardinal = CardinalDifferences::new();
        let mut diagonal = DiagonalGradients::new();
        let mut interpolation = DiagonalInterpolation::new();
        for top in (-HALO..height).step_by(STEP as usize) {
            for left in (-HALO..width).step_by(STEP as usize) {
                let rows = (height + HALO - top).min(TILE as isize) as usize;
                let cols = (width + HALO - left).min(TILE as isize) as usize;
                let mut check = |stage: usize, edge: usize, subsample: usize, planes: &[&[f32]]| {
                    let stride = TILE / subsample;
                    for (plane, values) in planes.iter().enumerate() {
                        for row in edge..rows - edge {
                            let start = row * stride + edge / subsample;
                            let tail = if stage >= 3 {
                                1 - (fc(filters, row as i64, 2) & 1)
                            } else {
                                subsample - 1
                            };
                            let end = row * stride + (cols - edge + tail) / subsample;
                            for (local, actual) in (start..end).zip(&values[start..end]) {
                                let bits = actual.to_bits();
                                if let Some(bytes) = &oracle[stage] {
                                    let offset = offsets[stage] * 4;
                                    let expected = u32::from_le_bytes(
                                        bytes[offset..offset + 4].try_into().unwrap(),
                                    );
                                    assert_eq!(bits, expected, "{} case {case}, tile ({left}, {top}), plane {plane}, ({}, {row})", names[stage], local % stride);
                                }
                                hashes[stage] =
                                    (hashes[stage] ^ u64::from(bits)).wrapping_mul(0x100000001b3);
                                offsets[stage] += 1;
                            }
                        }
                    }
                };
                tile.populate(&input, [width, height], [left, top]);
                cardinal.interpolate(&tile, [rows, cols], filters, clip);
                check(
                    0,
                    4,
                    1,
                    &[
                        &cardinal.vertical,
                        &cardinal.horizontal,
                        &cardinal.vertical_alternative,
                        &cardinal.horizontal_alternative,
                        &cardinal.vertical_fluctuation,
                        &cardinal.horizontal_fluctuation,
                    ],
                );
                diagonal.compute(&tile, [rows, cols], filters);
                check(
                    1,
                    6,
                    2,
                    &[
                        &diagonal.plus,
                        &diagonal.minus,
                        &diagonal.plus_squared,
                        &diagonal.minus_squared,
                    ],
                );
                interpolation.interpolate(&tile, &diagonal, [rows, cols], filters, clip);
                check(
                    3,
                    8,
                    2,
                    &[
                        &interpolation.plus,
                        &interpolation.minus,
                        &interpolation.weight,
                    ],
                );
                interpolation.combine(&tile, [rows, cols], filters);
                check(4, 10, 2, &[&interpolation.red_blue, &interpolation.weight]);
                if halo.is_some() {
                    // The earlier fixture planes come from Rust. Supply only
                    // inherited halo samples which the rest of the AMaZE port
                    // will eventually write through the plane aliases.
                    for (plane, values) in [
                        &mut cardinal.vertical,
                        &mut cardinal.horizontal,
                        &mut cardinal.vertical_alternative,
                        &mut cardinal.horizontal_alternative,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let mut load = |row, cols: std::ops::Range<usize>| {
                            for col in cols {
                                values[row * TILE + col] = f32::from_le_bytes(
                                    halo_words.next().unwrap().try_into().unwrap(),
                                );
                            }
                        };
                        if plane % 2 == 0 {
                            for row in [2, 3, rows - 4, rows - 3] {
                                load(row, 4..cols - 4);
                            }
                        } else {
                            for row in 4..rows - 4 {
                                load(row, 2..4);
                                load(row, cols - 4..cols - 2);
                            }
                        }
                    }
                }
                if halo.is_some() || (top == -HALO && left == -HALO) {
                    cardinal.bound(&tile, [rows, cols], filters, clip);
                    check(2, 4, 1, &[&cardinal.vertical, &cardinal.horizontal]);
                    let detected = tile.detect_nyquist(
                        &cardinal,
                        [rows, cols],
                        filters,
                        &mut tile_scores,
                        &mut majority,
                    );
                    for row in 6..rows - 6 {
                        let start = 6 + (fc(filters, row as i64, 2) & 1);
                        for col in (start..cols - 6).step_by(2) {
                            let i = (row * TILE + col) / 2;
                            let bits = tile_scores[i].to_bits();
                            if let (Some(scores), Some(flags)) = (&scores, &flags) {
                                let offset = nyquist_lanes * 4;
                                let expected = u32::from_le_bytes(
                                    scores[offset..offset + 4].try_into().unwrap(),
                                );
                                assert_eq!(bits, expected, "Nyquist score case {case}, tile ({left}, {top}), ({col}, {row})");
                                assert_eq!(tile.nyquist[i], flags[nyquist_lanes], "Nyquist flag case {case}, tile ({left}, {top}), ({col}, {row})");
                            }
                            nyquist_digest =
                                (nyquist_digest ^ u64::from(bits)).wrapping_mul(0x100000001b3);
                            nyquist_lanes += 1;
                        }
                    }
                    if detected {
                        for group in majority[4 * TILE / 2..(TILE - 4) * TILE / 2].chunks_exact(4) {
                            if let Some(expected) = &oracle_majority {
                                assert_eq!(group, &expected[majority_lanes..majority_lanes + 4], "Nyquist majority case {case}, tile ({left}, {top}), bytes {majority_lanes}");
                            }
                            let bits = u32::from_le_bytes(group.try_into().unwrap());
                            majority_digest =
                                (majority_digest ^ u64::from(bits)).wrapping_mul(0x100000001b3);
                            majority_lanes += 4;
                        }
                    }
                }
            }
        }
        for stage in 0..names.len() {
            if let Some(bytes) = &oracle[stage] {
                assert_eq!(
                    offsets[stage] * 4,
                    bytes.len(),
                    "{} case {case}",
                    names[stage]
                );
            }
            let hash = if stage == 2 && halo.is_none() {
                first_bounded[case]
            } else {
                digests[stage]
            };
            assert_eq!(hashes[stage], hash, "{} case {case}", names[stage]);
            total_lanes[stage] += offsets[stage];
        }
        assert!(halo_words.next().is_none());
        let expected = if let (Some(scores), Some(flags)) = (scores, flags) {
            assert_eq!(nyquist_lanes * 4, scores.len());
            assert_eq!(nyquist_lanes, flags.len());
            full_nyquist[case]
        } else {
            first_nyquist[case]
        };
        assert_eq!(nyquist_digest, expected, "Nyquist scores case {case}");
        let expected = if let Some(bytes) = oracle_majority {
            assert_eq!(majority_lanes, bytes.len());
            full_majority[case]
        } else {
            first_majority[case]
        };
        assert_eq!(majority_digest, expected, "Nyquist majority case {case}");
        total_nyquist += nyquist_lanes;
        total_majority += majority_lanes;
    }
    for (stage, lanes) in names.into_iter().zip(total_lanes) {
        println!("{lanes} AMaZE {stage} lanes match");
    }
    println!("{total_nyquist} AMaZE Nyquist scores match");
    println!("{total_majority} AMaZE Nyquist majority flags match");
}
