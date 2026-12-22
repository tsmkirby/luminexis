// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable amaze.cc, Copyright (C) 2011-2024 darktable developers.

//! AMaZE scratch and reconstruction with 32 virtual workers and a static tile partition.

const TILE: usize = 160;
const HALO: isize = 16;
const STEP: isize = TILE as isize - 2 * HALO;
const SAMPLES: usize = TILE * TILE;
const EPS: f32 = 1e-5;
const EPS_SQUARED: f32 = 1e-10;
const RATIO_THRESHOLD: f32 = 0.75;
const HALF_TILE: usize = SAMPLES / 2;
const PADDED_HALF_TILE: usize = HALF_TILE + 32;

use crate::fc;
use std::sync::{Mutex, OnceLock};

mod reconstruct;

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

    fn reset(&mut self) {
        self.cfa.fill(0.0);
        self.green.fill(0.0);
        self.gradient_squared.fill(0.0);
        self.vertical_weight.fill(0.0);
        self.horizontal_weight.fill(0.0);
        self.nyquist.fill(0);
    }

    fn populate(&mut self, input: &[f32], [width, height]: [isize; 2], [left, top]: [isize; 2]) {
        // The shipped worker uses flat indexing even when a corner column
        // crosses a row. Preserve in-ROI reads and zero anything outside it.
        let input = &input[..(width * height) as usize];
        let rows = (height + HALO - top).min(TILE as isize) as usize;
        let cols = (width + HALO - left).min(TILE as isize) as usize;
        self.nyquist[3 * TILE / 2..(TILE - 3) * TILE / 2].fill(0);
        let image_top = if top < 0 { HALO as usize } else { 0 };
        let image_left = if left < 0 { HALO as usize } else { 0 };
        let image_bottom = (height - top).min(rows as isize) as usize;
        let image_right = (width - left).min(cols as isize) as usize;
        let reflected_bottom = if image_bottom < rows {
            image_bottom + HALO as usize
        } else {
            image_bottom
        };
        let reflected_right = if image_right < cols {
            image_right + HALO as usize
        } else {
            image_right
        };

        // amaze.cc:294?387. Full 16-site strips can continue into the
        // next scratch row and, at the foot of the tile, into the following
        // plane. Preserve the store order where those ranges overlap.
        let mut fill = |ys: std::ops::Range<usize>, xs: std::ops::Range<usize>, corner: bool| {
            for row in ys {
                let y = top + row as isize;
                let source_y = if y < 0 {
                    -y + if corner { HALO } else { 0 }
                } else if y >= height {
                    2 * height - y - 2
                } else {
                    y
                };
                for col in xs.clone() {
                    let x = left + col as isize;
                    let source_x = if x < 0 {
                        -x + if corner { HALO } else { 0 }
                    } else if x >= width {
                        2 * width - x - 2
                    } else {
                        x
                    };
                    let index = (source_y * width + source_x) as usize;
                    let value = input.get(index).copied().unwrap_or(0.0);
                    let i = row * TILE + col;
                    if i < SAMPLES {
                        self.cfa[i] = value;
                        self.green[i] = value;
                    } else if i >= SAMPLES + 32 {
                        let j = i - SAMPLES - 32;
                        self.nyquist[4 * j..4 * j + 4].copy_from_slice(&value.to_le_bytes());
                        self.gradient_squared[j] = value;
                    }
                }
            }
        };
        fill(0..image_top, image_left..image_right, false);
        fill(image_top..image_bottom, image_left..image_right, false);
        fill(
            image_bottom..reflected_bottom,
            image_left..image_right,
            false,
        );
        fill(image_top..image_bottom, 0..image_left, false);
        fill(image_top..image_bottom, image_right..reflected_right, false);
        fill(0..image_top, 0..image_left, true);
        fill(
            image_bottom..reflected_bottom,
            image_right..reflected_right,
            true,
        );
        fill(0..image_top, image_right..reflected_right, true);
        fill(image_bottom..reflected_bottom, 0..image_left, true);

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

    #[cfg(test)]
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
    ) -> Option<[usize; 4]> {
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
            return None;
        }
        majority[4 * TILE / 2..(TILE - 4) * TILE / 2].fill(0);
        // amaze.cc:749–777. The column bound is rounded down to a pair
        // boundary before applying the Bayer phase for each row.
        let bounds = [
            first_row.max(8),
            (last_row + 1).min(rows - 8),
            (first_col & !1).max(8),
            (last_col + 1).min(cols - 8),
        ];
        for i in rb_sites(bounds, filters) {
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
        Some(bounds)
    }
}

