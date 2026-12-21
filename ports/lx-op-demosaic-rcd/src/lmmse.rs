// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable lmmse.c, Copyright (C) 2021-2026 darktable developers.

//! Darktable 5.6.2 LMMSE (iop/demosaicing/lmmse.c).
//!
//! The six planes persist between tiles in the shipped single-worker order.
//! Plane 5 holds the gamma-encoded mosaic. Planes 0 through 4 are reused for RGB and
//! median corrections after directional estimation.
//! Loop tails follow the shipped GCC worker's scalar and packed arithmetic.

use crate::{fc, ppg::demosaic_ppg};
use std::sync::OnceLock;

const STRIDE: usize = 136;
const PLANE: usize = STRIDE * STRIDE;
const BORDER: usize = 4;
const OVERLAP: usize = 8;
const INTERIOR: usize = STRIDE - 2 * BORDER;
const STEP: usize = INTERIOR - 2 * OVERLAP;

struct Gamma {
    forward: Vec<f32>,
    inverse: Vec<f32>,
}

fn gamma_tables() -> &'static Gamma {
    static TABLES: OnceLock<Gamma> = OnceLock::new();
    TABLES.get_or_init(|| {
        let (forward, inverse) = (0..65536)
            .map(|i| {
                let x = f64::from(i) * (1.0 / 65535.0);
                let forward = if i <= 122 {
                    x * 17.0
                } else {
                    1.044445 * (x.ln() * (1.0 / 2.4)).exp() - 0.044445
                };
                let inverse = if i <= 2080 {
                    x * (1.0 / 17.0)
                } else {
                    (((x + 0.044445) * (1.0 / 1.044445)).ln() * 2.4).exp()
                };
                (forward as f32, inverse as f32)
            })
            .unzip();
        Gamma { forward, inverse }
    })
}

/// Forward and inverse LMMSE gamma tables, shared with the device implementation.
pub fn lmmse_gamma_tables() -> [&'static [f32]; 2] {
    let tables = gamma_tables();
    [&tables.forward, &tables.inverse]
}

#[inline]
fn gamma(value: f32, table: &[f32]) -> f32 {
    let index = value * 65535.0;
    if index < 0.0 {
        return 0.0;
    }
    if index > 65534.99 {
        return 1.0;
    }
    let i = index as usize;
    table[i] + (table[i + 1] - table[i]) * (index - i as f32)
}

#[inline]
fn low_pass(data: &[f32], i: usize, stride: usize) -> f32 {
    // Constants and association from the shipped optimized worker.
    let center = data[i] * 0.204_163_7;
    let near = (data[i - stride] + data[i + stride]) * 0.180_173_83;
    let second = (data[i - 2 * stride] + data[i + 2 * stride]) * 0.123_831_55;
    let third = (data[i - 3 * stride] + data[i + 3 * stride]) * 0.066_282_25;
    let far = (data[i - 4 * stride] + data[i + 4 * stride]) * 0.027_630_553;
    (third + far) + ((near + second) + center)
}

#[inline]
fn estimate(diff: &[f32], low: &[f32], i: usize, stride: usize) -> (f32, f32) {
    let first = i - 4 * stride;
    let p: [f32; 9] = std::array::from_fn(|j| low[first + j * stride]);
    let mean =
        ((p[8] + (p[4] + p[5])) + ((p[6] + (p[0] + p[1])) + (p[7] + (p[2] + p[3])))) * (1.0 / 9.0);
    let variance = |v: [f32; 9]| {
        let s = v.map(|x| x * x);
        ((s[7] + (s[0] + s[1])) + 1e-7) + ((s[6] + (s[2] + s[3])) + (s[8] + (s[4] + s[5])))
    };
    let signal = variance(p.map(|x| x - mean));
    let noise = variance(std::array::from_fn(|j| p[j] - diff[first + j * stride]));
    let denominator = signal + noise;
    (
        (signal * diff[i] + noise * low[i]) / denominator,
        (signal * noise) / denominator,
    )
}

