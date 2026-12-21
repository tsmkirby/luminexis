// SPDX-License-Identifier: BSD-3-Clause
// Derived from LibRaw src/demosaic/dcb_demosaic.cpp.
// Copyright (C) 2010 Jacek Gozdz (cuniek@kft.umcs.lublin.pl). See COPYRIGHT.

use super::{border_interpolate, validate_image, BayerCfa, Error, Image, InvalidRawImage};

/// Directional Cubic Bayer interpolation with LibRaw's standard chroma pass.
/// The fourth channel contains the direction map in the interior.
pub fn dcb_bayer(image: &mut Image, cfa: BayerCfa, iterations: usize) -> Result<(), Error> {
    interpolate(image, cfa, iterations, false)
}

/// DCB with ratio-based green refinement and the full chroma reconstruction.
pub fn dcb_bayer_enhanced(
    image: &mut Image,
    cfa: BayerCfa,
    iterations: usize,
) -> Result<(), Error> {
    interpolate(image, cfa, iterations, true)
}

fn interpolate(
    image: &mut Image,
    cfa: BayerCfa,
    iterations: usize,
    enhance: bool,
) -> Result<(), Error> {
    validate_image(image)?;
    if !cfa.is_three_color_bayer() {
        return Err(InvalidRawImage);
    }
    border_interpolate(image, cfa, 6);
    let mut dcb = Dcb { image, cfa };
    dcb.choose_green();
    let measured: Vec<_> = dcb.image.pixels.iter().map(|p| [p[0], p[2]]).collect();
    for _ in 0..iterations {
        for _ in 0..3 {
            dcb.nyquist();
        }
        dcb.direction_map();
        dcb.correct_green(false);
    }
    dcb.fill_chroma();
    dcb.smooth_chroma();
    dcb.direction_map();
    dcb.correct_green(true);
    for _ in 0..3 {
        dcb.direction_map();
        dcb.correct_green(false);
    }
    dcb.direction_map();
    for (pixel, [red, blue]) in dcb.image.pixels.iter_mut().zip(measured) {
        pixel[0] = red;
        pixel[2] = blue;
    }
    dcb.fill_chroma();
    if enhance {
        dcb.refine_green();
        dcb.reconstruct_chroma();
    }
    Ok(())
}

struct Dcb<'a> {
    image: &'a mut Image,
    cfa: BayerCfa,
}