fn rb_sites([top, bottom, left, right]: [usize; 4], filters: u32) -> impl Iterator<Item = usize> {
    (top..bottom).flat_map(move |row| {
        let first_col = left + (fc(filters, row as i64, 2) & 1);
        (first_col..right)
            .step_by(2)
            .map(move |col| row * TILE + col)
    })
}

fn tile_sites(
    [rows, cols]: [usize; 2],
    margin: usize,
    filters: u32,
) -> impl Iterator<Item = usize> {
    rb_sites(
        [
            margin,
            rows.saturating_sub(margin),
            margin,
            cols.saturating_sub(margin),
        ],
        filters,
    )
}

struct Scratch {
    tile: TilePrefix,
    cardinal: CardinalDifferences,
    green: reconstruct::GreenReconstruction,
    diagonal: DiagonalGradients,
    interpolation: DiagonalInterpolation,
}

impl Scratch {
    fn new() -> Self {
        Self {
            tile: TilePrefix::new(),
            cardinal: CardinalDifferences::new(),
            green: reconstruct::GreenReconstruction::new(),
            diagonal: DiagonalGradients::new(),
            interpolation: DiagonalInterpolation::new(),
        }
    }

    fn reset(&mut self) {
        self.tile.reset();
        self.cardinal.reset();
        self.green.reset();
        self.diagonal.reset();
        self.interpolation.reset();
    }
}

fn amaze_scratches() -> &'static [Mutex<Scratch>; crate::omp32::THREADS] {
    static SCRATCHES: OnceLock<[Mutex<Scratch>; crate::omp32::THREADS]> = OnceLock::new();
    SCRATCHES.get_or_init(|| std::array::from_fn(|_| Mutex::new(Scratch::new())))
}

fn amaze_call_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn tile_grid(width: isize, height: isize) -> (Vec<isize>, Vec<isize>) {
    let tops: Vec<_> = (-HALO..height).step_by(STEP as usize).collect();
    let lefts: Vec<_> = (-HALO..width).step_by(STEP as usize).collect();
    (tops, lefts)
}

fn process_tile(
    scratch: &mut Scratch,
    out: *mut f32,
    out_len: usize,
    input: &[f32],
    width: usize,
    [w, h]: [isize; 2],
    filters: u32,
    clip: f32,
    left: isize,
    top: isize,
) {
    let size = [
        (h + HALO - top).min(TILE as isize) as usize,
        (w + HALO - left).min(TILE as isize) as usize,
    ];
    let Scratch {
        tile,
        cardinal,
        green,
        diagonal,
        interpolation,
    } = scratch;
    tile.populate(input, [w, h], [left, top]);
    cardinal.interpolate(tile, size, filters, clip);
    cardinal.bound(tile, size, filters, clip);
    green.cardinal_weights(tile, cardinal, size, filters);
    green.interpolate(tile, cardinal, size, filters);
    diagonal.compute(tile, size, filters);
    interpolation.interpolate(tile, diagonal, size, filters, clip);
    interpolation.combine(tile, size, filters);
    reconstruct::diagonal_aliases(tile, cardinal, diagonal, interpolation, size, filters);
    green.correct(tile, cardinal, interpolation, size, filters, clip);
    reconstruct::chroma(cardinal, size, filters);
    reconstruct::output(
        out, out_len, width, [left, top], size, filters, tile, cardinal, green,
    );
}

#[derive(Clone, Copy)]
#[allow(unsafe_code)]
struct OutPtr(*mut f32);
#[allow(unsafe_code)]
unsafe impl Sync for OutPtr {}
#[allow(unsafe_code)]
unsafe impl Send for OutPtr {}