#[inline]
fn median9(p: [f32; 9]) -> f32 {
    // math.h's MIN and MAX use ordered comparisons. In particular they pick
    // the second operand for an unordered comparison or equal values.
    fn min(a: f32, b: f32) -> f32 {
        if a < b {
            a
        } else {
            b
        }
    }
    fn max(a: f32, b: f32) -> f32 {
        if a > b {
            a
        } else {
            b
        }
    }
    median_network(p, min, max)
}

#[inline]
pub(crate) fn median_network<T: Copy>(
    p: [T; 9],
    min: impl Fn(T, T) -> T,
    max: impl Fn(T, T) -> T,
) -> T {
    let sort3 = |a, b, c| {
        let lo = min(b, c);
        let hi = max(b, c);
        let mid = max(a, lo);
        (min(a, lo), min(mid, hi), max(mid, hi))
    };
    let (min0, mid0, max0) = sort3(p[0], p[1], p[2]);
    let (min1, mid1, max1) = sort3(p[3], p[4], p[5]);
    let (min2, mid2, max2) = sort3(p[6], p[7], p[8]);
    let lo = max(max(min0, min1), min2);
    let mid = min(max(mid0, min(mid1, mid2)), max(mid1, mid2));
    let hi = min(max0, min(max1, max2));
    min(max(mid, hi), max(lo, min(mid, hi)))
}

#[inline]
fn color(filters: u32, row: usize, col: usize) -> usize {
    fc(filters, row as i64, col as i64)
}

fn directional(planes: &mut [Vec<f32>; 6], rows: usize, cols: usize, filters: u32, packed_input: bool) {
    let [horizontal, vertical, low_h, low_v, interp, cfa] = planes;
    // GCC counts the distance to the final column before using its
    // four-site loop. Two remaining sites go through the scalar loop.
    // Tile width fixes this lowering for every row.
    let mut lowering = [(false, false, false); STRIDE];
    for (col, flags) in lowering.iter_mut().enumerate().take(cols - 2).skip(2) {
        let start = 2 + (col & 1);
        let span = cols - 2 - start;
        let count = span.div_ceil(2);
        let lane = (col - start) / 2;
        let wide = (span - 1) / 8 * 4;
        let packed = lane < wide;
        let pair = !packed && count - wide >= 3 && lane < count / 2 * 2;
        *flags = (packed, pair, lane < wide + 2);
    }
    for row in 2..rows - 2 {
        let green_sites = [color(filters, row, 0) == 1, color(filters, row, 1) == 1];
        let base = row * STRIDE;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let start = if packed_input {
            crate::simd::lmmse_difference_row(
                cfa, [horizontal, vertical], base + 2, base + cols - 2, STRIDE, green_sites[0],
            ) - base
        } else { 2 };
        #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
        let start = { let _ = packed_input; 2 };
        for (col, &(packed, pair, first_pair)) in lowering.iter().enumerate().take(cols - 2).skip(start)
        {
            let i = row * STRIDE + col;
            let center = cfa[i];
            let green = green_sites[col & 1];
            let [ul, ur, dl, dr] = [
                cfa[i - STRIDE - 1],
                cfa[i - STRIDE + 1],
                cfa[i + STRIDE - 1],
                cfa[i + STRIDE + 1],
            ];
            let corners = if pair {
                (ul + dl) + (ur + dr)
            } else {
                (ul + ur) + (dl + dr)
            };
            let diagonal = corners * 0.0625 + center * 0.25;
            let difference = |step: usize| {
                let near: f32 = cfa[i - step];
                let far: f32 = cfa[i + step];
                let outer = (cfa[i - 2 * step] + cfa[i + 2 * step]) * 0.25;
                let inner = if step == STRIDE && (packed || (pair && !green)) {
                    ((near + far) + center) * 0.5
                } else if step == 1 && (packed || (pair && (first_pair || !green))) {
                    ((center + far) + near) * 0.5
                } else {
                    ((near + center) + far) * 0.5
                };
                if green {
                    (outer - inner).clamp(-1.0, 0.0) + center
                } else {
                    let value = inner - outer;
                    let limited = if center > 1.75 * (value * 0.5 + diagonal) {
                        value.min(near).max(value.max(near).min(far))
                    } else {
                        value.clamp(0.0, 1.0)
                    };
                    limited - center
                }
            };
            horizontal[i] = difference(1);
            vertical[i] = difference(STRIDE);
        }
    }

    for row in 4..rows - 4 {
        let start = row * STRIDE + 4;
        let end = row * STRIDE + cols - 4;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let start = crate::simd::lmmse_low_pass_row(
            [horizontal, vertical],
            [low_h, low_v],
            start,
            end,
            STRIDE,
        );
        for i in start..end {
            low_h[i] = low_pass(horizontal, i, 1);
            low_v[i] = low_pass(vertical, i, STRIDE);
        }
    }
    for row in 4..rows - 4 {
        let start = row * STRIDE + 4 + (color(filters, row, 4) & 1);
        let end = row * STRIDE + cols - 4;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let start = crate::simd::lmmse_estimate_row(
            [horizontal, vertical, low_h, low_v],
            interp,
            start,
            end,
            STRIDE,
        );
        for i in (start..end).step_by(2) {
            let (xh, vh) = estimate(horizontal, low_h, i, 1);
            let (xv, vv) = estimate(vertical, low_v, i, STRIDE);
            interp[i] = (xh * vv + vh * xv) / (vh + vv);
        }
    }
}

