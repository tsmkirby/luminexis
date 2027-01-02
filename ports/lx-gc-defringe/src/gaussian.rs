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

/// The same plain loops, compiled for eight lanes where the processor has them.
macro_rules! wide {
    ($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),*) $body:block) => {
        $(#[$doc])*
        pub(crate) fn $name($($arg: $ty),*) {
            #[inline(always)]
            fn plain($($arg: $ty),*) $body
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                fn lanes($($arg: $ty),*) { plain($($arg),*) }
                if lx_vmath::available() {
                    // SAFETY: the processor has AVX2.
                    return unsafe { lanes($($arg),*) };
                }
            }
            plain($($arg),*)
        }
    };
}

wide! {
    /// The centre tap of a column pass.
    fn scale_row(dst: &mut [f32], src: &[f32], w: f32) {
        for (d, s) in dst.iter_mut().zip(src) {
            *d = w * s;
        }
    }
}

wide! {
    /// A pair of taps of a column pass.
    fn add_taps(dst: &mut [f32], above: &[f32], below: &[f32], w: f32) {
        for ((d, a), b) in dst.iter_mut().zip(above).zip(below) {
            *d += w * (a + b);
        }
    }
}

wide! {
    /// The row pass. It takes the taps in the order a clamped index would, so
    /// the sums are to the bit what the plain loop gave, and its interior never
    /// clamps.
    fn blur_row(src: &[f32], dst: &mut [f32], kernel: &[f32]) {
        let (width, radius) = (src.len(), kernel.len() - 1);
        let clamped = |x: usize| {
            let mut acc = kernel[0] * src[x];
            for (k, &w) in kernel.iter().enumerate().skip(1) {
                acc += w * (src[x.saturating_sub(k)] + src[(x + k).min(width - 1)]);
            }
            acc
        };
        let edge = if width < 2 * radius + 1 { width } else { radius };
        for x in (0..edge).chain(width - edge..width) {
            dst[x] = clamped(x);
        }
        if edge == width {
            return;
        }
        // Process contiguous spans at each tap. The order for any
        // one pixel remains centre, then pairs from near to far.
        let middle = &mut dst[radius..width - radius];
        for (d, &v) in middle.iter_mut().zip(&src[radius..]) {
            *d = kernel[0] * v;
        }
        for (k, &w) in kernel.iter().enumerate().skip(1) {
            for ((d, &l), &r) in middle.iter_mut().zip(&src[radius - k..]).zip(&src[radius + k..]) {
                *d += w * (l + r);
            }
        }
    }
}

/// Separable Gaussian blur, edges clamped.
pub(crate) fn gaussian_blur(input: &[f32], data: &mut [f32], tmp: &mut [f32],
                            width: usize, height: usize, sigma: f32) {
    let kernel = blur_kernel(sigma);
    tmp.par_chunks_mut(width)
        .zip(input.par_chunks(width))
        .for_each(|(dst, src)| blur_row(src, dst, &kernel));
    // The column pass walks whole rows instead of a column at a time.
    data.par_chunks_mut(width).enumerate().for_each(|(y, dst)| {
        let row = |y: usize| &tmp[y * width..][..width];
        scale_row(dst, row(y), kernel[0]);
        for (k, &w) in kernel.iter().enumerate().skip(1) {
            add_taps(dst, row(y.saturating_sub(k)), row((y + k).min(height - 1)), w);
        }
    });
}