pub(crate) fn demosaic(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    clip: f32,
) {
    let [w, h] = [width as isize, height as isize];
    let (tops, lefts) = tile_grid(w, h);
    let tiles = tops.len() * lefts.len();
    let nleft = lefts.len();
    let out_len = out.len();
    let out_ptr = OutPtr(out.as_mut_ptr());
    let scratches = amaze_scratches();
    let _call = amaze_call_lock().lock().unwrap();
    crate::omp32::run_virtual_workers(|tid| {
        let range = crate::omp32::static_range(tiles, tid);
        if range.is_empty() {
            return;
        }
        let mut scratch = scratches[tid].lock().unwrap();
        scratch.reset();
        let out_ptr = out_ptr;
        for index in range {
            let top = tops[index / nleft];
            let left = lefts[index % nleft];
            process_tile(
                &mut scratch,
                out_ptr.0,
                out_len,
                input,
                width,
                [w, h],
                filters,
                clip,
                left,
                top,
            );
        }
    });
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

    fn reset(&mut self) {
        self.vertical.fill(0.0);
        self.horizontal.fill(0.0);
        self.vertical_alternative.fill(0.0);
        self.horizontal_alternative.fill(0.0);
        self.vertical_fluctuation.fill(0.0);
        self.horizontal_fluctuation.fill(0.0);
        self.squared_difference.fill(0.0);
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

    fn reset(&mut self) {
        self.plus.fill(0.0);
        self.minus.fill(0.0);
        self.weight.fill(0.0);
        self.red_blue.fill(0.0);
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

    fn reset(&mut self) {
        self.plus.fill(0.0);
        self.minus.fill(0.0);
        self.plus_squared.fill(0.0);
        self.minus_squared.fill(0.0);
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
fn full_and_dual_match_32_thread_darktable() {
    use crate::lmmse::tests::{compare, CASES, PHASES};
    use crate::{method, process, Ctx, Data, ImgFacts, Roi};

    let mut digests = include_str!("../tests/amaze-shipped-digests.txt").split_ascii_whitespace();
    let (mut captures, mut lanes) = (0, 0);
    for (case, (width, height, clip, offset, divisor)) in CASES.into_iter().enumerate() {
        // The shipped worker's top corner halo reaches coordinate 32.
        if width <= 32 || height <= 32 {
            continue;
        }
        let input: Vec<_> = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    let sample = ((17 * x + 31 * y + 7 * x * y) % 173) as i32;
                    (sample + offset) as f32 / divisor as f32
                })
            })
            .collect();
        let roi = Roi::new(0, 0, width as i64, height as i64);
        for (phase, filters) in PHASES.into_iter().enumerate() {
            for (name, selected, threshold, mask) in [
                ("amaze", method::AMAZE, 0.0, false),
                ("amaze-dual", method::AMAZE_DUAL, 0.2, false),
                ("amaze-mask", method::AMAZE_DUAL, 0.0, true),
            ] {
                let ctx = Ctx {
                    processed_maximum: [clip; 4],
                    white_balance: (selected == method::AMAZE_DUAL).then_some([2.2, 1.0, 1.6]),
                    show_dual_mask: mask,
                    ..Ctx::full(filters)
                };
                let data = Data {
                    demosaicing_method: selected,
                    dual_thrs: threshold,
                    ..Data::default()
                };
                let mut output = vec![0.0; input.len() * 4];
                if clip < 1.0 {
                    // The shipped worker accepts the direct clip value while
                    // the module clamps its processed minimum to one.
                    demosaic(&mut output, &input, width, height, filters, clip);
                    if selected == method::AMAZE_DUAL {
                        lx_op_demosaic_xtrans::blend_bayer_dual(
                            &mut output,
                            &input,
                            width,
                            height,
                            filters,
                            lx_op_demosaic_xtrans::DualOptions {
                                threshold,
                                white_balance: ctx.white_balance,
                                show_mask: mask,
                            },
                        );
                    }
                } else {
                    let result = process(
                        &data,
                        &ctx,
                        &ImgFacts::default(),
                        &roi,
                        &input,
                        &roi,
                        &mut output,
                    )
                    .unwrap();
                    assert_eq!(result.method, method::AMAZE);
                }
                compare(
                    &format!("{case}-{phase}-{name}"),
                    &output,
                    digests.next().unwrap(),
                );
                captures += 1;
                lanes += output.len();
            }
        }
    }
    assert!(digests.next().is_none());
    println!("{captures} shipped AMaZE primary, dual and mask outputs and {lanes} f32 lanes match");
}