fn reconstruct(
    planes: &mut [Vec<f32>; 6],
    rows: usize,
    cols: usize,
    origin: [usize; 2],
    size: [usize; 2],
    filters: u32,
) {
    for row in 0..rows {
        for col in 0..cols {
            let i = row * STRIDE + col;
            let c = color(filters, row, col);
            let source_row = origin[0] + row;
            let source_col = origin[1] + col;
            let inside = (BORDER..size[0] + BORDER).contains(&source_row)
                && (BORDER..size[1] + BORDER).contains(&source_col);
            planes[c][i] = if inside { planes[5][i] } else { 0.0 };
            if c != 1 {
                planes[1][i] = if inside {
                    planes[c][i] + planes[4][i]
                } else {
                    0.0
                };
            }
        }
    }
    for row in 1..rows - 1 {
        let start = 1 + (color(filters, row, 2) & 1);
        let span = cols - start - 1;
        let count = span.div_ceil(2);
        let wide = (span - 1) / 8 * 4;
        for (lane, col) in (start..cols - 1).step_by(2).enumerate() {
            let i = row * STRIDE + col;
            let c = color(filters, row, col + 1);
            for (channel, step) in [(c, 1), (2 - c, STRIDE)] {
                let a = i - step;
                let b = i + step;
                let delta =
                    if step == STRIDE || lane < wide || (count % 2 == 1 && lane == count - 1) {
                        (planes[channel][a] + planes[channel][b]) - (planes[1][a] + planes[1][b])
                    } else {
                        (planes[channel][a] - planes[1][a]) + (planes[channel][b] - planes[1][b])
                    };
                planes[channel][i] = planes[1][i] + 0.5 * delta;
            }
        }
    }
    for row in 1..rows - 1 {
        let start = 1 + (color(filters, row, 1) & 1);
        let span = cols - start - 1;
        let count = span.div_ceil(2);
        for (lane, col) in (start..cols - 1).step_by(2).enumerate() {
            let i = row * STRIDE + col;
            let c = 2 - color(filters, row, col);
            let [u, l, r, d] = [i - STRIDE, i - 1, i + 1, i + STRIDE];
            let p = &planes[c];
            let g = &planes[1];
            let wide = (span - 1) / 8 * 4;
            let delta = if lane < wide {
                (((p[u] + p[l]) - g[u]) - g[r]) + (((p[r] + p[d]) - g[l]) - g[d])
            } else if count % 2 == 1 && lane == count - 1 {
                (((p[u] + p[r]) + p[d]) - ((g[r] + g[d]) + (g[u] + g[l]))) + p[l]
            } else if lane >= wide + 2 {
                (((p[u] + p[r]) - g[r]) - g[d]) + (p[l] + ((p[d] - g[l]) - g[u]))
            } else {
                (((p[u] + p[r]) - g[u]) + p[d]) + (((p[l] - g[l]) - g[r]) - g[d])
            };
            planes[c][i] = g[i] + 0.25 * delta;
        }
    }
}

