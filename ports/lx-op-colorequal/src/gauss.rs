//! Young–van Vliet / Deriche IIR Gaussian, `common/gaussian.c` order 0 and
//! `dt_gaussian_mean_blur` (`common/gaussian.h:62-78`).
//!
//! Vertical forward, add backward, then horizontal forward, add backward.
//! Endpoint samples and each recursion input are `CLAMPF`'d at ±1e9. `ema2` is a
//! separate `expf(-2*alpha)`, not `ema*ema`. In-place: the vertical pass reads
//! the source and writes a temporary; the horizontal pass reads the temporary
//! and writes the source.

use crate::crt::{self, clampf};
use crate::parbuf::{Scratch, SyncBuf};

pub(crate) fn params(sigma: f32) -> [f32; 8] {
    // `_compute_gauss_params`, `DT_IOP_GAUSSIAN_ZERO` (`gaussian.c:29-87`).
    let alpha = 1.695 / sigma;
    let ema = crt::exp(-alpha);
    let ema2 = crt::exp(-2.0 * alpha);
    let b1 = -2.0 * ema;
    let b2 = ema2;
    // gaussian.gimple:2444?2540, the emitted coefficient association.
    let k = (1.0 - ema) * (1.0 - ema) / (-((-2.0 * alpha) * ema) - ema2 + 1.0);
    let a0 = k;
    let a1 = k * ((alpha - 1.0) * ema);
    let a2 = k * ((alpha + 1.0) * ema);
    let a3 = -k * ema2;
    let coefp = (a0 + a1) / (b1 + (1.0 + b2));
    let coefn = (a2 + a3) / (b1 + (1.0 + b2));
    [a0, a1, a2, a3, b1, b2, coefp, coefn]
}

/// The limit of `CLAMPF` on each recursion input.
const RANGE: f32 = 1.0e9;
/// Lanes of a vertical and of a horizontal step. Each is a multiple of every
/// channel count, so lane `k` always holds channel `k % ch`.
const COLUMN_LANES: usize = 64;
const ROW_LANES: usize = 16;

/// Both recursions over `n` steps of `L` neighbouring, independent lanes. A
/// lane runs in serial order with the arithmetic of a single sample.
///
/// The four-channel vector recurrence and lane zero of the general loop pair
/// each forward term with its feedback term; other general lanes group input
/// and feedback sums separately (gaussian.gimple:2?2339, 2909?3680). `TWO` is
/// the two-channel case, where that alternates.
///
/// SAFETY: for C == L each of n nonempty steps owns L consecutive lanes.
/// For C < L the strides separate L/C independent rows of n pixels with
/// C channels. The destination must be exclusive and disjoint from src.
#[inline(always)]
unsafe fn recurse<const L: usize, const TWO: bool, const C: usize>(
    src: *const f32, src_step: usize, dst: *mut f32, dst_step: usize, n: usize, c: &[f32; 8],
) {
    let [a0, a1, a2, a3, b1, b2, coefp, coefn] = *c;
    let read = |i: usize| -> [f32; L] {
        if C == L { return unsafe { src.add(i * src_step).cast::<[f32; L]>().read() }; }
        let mut pixel = [0.; L];
        for r in 0..L / C {
            unsafe { std::ptr::copy_nonoverlapping(src.add(r * src_step + i * C), pixel.as_mut_ptr().add(r * C), C) };
        }
        pixel
    };
    let mut xp = read(0);
    let mut yb = [0.0f32; L];
    for k in 0..L {
        xp[k] = clampf(xp[k], -RANGE, RANGE);
        yb[k] = xp[k] * coefp;
    }
    let mut yp = yb;
    for i in 0..n {
        let mut xc = read(i);
        let mut yc = [0.0f32; L];
        for k in 0..L {
            xc[k] = clampf(xc[k], -RANGE, RANGE);
            let paired = (a0 * xc[k] - b1 * yp[k]) + (a1 * xp[k] - b2 * yb[k]);
            let grouped = (a0 * xc[k] + a1 * xp[k]) - (b1 * yp[k] + b2 * yb[k]);
            yc[k] = if TWO && k % 2 == 1 { grouped } else { paired };
        }
        if C == L {
            unsafe { dst.add(i * dst_step).cast::<[f32; L]>().write(yc) };
        } else {
            for r in 0..L / C {
                unsafe { std::ptr::copy_nonoverlapping(yc.as_ptr().add(r * C), dst.add(r * dst_step + i * C), C) };
            }
        }
        xp = xc;
        yb = yp;
        yp = yc;
    }
    let mut xn = read(n - 1);
    let mut yn = [0.0f32; L];
    for k in 0..L {
        xn[k] = clampf(xn[k], -RANGE, RANGE);
        yn[k] = xn[k] * coefn;
    }
    let mut xa = xn;
    let mut ya = yn;
    for i in (0..n).rev() {
        let mut xc = read(i);
        let mut yc = [0.0f32; L];
        for k in 0..L {
            xc[k] = clampf(xc[k], -RANGE, RANGE);
            let paired = (a2 * xn[k] - b1 * yn[k]) + (a3 * xa[k] - b2 * ya[k]);
            let grouped = (a2 * xn[k] + a3 * xa[k]) - (b1 * yn[k] + b2 * ya[k]);
            yc[k] = if TWO && k % 2 == 1 { grouped } else { paired };
        }
        for r in 0..L / C {
            let offset = if C == L { i * dst_step } else { r * dst_step + i * C };
            for k in 0..C {
                unsafe { *dst.add(offset + k) += yc[r * C + k] };
            }
        }
        xa = xn;
        xn = xc;
        ya = yn;
        yn = yc;
    }
}