#[test]
fn small_amaze_matches_zero_padded_32_thread_worker() {
    use crate::lmmse::tests::PHASES;
    use crate::{method, process, Ctx, Data, ImgFacts, Roi};

    let dimensions = (16..=32)
        .flat_map(|w| (16..=32).map(move |h| (w, h)))
        .chain((16..=32).flat_map(|n| [(n, 151), (151, n)]));
    let data = Data { demosaicing_method: method::AMAZE, ..Data::default() };
    let fnv = |hash: u64, word: u64| (hash ^ word).wrapping_mul(0x100000001b3);
    let basis = 0xcbf29ce484222325;
    let mut combined = basis;
    let (mut cases, mut lanes) = (0, 0);
    for (w, h) in dimensions {
        let mut input: Vec<_> = (0..h).flat_map(|y| {
            (0..w).map(move |x| ((17 * x + 31 * y + 7 * x * y) % 173 - 42) as f32 / 128.0)
        }).collect();
        let count = input.len();
        // The caller may provide a larger backing slice. It cannot change the halo.
        input.resize(count.max((32 * w + 33) as usize), 0.75);
        let roi = Roi::new(0, 0, w, h);
        for filters in PHASES {
            let mut output = vec![0.0; count * 4];
            let result = process(&data, &Ctx::full(filters), &ImgFacts::default(),
                                 &roi, &input, &roi, &mut output).unwrap();
            assert_eq!(result.method, method::AMAZE);
            let digest = output.iter().fold(basis, |hash, value| fnv(hash, value.to_bits().into()));
            combined = fnv(combined, digest);
            cases += 1;
            lanes += output.len();
        }
    }
    // Fold the per-case RGBX digests from cref/amaze_small.py with FNV.
    assert_eq!(combined, 0xc8a7069736058022);
    println!("{cases} zero-padded shipped AMaZE outputs and {lanes} f32 lanes match");
}

