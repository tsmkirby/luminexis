// Copyright (C) 2016-2026 darktable developers.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Params;

struct Plane {
    w: usize,
    h: usize,
    first: usize,
    last: usize,
    pixels: Vec<f32>,
}

impl Plane {
    fn new(w: usize, h: usize) -> Self {
        Self::with_rows(w, h, 0, h - 1)
    }

    fn with_rows(w: usize, h: usize, first: usize, last: usize) -> Self {
        Self {
            w,
            h,
            first,
            last,
            pixels: vec![0.0; w * (last - first + 1)],
        }
    }

    fn row(&self, y: usize) -> &[f32] {
        let y = self.row_index(y) - self.first;
        &self.pixels[y * self.w..(y + 1) * self.w]
    }

    fn row_index(&self, y: usize) -> usize {
        y.clamp(self.first, self.last)
    }
}

fn sample(index: usize, pad: usize, len: usize) -> usize {
    index.saturating_sub(pad).min(len - 1)
}

#[derive(Clone, Copy)]
struct Remap<'a> {
    gamma: f32,
    params: &'a Params,
    avx2: bool,
}

fn reduce(input: &Plane, pad: usize, remap: Option<Remap<'_>>) -> Plane {
    let ow = (input.w + 2 * pad).div_ceil(2);
    let oh = (input.h + 2 * pad).div_ceil(2);
    // Ignore the copied outer rows. Beyond either end of the stored rows,
    // every tap sees the same replicated input row.
    let first = ((input.first + pad).saturating_sub(4) / 2 + 1).min(oh - 2);
    let last = ((input.last + pad).div_ceil(2) + 1).min(oh - 2);
    let mut out = Plane::with_rows(ow, oh, first, last);
    lx_par::par_bands_mut(&mut out.pixels, ow, 16, |start, band| {
        let mut vertical = vec![0.0; input.w + 2 * pad];
        let mut cache = remap.map(|_| std::array::from_fn::<_, 5, _>(|_| vec![0.0; input.w]));
        let mut cached = [usize::MAX; 5];
        for (dy, row) in band.chunks_exact_mut(ow).enumerate() {
            let y = 2 * (start + dy + first - 1);
            let indexes = std::array::from_fn(|dy| input.row_index((y + dy).saturating_sub(pad)));
            let [a, b, c, d, e] = if let (Some(cache), Some(remap)) = (&mut cache, remap) {
                // A five-tap window spans at most five consecutive input
                // rows. Distinct rows therefore have different cache slots.
                for y in indexes {
                    let slot = y % 5;
                    if cached[slot] != y {
                        remap_row(
                            input.row(y),
                            &mut cache[slot],
                            remap.gamma,
                            remap.params,
                            remap.avx2,
                            input.w / 4 * 4,
                        );
                        cached[slot] = y;
                    }
                }
                indexes.map(|y| cache[y % 5].as_slice())
            } else {
                indexes.map(|y| input.row(y))
            };
            for (x, v) in vertical[pad..pad + input.w].iter_mut().enumerate() {
                *v = ((a[x] + e[x]) + 2.0 * c[x]) + ((b[x] + c[x]) + d[x]) * 4.0;
            }
            let left = vertical[pad];
            let right = vertical[pad + input.w - 1];
            vertical[..pad].fill(left);
            vertical[pad + input.w..].fill(right);

            // The shipped paired loop uses distinct trees for odd and even
            // output columns. An unpaired final column has its own tree.
            let paired = (ow - 2) & !1;
            for (pair, dst) in row[1..1 + paired].chunks_exact_mut(2).enumerate() {
                let x = pair * 4;
                let a = vertical[x];
                let b = vertical[x + 1];
                let c = vertical[x + 2];
                let d = vertical[x + 3];
                let e = vertical[x + 4];
                let f = vertical[x + 5];
                let g = vertical[x + 6];
                dst[0] = ((4.0 * d + 6.0 * c) + ((a + 4.0 * b) + e)) / 256.0;
                dst[1] = ((c + g) + (4.0 * (d + f) + 6.0 * e)) / 256.0;
            }
            if ow % 2 == 1 {
                let x = 2 * (ow - 3);
                let k = sample(x + 4, pad, input.w);
                let tail = (a[k] + e[k]) + (4.0 * (b[k] + d[k]) + 6.0 * c[k]);
                row[ow - 2] = ((vertical[x] + 4.0 * vertical[x + 1])
                    + (6.0 * vertical[x + 2] + 4.0 * vertical[x + 3])
                    + tail)
                    / 256.0;
            }
            row[0] = row[1];
            row[ow - 1] = row[ow - 2];
        }
    });
    out
}

