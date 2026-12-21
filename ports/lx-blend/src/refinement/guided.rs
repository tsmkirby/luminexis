// SPDX-License-Identifier: GPL-3.0-or-later
//! Tiled three-channel guided filter from darktable's common/guided_filter.c.

use crate::{BlendError, MaskPlane};
use lx_par::par_bands_mut;

/// Filter a prepared plane using a guide at the same registration. The guide
/// has at least three interleaved lanes, of which only RGB or Lab are used.
pub fn guided_feather(
    mask: MaskPlane<'_>,
    guide: &[f32],
    channels: usize,
    window_radius: usize,
    guide_weight: f32,
    sqrt_epsilon: f32,
) -> Result<Vec<f32>, BlendError> {
    let roi = mask.roi();
    let (width, height) = (roi.width, roi.height);
    if channels < 3 || mask.weights().len().checked_mul(channels) != Some(guide.len()) {
        return Err(BlendError::BufferSize);
    }
    if window_radius == 0 || window_radius > i32::MAX as usize / 3 {
        return Err(BlendError::IncompatibleRoi);
    }
    let mut output = vec![0.0; mask.weights().len()];
    if output.is_empty() {
        return Ok(output);
    }
    let overlap = (3 * window_radius).next_multiple_of(16);
    let tile = overlap.max(512);
    let epsilon = sqrt_epsilon * sqrt_epsilon;
    for top in (0..height).step_by(tile) {
        for left in (0..width).step_by(tile) {
            let right = (left + tile).min(width);
            let bottom = (top + tile).min(height);
            let source_left = left.saturating_sub(overlap);
            let source_top = top.saturating_sub(overlap);
            let source_right = (right + overlap).min(width);
            let source_bottom = (bottom + overlap).min(height);
            let w = source_right - source_left;
            let h = source_bottom - source_top;
            let mut mean = vec![[0.0; 4]; w * h];
            let mut moment = vec![[0.0; 9]; w * h];
            for row in 0..h {
                let start = (source_top + row) * width + source_left;
                for column in 0..w {
                    let src = start + column;
                    let dst = row * w + column;
                    let p = mask.weights()[src];
                    let r = guide[src * channels] * guide_weight;
                    let g = guide[src * channels + 1] * guide_weight;
                    let b = guide[src * channels + 2] * guide_weight;
                    mean[dst] = [p, r, g, b];
                    moment[dst] = [
                        r * p,
                        g * p,
                        b * p,
                        r * r,
                        r * g,
                        r * b,
                        g * g,
                        g * b,
                        b * b,
                    ];
                }
            }
            box_mean(&mut mean, w, h, window_radius);
            box_mean(&mut moment, w, h, window_radius);
            par_bands_mut(&mut mean, 1, 4096, |start, band| {
                for (value, &moment) in band.iter_mut().zip(&moment[start..]) {
                    *value = solve(*value, moment, epsilon);
                }
            });
            drop(moment);
            box_mean(&mut mean, w, h, window_radius);
            let packed_end = left + ((right - left) & !1);
            for y in top..bottom {
                for x in left..right {
                    let i = y * width + x;
                    let [ar, ag, ab, bias] = mean[(y - source_top) * w + x - source_left];
                    let pixel = &guide[i * channels..];
                    let (r, g, b) = (ar * pixel[0], ag * pixel[1], ab * pixel[2]);
                    // Both packed bodies pair green and blue first. A final
                    // single pixel uses the scalar red-green association.
                    let dot = if x < packed_end {
                        (g + b) + r
                    } else {
                        (r + g) + b
                    };
                    output[i] = (guide_weight * dot + bias).clamp(0.0, 1.0);
                }
            }
        }
    }
    Ok(output)
}

