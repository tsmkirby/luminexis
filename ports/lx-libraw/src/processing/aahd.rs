// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/demosaic/aahd_demosaic.cpp.
// Copyright 2013 Anton Petrusevich.

use super::{validate_image, BayerCfa, Error, Image, InvalidRawImage};
use std::sync::OnceLock;

const MARGIN: usize = 4;
const HORIZONTAL: u8 = 2;
const VERTICAL: u8 = 4;
const STRONG: u8 = 1;
const HOT: u8 = 8;

/// Interpolate a prepared Bayer raster using LibRaw's alternate AHD algorithm.
pub fn aahd_bayer(image: &mut Image, cfa: BayerCfa, rgb_cam: [[f32; 4]; 3]) -> Result<(), Error> {
    validate_image(image)?;
    if !cfa.is_three_color_bayer() {
        return Err(InvalidRawImage);
    }
    let stride = image.width.checked_add(2 * MARGIN).ok_or(InvalidRawImage)?;
    let len = image
        .height
        .checked_add(2 * MARGIN)
        .and_then(|height| height.checked_mul(stride))
        .ok_or(InvalidRawImage)?;
    let mut aahd = Aahd {
        width: image.width,
        height: image.height,
        stride,
        cfa,
        minimum: std::array::from_fn(|c| i32::from(image.pixels[0][c])),
        maximum: [0; 3],
        directions: vec![0; len],
    };
    let mut initial = vec![[0u16; 3]; len];
    for (y, row) in image.pixels.chunks_exact(image.width).enumerate() {
        for (x, pixel) in row.iter().enumerate() {
            let c = cfa.channel(y, x);
            let value = pixel[c];
            initial[aahd.index(y, x)][c] = value;
            if value != 0 {
                aahd.minimum[c] = aahd.minimum[c].min(i32::from(value));
                aahd.maximum[c] = aahd.maximum[c].max(i32::from(value));
            }
        }
    }
    aahd.hide_hot_pixels(&mut initial);
    let mut candidates = [initial.clone(), initial];
    for (axis, candidate) in candidates.iter_mut().enumerate() {
        aahd.interpolate(candidate, axis);
    }
    aahd.evaluate(&candidates, rgb_cam);
    aahd.refine();

    for (row, line) in image.pixels.chunks_exact_mut(aahd.width).enumerate() {
        for (col, pixel) in line.iter_mut().enumerate() {
            let i = aahd.index(row, col);
            let direction = aahd.directions[i];
            let mut rgb = candidates[usize::from(direction & VERTICAL != 0)][i];
            if direction & HOT != 0 {
                let color = cfa.channel(row, col);
                rgb[color] = pixel[color];
            }
            *pixel = [rgb[0], rgb[1], rgb[2], rgb[1]];
        }
    }
    Ok(())
}

struct Aahd {
    width: usize,
    height: usize,
    stride: usize,
    cfa: BayerCfa,
    minimum: [i32; 3],
    maximum: [i32; 3],
    directions: Vec<u8>,
}

impl Aahd {
    fn index(&self, row: usize, col: usize) -> usize {
        (row + MARGIN) * self.stride + col + MARGIN
    }

