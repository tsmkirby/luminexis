// Copyright (C) 2016-2026 darktable developers.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bilateral grid arithmetic following the shipped darktable CPU lowering.

mod float_mode;
pub use float_mode::FloatMode;

/// Logical splat partition and floating-point mode of the two shipped gates.
#[derive(Clone, Copy)]
pub enum Oracle {
    LocalContrast,
    LocalContrastSingleThread,
    ShadowsHighlights,
}

#[derive(Clone, Copy)]
struct Coordinate {
    index: usize,
    fraction: f32,
    complement: f32,
}

#[inline]
fn coordinate(value: f32, size: usize) -> Coordinate {
    let value = value.max(0.0).min((size - 1) as f32);
    // The clamp makes the value finite and limits it to the grid dimension.
    let index = unsafe { value.to_int_unchecked::<i32>() }.min((size - 2) as i32);
    Coordinate {
        index: index as usize,
        fraction: value - index as f32,
        complement: (1.0 - value) + index as f32,
    }
}

pub struct Grid {
    x: usize,
    y: usize,
    z: usize,
    range: f32,
    range_inv: f32,
    xs: Vec<Coordinate>,
    ys: Vec<Coordinate>,
    values: Vec<f32>,
    oracle: Oracle,
    denormals: u32,
}

impl Grid {
    /// Build and blur a grid from a nonempty interleaved Labx image.
    pub fn new(
        input: &[f32],
        width: usize,
        height: usize,
        sigma_s: f32,
        sigma_r: f32,
        oracle: Oracle,
    ) -> Self {
        assert!(width > 0 && height > 0);
        assert_eq!(input.len(), width * height * 4);
        let denormals = match oracle {
            Oracle::LocalContrast | Oracle::LocalContrastSingleThread => FloatMode::denormals(),
            Oracle::ShadowsHighlights => FloatMode::flushed_denormals(),
        };
        let _mode = FloatMode::with_denormals(denormals);
        let sigma_s = sigma_s.max(0.5);
        let x = (width as f32 / sigma_s).round().clamp(4.0, 3000.0);
        let y = (height as f32 / sigma_s).round().clamp(4.0, 3000.0);
        let z = if sigma_r == 0.0 {
            // The shipped lroundf(infinity) path clamps to four.
            4.0
        } else {
            (100.0 / sigma_r).round().clamp(4.0, 50.0)
        };
        let spatial = (width as f32 / x).max(height as f32 / y);
        let range = 100.0 / z;
        let spatial_inv = 1.0 / spatial;
        let range_inv = 1.0 / range;
        let x = (width as f32 * spatial_inv).ceil() as usize + 1;
        let y = (height as f32 * spatial_inv).ceil() as usize + 1;
        let z = (100.0 * range_inv).ceil() as usize + 1;
        // Store X offsets in grid elements so the hot loops can add Z directly.
        let xs = (0..width)
            .map(|i| {
                let mut coord = coordinate(i as f32 * spatial_inv, x);
                coord.index *= z;
                coord
            })
            .collect();
        let ys = (0..height)
            .map(|i| coordinate(i as f32 * spatial_inv, y))
            .collect();
        let mut grid = Self {
            x,
            y,
            z,
            range,
            range_inv,
            xs,
            ys,
            values: Vec::new(),
            oracle,
            denormals,
        };
        grid.splat(input, spatial, spatial_inv);
        grid.blur();
        grid
    }

