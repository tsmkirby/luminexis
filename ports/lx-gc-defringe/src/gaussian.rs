// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from GreyCard 0.14.1 by Jess Olmstead and contributors.

use rayon::prelude::*;

/// The taps of [`gaussian_blur`]'s kernel at `sigma`, from the center
/// out, normalized: three sigmas of them past the center.
pub(crate) fn blur_kernel(sigma: f32) -> Vec<f32> {
    let radius = (3.0 * sigma).ceil() as usize;
    let mut kernel: Vec<f32> = (0..=radius)
        .map(|i| (-(i as f32 * i as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let norm = kernel[0] + 2.0 * kernel[1..].iter().sum::<f32>();
    for k in &mut kernel {
        *k /= norm;
    }
    kernel
}

/// Separable Gaussian blur, edges clamped.
pub(crate) fn gaussian_blur(input: &[f32], data: &mut [f32], tmp: &mut [f32],
                            width: usize, height: usize, sigma: f32) {
    let kernel = blur_kernel(sigma);
    let radius = kernel.len() - 1;
    let taps = |i: isize, n: usize| i.clamp(0, n as isize - 1) as usize;

    // Both passes take the taps in the same order as a clamped index
    // would, so the sums are to the bit what the plain loop gave; what
    // changes is that the interior of a row never clamps, and the column
    // pass walks whole rows instead of a column at a time.
    let clamped = |src: &[f32], x: usize| {
        let mut acc = kernel[0] * src[x];
        for (k, &w) in kernel.iter().enumerate().skip(1) {
            let k = k as isize;
            acc += w * (src[taps(x as isize - k, width)] + src[taps(x as isize + k, width)]);
        }
        acc
    };

    tmp.par_chunks_mut(width)
        .zip(input.par_chunks(width))
        .for_each(|(dst, src)| {
            own_row(dst, |dst| {
                if width < 2 * radius + 1 {
                    for (x, d) in dst.iter_mut().enumerate() {
                        *d = clamped(src, x);
                    }
                    return;
                }
                for (x, d) in dst.iter_mut().enumerate().take(radius) {
                    *d = clamped(src, x);
                }
                // Process contiguous spans at each tap. The order for any
                // one pixel remains centre, then pairs from near to far.
                let middle = &mut dst[radius..width-radius];
                for (d, &v) in middle.iter_mut().zip(&src[radius..]) {
                    *d = kernel[0] * v;
                }
                for (k, &w) in kernel.iter().enumerate().skip(1) {
                    let left = &src[radius-k..];
                    let right = &src[radius+k..];
                    for ((d, &l), &r) in middle.iter_mut().zip(left).zip(right) {
                        *d += w * (l + r);
                    }
                }
                for (x, d) in dst.iter_mut().enumerate().skip(width - radius) {
                    *d = clamped(src, x);
                }
            })
        });
    data.par_chunks_mut(width).enumerate().for_each(|(y, dst)| {
        own_row(dst, |dst| {
            let row = |i: isize| {
                let r = taps(i, height);
                &tmp[r * width..r * width + width]
            };
            for (d, s) in dst.iter_mut().zip(row(y as isize)) {
                *d = kernel[0] * s;
            }
            for (k, &w) in kernel.iter().enumerate().skip(1) {
                let (above, below) = (row(y as isize - k as isize), row(y as isize + k as isize));
                for ((d, a), b) in dst.iter_mut().zip(above).zip(below) {
                    *d += w * (a + b);
                }
            }
        })
    });
}

#[inline(never)]
fn own_row<T>(row: &mut [T], f: impl FnOnce(&mut [T])) {
    f(row);
}