    fn hide_hot_pixels(&mut self, image: &mut [[u16; 3]]) {
        let s = self.stride;
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let color = self.cfa.channel(y, chroma);
            for (phase, c, h, v) in [(chroma, color, 1, 1), (chroma ^ 1, 1, color, color ^ 2)] {
                for x in (phase..self.width).step_by(2) {
                    let i = self.index(y, x);
                    let read = |j: usize, channel: usize| i32::from(image[j][channel]);
                    let value = read(i, c);
                    let (north, south) = (read(i - 2 * s, c), read(i + 2 * s, c));
                    let (west, east) = (read(i - 2, c), read(i + 2, c));
                    let (n, south_adjacent) = (read(i - s, v), read(i + s, v));
                    let (w, e) = (read(i - 1, h), read(i + 1, h));
                    let neighbors = [north, south, west, east, n, south_adjacent, w, e];
                    if !neighbors.iter().all(|&entry| value > entry)
                        && !neighbors.iter().all(|&entry| value < entry)
                    {
                        continue;
                    }
                    let average = (north
                        + south
                        + west
                        + east
                        + read(i - 2 * s - 2, c)
                        + read(i - 2 * s + 2, c)
                        + read(i + 2 * s - 2, c)
                        + read(i + 2 * s + 2, c))
                        / 8;
                    if value >> 4 > average || value << 4 < average {
                        let h = west - east;
                        let v = north - south;
                        let dh = h.abs() + (w - e).abs() + (w - e - h).abs();
                        let dv =
                            v.abs() + (n - south_adjacent).abs() + (n - south_adjacent - v).abs();
                        image[i][c] = if dv > dh {
                            (west + east) / 2
                        } else {
                            (north + south) / 2
                        } as u16;
                        self.directions[i] |= HOT;
                    }
                }
            }
        }
    }

    fn limit(&self, value: i32, color: usize) -> u16 {
        if value > self.maximum[color] {
            self.maximum[color] as u16
        } else {
            value.max(self.minimum[color]) as u16
        }
    }

    fn interpolate(&self, rgb: &mut [[u16; 3]], axis: usize) {
        let step = [1, self.stride][axis];
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let c = self.cfa.channel(y, chroma);
            for x in (chroma..self.width).step_by(2) {
                let i = self.index(y, x);
                let center = i32::from(rgb[i][c]);
                let a = i32::from(rgb[i - step][1]);
                let b = i32::from(rgb[i + step][1]);
                let h1 = 2 * a - i32::from(rgb[i - 2 * step][c]) - center;
                let h2 = 2 * b - i32::from(rgb[i + 2 * step][c]) - center;
                let mut estimate = center + (h1 + h2) / 4;
                let min = a.min(b) - a.min(b) / 8;
                let max = a.max(b) + a.max(b) / 8;
                if estimate < min {
                    estimate = min - ((min - estimate) as f32).sqrt() as i32;
                } else if estimate > max {
                    estimate = max + ((estimate - max) as f32).sqrt() as i32;
                }
                rgb[i][1] = self.limit(estimate, 1);
            }
        }
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let c = self.cfa.channel(y, chroma) ^ (axis << 1);
            for x in ((chroma ^ 1)..self.width).step_by(2) {
                let i = self.index(y, x);
                let a = rgb[i - step].map(i32::from);
                let b = rgb[i + step].map(i32::from);
                let estimate = i32::from(rgb[i][1]) + (a[c] - a[1] + b[c] - b[1]) / 2;
                rgb[i][c] = self.limit(estimate, c);
            }
        }
        let stride = self.stride as isize;
        let offsets = [
            [-stride - 1, -stride, -stride + 1],
            [-stride - 1, -1, stride - 1],
        ][axis];
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let opposite = self.cfa.channel(y, chroma) ^ 2;
            for x in 0..self.width {
                let i = self.index(y, x);
                let c = opposite ^ if x & 1 == chroma { 0 } else { axis << 1 };
                let green = i32::from(rgb[i][1]);
                let mut best = 0;
                let mut correction = 0;
                for k in offsets {
                    let a = rgb[i.wrapping_add_signed(k)].map(i32::from);
                    for h in offsets {
                        let b = rgb[i.wrapping_add_signed(-h)].map(i32::from);
                        let gradient = (2 * green - a[1] - b[1]).abs()
                            + (a[c] - b[c]).abs() / 4
                            + (a[c] - a[1] + b[1] - b[c]).abs() / 4;
                        if best == 0 || gradient < best {
                            best = gradient;
                            correction = (a[c] - a[1] + b[c] - b[1]) / 2;
                        }
                    }
                }
                rgb[i][c] = self.limit(green + correction, c);
            }
        }
    }

    fn evaluate(&mut self, candidates: &[Vec<[u16; 3]>; 2], rgb_cam: [[f32; 4]; 3]) {
        const YUV: [[f32; 3]; 3] = [
            [0.2627, 0.6780, 0.0593],
            [-0.13963, -0.36037, 0.5],
            [0.5034, -0.4629, -0.0405],
        ];
        let matrix: [[f32; 3]; 3] = std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                let [a, b, d] = std::array::from_fn(|k| YUV[r][k] * rgb_cam[k][c]);
                // The packed pair spanning the first two rows uses the
                // red/blue sum first in the shipped GCC lowering.
                if matches!((r, c), (0, 2) | (1, 0)) {
                    (a + d) + b
                } else {
                    (a + b) + d
                }
            })
        });
        let gamma = gamma_lut();
        let yuv = candidates.each_ref().map(|rgb| {
            rgb.iter()
                .map(|pixel| {
                    let [r, g, b] = pixel.map(|v| f32::from(gamma[usize::from(v)]));
                    matrix.map(|row| (row[0] * r + row[1] * g + row[2] * b) as i32)
                })
                .collect::<Vec<_>>()
        });
        let s = self.stride as isize;
        let steps = [-1, 1, -s, s];
        let mut homo = [0, 1].map(|_| vec![0i8; yuv[0].len()]);
        for y in 0..self.height {
            for x in 0..self.width {
                let i = self.index(y, x);
                let differences = yuv.each_ref().map(|samples| {
                    steps.map(|step| {
                        yuv_difference(samples[i], samples[i.wrapping_add_signed(step)])
                    })
                });
                let yeps = differences[0][0]
                    .0
                    .max(differences[0][1].0)
                    .min(differences[1][2].0.max(differences[1][3].0));
                let uveps = differences[0][0]
                    .1
                    .max(differences[0][1].1)
                    .min(differences[1][2].1.max(differences[1][3].1));
                for d in 0..2 {
                    for (k, step) in steps.into_iter().enumerate() {
                        let (dy, duv) = differences[d][k];
                        if dy <= yeps && duv <= uveps {
                            homo[d][i.wrapping_add_signed(step)] += 1;
                            if k / 2 == d {
                                for distance in [2, 3] {
                                    let j = i.wrapping_add_signed(distance * step);
                                    let (dy, duv) = yuv_difference(yuv[d][i], yuv[d][j]);
                                    if dy >= yeps || duv >= uveps {
                                        break;
                                    }
                                    homo[d][j] += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        for y in 0..self.height {
            for x in 0..self.width {
                let i = self.index(y, x);
                let [h, v] = homo.each_ref().map(|entries| {
                    let mut sum = 0i8;
                    for row in [-s, 0, s] {
                        for col in [-1, 0, 1] {
                            sum = sum.wrapping_add(entries[i.wrapping_add_signed(row + col)]);
                        }
                    }
                    sum
                });
                let dir = match h.cmp(&v) {
                    std::cmp::Ordering::Greater => HORIZONTAL | STRONG,
                    std::cmp::Ordering::Less => VERTICAL | STRONG,
                    std::cmp::Ordering::Equal => {
                        if curvature(&yuv[1], i, self.stride) > curvature(&yuv[0], i, 1) {
                            HORIZONTAL
                        } else {
                            VERTICAL
                        }
                    }
                };
                self.directions[i] |= dir;
            }
        }
    }

    fn refine(&mut self) {
        let s = self.stride;
        for pass in 0..3 {
            for y in 0..self.height {
                let (phase, stride) = if pass == 2 {
                    (0, 1)
                } else {
                    ((y & 1) ^ pass, 2)
                };
                for x in (phase..self.width).step_by(stride) {
                    let i = self.index(y, x);
                    if pass == 2 && self.directions[i] & STRONG != 0 {
                        continue;
                    }
                    let (axis, same, other) = if self.directions[i] & VERTICAL != 0 {
                        (s, VERTICAL, HORIZONTAL)
                    } else {
                        (1, HORIZONTAL, VERTICAL)
                    };
                    let count = [i - s, i + s, i - 1, i + 1]
                        .into_iter()
                        .filter(|&j| self.directions[j] & other != 0)
                        .count();
                    let aligned =
                        (self.directions[i - axis] | self.directions[i + axis]) & same != 0;
                    if count == 4 || (pass != 2 && count == 3 && !aligned) {
                        self.directions[i] ^= same | other;
                    }
                }
            }
        }
    }
}

fn gamma_lut() -> &'static [u16] {
    static GAMMA: OnceLock<Vec<u16>> = OnceLock::new();
    GAMMA.get_or_init(|| {
        (0..65536)
            .map(|i| {
                let r = i as f32 * (1. / 65536.);
                let encoded = if f64::from(r) < 0.0181 {
                    4.5 * r
                } else {
                    1.0993 * r.powf(0.45) - 0.0993
                };
                (65536. * encoded) as i32 as u16
            })
            .collect()
    })
}

fn yuv_difference(a: [i32; 3], b: [i32; 3]) -> (i32, i32) {
    let u = a[1] - b[1];
    let v = a[2] - b[2];
    (
        (a[0] - b[0]).abs(),
        u.wrapping_mul(u).wrapping_add(v.wrapping_mul(v)),
    )
}

fn curvature(yuv: &[[i32; 3]], i: usize, step: usize) -> i32 {
    let second_difference = |j: usize| {
        (0..3).fold(0i32, |sum, c| {
            let delta = 2 * yuv[j][c] - yuv[j - step][c] - yuv[j + step][c];
            sum.wrapping_add(delta.wrapping_mul(delta))
        })
    };
    second_difference(i)
        .wrapping_add(second_difference(i - step) / 2)
        .wrapping_add(second_difference(i + step) / 2)
}