/// [`recurse`] with 256-bit registers where the processor has them. The
/// operations and so the results are the same.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn recurse_avx2<const L: usize, const TWO: bool>(
    src: *const f32, src_step: usize, dst: *mut f32, dst_step: usize, n: usize, c: &[f32; 8],
) {
    unsafe { recurse::<L, TWO, L>(src, src_step, dst, dst_step, n, c) }
}

/// SAFETY: as [`recurse`].
unsafe fn run<const L: usize>(
    two: bool, src: *const f32, src_step: usize, dst: *mut f32, dst_step: usize, n: usize, c: &[f32; 8],
) {
    unsafe {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            return if two {
                recurse_avx2::<L, true>(src, src_step, dst, dst_step, n, c)
            } else {
                recurse_avx2::<L, false>(src, src_step, dst, dst_step, n, c)
            };
        }
        if two {
            recurse::<L, true, L>(src, src_step, dst, dst_step, n, c)
        } else {
            recurse::<L, false, L>(src, src_step, dst, dst_step, n, c)
        }
    }
}

/// Widest Gaussian that [`narrow_blur`] treats as no blur at all.
const NO_BLUR_SIGMA: f32 = 0.05;

/// One-channel [`mean_blur`] that skips the recursion when it cannot matter.
/// Up to [`NO_BLUR_SIGMA`] a neighbour's weight is at most 7e-14, far below
/// `f32` precision, while the recursion runs on slow subnormal numbers. The
/// input limit, which also replaces NaN, still applies. Wider blurs, such as
/// those of a larger effect radius, are the full [`mean_blur`].
pub fn narrow_blur(buf: &mut [f32], scratch: &mut Scratch, width: i32, height: i32, sigma: f32) {
    if !(sigma <= NO_BLUR_SIGMA) {
        return mean_blur(buf, scratch, width, height, 1, sigma);
    }
    if width <= 0 || height <= 0 {
        return;
    }
    let n = width as usize * height as usize;
    if buf.len() < n {
        return;
    }
    let out = SyncBuf::from_mut(&mut buf[..n]);
    lx_par::par_index(n, 16_384, |k| {
        // SAFETY: each worker owns its own elements.
        unsafe { *out.at(k) = clampf(*out.at(k), -RANGE, RANGE) };
    });
}

