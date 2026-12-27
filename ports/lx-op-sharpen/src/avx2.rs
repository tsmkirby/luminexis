//! Eight pixels at a time, with the operations and their order of `sharpen_row`.
//!
//! A band keeps the lightness of the rows under the kernel as packed lines, so
//! every input row is picked apart once instead of once per tap.

use crate::{Data, MAXR, red4_products, sharpened};
use lx_vmath::lanes::{F, LANES, f, load, max, pick};
use std::arch::x86_64::*;
use std::cell::RefCell;

thread_local! { static LINES: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) }; }

/// `kernel` has `2 * rad + 1` taps and the picture is at least that large both ways.
pub fn band(d: &Data, input: &[f32], out: &mut [f32], y0: usize, width: usize, height: usize, kernel: &[f32]) {
    assert!(lx_vmath::available());
    let lines_needed = (kernel.len() + 2) * width;
    const { assert!(MAXR == 12) };
    LINES.with_borrow_mut(|lines| {
        if lines.len() < lines_needed { lines.resize(lines_needed, 0.0); }
        band_with(d, input, out, y0, width, height, kernel, &mut lines[..lines_needed]);
    })
}

#[allow(clippy::too_many_arguments)]
fn band_with(d: &Data, input: &[f32], out: &mut [f32], y0: usize, width: usize, height: usize, kernel: &[f32], lines: &mut [f32]) {
    macro_rules! taps {
        ($($t:literal)*) => { match kernel.len() {
            // SAFETY: `available` detected AVX2 and FMA.
            $($t => unsafe { run::<$t>(d, input, out, y0, width, height, kernel.try_into().unwrap(), lines) },)*
            taps => unreachable!("{taps} taps"),
        } };
    }
    taps!(3 5 7 9 11 13 15 17 19 21 23 25)
}

#[target_feature(enable = "avx2,fma")]
#[allow(clippy::too_many_arguments)]
unsafe fn run<const T: usize>(d: &Data, input: &[f32], out: &mut [f32], y0: usize, width: usize, height: usize,
                              kernel: &[f32; T], lines: &mut [f32]) {
    let rad = T / 2;
    let (ring, rest) = lines.split_at_mut(T * width);
    let (temp, line) = rest.split_at_mut(width);
    let mut taps = [f(0.0); T];
    let mut k = 0;
    while k < T { taps[k] = f(kernel[k]); k += 1; }
    // Input rows below this one are in the ring, row `s` in line `s % T`.
    let mut ready = 0;
    for (r, row) in out.chunks_exact_mut(width * 4).enumerate() {
        let y = y0 + r;
        let center = &input[y * width * 4..][..width * 4];
        if y < rad || y >= height - rad {
            row.copy_from_slice(center);
            continue;
        }
        for s in ready.max(y - rad)..=y + rad {
            lightness(&input[s * width * 4..][..width * 4], &mut ring[s % T * width..][..width]);
        }
        ready = y + rad + 1;

        let mut start = [0; T];
        for (k, start) in start.iter_mut().enumerate() { *start = (y - rad + k) % T * width; }
        let mut x = 0;
        while x + LANES <= width & !3 {
            let mut sum = f(0.0);
            let mut k = 0;
            while k < T { sum = sum + taps[k] * block(ring, start[k] + x); k += 1; }
            put(temp, x, sum);
            x += LANES;
        }
        while x < width {
            temp[x] = if x < width & !3 {
                let mut sum = 0.0;
                for (&tap, &start) in kernel.iter().zip(&start) { sum += tap * ring[start + x]; }
                sum
            } else {
                red4_products(kernel, |k| ring[start[k] + x])
            };
            x += 1;
        }

        let center_l = &ring[y % T * width..][..width];
        let inner = width - 2 * rad;
        let mut i = 0;
        while i + LANES <= inner {
            let sum = red4::<T>(&taps, temp, i);
            let l = block(center_l, rad + i);
            let diff = l - sum;
            let over = diff.abs();
            let detail = max(over - d.threshold, f(0.0));
            // The sign of `diff` on a value that is not negative.
            let detail = F(_mm256_or_ps(detail.0, _mm256_and_ps(diff.0, _mm256_set1_ps(-0.0))));
            put(line, i, l + pick(over.gt(f(d.threshold)), detail, f(0.0)) * d.amount);
            i += LANES;
        }
        while i < inner {
            line[i] = sharpened(d, center_l[rad + i], red4_products(kernel, |k| temp[i + k]));
            i += 1;
        }
        let edge = rad * 4;
        let end = (width - rad) * 4;
        row[..edge].copy_from_slice(&center[..edge]);
        row[end..].copy_from_slice(&center[end..]);
        for ((dst, px), value) in row[edge..end].chunks_exact_mut(4).zip(center[edge..end].chunks_exact(4)).zip(&*line) {
            // Alpha stays what it was.
            let new = _mm_move_ss(_mm_loadu_ps(px.as_ptr()), _mm_set_ss(*value));
            _mm_storeu_ps(dst.as_mut_ptr(), _mm_blend_ps::<8>(new, _mm_loadu_ps(dst.as_ptr())));
        }
    }
}

#[inline(always)]
fn lightness(row: &[f32], line: &mut [f32]) {
    let (blocks, rest) = row.as_chunks::<{ LANES * 4 }>();
    for (i, pixels) in blocks.iter().enumerate() { put(line, i * LANES, load(pixels)[0]); }
    let done = blocks.len() * LANES;
    for (l, px) in line[done..].iter_mut().zip(rest.chunks_exact(4)) { *l = px[0]; }
}

/// `red4` over the taps that start at `at`, for eight neighbours.
#[inline(always)]
fn red4<const T: usize>(taps: &[F; T], temp: &[f32], at: usize) -> F {
    if T <= 3 {
        let mut sum = f(0.0);
        let mut k = 0;
        while k < T { sum = sum + taps[k] * block(temp, at + k); k += 1; }
        return sum;
    }
    let mut lanes = [f(0.0); 4];
    let mut k = 0;
    while k < T / 4 * 4 { lanes[k % 4] = lanes[k % 4] + taps[k] * block(temp, at + k); k += 1; }
    let mut sum = (lanes[0] + lanes[2]) + (lanes[1] + lanes[3]);
    while k < T { sum = sum + taps[k] * block(temp, at + k); k += 1; }
    sum
}

/// A cast to an eight-lane block at `at`; the slice index checks the bounds.
#[inline(always)]
fn block(line: &[f32], at: usize) -> F {
    let line: &[f32; LANES] = line[at..at + LANES].try_into().unwrap();
    F(unsafe { _mm256_loadu_ps(line.as_ptr()) })
}
#[inline(always)]
fn put(line: &mut [f32], at: usize, v: F) {
    let line: &mut [f32; LANES] = (&mut line[at..at + LANES]).try_into().unwrap();
    unsafe { _mm256_storeu_ps(line.as_mut_ptr(), v.0) }
}