    fn splat(&mut self, input: &[f32], spatial: f32, spatial_inv: f32) {
        let width = self.xs.len();
        let height = self.ys.len();
        let stride = self.x * self.z;
        let slices = match self.oracle {
            Oracle::LocalContrast => 6,
            Oracle::LocalContrastSingleThread | Oracle::ShadowsHighlights => 1,
        };
        let slice_height = height.div_ceil(slices);
        let rows = if slices == 1 {
            self.y
        } else {
            self.y.div_ceil(slices) + 2
        };
        let destrow = |slice| ((slice * slice_height) as f32 * spatial_inv) as usize;
        let mut values = vec![0.0; slices * rows * stride];
        let inv_sigma2 = 1.0 / (spatial * spatial);

        // A grid row receives pixels whose base row is that row or the
        // preceding row. Each worker visits just those source rows in raster
        // order within the original logical slice. At a band boundary both
        // workers read the same pixels, but update different corners.
        lx_par::par_bands_mut(&mut values, stride, 2, |mut start, mut band| {
            let _mode = FloatMode::with_denormals(self.denormals);
            while !band.is_empty() {
                let slice = start / rows;
                let local_start = start % rows;
                let count = (rows - local_start).min(band.len() / stride);
                let (local, rest) = band.split_at_mut(count * stride);
                let first = (slice * slice_height).min(height);
                let end = (first + slice_height).min(height);
                let y0 = destrow(slice) + local_start;
                let y1 = y0 + count;
                let ys = &self.ys[first..end];
                let begin = ys.partition_point(|y| y.index + 1 < y0);
                let end = ys.partition_point(|y| y.index < y1);
                for (j, y) in ys[begin..end].iter().enumerate() {
                    let image_row = first + begin + j;
                    let src = &input[image_row * width * 4..][..width * 4];
                    let wy0 = inv_sigma2 * (y.complement * 100.0);
                    let wy1 = inv_sigma2 * (y.fraction * 100.0);
                    if y.index < y0 {
                        self.splat_row::<false, true>(src, local, 0, wy0, wy1);
                    } else {
                        let base = (y.index - y0) * stride;
                        if y.index + 1 == y1 {
                            self.splat_row::<true, false>(src, local, base, wy0, wy1);
                        } else {
                            self.splat_row::<true, true>(src, local, base, wy0, wy1);
                        }
                    }
                }
                start += count;
                band = rest;
            }
        });

        // Preserve darktable's in-place six-slice merge, including its clearing
        // of consumed partial rows within the final grid.
        for slice in 1..slices {
            for row in 0..rows {
                let src = slice * rows + row;
                let dst = destrow(slice) + row;
                if dst >= slices * rows {
                    continue;
                }
                for i in 0..stride {
                    values[dst * stride + i] += values[src * stride + i];
                }
                if src < self.y {
                    values[src * stride..][..stride].fill(0.0);
                }
            }
        }
        values.truncate(self.y * stride);
        self.values = values;
    }

    #[inline]
    fn splat_row<const LOWER: bool, const UPPER: bool>(
        &self,
        src: &[f32],
        local: &mut [f32],
        base: usize,
        wy0: f32,
        wy1: f32,
    ) {
        let stride = self.x * self.z;
        let upper = if LOWER { base + stride } else { base };
        for (pixel, x) in src.chunks_exact(4).zip(&self.xs) {
            let z = coordinate(pixel[0] * self.range_inv, self.z);
            let i = x.index + z.index;
            if LOWER {
                splat_pair(local, base + i, wy0 * x.complement, z);
                splat_pair(local, base + i + self.z, wy0 * x.fraction, z);
            }
            if UPPER {
                splat_pair(local, upper + i, wy1 * x.complement, z);
                splat_pair(local, upper + i + self.z, wy1 * x.fraction, z);
            }
        }
    }

    fn blur(&mut self) {
        let row_len = self.x * self.z;
        lx_par::par_bands_mut(&mut self.values, row_len, 2, |_, band| {
            let _mode = FloatMode::with_denormals(self.denormals);
            for row in band.chunks_exact_mut(row_len) {
                for z in 0..self.z {
                    let mut before1 = 0.0;
                    let mut before2 = 0.0;
                    for x in 0..self.x {
                        let at = x * self.z + z;
                        let current = row[at];
                        let after1 = if x + 1 < self.x {
                            row[at + self.z]
                        } else {
                            0.0
                        };
                        let after2 = if x + 2 < self.x {
                            row[at + 2 * self.z]
                        } else {
                            0.0
                        };
                        row[at] = smooth(current, before1, before2, after1, after2, x, self.x);
                        before2 = before1;
                        before1 = current;
                    }
                }
            }
        });

        // Split each row into the same column ranges, so each strip can
        // traverse its Y lines in-place without aliasing another worker.
        let strip_width = row_len.div_ceil(lx_par::threads() * 4).max(32);
        let mut strips: Vec<_> = (0..row_len.div_ceil(strip_width))
            .map(|_| Vec::with_capacity(self.y))
            .collect();
        for row in self.values.chunks_exact_mut(row_len) {
            for (strip, columns) in strips.iter_mut().zip(row.chunks_mut(strip_width)) {
                strip.push(columns);
            }
        }
        lx_par::par_bands_mut(&mut strips, 1, 1, |_, band| {
            let _mode = FloatMode::with_denormals(self.denormals);
            for rows in band {
                for col in 0..rows[0].len() {
                    let mut before1 = 0.0;
                    let mut before2 = 0.0;
                    for y in 0..rows.len() {
                        let current = rows[y][col];
                        let after1 = rows.get(y + 1).map_or(0.0, |row| row[col]);
                        let after2 = rows.get(y + 2).map_or(0.0, |row| row[col]);
                        rows[y][col] =
                            smooth(current, before1, before2, after1, after2, y, rows.len());
                        before2 = before1;
                        before1 = current;
                    }
                }
            }
        });

        lx_par::par_bands_mut(&mut self.values, row_len, 2, |_, band| {
            let _mode = FloatMode::with_denormals(self.denormals);
            for line in band.chunks_exact_mut(self.z) {
                let mut before1 = 0.0;
                let mut before2 = 0.0;
                for z in 0..line.len() {
                    let current = line[z];
                    let after1 = line.get(z + 1).copied().unwrap_or(0.0);
                    let after2 = line.get(z + 2).copied().unwrap_or(0.0);
                    line[z] = 0.25 * (after1 - before1) + 0.125 * (after2 - before2);
                    before2 = before1;
                    before1 = current;
                }
            }
        });
    }

