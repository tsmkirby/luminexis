// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/demosaic/dht_demosaic.cpp.
// Copyright 2013 Anton Petrusevich.

use super::{validate_image, BayerCfa, Error, Image, InvalidRawImage};

const H_STRONG: u8 = 1;
const HORIZONTAL: u8 = 2;
const VERTICAL: u8 = 4;
const D_STRONG: u8 = 8;
const DESCENDING: u8 = 16;
const ASCENDING: u8 = 32;
const HOT: u8 = 64;
const MARGIN: usize = 4;

/// Directional homogeneity interpolation for a prepared three-colour Bayer raster.
pub fn dht_bayer(image: &mut Image, cfa: BayerCfa) -> Result<(), Error> {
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
    let mut dht = Dht {
        stride,
        width: image.width,
        height: image.height,
        cfa,
        samples: vec![[0.5; 3]; len],
        directions: vec![0; len],
        maximum: [0.; 3],
        minimum: std::array::from_fn(|c| f32::from(image.pixels[0][c]) + 0.5),
    };
    for (y, row) in image.pixels.chunks_exact(image.width).enumerate() {
        for (x, pixel) in row.iter().enumerate() {
            let c = cfa.channel(y, x);
            let value = f32::from(pixel[c]);
            if value > 0. {
                let index = dht.index(y, x);
                dht.samples[index][c] = value;
                dht.maximum[c] = dht.maximum[c].max(value);
                dht.minimum[c] = dht.minimum[c].min(value + 0.5);
            }
        }
    }
    dht.hide_hot_pixels();
    dht.axial_directions();
    dht.interpolate_green();
    dht.diagonal_directions();
    dht.interpolate_chroma();

    for (y, row) in image.pixels.chunks_exact_mut(dht.width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let index = dht.index(y, x);
            let mut rgb = dht.samples[index].map(|value| value as u16);
            if dht.directions[index] & HOT != 0 {
                let c = cfa.channel(y, x);
                rgb[c] = pixel[c];
            }
            *pixel = [rgb[0], rgb[1], rgb[2], rgb[1]];
        }
    }
    Ok(())
}

struct Dht {
    stride: usize,
    width: usize,
    height: usize,
    cfa: BayerCfa,
    samples: Vec<[f32; 3]>,
    directions: Vec<u8>,
    maximum: [f32; 3],
    minimum: [f32; 3],
}

fn distance(a: f32, b: f32) -> f32 {
    if a > b {
        a / b
    } else {
        b / a
    }
}

impl Dht {
    fn index(&self, row: usize, col: usize) -> usize {
        (row + MARGIN) * self.stride + col + MARGIN
    }