impl Dcb<'_> {
    fn sites(&self, border: usize, green: bool) -> impl Iterator<Item = (usize, usize)> {
        let (width, height, cfa) = (self.image.width, self.image.height, self.cfa);
        (border..height.saturating_sub(border)).flat_map(move |row| {
            let first = border + usize::from((cfa.channel(row, border) == 1) != green);
            (first..width.saturating_sub(border))
                .step_by(2)
                .map(move |col| (row * width + col, cfa.channel(row, col)))
        })
    }

    fn sample(&self, index: usize, offset: isize, channel: usize) -> i32 {
        i32::from(self.image.pixels[index.wrapping_add_signed(offset)][channel])
    }

    fn choose_green(&mut self) {
        let stride = self.image.width as isize;
        let diagonal = [-stride - 1, -stride + 1, stride - 1, stride + 1];
        let axial = [-2 * stride, 2 * stride, -2, 2];
        let [horizontal, vertical] = [1, stride].map(|axis| {
            let mut candidate = vec![[0u16; 2]; self.image.pixels.len()];
            for (i, _) in self.sites(2, false) {
                candidate[i][0] = ((self.sample(i, -axis, 1) + self.sample(i, axis, 1)) / 2) as u16;
            }
            for (i, c) in self.sites(1, false) {
                let sum: i32 = diagonal
                    .iter()
                    .map(|&d| {
                        self.sample(i, d, 2 - c) - i32::from(candidate[i.wrapping_add_signed(d)][0])
                    })
                    .sum();
                candidate[i][1] = clip(4 * i32::from(candidate[i][0]) + sum, 4);
            }
            // The direction decision samples only red and blue sites.
            candidate
        });
        for (i, c) in self.sites(2, false) {
            let measured = spread(axial.map(|d| self.sample(i, d, c)))
                + spread(diagonal.map(|d| self.sample(i, d, 2 - c)));
            let score = |candidate: &[[u16; 2]]| {
                let at = |d| i32::from(candidate[i.wrapping_add_signed(d)][1]);
                (measured - spread(axial.map(at)) - spread(diagonal.map(at))).abs()
            };
            self.image.pixels[i][1] = if score(&horizontal) < score(&vertical) {
                horizontal[i][0]
            } else {
                vertical[i][0]
            };
        }
    }

    fn nyquist(&mut self) {
        let stride = self.image.width as isize;
        for (i, c) in self.sites(2, false) {
            let sum: i32 = [-2, 2, -2 * stride, 2 * stride]
                .into_iter()
                .map(|d| self.sample(i, d, 1) - self.sample(i, d, c))
                .sum();
            self.image.pixels[i][1] = clip(4 * self.sample(i, 0, c) + sum, 4);
        }
    }

    fn direction_map(&mut self) {
        let (width, height) = (self.image.width, self.image.height);
        let stride = width as isize;
        for y in 1..height.saturating_sub(1) {
            for x in 1..width.saturating_sub(1) {
                let i = y * width + x;
                let [left, right, up, down] =
                    [-1, 1, -stride, stride].map(|d| self.sample(i, d, 1));
                let (h, v) = (left + right, up + down);
                self.image.pixels[i][3] = u16::from(if 4 * self.sample(i, 0, 1) > h + v {
                    h + left.min(right) < v + up.min(down)
                } else {
                    h + left.max(right) > v + up.max(down)
                });
            }
        }
    }

    fn correct_green(&mut self, contrast: bool) {
        let stride = self.image.width as isize;
        for (i, c) in self.sites(if contrast { 4 } else { 2 }, false) {
            let pair = |step: isize, c| self.sample(i, -step, c) + self.sample(i, step, c);
            let vertical = self.vertical_weight(i, stride);
            let horizontal = 16 - vertical;
            self.image.pixels[i][1] = if contrast {
                let center = 2 * self.sample(i, 0, c);
                clip(
                    horizontal * (pair(1, 1) + center - pair(2, c))
                        + vertical * (pair(stride, 1) + center - pair(2 * stride, c)),
                    32,
                )
            } else {
                let sum = i64::from(horizontal.wrapping_mul(pair(1, 1)))
                    + i64::from(vertical.wrapping_mul(pair(stride, 1)));
                (sum / 32) as u16
            };
        }
    }

    fn vertical_weight(&self, i: usize, stride: isize) -> i32 {
        let pair = |step: isize| self.sample(i, -step, 3) + self.sample(i, step, 3);
        4 * self.sample(i, 0, 3) + 2 * (pair(1) + pair(stride)) + pair(2) + pair(2 * stride)
    }

    fn refine_green(&mut self) {
        let stride = self.image.width as isize;
        for (i, c) in self.sites(4, false) {
            let center = self.sample(i, 0, c) as f32;
            let green = if center > 1. {
                let directional_ratio = |step: isize| {
                    let green = |d| self.sample(i, d, 1) as f32;
                    let mean = (green(-step) + green(step)) / (2. * center);
                    let ratios = |d| {
                        let distant = self.sample(i, 2 * d, c) as f32;
                        if distant == 0. {
                            (mean, mean)
                        } else {
                            (
                                2. * green(d) / (center + distant),
                                (green(d) + green(3 * d)) / (2. * distant),
                            )
                        }
                    };
                    let (first, second) = ratios(-step);
                    let (third, fourth) = ratios(step);
                    ((5. * mean + second) + 3. * third) + (3. * first + fourth)
                };
                let vertical = self.vertical_weight(i, stride);
                let blend = (vertical as f32 * (1. / 13.)) * directional_ratio(stride)
                    + ((16 - vertical) as f32 * (1. / 13.)) * directional_ratio(1);
                (center * blend * (1. / 16.)) as u16
            } else {
                center as u16
            };
            self.image.pixels[i][1] = self.limit_to_neighbors(green, i, 1, stride);
        }
    }

    fn reconstruct_chroma(&mut self) {
        let (width, height) = (self.image.width, self.image.height);
        let stride = width as isize;
        let mut chroma = vec![[0f32; 2]; self.image.pixels.len()];
        for (i, c) in self.sites(1, false) {
            chroma[i][c / 2] = (self.sample(i, 0, c) - self.sample(i, 0, 1)) as f32;
        }
        for (i, c) in self.sites(3, false) {
            let c = 1 - c / 2;
            let at = |d| chroma[i.wrapping_add_signed(d)][c];
            let directions = [(-stride, -1), (-stride, 1), (stride, -1), (stride, 1)];
            let weighted = directions.map(|(y, x)| {
                let (near, opposite, far) = (at(y + x), at(-y - x), at(3 * (y + x)));
                let far_for_near = if y > 0 { at(3 * (y - x)) } else { far };
                let weight = 1.
                    / (1.
                        + f64::from((near - opposite).abs())
                        + f64::from((near - far_for_near).abs())
                        + f64::from((opposite - far).abs())) as f32;
                let value =
                    (1.325 * near - 0.075 * at(y + 3 * x)) - (0.175 * far + 0.075 * at(3 * y + x));
                (weight, weight * value)
            });
            let col = i % width;
            let first = 3 + (col.wrapping_sub(3) & 1);
            let vectorized = (width - 3 - first).div_ceil(2) / 4 * 4;
            let [nw, ne, sw, se] = weighted;
            chroma[i][c] = if (col - first) / 2 < vectorized {
                weighted_chroma([nw, sw, ne, se])
            } else {
                weighted_chroma([se, sw, nw, ne])
            };
        }
        for (i, _) in self.sites(3, true) {
            for channel in 0..2 {
                let at = |d| chroma[i.wrapping_add_signed(d)][channel];
                let weighted = [stride, 1, -stride, -1].map(|d| {
                    let (near, opposite, far) = (at(d), at(-d), at(3 * d));
                    let (first, second, third) = (
                        (near - opposite).abs(),
                        (near - far).abs(),
                        (opposite - far).abs(),
                    );
                    let denom = if d == -stride {
                        (first + second) + (third + 1.)
                    } else if d == 1 {
                        (first + 1.) + (second + third)
                    } else {
                        ((f64::from(second) + f64::from(third)) + 1. + f64::from(first)) as f32
                    };
                    let weight = 1. / denom;
                    (weight, weight * (0.875 * near + 0.125 * far))
                });
                chroma[i][channel] = weighted_chroma(weighted);
            }
        }
        for y in 6..height.saturating_sub(6) {
            for x in 6..width.saturating_sub(6) {
                let i = y * width + x;
                for c in [0, 2] {
                    let value = (chroma[i][c / 2] + self.sample(i, 0, 1) as f32) as u16;
                    self.image.pixels[i][c] = self.limit_to_neighbors(value, i, c, stride);
                }
            }
        }
    }

    fn limit_to_neighbors(&self, sample: u16, i: usize, c: usize, stride: isize) -> u16 {
        let neighbors = [
            -stride - 1,
            -stride,
            -stride + 1,
            -1,
            1,
            stride - 1,
            stride,
            stride + 1,
        ]
        .map(|d| self.sample(i, d, c) as u16);
        let (min, max) = neighbors
            .into_iter()
            .fold((u16::MAX, 0), |(min, max), n| (min.min(n), max.max(n)));
        sample.clamp(min, max)
    }

    fn fill_chroma(&mut self) {
        let stride = self.image.width as isize;
        for (i, c) in self.sites(1, false) {
            let other = 2 - c;
            let sum: i32 = [-stride - 1, -stride + 1, stride - 1, stride + 1]
                .into_iter()
                .map(|d| self.sample(i, d, other) - self.sample(i, d, 1))
                .sum();
            self.image.pixels[i][other] = clip(4 * self.sample(i, 0, 1) + sum, 4);
        }
        for (i, _) in self.sites(1, true) {
            let row = i / self.image.width;
            let col = i % self.image.width;
            let horizontal = self.cfa.channel(row, col + 1);
            for (step, c) in [(1, horizontal), (stride, 2 - horizontal)] {
                let sum = self.sample(i, -step, c) + self.sample(i, step, c)
                    - self.sample(i, -step, 1)
                    - self.sample(i, step, 1);
                self.image.pixels[i][c] = clip(2 * self.sample(i, 0, 1) + sum, 2);
            }
        }
    }

    fn smooth_chroma(&mut self) {
        let (width, height) = (self.image.width, self.image.height);
        let stride = width as isize;
        let neighbors = [
            -stride - 1,
            -stride,
            -stride + 1,
            -1,
            1,
            stride - 1,
            stride,
            stride + 1,
        ];
        for y in 2..height.saturating_sub(2) {
            for x in 2..width.saturating_sub(2) {
                let i = y * width + x;
                let average = |c| neighbors.iter().map(|&d| self.sample(i, d, c)).sum::<i32>() / 8;
                let green = self.sample(i, 0, 1) - average(1);
                let [red, blue] = [clip(average(0) + green, 1), clip(average(2) + green, 1)];
                self.image.pixels[i][0] = red;
                self.image.pixels[i][2] = blue;
            }
        }
    }
}

fn spread(samples: [i32; 4]) -> i32 {
    let [a, b, c, d] = samples;
    a.max(b).max(c).max(d) - a.min(b).min(c).min(d)
}

fn weighted_chroma([(w0, p0), (w1, p1), (w2, p2), (w3, p3)]: [(f32, f32); 4]) -> f32 {
    ((p0 + p2) + (p1 + p3)) / ((w0 + w2) + (w1 + w3))
}

fn clip(value: i32, divisor: i32) -> u16 {
    (value / divisor).clamp(0, 65535) as u16
}