#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    fn parent(self, full_w: usize, full_h: usize) -> Self {
        fn axis(start: usize, len: usize, full: usize) -> (usize, usize) {
            let max = ((full - 1) & !1) - 1;
            // Expansion clamps the fine coordinate, then reads at most
            // one parent sample on either side of its halved coordinate.
            let first = (start.clamp(1, max) / 2).saturating_sub(1);
            let end = (start + len - 1).clamp(1, max) / 2 + 2;
            (first, end - first)
        }
        let (x, w) = axis(self.x, self.w, full_w);
        let (y, h) = axis(self.y, self.h, full_h);
        Self { x, y, w, h }
    }
}

#[derive(Clone, Copy)]
struct ExpandRows<'a> {
    top: &'a [f32],
    mid: &'a [f32],
    bottom: &'a [f32],
}

impl<'a> ExpandRows<'a> {
    fn new(plane: &'a Plane, y: usize) -> Self {
        Self {
            top: plane.row(y.saturating_sub(1)),
            mid: plane.row(y),
            bottom: plane.row(y + 1),
        }
    }

    #[inline(always)]
    fn expand(self, x: usize, odd_x: bool, odd_y: bool) -> f32 {
        let c = self.mid[x];
        let r = self.mid[x + 1];
        let b = self.bottom[x];
        let br = self.bottom[x + 1];
        match (odd_x, odd_y) {
            (false, false) => {
                let t = self.top[x];
                let l = self.mid[x - 1];
                let center = 6.0 * ((t + l) + (6.0 * c + (b + r)));
                let corners1 = self.top[x - 1] + br;
                let corners2 = self.top[x + 1] + self.bottom[x - 1];
                (corners2 + (corners1 + center)) * (4.0 / 256.0)
            }
            (true, false) => {
                let sum = (self.top[x] + b) + (self.top[x + 1] + br);
                ((24.0 * (c + r) as f64 + 4.0 * sum as f64) * (4.0 / 256.0)) as f32
            }
            (false, true) => {
                let sum = (self.mid[x - 1] + r) + (self.bottom[x - 1] + br);
                ((24.0 * (c + b) as f64 + 4.0 * sum as f64) * (4.0 / 256.0)) as f32
            }
            (true, true) => 0.25 * ((b + r) + (c + br)),
        }
    }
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
fn remap_row(src: &[f32], dst: &mut [f32], g: f32, p: &Params, avx2: bool, vector_end: usize) {
    #[cfg(target_arch = "x86_64")]
    let start = if avx2 {
        // SAFETY: The caller checked AVX2. Both slices have the same length.
        unsafe { remap_avx2(&src[..vector_end], &mut dst[..vector_end], g, p) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let start = {
        let _ = avx2;
        0
    };
    for (i, (&src, dst)) in src.iter().zip(dst).enumerate().skip(start) {
        *dst = curve(src, g, p, i < vector_end);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn remap_avx2(src: &[f32], dst: &mut [f32], g: f32, p: &Params) -> usize {
    use std::arch::x86_64::*;

    let sigma = p.midtone;
    let zero = _mm256_setzero_ps();
    let one = _mm256_set1_ps(1.0);
    let two = _mm256_set1_ps(2.0);
    let gamma = _mm256_set1_ps(g);
    let sigma_vec = _mm256_set1_ps(sigma);
    let twice = _mm256_set1_ps(2.0 * sigma);
    let neg_twice = _mm256_set1_ps(-2.0 * sigma);
    let inv = _mm256_set1_ps((1.0 / sigma) * 0.5);
    let shadow = _mm256_set1_ps(p.sigma_s);
    let highlight = _mm256_set1_ps(p.sigma_r);
    let shadow_quad = _mm256_set1_ps(p.sigma_s + 1.0);
    let highlight_quad = _mm256_set1_ps(-(p.sigma_r + 1.0) * sigma);
    let exp_scale = _mm256_set1_ps((1.0 / (sigma * sigma)) * 17101950.0);
    let exp_bias = _mm256_set1_ps(1065353216.0);
    let detail = _mm256_set1_ps(p.detail);
    let gamma_plus = _mm256_set1_ps(g + sigma);
    let gamma_minus = _mm256_set1_ps(g - sigma);

    for (src, dst) in src.chunks_exact(8).zip(dst.chunks_exact_mut(8)) {
        // SAFETY: Each unaligned load and store is within a complete chunk.
        let v = unsafe { _mm256_loadu_ps(src.as_ptr()) };
        let c = _mm256_sub_ps(v, gamma);
        let neg_c = _mm256_sub_ps(gamma, v);
        let ts = _mm256_min_ps(one, _mm256_max_ps(zero, _mm256_mul_ps(c, inv)));
        let th = _mm256_min_ps(one, _mm256_max_ps(zero, _mm256_mul_ps(neg_c, inv)));
        let s = _mm256_add_ps(
            gamma,
            _mm256_mul_ps(
                _mm256_mul_ps(sigma_vec, ts),
                _mm256_add_ps(
                    _mm256_mul_ps(ts, shadow_quad),
                    _mm256_mul_ps(two, _mm256_sub_ps(one, ts)),
                ),
            ),
        );
        let h = _mm256_sub_ps(
            _mm256_add_ps(gamma, _mm256_mul_ps(highlight_quad, _mm256_mul_ps(th, th))),
            _mm256_mul_ps(_mm256_mul_ps(twice, th), _mm256_sub_ps(one, th)),
        );
        let s_far = _mm256_add_ps(
            gamma_plus,
            _mm256_mul_ps(shadow, _mm256_sub_ps(c, sigma_vec)),
        );
        let h_far = _mm256_add_ps(
            gamma_minus,
            _mm256_mul_ps(highlight, _mm256_add_ps(sigma_vec, c)),
        );
        let mid = _mm256_blendv_ps(h, s, _mm256_cmp_ps::<_CMP_GT_OQ>(c, zero));
        let mid_or_h = _mm256_blendv_ps(mid, h_far, _mm256_cmp_ps::<_CMP_LT_OQ>(c, neg_twice));
        let val = _mm256_blendv_ps(mid_or_h, s_far, _mm256_cmp_ps::<_CMP_GT_OQ>(c, twice));

        // The signed difference product is nonpositive, so the conversion
        // can overflow only on the negative side. Its sentinel and the
        // scalar saturated result both clamp to zero. NaN also clamps to zero.
        let exp_bits = _mm256_cvttps_epi32(_mm256_add_ps(
            _mm256_mul_ps(exp_scale, _mm256_mul_ps(c, neg_c)),
            exp_bias,
        ));
        let exp = _mm256_castsi256_ps(_mm256_max_epi32(exp_bits, _mm256_setzero_si256()));
        let result = _mm256_add_ps(_mm256_mul_ps(_mm256_mul_ps(detail, c), exp), val);
        unsafe { _mm256_storeu_ps(dst.as_mut_ptr(), result) };
    }
    src.len() / 8 * 8
}

fn pyramid(base: Plane, levels: usize, pad: usize) -> Vec<Plane> {
    let mut result = Vec::with_capacity(levels);
    result.push(base);
    for l in 1..levels {
        result.push(reduce(&result[l - 1], if l == 1 { pad } else { 0 }, None));
    }
    result
}

fn remap_pyramid(base: &Plane, levels: usize, pad: usize, remap: Remap<'_>) -> Vec<Plane> {
    let mut result = Vec::with_capacity(levels - 1);
    result.push(reduce(base, pad, Some(remap)));
    for l in 1..levels - 1 {
        result.push(reduce(&result[l - 1], 0, None));
    }
    result
}

struct CollapseLevel<'a> {
    fine: &'a Plane,
    coarse: &'a Plane,
    remapped: &'a [Vec<Plane>],
    gamma: &'a [f32; 6],
    level: usize,
    rect: Rect,
    parent: Rect,
    pad: usize,
}

struct RowRemap<'a> {
    low: &'a mut [f32],
    high: &'a mut [f32],
    params: &'a Params,
    avx2: bool,
}

impl CollapseLevel<'_> {
    fn row(&self, y: usize, scratch: Option<RowRemap<'_>>, write: impl FnMut(usize, f32)) {
        let Self {
            fine,
            coarse,
            remapped,
            gamma,
            level,
            rect,
            parent,
            pad,
        } = *self;
        let mut write = write;
        let full_w = fine.w + 2 * pad;
        let full_h = fine.h + 2 * pad;
        let j = y.clamp(1, ((full_h - 1) & !1) - 1);
        let odd_y = j % 2 != 0;
        let out_rows = ExpandRows::new(coarse, j / 2 - parent.y);
        let remap_rows: [_; 6] =
            std::array::from_fn(|k| ExpandRows::new(&remapped[k][level], j / 2));
        let src_rows: [_; 6] = std::array::from_fn(|k| {
            if level == 0 {
                &[][..]
            } else {
                remapped[k][level - 1].row(y)
            }
        });
        let src = fine.row(y - pad);
        let max_i = ((full_w - 1) & !1) - 1;
        let mut scratch = scratch;
        // A run shares its gamma pair, so its row references and weight
        // denominator can be reused. Finest remaps exist only for this run.
        let mut start = rect.x - pad;
        let end = start + rect.w;
        while start < end {
            let v = src[start];
            let hi = if v >= gamma[3] {
                if v >= gamma[4] {
                    5
                } else {
                    4
                }
            } else if v >= gamma[2] {
                3
            } else if v >= gamma[1] {
                2
            } else {
                1
            };
            let lo = hi - 1;
            let run = &src[start + 1..end];
            let offset = match hi {
                1 => run.iter().position(|&v| v >= gamma[1]),
                5 => run.iter().position(|&v| !(v >= gamma[4])),
                _ => run.iter().position(|&v| !(v >= gamma[lo] && v < gamma[hi])),
            };
            let stop = start + 1 + offset.unwrap_or(run.len());
            let values = &src[start..stop];
            let (f0, f1) = if let Some(RowRemap {
                low,
                high,
                params,
                avx2,
            }) = &mut scratch
            {
                let vector_end = (fine.w / 4 * 4).saturating_sub(start).min(values.len());
                let f0 = &mut low[..values.len()];
                let f1 = &mut high[..values.len()];
                remap_row(values, f0, gamma[lo], params, *avx2, vector_end);
                remap_row(values, f1, gamma[hi], params, *avx2, vector_end);
                (&*f0, &*f1)
            } else {
                (&src_rows[lo][start..stop], &src_rows[hi][start..stop])
            };
            let gap = gamma[hi] - gamma[lo];
            let output_start = start + pad - rect.x;
            for (dx, ((&v, &f0), &f1)) in values.iter().zip(f0).zip(f1).enumerate() {
                let i = (start + dx + pad).clamp(1, max_i);
                let odd_x = i % 2 != 0;
                let ix = i / 2;
                let a = ((v - gamma[lo]) / gap).clamp(0.0, 1.0);
                let l0 = f0 - remap_rows[lo].expand(ix, odd_x, odd_y);
                let l1 = f1 - remap_rows[hi].expand(ix, odd_x, odd_y);
                let expanded = out_rows.expand(ix - parent.x, odd_x, odd_y);
                write(output_start + dx, (expanded + l0 * (1.0 - a)) + l1 * a);
            }
            start = stop;
        }
    }
}

pub(crate) fn process(input: &[f32], output: &mut [f32], w: usize, h: usize, p: &Params) {
    process_window(input, output, w, h, p, [0, 0, w, h]);
}

/// Keep the full reduction and its padding phase. Only expansion and
/// assembly follow the support of the requested Lab rectangle.
pub fn process_window(
    input: &[f32], output: &mut [f32], w: usize, h: usize, p: &Params,
    [left, top, width, height]: [usize; 4],
) {
    assert_eq!(p.mode, crate::Mode::LocalLaplacian);
    assert!(left <= w && width <= w - left && top <= h && height <= h - top);
    assert_eq!(input.len(), w * h * 4);
    assert_eq!(output.len(), width * height * 4);
    if w <= 1 || h <= 1 || width == 0 || height == 0 {
        return;
    }
    let levels = ((usize::BITS - 1 - w.min(h).leading_zeros()) as usize).min(30);
    // Upstream indexes padded[-1] at this size. Preserve input as safe fallback.
    if levels < 2 {
        for (dy, row) in output.chunks_exact_mut(width * 4).enumerate() {
            let offset = ((top + dy) * w + left) * 4;
            row.copy_from_slice(&input[offset..offset + width * 4]);
        }
        return;
    }

    let pad = 1 << (levels - 1);
    let mut base = Plane::new(w, h);
    lx_par::par_bands_mut(&mut base.pixels, w, 16, |start, band| {
        let src = &input[start * w * 4..][..band.len() * 4];
        for (dst, pixel) in band.iter_mut().zip(src.chunks_exact(4)) {
            *dst = pixel[0] * 0.01;
        }
    });

    let mut original = pyramid(base, levels, pad);
    let gamma: [f32; 6] = std::array::from_fn(|k| (k as f32 + 0.5) * (1.0 / 6.0));
    #[cfg(target_arch = "x86_64")]
    let avx2 = std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    let avx2 = false;
    let mut remapped = lx_par::par_map_index(gamma.len(), 1, |k| {
        remap_pyramid(
            &original[0],
            levels,
            pad,
            Remap {
                gamma: gamma[k],
                params: p,
                avx2,
            },
        )
    });

    // Follow the expansion footprint back from the requested output crop.
    let mut rects = Vec::with_capacity(levels);
    rects.push(Rect {
        x: pad + left,
        y: pad + top,
        w: width,
        h: height,
    });
    for l in 0..levels - 2 {
        let halo = if l == 0 { 2 * pad } else { 0 };
        rects.push(rects[l].parent(original[l].w + halo, original[l].h + halo));
    }
    let mut coarse = original.pop().unwrap();
    rects.push(Rect {
        x: 0,
        y: 0,
        w: coarse.w,
        h: coarse.h,
    });
    for l in (1..levels - 1).rev() {
        let rect = rects[l];
        let mut out = Plane::new(rect.w, rect.h);
        let collapse = CollapseLevel {
            fine: &original[l],
            coarse: &coarse,
            remapped: &remapped,
            gamma: &gamma,
            level: l,
            rect,
            parent: rects[l + 1],
            pad: 0,
        };
        lx_par::par_bands_mut(&mut out.pixels, rect.w, 16, |start, band| {
            for (dy, row) in band.chunks_exact_mut(rect.w).enumerate() {
                collapse.row(rect.y + start + dy, None, |x, v| row[x] = v);
            }
        });
        coarse = out;
    }

    let collapse = CollapseLevel {
        fine: &original[0],
        coarse: &coarse,
        remapped: &remapped,
        gamma: &gamma,
        level: 0,
        rect: rects[0],
        parent: rects[1],
        pad,
    };
    lx_par::par_bands_mut(output, width * 4, 16, |start, band| {
        let mut f0 = vec![0.0; width];
        let mut f1 = vec![0.0; width];
        for (dy, row) in band.chunks_exact_mut(width * 4).enumerate() {
            let y = top + start + dy;
            let colors = &input[(y * w + left) * 4..][..width * 4];
            let remap = RowRemap {
                low: &mut f0,
                high: &mut f1,
                params: p,
                avx2,
            };
            collapse.row(pad + y, Some(remap), |x, v| {
                let idx = 4 * x;
                row[idx] = 100.0 * v;
                row[idx + 1..idx + 3].copy_from_slice(&colors[idx + 1..idx + 3]);
            });
        }
    });

    // Release the six large sets of Gaussian planes concurrently.
    lx_par::par_bands_mut(&mut remapped, 1, 1, |_, band| {
        for pyramid in band {
            pyramid.clear();
        }
    });
}