    fn hide_hot_pixels(&mut self) {
        let stride = self.stride;
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let color = self.cfa.channel(y, chroma);
            for (phase, c, h, v) in [(chroma, color, 1, 1), (chroma ^ 1, 1, color, color ^ 2)] {
                for x in (phase..self.width).step_by(2) {
                    let i = self.index(y, x);
                    let value = self.samples[i][c];
                    let n = self.samples[i - 2 * stride][c];
                    let s = self.samples[i + 2 * stride][c];
                    let w = self.samples[i - 2][c];
                    let e = self.samples[i + 2][c];
                    let gn = self.samples[i - stride][v];
                    let gs = self.samples[i + stride][v];
                    let gw = self.samples[i - 1][h];
                    let ge = self.samples[i + 1][h];
                    let neighbors = [n, s, w, e, gn, gs, gw, ge];
                    if !neighbors.iter().all(|&entry| value > entry)
                        && !neighbors.iter().all(|&entry| value < entry)
                    {
                        continue;
                    }
                    let average = (self.samples[i - 2 * stride - 2][c]
                        + n
                        + self.samples[i - 2 * stride + 2][c]
                        + w
                        + e
                        + self.samples[i + 2 * stride - 2][c]
                        + s
                        + self.samples[i + 2 * stride + 2][c])
                        * 0.125;
                    if distance(value, average) > 64. {
                        self.directions[i] |= HOT;
                        self.samples[i][c] = if distance(n * gn, s * gs) > distance(w * gw, e * ge)
                        {
                            (e + w) * 0.5
                        } else {
                            (n + s) * 0.5
                        };
                    }
                }
            }
        }
    }

    fn axial_cost(&self, i: usize, step: usize, c: usize, adjacent: usize) -> f32 {
        let center = self.samples[i][c];
        let near = self.samples[i - 2 * step][c];
        let far = self.samples[i + 2 * step][c];
        let a = self.samples[i - step][adjacent];
        let b = self.samples[i + step][adjacent];
        let k = distance(2. * a / (near + center), 2. * b / (far + center))
            * distance(center * center, near * far);
        let square = k * k;
        let fourth = square * square;
        (fourth * fourth)
            * distance(
                self.samples[i - 3 * step][adjacent] * self.samples[i + 3 * step][adjacent],
                a * b,
            )
    }

    fn axial_directions(&mut self) {
        let stride = self.stride;
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let row_color = self.cfa.channel(y, chroma);
            for x in 0..self.width {
                let i = self.index(y, x);
                let (c, h, v) = if x & 1 == chroma {
                    (row_color, 1, 1)
                } else {
                    (1, row_color, row_color ^ 2)
                };
                let dh = self.axial_cost(i, 1, c, h);
                let dv = self.axial_cost(i, stride, c, v);
                self.directions[i] |= if dh < dv { HORIZONTAL } else { VERTICAL };
                if distance(dh, dv) > 256. {
                    self.directions[i] |= H_STRONG;
                }
            }
        }
        for phase in [0, 1] {
            for y in 0..self.height {
                for x in ((y & 1) ^ phase..self.width).step_by(2) {
                    let i = self.index(y, x);
                    if self.directions[i] & H_STRONG != 0 {
                        continue;
                    }
                    let vertical = self.directions[i] & VERTICAL != 0;
                    let (axis, same, opposite) = if vertical {
                        (stride, VERTICAL, HORIZONTAL)
                    } else {
                        (1, HORIZONTAL, VERTICAL)
                    };
                    let aligned = (self.directions[i - axis] | self.directions[i + axis]) & same;
                    let count = [i - stride, i + stride, i - 1, i + 1]
                        .into_iter()
                        .filter(|&j| self.directions[j] & opposite != 0)
                        .count();
                    if aligned == 0 && count > 2 {
                        self.directions[i] ^= same | opposite;
                    }
                }
            }
        }
        self.refine_isolated(false);
    }

    fn refine_isolated(&mut self, diagonal: bool) {
        let stride = self.stride;
        let (first, second, strong) = if diagonal {
            (DESCENDING, ASCENDING, D_STRONG)
        } else {
            (HORIZONTAL, VERTICAL, H_STRONG)
        };
        for y in 0..self.height {
            for x in 0..self.width {
                let i = self.index(y, x);
                if self.directions[i] & strong != 0 {
                    continue;
                }
                let opposite = if self.directions[i] & first != 0 {
                    second
                } else {
                    first
                };
                if [i - stride, i + stride, i - 1, i + 1]
                    .into_iter()
                    .all(|j| self.directions[j] & opposite != 0)
                    && (!diagonal
                        || [
                            i - stride - 1,
                            i - stride + 1,
                            i + stride - 1,
                            i + stride + 1,
                        ]
                        .into_iter()
                        .all(|j| self.directions[j] & opposite != 0))
                {
                    self.directions[i] ^= first | second;
                }
            }
        }
    }

    fn interpolate_green(&mut self) {
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let c = self.cfa.channel(y, chroma);
            for x in (chroma..self.width).step_by(2) {
                let i = self.index(y, x);
                let (a, b) = if self.directions[i] & VERTICAL != 0 {
                    (i - self.stride, i + self.stride)
                } else {
                    (i + 1, i - 1)
                };
                let center = self.samples[i][c];
                let ca = self.samples[2 * a - i][c];
                let cb = self.samples[2 * b - i][c];
                let ga = self.samples[a][1];
                let gb = self.samples[b][1];
                let ra = 2. * ga / (ca + center);
                let rb = 2. * gb / (cb + center);
                let wa = 1. / distance(center, ca);
                let wb = 1. / distance(center, cb);
                let wa = wa * wa;
                let wb = wb * wb;
                let estimate = center * (wa * ra + wb * rb) / (wa + wb);
                self.samples[i][1] = self.limit(estimate, ga, gb, 1);
            }
        }
    }

    fn diagonal_directions(&mut self) {
        let stride = self.stride;
        for y in 0..self.height {
            for x in 0..self.width {
                let i = self.index(y, x);
                let c = self.cfa.channel(y, x);
                let center = self.samples[i][1];
                let nw = self.samples[i - stride - 1];
                let se = self.samples[i + stride + 1];
                let ne = self.samples[i - stride + 1];
                let sw = self.samples[i + stride - 1];
                let ratio = if c == 1 {
                    1.
                } else {
                    distance(nw[1] / nw[c], se[1] / se[c])
                };
                let descending = ratio * distance(nw[1] * se[1], center * center);
                let ascending = ratio * distance(ne[1] * sw[1], center * center);
                self.directions[i] |= if ascending < descending {
                    ASCENDING
                } else {
                    DESCENDING
                };
                if distance(descending, ascending) > 1.4 {
                    self.directions[i] |= D_STRONG;
                }
            }
        }
        self.refine_isolated(true);
    }

    fn interpolate_chroma(&mut self) {
        let stride = self.stride;
        for y in 0..self.height {
            let chroma = self.cfa.channel(y, 0) & 1;
            let c = self.cfa.channel(y, chroma) ^ 2;
            for x in (chroma..self.width).step_by(2) {
                let i = self.index(y, x);
                let (a, b) = if self.directions[i] & DESCENDING != 0 {
                    (i - stride - 1, i + stride + 1)
                } else {
                    (i + stride - 1, i - stride + 1)
                };
                self.samples[i][c] = self.chroma(i, a, b, c, true);
            }
        }
        for y in 0..self.height {
            let green = (self.cfa.channel(y, 0) & 1) ^ 1;
            for x in (green..self.width).step_by(2) {
                let i = self.index(y, x);
                let (a, b) = if self.directions[i] & VERTICAL != 0 {
                    (i - stride, i + stride)
                } else {
                    (i + 1, i - 1)
                };
                for c in [0, 2] {
                    self.samples[i][c] = self.chroma(i, a, b, c, false);
                }
            }
        }
    }

    fn chroma(&self, i: usize, a: usize, b: usize, c: usize, diagonal: bool) -> f32 {
        let green = self.samples[i][1];
        let [ga, gb] = [self.samples[a][1], self.samples[b][1]];
        let [ca, cb] = [self.samples[a][c], self.samples[b][c]];
        let wa = 1. / distance(green, ga);
        let wb = 1. / distance(green, gb);
        let (wa, wb) = if diagonal {
            (wa * (wa * wa), wb * (wb * wb))
        } else {
            (wa * wa, wb * wb)
        };
        let estimate = green * ((wa * ca) / ga + (wb * cb) / gb) / (wa + wb);
        self.limit(estimate, ca, cb, c)
    }

    fn limit(&self, mut value: f32, a: f32, b: f32, c: usize) -> f32 {
        // The shipped GCC lowering folds the division and reassociates both curves.
        let low = a.min(b) * (1. / 1.2);
        let high = a.max(b) * 1.2;
        if value < low {
            let scale = low * 0.6;
            let base = low + scale;
            value = base - (scale * (base - value)).sqrt();
        } else if value > high {
            let scale = high * 0.4;
            value = (high - scale) + (scale * (value + (scale - high))).sqrt();
        }
        if value > self.maximum[c] {
            self.maximum[c]
        } else if value < self.minimum[c] {
            self.minimum[c]
        } else {
            value
        }
    }
}