    /// Slice each pixel and optionally combine the resulting L with its Labx input.
    pub fn slice(
        &self,
        input: &[f32],
        output: &mut [f32],
        detail: f32,
        apply: impl Fn([f32; 4], f32) -> [f32; 4] + Sync + Send,
    ) {
        let _mode = FloatMode::with_denormals(self.denormals);
        let row = self.xs.len() * 4;
        assert_eq!(input.len(), self.ys.len() * row);
        assert_eq!(output.len(), input.len());
        let ox = self.z;
        let oy = self.x * ox;
        let norm = self.range * (detail * -0.04);
        lx_par::par_bands_mut(output, row, 2, |start, band| {
            let _mode = FloatMode::with_denormals(self.denormals);
            for (j, dst) in band.chunks_exact_mut(row).enumerate() {
                let y = self.ys[start + j];
                let src = &input[(start + j) * row..][..row];
                let top = &self.values[y.index * oy..][..oy];
                let bottom = &self.values[(y.index + 1) * oy..][..oy];
                for ((src, dst), x) in src
                    .chunks_exact(4)
                    .zip(dst.chunks_exact_mut(4))
                    .zip(&self.xs)
                {
                    let z = coordinate(src[0] * self.range_inv, self.z);
                    let i = x.index + z.index;
                    let j = i + ox;
                    let sum = interpolate(top, bottom, i, j, *x, y, z);
                    let l = (src[0] + norm * sum).max(0.0);
                    dst.copy_from_slice(&apply([src[0], src[1], src[2], src[3]], l));
                }
            }
        });
    }
}

#[inline]
fn smooth(
    current: f32,
    before1: f32,
    before2: f32,
    after1: f32,
    after2: f32,
    i: usize,
    n: usize,
) -> f32 {
    let center = current * 0.375;
    let near = 0.25 * (after1 + before1);
    let far = 0.0625 * (after2 + before2);
    if i == 0 || i == n - 1 {
        center + (near + far)
    } else if i == 1 || i == n - 2 {
        (center + far) + near
    } else {
        (center + near) + far
    }
}

#[inline]
fn splat_pair(local: &mut [f32], index: usize, weight: f32, z: Coordinate) {
    let pair = &mut local[index..][..2];
    pair[0] += weight * z.complement;
    pair[1] += weight * z.fraction;
}

#[inline]
fn interpolate(
    top: &[f32],
    bottom: &[f32],
    i: usize,
    j: usize,
    x: Coordinate,
    y: Coordinate,
    z: Coordinate,
) -> f32 {
    let a = &top[i..][..2];
    let b = &top[j..][..2];
    let c = &bottom[i..][..2];
    let d = &bottom[j..][..2];

    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        // SAFETY: SSE2 is baseline on x86-64. Each input slice has two
        // readable floats, and MOVQ does not require an aligned address.
        unsafe {
            let load = |pair: &[f32]| _mm_castsi128_ps(_mm_loadl_epi64(pair.as_ptr().cast()));
            let left = _mm_movelh_ps(load(a), load(c));
            let right = _mm_movelh_ps(load(b), load(d));
            let along_x = _mm_add_ps(
                _mm_mul_ps(left, _mm_set1_ps(x.complement)),
                _mm_mul_ps(right, _mm_set1_ps(x.fraction)),
            );
            let weighted_y = _mm_mul_ps(
                along_x,
                _mm_setr_ps(y.complement, y.complement, y.fraction, y.fraction),
            );
            let along_y = _mm_add_ps(weighted_y, _mm_movehl_ps(weighted_y, weighted_y));
            let weighted_z = _mm_mul_ps(along_y, _mm_setr_ps(z.complement, z.fraction, 0.0, 0.0));
            _mm_cvtss_f32(_mm_add_ss(
                weighted_z,
                _mm_shuffle_ps::<0x55>(weighted_z, weighted_z),
            ))
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let at_z = |k: usize| {
            (a[k] * x.complement + b[k] * x.fraction) * y.complement
                + (c[k] * x.complement + d[k] * x.fraction) * y.fraction
        };
        at_z(0) * z.complement + at_z(1) * z.fraction
    }
}