fn solve([p, r, g, b]: [f32; 4], moment: [f32; 9], eps: f32) -> [f32; 4] {
    let [rp, gp, bp, rr, rg, rb, gg, gb, bb] = moment;
    let rr = (eps + rr) - r * r;
    let rg = rg - r * g;
    let rb = rb - r * b;
    let gg = (eps + gg) - g * g;
    let gb = gb - g * b;
    let bb = (eps + bb) - b * b;
    let bb_gg = gg * bb - gb * gb;
    let negative_bb_rg = rb * gb - rg * bb;
    let gb_rg = rg * gb - rb * gg;
    let determinant = (rr * bb_gg + rg * negative_bb_rg) + rb * gb_rg;
    if determinant.abs() <= 4.0 * f32::EPSILON {
        return [0.0, 0.0, 0.0, p];
    }

    let cr = rp - p * r;
    let cg = gp - p * g;
    let cb = bp - p * b;
    let det_r = bb_gg * cr + (rg * (gb * cb - bb * cg) + rb * (gb * cg - gg * cb));
    let det_g = rb * (rg * cb - rb * cg) + (rr * (bb * cg - gb * cb) + negative_bb_rg * cr);
    let det_b = (rr * (gg * cb - gb * cg) + rg * (rb * cg - rg * cb)) + gb_rg * cr;
    let inv = 1.0 / determinant;
    let (ar, ag, ab) = (inv * det_r, inv * det_g, inv * det_b);
    [ar, ag, ab, (p - r * ar) - (g * ag + b * ab)]
}

fn box_mean<const N: usize>(plane: &mut [[f32; N]], width: usize, height: usize, radius: usize) {
    let mut rows = vec![[0.0; N]; plane.len()];
    par_bands_mut(&mut rows, width, 8, |start, band| {
        for (y, out) in (start..).zip(band.chunks_exact_mut(width)) {
            let row = &plane[y * width..][..width];
            average_line(out, |x| row[x], radius, N == 4, 0);
        }
    });

    let mut columns = vec![[0.0; N]; plane.len()];
    par_bands_mut(&mut columns, height, 8, |start, band| {
        for (x, out) in (start..).zip(band.chunks_exact_mut(height)) {
            let scalar_lanes = ((x + 1) * N).saturating_sub((width * N) & !3).min(N);
            average_line(out, |y| rows[y * width + x], radius, false, scalar_lanes);
        }
    });
    par_bands_mut(plane, width, 8, |start, band| {
        for (y, row) in (start..).zip(band.chunks_exact_mut(width)) {
            for (x, out) in row.iter_mut().enumerate() {
                *out = columns[x * height + y];
            }
        }
    });
}

fn average_line<const N: usize>(
    output: &mut [[f32; N]],
    input: impl Fn(usize) -> [f32; N],
    radius: usize,
    horizontal_rgba: bool,
    scalar_tail_lanes: usize,
) {
    // GCC groups pairs in the initial four-lane horizontal scan. Its bulk
    // update is sum + (new - old), also used for the vertical scalar tail.
    let mut sum = [0.0; N];
    let len = output.len();
    let mut end = radius.min(len);
    let paired = if horizontal_rgba {
        end.saturating_sub(1) & !1
    } else {
        0
    };
    for i in (0..paired).step_by(2) {
        let a = input(i);
        let b = input(i + 1);
        for c in 0..N {
            sum[c] += a[c] + b[c];
        }
    }
    for sample in (paired..end).map(&input) {
        for c in 0..N {
            sum[c] += sample[c];
        }
    }
    for (i, out) in output.iter_mut().enumerate() {
        let first = i.saturating_sub(radius);
        match (i > radius, end < len) {
            (true, true) => {
                let old = input(first - 1);
                let new = input(end);
                for c in 0..N {
                    if horizontal_rgba || c >= N - scalar_tail_lanes {
                        sum[c] += new[c] - old[c];
                    } else {
                        sum[c] = (sum[c] - old[c]) + new[c];
                    }
                }
                end += 1;
            }
            (true, false) => {
                let old = input(first - 1);
                for c in 0..N {
                    sum[c] -= old[c];
                }
            }
            (false, true) => {
                let new = input(end);
                for c in 0..N {
                    sum[c] += new[c];
                }
                end += 1;
            }
            (false, false) => {}
        }
        let hits = (end - first) as f32;
        let inverse = 1.0 / hits;
        for c in 0..N {
            out[c] = if c >= N - scalar_tail_lanes && (i <= radius || i + radius >= len) {
                sum[c] / hits
            } else {
                sum[c] * inverse
            };
        }
    }
}