fn median_pass(
    planes: &mut [Vec<f32>; 6],
    rows: usize,
    cols: usize,
    bounds: [usize; 4],
    filters: u32,
) {
    let [red, green, blue, red_median, blue_median, _] = planes;
    // Adjacent 3-by-3 windows share six color differences. Cache the
    // subtractions for three rows and keep the shipped median operand order.
    let mut line_a = [0.0; STRIDE];
    let mut line_b = [0.0; STRIDE];
    let mut line_c = [0.0; STRIDE];
    let mut lines = [&mut line_a, &mut line_b, &mut line_c];
    for (color, medians) in [(red, red_median), (blue, blue_median)] {
        let difference_row = |row, dest: &mut [f32]| {
            let offset = row * STRIDE;
            for ((value, color), green) in dest[..cols]
                .iter_mut()
                .zip(&color[offset..offset + cols])
                .zip(&green[offset..offset + cols])
            {
                *value = color - green;
            }
        };
        difference_row(0, lines[0]);
        difference_row(1, lines[1]);
        for row in 1..rows - 1 {
            difference_row(row + 1, lines[2]);
            let dest = &mut medians[row * STRIDE..row * STRIDE + cols];
            let [top, center, bottom] = &lines;
            #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
            let start = 1;
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            let start = crate::simd::lmmse_median_row([&top[..], &center[..], &bottom[..]], dest);
            for col in start..cols - 1 {
                dest[col] = median9([
                    top[col - 1],
                    top[col],
                    top[col + 1],
                    center[col - 1],
                    center[col],
                    center[col + 1],
                    bottom[col - 1],
                    bottom[col],
                    bottom[col + 1],
                ]);
            }
            lines.rotate_left(1);
        }
    }
    let [top, bottom, left, right] = bounds;
    for row in top..bottom - 1 {
        for col in left..right {
            let i = row * STRIDE + col;
            let c = color(filters, row, col);
            if c == 1 {
                planes[0][i] = planes[1][i] + planes[3][i];
                planes[2][i] = planes[1][i] + planes[4][i];
            } else {
                let opposite = 2 - c;
                planes[opposite][i] = planes[1][i] + planes[3 + opposite / 2][i];
                planes[1][i] =
                    0.5 * ((planes[0][i] + planes[2][i]) - (planes[3][i] + planes[4][i]));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RefineLowering {
    FourAdjacentSites,
    TwoAdjacentSites,
    FirstGreenPair,
    ScalarSite,
}

#[derive(Clone, Copy)]
pub(crate) enum RefinePass {
    Green,
    ChromaAtGreen,
    Opposite,
}

#[inline]
pub(crate) fn refine_reciprocal(value: f32) -> f32 {
    crate::rcp_table::newton(value, crate::rcp_table::rcpss_pos(value))
}

#[inline]
fn correction(
    planes: &[Vec<f32>; 6],
    i: usize,
    center_channel: usize,
    across: usize,
    c: usize,
    lowering: RefineLowering,
    reciprocal: impl Fn(f32) -> f32,
) -> f32 {
    use RefineLowering::*;

    let green_site_wide = center_channel == 1 && lowering == FourAdjacentSites;
    let center = &planes[center_channel];
    let across = &planes[across];
    let d_h = (across[i + 1] - across[i - 1]).abs();
    let d_v = (across[i + STRIDE] - across[i - STRIDE]).abs();
    // The weights use rcpps and a Newton step even for the scalar-site tail,
    // where GCC packs directions instead of adjacent sites. Only the scalar
    // site's final division uses divss.
    let weight = |j: usize, d: f32| {
        let near = (center[j] - center[i]).abs();
        reciprocal(if green_site_wide {
            near + (d + 1.0)
        } else {
            (near + d) + 1.0
        })
    };
    let left = if lowering == FirstGreenPair {
        reciprocal(((center[i - 2] - center[i]).abs() + 1.0) + d_h)
    } else {
        weight(i - 2, d_h)
    };
    let right = weight(i + 2, d_h);
    let up = weight(i - 2 * STRIDE, d_v);
    let down = weight(i + 2 * STRIDE, d_v);
    let delta = |j| planes[1][j] - planes[c][j];
    let l = delta(i - 1) * left;
    let r = delta(i + 1) * right;
    let u = delta(i - STRIDE) * up;
    let d = delta(i + STRIDE) * down;
    if green_site_wide {
        ((l + u) + (r + d)) * reciprocal((left + up) + (right + down))
    } else if lowering == FirstGreenPair {
        ((l + d) + (r + u)) * reciprocal((left + down) + (right + up))
    } else if lowering != ScalarSite {
        ((l + r) + (u + d)) * reciprocal((left + right) + (up + down))
    } else {
        ((l + d) + (r + u)) / ((left + down) + (right + up))
    }
}

fn refine_lowering(lane: usize, span: usize, update_green: bool) -> RefineLowering {
    use RefineLowering::*;

    let wide = (span - 1) / 8 * 4;
    if lane < wide {
        FourAdjacentSites
    } else if lane >= span.div_ceil(2) / 2 * 2 {
        ScalarSite
    } else if update_green && lane < wide + 2 {
        FirstGreenPair
    } else {
        TwoAdjacentSites
    }
}

fn refine(
    planes: &mut [Vec<f32>; 6],
    bounds: [usize; 4],
    filters: u32,
    reciprocal: impl Fn(f32) -> f32 + Copy,
    kernel: Option<crate::simd::Kernel>,
) {
    let [top, bottom, left, right] = bounds;
    for row in top + 2..bottom - 2 {
        let start = left + 2 + (color(filters, row, 2) & 1);
        let count = right - 2 - start;
        let c = color(filters, row, start);
        let done = kernel.map_or(0, |k| {
            k.lmmse_refine_row(planes, row * STRIDE + start, count, STRIDE, c, RefinePass::Green)
        });
        for (lane, col) in (start..right - 2).step_by(2).enumerate().skip(done) {
            let i = row * STRIDE + col;
            let lowering = refine_lowering(lane, count, true);
            planes[1][i] = planes[c][i] + correction(planes, i, c, 1, c, lowering, reciprocal);
        }
    }
    for row in top + 2..bottom - 2 {
        let start = left + 2 + (color(filters, row, 3) & 1);
        let count = right - 2 - start;
        let c = color(filters, row, start + 1);
        let done = kernel.map_or(0, |k| {
            k.lmmse_refine_row(planes, row * STRIDE + start, count, STRIDE, c, RefinePass::ChromaAtGreen)
        });
        for (lane, col) in (start..right - 2).step_by(2).enumerate().skip(done) {
            let i = row * STRIDE + col;
            for c in [c, 2 - c] {
                let lowering = refine_lowering(lane, count, false);
                planes[c][i] = planes[1][i] - correction(planes, i, 1, c, c, lowering, reciprocal);
            }
        }
    }
    for row in top + 2..bottom - 2 {
        let start = left + 2 + (color(filters, row, 2) & 1);
        let count = right - 2 - start;
        let c = color(filters, row, start);
        let done = kernel.map_or(0, |k| {
            k.lmmse_refine_row(planes, row * STRIDE + start, count, STRIDE, c, RefinePass::Opposite)
        });
        for (lane, col) in (start..right - 2).step_by(2).enumerate().skip(done) {
            let i = row * STRIDE + col;
            let lowering = refine_lowering(lane, count, false);
            planes[2 - c][i] =
                planes[1][i] - correction(planes, i, c, 1, 2 - c, lowering, reciprocal);
        }
    }
}

pub(crate) fn demosaic(
    output: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    mode: i32,
    scaler: f32,
) {
    demosaic_ppg(output, input, width, height, filters, 0.0, BORDER as i32);
    if width < 2 * BORDER || height < 2 * BORDER {
        return;
    }

    let tables = gamma_tables();
    let revscaler = 1.0 / scaler;
    let packed_input = revscaler.is_normal() && !input[..width * height].iter().any(|value| value.is_nan());
    let tile_rows = 1 + height.saturating_sub(2 * OVERLAP + 1) / STEP;
    let tile_cols = 1 + width.saturating_sub(2 * OVERLAP + 1) / STEP;
    let medians = if mode < 2 { mode } else { 3 };
    let refinements = (mode - 2).max(0);
    let kernel = (refinements > 0)
        .then(crate::simd::Kernel::detect)
        .flatten();
    let mut planes = std::array::from_fn(|_| vec![0.0; PLANE]);

    for tile_row in 0..tile_rows {
        for tile_col in 0..tile_cols {
            let row_start = tile_row * STEP;
            let col_start = tile_col * STEP;
            let rows = (height - row_start).min(INTERIOR) + 2 * BORDER;
            let cols = (width - col_start).min(INTERIOR) + 2 * BORDER;

            for row in BORDER..rows - BORDER {
                let source = (row_start + row - BORDER) * width + col_start;
                let dest = row * STRIDE + BORDER;
                for col in 0..cols - 2 * BORDER {
                    planes[5][dest + col] = gamma(revscaler * input[source + col], &tables.forward);
                }
            }
            directional(&mut planes, rows, cols, filters, packed_input);
            reconstruct(
                &mut planes,
                rows,
                cols,
                [row_start, col_start],
                [height, width],
                filters,
            );

            let first_row = tile_row == 0;
            let last_row = tile_row + 1 == tile_rows;
            let first_col = tile_col == 0;
            let last_col = tile_col + 1 == tile_cols;
            let bounds = [
                if first_row { 6 } else { 0 },
                rows - if last_row { 6 } else { 0 },
                if first_col { 6 } else { 0 },
                cols - if last_col { 6 } else { 0 },
            ];
            for _ in 0..medians {
                median_pass(&mut planes, rows, cols, bounds, filters);
            }
            for row in BORDER..rows - BORDER {
                for col in BORDER..cols - BORDER {
                    let i = row * STRIDE + col;
                    planes[color(filters, row, col)][i] = planes[5][i];
                }
            }
            for _ in 0..refinements {
                if let Some(kernel) = kernel {
                    refine(&mut planes, bounds, filters, |value| kernel.reciprocal(value), Some(kernel));
                } else {
                    refine(&mut planes, bounds, filters, refine_reciprocal, None);
                }
            }
            let trim = |edge| if edge { BORDER } else { OVERLAP };
            for row in BORDER + trim(first_row)..rows - BORDER - trim(last_row) {
                for col in BORDER + trim(first_col)..cols - BORDER - trim(last_col) {
                    let i = row * STRIDE + col;
                    let j = 4 * ((row_start + row - BORDER) * width + col_start + col - BORDER);
                    for c in 0..3 {
                        output[j + c] = (scaler * gamma(planes[c][i], &tables.inverse)).max(0.0);
                    }
                    output[j + 3] = 0.0;
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{method, process, Ctx, Data, ImgFacts, Roi};

    // Grouped by input case, then CFA phase, then refinement 0 through 4.
    const DIGESTS: &str = include_str!("../tests/lmmse-shipped-digests.txt");
    pub(crate) const CASES: [(usize, usize, f32, i32, i32); 13] = [
        (33, 35, 1.0, -42, 128),
        (119, 95, 0.75, -42, 128),
        (289, 257, 1.25, -42, 128),
        (289, 257, 1.0, 0, 256),
        (16, 17, 1.0, -42, 128),
        (128, 130, 1.25, 0, 256),
        (34, 42, 1.0, -42, 128),
        (35, 42, 1.0, -42, 128),
        (36, 42, 1.0, -42, 128),
        (37, 42, 1.0, -42, 128),
        (38, 42, 1.0, -42, 128),
        (39, 42, 1.0, -42, 128),
        (40, 42, 1.0, -42, 128),
    ];
    pub(crate) const PHASES: [u32; 4] = [0x94949494, 0x61616161, 0x49494949, 0x16161616];

    pub(crate) fn compare(name: &str, values: &[f32], digest: &str) {
        if let Some(root) = std::env::var_os("LX_BAYER_ORACLE_BITS") {
            let path = std::path::Path::new(&root)
                .join("advanced")
                .join(format!("{name}.f32"));
            let bytes =
                std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            assert_eq!(bytes.len(), values.len() * 4, "{name}");
            for (lane, (actual, expected)) in values.iter().zip(bytes.chunks_exact(4)).enumerate() {
                assert_eq!(
                    actual.to_bits(),
                    u32::from_le_bytes(expected.try_into().unwrap()),
                    "{name}, lane {lane}"
                );
            }
        }
        let hash = values.iter().fold(0xcbf29ce484222325u64, |hash, value| {
            (hash ^ u64::from(value.to_bits())).wrapping_mul(0x100000001b3)
        });
        assert_eq!(hash, u64::from_str_radix(digest, 16).unwrap(), "{name}");
    }

    #[test]
    fn gamma_tables_match_shipped_darktable() {
        let tables = gamma_tables();
        compare("lmmse-gamma-forward", &tables.forward, "3a8be1466a99e804");
        compare("lmmse-gamma-inverse", &tables.inverse, "10dd5434812218b5");
        println!("131072 shipped gamma values match");
    }

    #[test]
    fn all_refinements_match_single_worker_darktable() {
        let mut digests = DIGESTS.split_ascii_whitespace();
        let mut lanes = 0;
        for (case, (width, height, scaler, offset, divisor)) in CASES.into_iter().enumerate() {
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
                for mode in 0..5 {
                    let mut output = vec![0.0; width * height * 4];
                    if scaler < 1.0 {
                        // The worker accepts this direct input, while the module
                        // clamps its processed maximum to a minimum of one.
                        demosaic(&mut output, &input, width, height, filters, mode, scaler);
                    } else {
                        let ctx = Ctx {
                            processed_maximum: [scaler; 4],
                            ..Ctx::full(filters)
                        };
                        let data = Data {
                            demosaicing_method: method::LMMSE,
                            lmmse_refine: mode,
                            ..Data::default()
                        };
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
                        assert_eq!(result.method, method::LMMSE);
                    }
                    compare(
                        &format!("{case}-{phase}-lmmse-{mode}"),
                        &output,
                        digests.next().unwrap(),
                    );
                    lanes += output.len();
                }
            }
        }
        assert!(digests.next().is_none());
        println!(
            "{} shipped outputs and {lanes} f32 lanes match",
            CASES.len() * PHASES.len() * 5
        );
    }
}