#[test]
fn tile_prefix_matches_single_worker_darktable() {
    let cases = [
        ([33, 35], 0xb27789814e08fb52),
        ([289, 257], 0xcf02110ba7b2f5f4),
        ([131, 135], 0x75c723aed81dfa31),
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
        if case == 2 {
            let mut rgb = vec![0.0; input.len() * 4];
            demosaic(
                &mut rgb,
                &input,
                width as usize,
                height as usize,
                0x94949494,
                1.0,
            );
            crate::lmmse::tests::compare("amaze-overlapping-halo", &rgb, "70f1cc6da6dbf20b");
        }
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
    let full_nyquist = [
        0x6ad63273e1520e16,
        0x5a905196a9094939,
        0x10a09dfc2e7978b7,
        0x2bde2ec5ce697cc1,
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
        let weights = read_oracle(&format!("amaze-cardinal-weights-{case}.f32"));
        let refined = read_oracle(&format!("amaze-refined-green-{case}.f32"));
        let final_scratch = read_oracle(&format!("amaze-final-scratch-{case}.f32"));
        let rgb = read_oracle(&format!("amaze-rgb-{case}.f32"));
        let mut halo_words = halo.as_deref().unwrap_or_default().chunks_exact(4);
        let mut nyquist_digest = 0xcbf29ce484222325u64;
        let mut nyquist_lanes = 0;
        let mut majority_lanes = 0;
        let mut majority_digest = 0xcbf29ce484222325u64;
        let mut green = reconstruct::GreenReconstruction::new();
        let mut hashes = [0xcbf29ce484222325u64; 5];
        let mut offsets = [0; 5];
        let mut tile = TilePrefix::new();
        let mut cardinal = CardinalDifferences::new();
        let mut diagonal = DiagonalGradients::new();
        let mut interpolation = DiagonalInterpolation::new();
        let tile_columns = (-HALO..width).step_by(STEP as usize).count();
        for (y, top) in (-HALO..height).step_by(STEP as usize).enumerate() {
            for (x, left) in (-HALO..width).step_by(STEP as usize).enumerate() {
                let rows = (height + HALO - top).min(TILE as isize) as usize;
                let cols = (width + HALO - left).min(TILE as isize) as usize;
                let check_sample = |name: &str,
                                    bytes: &[u8],
                                    tile_lanes,
                                    plane,
                                    i: usize,
                                    actual: f32| {
                    let offset = 4 * ((y * tile_columns + x) * tile_lanes + plane + i);
                    let expected =
                        u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
                    assert_eq!(actual.to_bits(), expected,
                        "{name} case {case}, tile ({left}, {top}), plane word offset {plane}, sample {i}");
                };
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
                if halo.is_some() {
                    // Check the inherited samples that the bounding pass reads.
                    for (plane, values) in [
                        &cardinal.vertical,
                        &cardinal.horizontal,
                        &cardinal.vertical_alternative,
                        &cardinal.horizontal_alternative,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let mut compare = |row: usize, cols: std::ops::Range<usize>| {
                            for col in cols {
                                let expected = u32::from_le_bytes(
                                    halo_words.next().unwrap().try_into().unwrap(),
                                );
                                assert_eq!(values[row * TILE + col].to_bits(), expected,
                                    "Cardinal halo case {case}, tile ({left}, {top}), plane {plane}, ({col}, {row})");
                            }
                        };
                        if plane % 2 == 0 {
                            for row in [2, 3, rows - 4, rows - 3] {
                                compare(row, 4..cols - 4);
                            }
                        } else {
                            for row in 4..rows - 4 {
                                compare(row, 2..4);
                                compare(row, cols - 4..cols - 2);
                            }
                        }
                    }
                }
                {
                    cardinal.bound(&tile, [rows, cols], filters, clip);
                    check(2, 4, 1, &[&cardinal.vertical, &cardinal.horizontal]);
                    green.cardinal_weights(&tile, &cardinal, [rows, cols], filters);
                    if let Some(bytes) = &weights {
                        for i in tile_sites([rows, cols], 6, filters) {
                            check_sample(
                                "Cardinal weight",
                                bytes,
                                HALF_TILE,
                                0,
                                i / 2,
                                green.weight[i / 2],
                            );
                        }
                    }
                    let detected =
                        green.interpolate(&mut tile, &mut cardinal, [rows, cols], filters);
                    if let Some(bytes) = &refined {
                        for i in tile_sites([rows, cols], 8, filters) {
                            check_sample("Refined green", bytes, 2 * SAMPLES, 0, i, tile.green[i]);
                            check_sample(
                                "Refined green difference",
                                bytes,
                                2 * SAMPLES,
                                SAMPLES,
                                i / 2,
                                cardinal.vertical_alternative[i / 2],
                            );
                        }
                    }
                    for row in 6..rows - 6 {
                        let start = 6 + (fc(filters, row as i64, 2) & 1);
                        for col in (start..cols - 6).step_by(2) {
                            let i = (row * TILE + col) / 2;
                            let bits = green.scores[i].to_bits();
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
                    if detected.is_some() {
                        for group in
                            green.majority[4 * TILE / 2..(TILE - 4) * TILE / 2].chunks_exact(4)
                        {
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
                reconstruct::diagonal_aliases(
                    &mut tile,
                    &mut cardinal,
                    &diagonal,
                    &interpolation,
                    [rows, cols],
                    filters,
                );
                green.correct(
                    &mut tile,
                    &mut cardinal,
                    &interpolation,
                    [rows, cols],
                    filters,
                    clip,
                );
                reconstruct::chroma(&mut cardinal, [rows, cols], filters);
                if let Some(bytes) = &final_scratch {
                    for i in tile_sites([rows, cols], 14, filters) {
                        check_sample("Final green", bytes, 2 * SAMPLES, 0, i, tile.green[i]);
                        for plane in [0, HALF_TILE] {
                            check_sample(
                                "Final chroma",
                                bytes,
                                2 * SAMPLES,
                                SAMPLES,
                                plane + i / 2,
                                cardinal.vertical_alternative[plane + i / 2],
                            );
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
            assert_eq!(
                hashes[stage], digests[stage],
                "{} case {case}",
                names[stage]
            );
            total_lanes[stage] += offsets[stage];
        }
        assert!(halo_words.next().is_none());
        if let (Some(scores), Some(flags)) = (scores, flags) {
            assert_eq!(nyquist_lanes * 4, scores.len());
            assert_eq!(nyquist_lanes, flags.len());
        }
        assert_eq!(
            nyquist_digest, full_nyquist[case],
            "Nyquist scores case {case}"
        );
        if let Some(bytes) = oracle_majority {
            assert_eq!(majority_lanes, bytes.len());
        }
        assert_eq!(
            majority_digest, full_majority[case],
            "Nyquist majority case {case}"
        );
        total_nyquist += nyquist_lanes;
        total_majority += majority_lanes;
        if let Some(bytes) = rgb {
            let mut actual = vec![0.0; input.len() * 4];
            demosaic(
                &mut actual,
                &input,
                width as usize,
                height as usize,
                filters,
                clip,
            );
            for (i, (actual, expected)) in actual.iter().zip(bytes.chunks_exact(4)).enumerate() {
                assert_eq!(
                    actual.to_bits(),
                    u32::from_le_bytes(expected.try_into().unwrap()),
                    "RGB case {case}, pixel ({}, {}), channel {}",
                    i / 4 % width as usize,
                    i / 4 / width as usize,
                    i % 4
                );
            }
        }
    }
    for (stage, lanes) in names.into_iter().zip(total_lanes) {
        println!("{lanes} AMaZE {stage} lanes match");
    }
    println!("{total_nyquist} AMaZE Nyquist scores match");
    println!("{total_majority} AMaZE Nyquist majority flags match");
}
