// Copyright (C) 2016-2026 darktable developers.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Params;

struct Plane {
    w: usize,
    h: usize,
    pixels: Vec<f32>,
}

impl Plane {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            pixels: vec![0.0; w * h],
        }
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        self.pixels[y * self.w + x]
    }

    fn set(&mut self, x: usize, y: usize, v: f32) {
        self.pixels[y * self.w + x] = v;
    }

    fn fill_boundary(&mut self, right: usize, bottom: usize) {
        for y in 1..self.h - 1 {
            self.set(0, y, self.at(1, y));
            for x in self.w - right..self.w {
                self.set(x, y, self.at(self.w - right - 1, y));
            }
        }
        self.pixels.copy_within(self.w..2 * self.w, 0);
        let start = (self.h - bottom - 1) * self.w;
        for y in self.h - bottom..self.h {
            self.pixels.copy_within(start..start + self.w, y * self.w);
        }
    }

    fn replicate_padding(&mut self, pad: usize) {
        for y in pad..self.h - pad {
            let left = self.at(pad, y);
            let right = self.at(self.w - pad - 1, y);
            self.pixels[y * self.w..y * self.w + pad].fill(left);
            self.pixels[(y + 1) * self.w - pad..(y + 1) * self.w].fill(right);
        }
        for y in 0..pad {
            self.pixels
                .copy_within(pad * self.w..(pad + 1) * self.w, y * self.w);
            let start = (self.h - pad - 1) * self.w;
            self.pixels
                .copy_within(start..start + self.w, (self.h - pad + y) * self.w);
        }
    }
}

fn vertical(input: &Plane, x: usize, y: usize) -> f32 {
    let r0 = input.at(x, y) + input.at(x, y + 4);
    let r2 = input.at(x, y + 2);
    let r1 = input.at(x, y + 1) + r2 + input.at(x, y + 3);
    (r0 + 2.0 * r2) + r1 * 4.0
}

fn reduce(input: &Plane) -> Plane {
    let mut out = Plane::new((input.w + 1) / 2, (input.h + 1) / 2);
    let ow = out.w;
    let oh = out.h;
    lx_par::par_bands_mut(&mut out.pixels[ow..(oh - 1) * ow], ow, 16, |start, band| {
        for (offset, row) in band.chunks_exact_mut(ow).enumerate() {
            let j = start + offset + 1;
            let y = 2 * (j - 1);
            for i in 1..ow - 1 {
                let x = 2 * (i - 1);
                let a = vertical(input, x, y);
                let b = vertical(input, x + 1, y);
                let c = vertical(input, x + 2, y);
                let d = vertical(input, x + 3, y);
                let e = if ow % 2 == 1 && i == ow - 2 {
                    (input.at(x + 4, y) + input.at(x + 4, y + 4))
                        + (4.0 * (input.at(x + 4, y + 1) + input.at(x + 4, y + 3))
                            + 6.0 * input.at(x + 4, y + 2))
                } else {
                    vertical(input, x + 4, y)
                };
                let v = if i % 2 == 1 {
                    if ow % 2 == 1 && i == ow - 2 {
                        ((a + 4.0 * b) + (6.0 * c + 4.0 * d) + e) / 256.0
                    } else {
                        ((4.0 * d + 6.0 * c) + ((a + 4.0 * b) + e)) / 256.0
                    }
                } else {
                    ((a + e) + (4.0 * (b + d) + 6.0 * c)) / 256.0
                };
                row[i] = v;
            }
        }
    });
    out.fill_boundary(1, 1);
    out
}

fn expand_at(coarse: &Plane, i: usize, j: usize) -> f32 {
    let x = i / 2;
    let y = j / 2;
    let c = coarse.at(x, y);
    let r = coarse.at(x + 1, y);
    let b = coarse.at(x, y + 1);
    let br = coarse.at(x + 1, y + 1);
    match (i % 2, j % 2) {
        (0, 0) => {
            let t = coarse.at(x, y - 1);
            let l = coarse.at(x - 1, y);
            let center = 6.0 * ((t + l) + (6.0 * c + (b + r)));
            let corners1 = coarse.at(x - 1, y - 1) + br;
            let corners2 = coarse.at(x + 1, y - 1) + coarse.at(x - 1, y + 1);
            (corners2 + (corners1 + center)) * (4.0 / 256.0)
        }
        (1, 0) => {
            let sum = (coarse.at(x, y - 1) + b) + (coarse.at(x + 1, y - 1) + br);
            ((24.0 * (c + r) as f64 + 4.0 * sum as f64) * (4.0 / 256.0)) as f32
        }
        (0, 1) => {
            let sum = (coarse.at(x - 1, y) + r) + (coarse.at(x - 1, y + 1) + br);
            ((24.0 * (c + b) as f64 + 4.0 * sum as f64) * (4.0 / 256.0)) as f32
        }
        _ => 0.25 * ((b + r) + (c + br)),
    }
}

fn laplacian(coarse: &Plane, fine: &Plane, x: usize, y: usize) -> f32 {
    let i = x.clamp(1, ((fine.w - 1) & !1) - 1);
    let j = y.clamp(1, ((fine.h - 1) & !1) - 1);
    fine.at(x, y) - expand_at(coarse, i, j)
}