/// In-place blur. `ch` is 1, 2 or 4. A non-positive size leaves `buf` unchanged
/// (the C helpers require a positive intermediate; a zero-size downsample is
/// undefined upstream).
pub fn mean_blur(buf: &mut [f32], scratch: &mut Scratch, width: i32, height: i32, ch: i32, sigma: f32) {
    if width <= 0 || height <= 0 || ch <= 0 {
        return;
    }
    let cu = ch.min(4) as usize;
    assert!(cu != 3, "one, two or four channels");
    let hu = height as usize;
    let row = width as usize * cu;
    let n = row * hu;
    if buf.len() < n {
        return;
    }
    let coefficients = params(sigma);
    let c = &coefficients;
    let two = cu == 2;
    let mut temp = scratch.take(n);
    // Small pictures stay on the calling thread.
    let min = if n <= 16_384 { usize::MAX } else { 1 };

    let out = SyncBuf::from_mut(&mut temp);
    lx_par::par_index(row.div_ceil(COLUMN_LANES), min, |block| {
        // SAFETY: each block exclusively owns these columns.
        unsafe { columns(buf, &out, block, row, hu, two, c) };
    });

    // Walk the same pixel in independent rows directly. Packing and
    // unpacking a full pair of transposed strips dominated narrow blurs.
    match cu {
        1 => horizontal::<1, false>(&temp, &mut buf[..n], width as usize, hu, min, c),
        2 => horizontal::<2, true>(&temp, &mut buf[..n], width as usize, hu, min, c),
        4 => horizontal::<4, false>(&temp, &mut buf[..n], width as usize, hu, min, c),
        _ => unreachable!(),
    }
    scratch.give(temp);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn rows_avx2<const C: usize, const TWO: bool>(
    src: *const f32, dst: *mut f32, stride: usize, n: usize, c: &[f32; 8],
) {
    unsafe { recurse::<ROW_LANES, TWO, C>(src, stride, dst, stride, n, c) }
}

fn horizontal<const C: usize, const TWO: bool>(
    src: &[f32], output: &mut [f32], steps: usize, height: usize, min: usize, c: &[f32; 8],
) {
    let rows = ROW_LANES / C;
    let out = SyncBuf::from_mut(output);
    lx_par::par_index(height.div_ceil(rows), min, |group| {
        // SAFETY: distinct groups write disjoint rows.
        unsafe { row_group::<C, TWO>(src, &out, steps, height, group, c) };
    });
}

// SAFETY: each call owns a valid group of rows in a matching destination.
unsafe fn row_group<const C: usize, const TWO: bool>(
    src: &[f32], out: &SyncBuf<'_>, steps: usize, height: usize, group: usize, c: &[f32; 8],
) {
    let rows = ROW_LANES / C;
    let row = steps * C;
    let first = group * rows;
    let count = rows.min(height - first);
    // SAFETY: this group owns count complete rows. A partial group
    // uses one pixel at a time and never touches a missing row.
    unsafe {
        let from = src.as_ptr().add(first * row);
        let to = out.ptr().add(first * row);
        if count == rows {
            #[cfg(target_arch = "x86_64")]
            if std::arch::is_x86_feature_detected!("avx2") {
                return rows_avx2::<C, TWO>(from, to, row, steps, c);
            }
            recurse::<ROW_LANES, TWO, C>(from, row, to, row, steps, c);
        } else {
            for r in 0..count {
                recurse::<C, TWO, C>(from.add(r * row), C, to.add(r * row), C, steps, c);
            }
        }
    }
}

// SAFETY: the caller owns this column block for all rows of the destination.
// All lane groups start on an even boundary for two-channel rounding.
unsafe fn columns(
    src: &[f32], out: &SyncBuf<'_>, block: usize, row: usize, height: usize,
    two: bool, c: &[f32; 8],
) {
    let mut first = block * COLUMN_LANES;
    let end = row.min(first + COLUMN_LANES);
    macro_rules! scan {
        ($lanes:expr) => {
            while end - first >= $lanes {
                unsafe {
                    run::<$lanes>(two, src.as_ptr().add(first), row,
                        out.ptr().add(first), row, height, c);
                }
                first += $lanes;
            }
        };
    }
    scan!(COLUMN_LANES);
    scan!(16);
    scan!(8);
    scan!(2);
    scan!(1);
}

/// Schedule a UV pair and four moments together. The two recurrences
/// have different arithmetic, so keep their own lane layout in each job.
pub fn mean_pair(pair: &mut [f32], quad: &mut [f32], scratch: &mut Scratch,
    w: i32, h: i32, sigma: f32,
) {
    let (w, h) = (w as usize, h as usize);
    assert_eq!(pair.len(), w * h * 2);
    assert_eq!(quad.len(), w * h * 4);
    let c = params(sigma);
    let mut p = scratch.take(pair.len());
    let mut q = scratch.take(quad.len());
    let min = if pair.len() <= 16_384 { usize::MAX } else { 1 };
    let (po, qo) = (SyncBuf::from_mut(&mut p), SyncBuf::from_mut(&mut q));
    // Queue independent blocks from both planes at once. Grouping a
    // pair block with two quad blocks left too few jobs at Fit.
    let split = (2 * w).div_ceil(COLUMN_LANES);
    lx_par::par_index(split + (4 * w).div_ceil(COLUMN_LANES), min, |i| unsafe {
        // SAFETY: each job owns one column block in one destination.
        if i < split {
            columns(pair, &po, i, 2 * w, h, true, &c);
        } else {
            columns(quad, &qo, i - split, 4 * w, h, false, &c);
        }
    });
    let (po, qo) = (SyncBuf::from_mut(pair), SyncBuf::from_mut(quad));
    let split = h.div_ceil(ROW_LANES / 2);
    lx_par::par_index(split + h.div_ceil(ROW_LANES / 4), min, |i| unsafe {
        // SAFETY: each job owns one group of rows in one destination.
        if i < split {
            row_group::<2, true>(&p, &po, w, h, i, &c);
        } else {
            row_group::<4, false>(&q, &qo, w, h, i - split, &c);
        }
    });
    scratch.give(p);
    scratch.give(q);
}

#[cfg(test)]
mod tests {
    #[test]
    fn paired_scans_match_separate_planes() {
        for (w, h) in [(1, 1), (31, 13), (339, 227)] {
            let mut scratch = Scratch::new(w * h);
            let mut p = correction(w * 2, h);
            let mut q = correction(w * 4, h);
            p[0] = -0.;
            q[1] = f32::NAN;
            let (mut a, mut b) = (p.clone(), q.clone());
            super::mean_blur(&mut p, &mut scratch, w as i32, h as i32, 2, 0.5);
            super::mean_blur(&mut q, &mut scratch, w as i32, h as i32, 4, 0.5);
            super::mean_pair(&mut a, &mut b, &mut scratch, w as i32, h as i32, 0.5);
            assert!(a.iter().chain(&b).zip(p.iter().chain(&q)).all(|(x, y)| x.to_bits() == y.to_bits()));
        }
    }

    /// A picture of hard edges and noise in the range of the brightness
    /// correction, large enough to run on several threads.
    fn correction(w: usize, h: usize) -> Vec<f32> {
        let mut seed = 0x9e37_79b9u32;
        (0..w * h)
            .map(|k| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let edge = if (k % w / 7 + k / w / 5) % 2 == 0 { 1.0 } else { -1.0 };
                edge * (seed as f32 / u32::MAX as f32)
            })
            .collect()
    }

    #[test]
    fn narrow_blur_equals_the_full_blur_up_to_the_limit() {
        let (w, h) = (331usize, 217usize);
        let source = correction(w, h);
        for sigma in [0.02f32, 0.03, 0.04, 0.05, 0.1 * 0.5] {
            let (mut full, mut got) = (source.clone(), source.clone());
            let mut scratch = Scratch::new(w * h);
            super::mean_blur(&mut full, &mut scratch, w as i32, h as i32, 1, sigma);
            super::narrow_blur(&mut got, &mut scratch, w as i32, h as i32, sigma);
            let worst = full.iter().zip(&got).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            println!("sigma {sigma}: worst difference {worst:e}");
            assert!(worst <= 1.0e-12, "sigma {sigma}: {worst:e}");
        }
    }

    #[test]
    fn narrow_blur_is_the_full_blur_above_the_limit() {
        let (w, h) = (331usize, 217usize);
        let source = correction(w, h);
        for sigma in [0.050_000_004f32, 0.1, 0.2, 0.3, 0.8, 1.6] {
            let (mut full, mut got) = (source.clone(), source.clone());
            let mut scratch = Scratch::new(w * h);
            super::mean_blur(&mut full, &mut scratch, w as i32, h as i32, 1, sigma);
            super::narrow_blur(&mut got, &mut scratch, w as i32, h as i32, sigma);
            assert!(full.iter().zip(&got).all(|(a, b)| a.to_bits() == b.to_bits()), "sigma {sigma}");
        }
    }

    #[test]
    fn narrow_blur_keeps_the_input_limit() {
        let mut got = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.25];
        super::narrow_blur(&mut got, &mut Scratch::new(4), 2, 2, 0.02);
        assert_eq!(got, [-1.0e9, 1.0e9, -1.0e9, 0.25]);
    }

    use super::*;

    /// The blur one column and one row at a time, which the DLL captures and
    /// fixtures were first checked with.
    fn single_lane_blur(buf: &mut [f32], width: i32, height: i32, ch: i32, sigma: f32) {
        if width <= 0 || height <= 0 || ch <= 0 {
            return;
        }
        let ch = ch.min(4);
        let cu = ch as usize;
        let wu = width as usize;
        let hu = height as usize;
        let n = wu * hu * cu;
        if buf.len() < n {
            return;
        }
        let range = 1.0e9;
        let [a0, a1, a2, a3, b1, b2, coefp, coefn] = params(sigma);
        let mut temp = vec![0.0f32; n];

        // Columns are independent. Each column keeps the serial IIR order.
        let temp_sync = crate::parbuf::SyncBuf::from_mut(&mut temp);

        // The four-channel vector recurrence and lane zero of the general loop
        // pair each forward term with its feedback term; other general lanes
        // group input and feedback sums separately (gaussian.gimple:2?2339, 2909?3680).
        lx_par::par_index(wu, 16, |i| {
            // SAFETY: vertical pass reads buf and writes a disjoint column of temp.
            let mut xp = [0.0f32; 4];
            let mut yb = [0.0f32; 4];
            let mut yp = [0.0f32; 4];
            for k in 0..cu {
                xp[k] = clampf(buf[i * cu + k], -range, range);
                yb[k] = xp[k] * coefp;
                yp[k] = yb[k];
            }
            for j in 0..hu {
                let offset = (j * wu + i) * cu;
                for k in 0..cu {
                    let xc = clampf(buf[offset + k], -range, range);
                    let yc = if cu == 4 || k == 0 {
                        (a0 * xc - b1 * yp[k]) + (a1 * xp[k] - b2 * yb[k])
                    } else {
                        (a0 * xc + a1 * xp[k]) - (b1 * yp[k] + b2 * yb[k])
                    };
                    unsafe { *temp_sync.at(offset + k) = yc };
                    xp[k] = xc;
                    yb[k] = yp[k];
                    yp[k] = yc;
                }
            }
            let mut xn = [0.0f32; 4];
            let mut xa = [0.0f32; 4];
            let mut yn = [0.0f32; 4];
            let mut ya = [0.0f32; 4];
            let edge = ((hu - 1) * wu + i) * cu;
            for k in 0..cu {
                xn[k] = clampf(buf[edge + k], -range, range);
                xa[k] = xn[k];
                yn[k] = xn[k] * coefn;
                ya[k] = yn[k];
            }
            for j in (0..hu).rev() {
                let offset = (j * wu + i) * cu;
                for k in 0..cu {
                    let xc = clampf(buf[offset + k], -range, range);
                    let yc = if cu == 4 || k == 0 {
                        (a2 * xn[k] - b1 * yn[k]) + (a3 * xa[k] - b2 * ya[k])
                    } else {
                        (a2 * xn[k] + a3 * xa[k]) - (b1 * yn[k] + b2 * ya[k])
                    };
                    xa[k] = xn[k];
                    xn[k] = xc;
                    ya[k] = yn[k];
                    yn[k] = yc;
                    unsafe { *temp_sync.at(offset + k) += yc };
                }
            }
        });

        let buf_sync = crate::parbuf::SyncBuf::from_mut(buf);
        lx_par::par_index(hu, 8, |j| {
            // SAFETY: horizontal pass reads temp and writes a disjoint row of buf.
            let mut xp = [0.0f32; 4];
            let mut yb = [0.0f32; 4];
            let mut yp = [0.0f32; 4];
            let row0 = j * wu * cu;
            for k in 0..cu {
                xp[k] = clampf(temp[row0 + k], -range, range);
                yb[k] = xp[k] * coefp;
                yp[k] = yb[k];
            }
            for i in 0..wu {
                let offset = (j * wu + i) * cu;
                for k in 0..cu {
                    let xc = clampf(temp[offset + k], -range, range);
                    let yc = if cu == 4 || k == 0 {
                        (a0 * xc - b1 * yp[k]) + (a1 * xp[k] - b2 * yb[k])
                    } else {
                        (a0 * xc + a1 * xp[k]) - (b1 * yp[k] + b2 * yb[k])
                    };
                    unsafe { *buf_sync.at(offset + k) = yc };
                    xp[k] = xc;
                    yb[k] = yp[k];
                    yp[k] = yc;
                }
            }
            let mut xn = [0.0f32; 4];
            let mut xa = [0.0f32; 4];
            let mut yn = [0.0f32; 4];
            let mut ya = [0.0f32; 4];
            let edge = ((j + 1) * wu - 1) * cu;
            for k in 0..cu {
                xn[k] = clampf(temp[edge + k], -range, range);
                xa[k] = xn[k];
                yn[k] = xn[k] * coefn;
                ya[k] = yn[k];
            }
            for i in (0..wu).rev() {
                let offset = (j * wu + i) * cu;
                for k in 0..cu {
                    let xc = clampf(temp[offset + k], -range, range);
                    let yc = if cu == 4 || k == 0 {
                        (a2 * xn[k] - b1 * yn[k]) + (a3 * xa[k] - b2 * ya[k])
                    } else {
                        (a2 * xn[k] + a3 * xa[k]) - (b1 * yn[k] + b2 * ya[k])
                    };
                    xa[k] = xn[k];
                    xn[k] = xc;
                    ya[k] = yn[k];
                    yn[k] = yc;
                    unsafe { *buf_sync.at(offset + k) += yc };
                }
            }
        });
    }

    #[test]
    fn blocks_of_lanes_match_single_lanes() {
        let mut seed = 0x2545_f491u32;
        let mut temp = Scratch::new(0);
        for (w, h) in [(1, 1), (1, 9), (9, 1), (3, 5), (16, 16), (17, 33), (65, 8), (300, 210), (1169, 61)] {
            for ch in [1usize, 2, 4] {
                for sigma in [0.02f32, 0.2, 0.5, 1.3, 4.0, 30.0] {
                    let input: Vec<f32> = (0..w * h * ch).map(|i| {
                        seed ^= seed << 13;
                        seed ^= seed >> 17;
                        seed ^= seed << 5;
                        match seed % 97 {
                            0 => f32::from_bits(seed.rotate_left(7)),
                            1 => f32::NAN,
                            2 => -3.0e12,
                            // Long flat areas run into the smallest numbers.
                            _ if i / 700 % 2 == 0 => 0.0,
                            _ => (seed >> 8) as f32 / 16_777_216.0 - 0.3,
                        }
                    }).collect();
                    let mut want = input.clone();
                    single_lane_blur(&mut want, w as i32, h as i32, ch as i32, sigma);
                    let mut got = input;
                    mean_blur(&mut got, &mut temp, w as i32, h as i32, ch as i32, sigma);
                    let differ = got.iter().zip(&want).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
                    assert_eq!(differ, 0, "{w}x{h}x{ch} sigma {sigma}");
                }
            }
        }
    }
}
