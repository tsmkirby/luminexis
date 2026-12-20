// Copyright (C) 2016-2026 darktable developers.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Params;

// Fixed logical partition for the six-thread oracle. lx-par may schedule these independently.
const SLICES: usize = 6;

struct Grid {
    x: usize,
    y: usize,
    z: usize,
    spatial: f32,
    range: f32,
    spatial_inv: f32,
    range_inv: f32,
    buf: Vec<f32>,
}

fn coord(v: f32, inv: f32, size: usize) -> (usize, f32, f32) {
    let p = (v * inv).max(0.0).min((size - 1) as f32);
    let i = (p as usize).min(size - 2);
    (i, p - i as f32, (1.0 - p) + i as f32)
}

impl Grid {
    fn new(w: usize, h: usize, sigma_s: f32, sigma_r: f32) -> Self {
        let s = sigma_s.max(0.5);
        let x = (w as f32 / s).round().clamp(4.0, 3000.0);
        let y = (h as f32 / s).round().clamp(4.0, 3000.0);
        // The shipped lroundf(infinity) path clamps to four on this build.
        let z = if sigma_r == 0.0 {
            4.0
        } else {
            (100.0 / sigma_r).round().clamp(4.0, 50.0)
        };
        let spatial = (w as f32 / x).max(h as f32 / y);
        let range = 100.0 / z;
        let spatial_inv = 1.0 / spatial;
        let range_inv = 1.0 / range;
        let x = (w as f32 * spatial_inv).ceil() as usize + 1;
        let y = (h as f32 * spatial_inv).ceil() as usize + 1;
        let z = (100.0 * range_inv).ceil() as usize + 1;
        let rows = y.div_ceil(SLICES) + 2;
        Self {
            x,
            y,
            z,
            spatial,
            range,
            spatial_inv,
            range_inv,
            buf: vec![0.0; x * z * SLICES * rows],
        }
    }

    fn splat(&mut self, input: &[f32], w: usize, h: usize) {
        let ox = self.z;
        let oy = self.x * self.z;
        let offsets = [0, ox, oy, ox + oy, 1, ox + 1, oy + 1, ox + oy + 1];
        let slice_height = h.div_ceil(SLICES);
        let rows = self.y.div_ceil(SLICES) + 2;
        let sigma2 = self.spatial * self.spatial;
        lx_par::par_bands_mut(&mut self.buf, rows * oy, 1, |start, band| {
            for (offset, local) in band.chunks_exact_mut(rows * oy).enumerate() {
                let slice = start + offset;
                let first = slice * slice_height;
                let last = ((slice + 1) * slice_height).min(h);
                let destrow = (first as f32 * self.spatial_inv) as usize;
                for j in first..last {
                    let (yi, yf, my) = coord(j as f32, self.spatial_inv, self.y);
                    let base = (yi - destrow) * oy;
                    for i in 0..w {
                        let (xi, xf, mx) = coord(i as f32, self.spatial_inv, self.x);
                        let (zi, zf, mz) = coord(input[4 * (j * w + i)], self.range_inv, self.z);
                        let index = base + xi * ox + zi;
                        let inv = 1.0 / sigma2;
                        let wy0 = inv * (my * 100.0);
                        let wy1 = inv * (yf * 100.0);
                        let contrib = [wy0 * mx, wy0 * xf, wy1 * mx, wy1 * xf];
                        for k in 0..4 {
                            local[index + offsets[k]] += contrib[k] * mz;
                            local[index + offsets[k + 4]] += contrib[k] * zf;
                        }
                    }
                }
            }
        });
        for slice in 1..SLICES {
            let destrow = ((slice * slice_height) as f32 * self.spatial_inv) as usize;
            for row in 0..rows {
                let src = slice * rows + row;
                let dest = destrow + row;
                // Empty trailing slices can point past the allocation for tiny images.
                if dest >= SLICES * rows {
                    continue;
                }
                for i in 0..oy {
                    self.buf[dest * oy + i] += self.buf[src * oy + i];
                }
                if src < self.y {
                    self.buf[src * oy..(src + 1) * oy].fill(0.0);
                }
            }
        }
    }

    fn blur_axis(
        &mut self,
        offset1: usize,
        offset2: usize,
        stride: usize,
        n1: usize,
        n2: usize,
        n: usize,
        derivative: bool,
    ) {
        let mut line = vec![0.0; n];
        for k in 0..n1 {
            for j in 0..n2 {
                let base = k * offset1 + j * offset2;
                for (i, v) in line.iter_mut().enumerate() {
                    *v = self.buf[base + i * stride];
                }
                for i in 0..n {
                    let before1 = if i >= 1 { line[i - 1] } else { 0.0 };
                    let before2 = if i >= 2 { line[i - 2] } else { 0.0 };
                    let after1 = line.get(i + 1).copied().unwrap_or(0.0);
                    let after2 = line.get(i + 2).copied().unwrap_or(0.0);
                    self.buf[base + i * stride] = if derivative {
                        0.25 * (after1 - before1) + 0.125 * (after2 - before2)
                    } else {
                        let center = line[i] * 0.375;
                        let near = 0.25 * (after1 + before1);
                        let far = 0.0625 * (after2 + before2);
                        if i == 0 || i == n - 1 {
                            center + (near + far)
                        } else if i == 1 || i == n - 2 {
                            (center + far) + near
                        } else {
                            (center + near) + far
                        }
                    };
                }
            }
        }
    }

    fn blur(&mut self) {
        let ox = self.z;
        let oy = self.x * self.z;
        self.blur_axis(1, oy, ox, self.z, self.y, self.x, false);
        self.blur_axis(1, ox, oy, self.z, self.x, self.y, false);
        self.blur_axis(ox, oy, 1, self.x, self.y, self.z, true);
    }

    fn slice(&self, input: &[f32], output: &mut [f32], w: usize, h: usize, detail: f32) {
        let ox = self.z;
        let oy = self.x * self.z;
        let norm = self.range * (detail * -0.04);
        for j in 0..h {
            let (yi, yf, my) = coord(j as f32, self.spatial_inv, self.y);
            for i in 0..w {
                let pixel = 4 * (j * w + i);
                let l = input[pixel];
                let (xi, xf, mx) = coord(i as f32, self.spatial_inv, self.x);
                let (zi, zf, mz) = coord(l, self.range_inv, self.z);
                let gi = yi * oy + xi * ox + zi;
                let b = &self.buf;
                let z0 = ((b[gi] * mx + b[gi + ox] * xf) * my
                    + (b[gi + oy] * mx + b[gi + ox + oy] * xf) * yf)
                    * mz;
                let z1 = ((b[gi + 1] * mx + b[gi + ox + 1] * xf) * my
                    + (b[gi + oy + 1] * mx + b[gi + ox + oy + 1] * xf) * yf)
                    * zf;
                let sum = z0 + z1;
                output[pixel..pixel + 4].copy_from_slice(&input[pixel..pixel + 4]);
                output[pixel] = (l + norm * sum).max(0.0);
            }
        }
    }
}

pub(crate) fn process(
    input: &[f32],
    output: &mut [f32],
    w: usize,
    h: usize,
    p: &Params,
    scale: f32,
) {
    if w == 0 || h == 0 {
        return;
    }
    let mut grid = Grid::new(w, h, p.sigma_s / scale, p.sigma_r);
    grid.splat(input, w, h);
    grid.blur();
    grid.slice(input, output, w, h, p.detail);
}