// GCC lowering recovered from apply_curve._omp_fn.0, including scalar tail.
fn curve(x: f32, g: f32, p: &Params, vector_lane: bool) -> f32 {
    let sigma = p.midtone;
    let c = x - g;
    let neg_c = g - x;
    let inv = 1.0 / sigma;
    let val = if c > 2.0 * sigma {
        (g + sigma) + p.sigma_s * (c - sigma)
    } else if c < -2.0 * sigma {
        (g - sigma) + p.sigma_r * (sigma + c)
    } else if c > 0.0 {
        let t = (c * (inv * 0.5)).clamp(0.0, 1.0);
        g + (sigma * t) * (t * (p.sigma_s + 1.0) + 2.0 * (1.0 - t))
    } else {
        let t = (neg_c * (inv * 0.5)).clamp(0.0, 1.0);
        let adjustment = if vector_lane {
            ((2.0 * sigma) * t) * (1.0 - t)
        } else {
            (2.0 * sigma) * (t * (1.0 - t))
        };
        (g + (-(p.sigma_r + 1.0) * sigma) * (t * t)) - adjustment
    };
    let exp_scale = (1.0 / (sigma * sigma)) * 17101950.0;
    let bits = (exp_scale * (c * neg_c) + 1065353216.0) as i32;
    let exp = f32::from_bits(bits.max(0) as u32);
    (p.detail * c) * exp + val
}
fn pyramid(base: Plane, levels: usize) -> Vec<Plane> {
    let mut result = vec![base];
    for l in 1..levels {
        result.push(reduce(&result[l - 1]));
    }
    result
}

pub(crate) fn process(input: &[f32], output: &mut [f32], w: usize, h: usize, p: &Params) {
    if w <= 1 || h <= 1 {
        return;
    }
    let levels = ((usize::BITS - 1 - w.min(h).leading_zeros()) as usize).min(30);
    // Upstream indexes padded[-1] at this size. Preserve input as safe fallback.
    if levels < 2 {
        output.copy_from_slice(input);
        return;
    }
    let pad = 1 << (levels - 1);
    let mut base = Plane::new(w + 2 * pad, h + 2 * pad);
    for y in 0..h {
        for x in 0..w {
            base.set(x + pad, y + pad, input[4 * (y * w + x)] * 0.01);
        }
    }
    base.replicate_padding(pad);
    let mut original = pyramid(base, levels);
    let gamma: [f32; 6] = std::array::from_fn(|k| (k as f32 + 0.5) * (1.0 / 6.0));
    let remapped: Vec<_> = gamma
        .iter()
        .map(|&g| {
            let base = &original[0];
            let mut remap = Plane::new(base.w, base.h);
            lx_par::par_bands_mut(
                &mut remap.pixels[pad * base.w..(base.h - pad) * base.w],
                base.w,
                16,
                |start, band| {
                    for (dy, row) in band.chunks_exact_mut(base.w).enumerate() {
                        let y = pad + start + dy;
                        for x in pad..base.w - pad {
                            row[x] = curve(base.at(x, y), g, p, x - pad < w / 4 * 4);
                        }
                    }
                },
            );
            remap.replicate_padding(pad);
            pyramid(remap, levels)
        })
        .collect();
    let mut coarse = original.pop().unwrap();
    for l in (0..levels - 1).rev() {
        let fine = &original[l];
        let mut out = Plane::new(fine.w, fine.h);
        lx_par::par_bands_mut(
            &mut out.pixels[fine.w..((fine.h - 1) & !1) * fine.w],
            fine.w,
            16,
            |start, band| {
                for (dy, row) in band.chunks_exact_mut(fine.w).enumerate() {
                    let y = start + dy + 1;
                    for x in 1..((fine.w - 1) & !1) {
                        row[x] = expand_at(&coarse, x, y);
                    }
                }
            },
        );
        out.fill_boundary(2 - fine.w % 2, 2 - fine.h % 2);
        lx_par::par_bands_mut(&mut out.pixels, fine.w, 16, |start, band| {
            for (dy, row) in band.chunks_exact_mut(fine.w).enumerate() {
                let y = start + dy;
                for x in 0..fine.w {
                    let v = fine.at(x, y);
                    let mut hi = 1;
                    while hi < 5 && gamma[hi] <= v {
                        hi += 1;
                    }
                    let lo = hi - 1;
                    let a = ((v - gamma[lo]) / (gamma[hi] - gamma[lo])).clamp(0.0, 1.0);
                    let l0 = laplacian(&remapped[lo][l + 1], &remapped[lo][l], x, y);
                    let l1 = laplacian(&remapped[hi][l + 1], &remapped[hi][l], x, y);
                    row[x] = (row[x] + l0 * (1.0 - a)) + l1 * a;
                }
            }
        });
        coarse = out;
    }
    for y in 0..h {
        for x in 0..w {
            let idx = 4 * (y * w + x);
            output[idx] = 100.0 * coarse.at(x + pad, y + pad);
            output[idx + 1..idx + 3].copy_from_slice(&input[idx + 1..idx + 3]);
        }
    }
}
