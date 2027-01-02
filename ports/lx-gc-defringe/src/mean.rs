// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from GreyCard 0.14.1 by Jess Olmstead and contributors.

//! The mean of [`crate::Detection`] without its planes. Everything else in the
//! pass is local, so a caller that shows a part of the picture needs only this
//! number from the rest. Same arithmetic and same order of sums, same bits.

use crate::color::Oklab;
use crate::gaussian::{add_taps, blur_kernel, blur_row, scale_row};
use crate::sum::CHUNK;
use rayon::prelude::*;

/// Pieces of the sum a task takes. Its rows overlap the next task's by the blur.
const PIECES: usize = 16;

/// A row of RGB or RGBA as the two chroma planes.
pub(crate) fn chroma_row<const CHANNELS: usize>(src: &[f32], a: &mut [f32], b: &mut [f32]) {
    let ok = Oklab::for_working_space();
    let mut done = 0;
    #[cfg(target_arch = "x86_64")]
    if CHANNELS == 4 && lx_vmath::available() {
        // SAFETY: the processor has AVX2 and FMA.
        done = unsafe { chroma_lanes(&ok, src, a, b) };
    }
    for ((p, a), b) in src[done * CHANNELS..].chunks_exact(CHANNELS).zip(&mut a[done..]).zip(&mut b[done..]) {
        let lab = ok.of([p[0], p[1], p[2]]);
        (*a, *b) = (lab[1], lab[2]);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn chroma_lanes(ok: &Oklab, src: &[f32], a: &mut [f32], b: &mut [f32]) -> usize {
    use lx_vmath::lanes::{F, each3, f, load};
    use std::arch::x86_64::_mm256_storeu_ps;
    let (m, n) = (&ok.to_lms, &crate::color::LMS_TO_LAB);
    let mut done = 0;
    let groups = src.as_chunks::<32>().0.iter().zip(a.as_chunks_mut::<8>().0).zip(b.as_chunks_mut::<8>().0);
    for ((src, a), b) in groups {
        let [x, y, z, _] = load(src);
        let lms: [F; 3] = each3!(r => {
            let v = m[r][0] * x + m[r][1] * y + m[r][2] * z;
            v.abs().cbrt().or(v.and(f(-0.0)))
        });
        let row = each3!(r => n[r][0] * lms[0] + n[r][1] * lms[1] + n[r][2] * lms[2]);
        // SAFETY: both arrays hold eight floats.
        unsafe {
            _mm256_storeu_ps(a.as_mut_ptr(), row[1].0);
            _mm256_storeu_ps(b.as_mut_ptr(), row[2].0);
        }
        done += 8;
    }
    done
}

/// The mean squared chroma deviation of a whole picture at a blur of `sigma`.
pub fn mean_deviation<const CHANNELS: usize>(data: &[f32], width: usize, height: usize, sigma: f32) -> f32 {
    assert!(CHANNELS == 3 || CHANNELS == 4);
    let n = width * height;
    assert_eq!(data.len(), n * CHANNELS);
    if n == 0 { return 0.; }
    let kernel = blur_kernel(sigma);
    let step = PIECES * CHUNK;
    let sums: Vec<f64> = (0..n.div_ceil(step)).into_par_iter().flat_map_iter(|task| {
        let first = task * step;
        pieces::<CHANNELS>(data, width, height, &kernel, first..(first + step).min(n))
    }).collect();
    (sums.into_iter().fold(0., |total, piece| total + piece) / n as f64) as f32
}

fn pieces<const CHANNELS: usize>(data: &[f32], width: usize, height: usize, kernel: &[f32],
                                 range: std::ops::Range<usize>) -> Vec<f64> {
    let radius = kernel.len() - 1;
    let ring = 2 * radius + 1;
    let mut planes = vec![0f32; (4 * ring + 2) * width];
    let (rows, mean) = planes.split_at_mut(4 * ring * width);
    let (mean_a, mean_b) = mean.split_at_mut(width);
    let mut next = (range.start / width).saturating_sub(radius);
    let mut sums = vec![0f64; range.len().div_ceil(CHUNK)];
    for y in range.start / width..=(range.end - 1) / width {
        while next <= (y + radius).min(height - 1) {
            let slot = &mut rows[next % ring * 4 * width..][..4 * width];
            let (own, blurred) = slot.split_at_mut(2 * width);
            let (a, b) = own.split_at_mut(width);
            let (blur_a, blur_b) = blurred.split_at_mut(width);
            chroma_row::<CHANNELS>(&data[next * width * CHANNELS..][..width * CHANNELS], a, b);
            blur_row(a, blur_a, kernel);
            blur_row(b, blur_b, kernel);
            next += 1;
        }
        let plane = |row: usize, plane: usize| &rows[(row % ring * 4 + plane) * width..][..width];
        for (mean, p) in [(&mut *mean_a, 2), (&mut *mean_b, 3)] {
            scale_row(mean, plane(y, p), kernel[0]);
            for (k, &w) in kernel.iter().enumerate().skip(1) {
                add_taps(mean, plane(y.saturating_sub(k), p), plane((y + k).min(height - 1), p), w);
            }
        }
        // The pieces end anywhere in a row.
        let mut at = (y * width).max(range.start);
        let end = ((y + 1) * width).min(range.end);
        let (a, b) = (plane(y, 0), plane(y, 1));
        while at < end {
            let piece = (at - range.start) / CHUNK;
            let stop = end.min(range.start + (piece + 1) * CHUNK);
            let x = at - y * width..stop - y * width;
            let sum = &mut sums[piece];
            for (((a, b), ma), mb) in a[x.clone()].iter().zip(&b[x.clone()]).zip(&mean_a[x.clone()]).zip(&mean_b[x]) {
                let (da, db) = (a - ma, b - mb);
                *sum += f64::from(da * da + db * db);
            }
            at = stop;
        }
    }
    sums
}

/// Rolling chroma and blur rows for one vertical RGBA strip. Supply real
/// neighbours on internal edges and count only the requested interior.
pub struct MeanStrip {
    kernel: Vec<f32>,
    rows: Vec<f32>,
    width: usize,
    next: usize,
}

impl MeanStrip {
    pub fn new(width: usize, sigma: f32) -> Self {
        let kernel = blur_kernel(sigma);
        let ring = 2 * kernel.len() - 1;
        Self { kernel, rows: vec![0.; (4 * ring + 2) * width], width, next: 0 }
    }

    pub fn push(&mut self, rgba: &[f32]) {
        let width = self.width;
        assert_eq!(rgba.len(), width * 4);
        let ring = 2 * self.kernel.len() - 1;
        let at = self.next % ring * 4 * width;
        let (own, blurred) = self.rows[at..at + 4 * width].split_at_mut(2 * width);
        let (a, b) = own.split_at_mut(width);
        let (ma, mb) = blurred.split_at_mut(width);
        chroma_row::<4>(rgba, a, b);
        blur_row(a, ma, &self.kernel);
        blur_row(b, mb, &self.kernel);
        self.next += 1;
    }

    /// Call once the last contributing row has arrived, before pushing another.
    pub fn sum(&mut self, y: usize, height: usize, x: std::ops::Range<usize>) -> f64 {
        let w = self.width;
        let ring = 2 * self.kernel.len() - 1;
        assert!(y < height && self.next == (y + self.kernel.len()).min(height));
        let (rows, mean) = self.rows.split_at_mut(4 * ring * w);
        let plane = |row: usize, p: usize| &rows[(row % ring * 4 + p) * w..][..w];
        let (ma, mb) = mean.split_at_mut(w);
        for (dst, p) in [(&mut *ma, 2), (&mut *mb, 3)] {
            scale_row(dst, plane(y, p), self.kernel[0]);
            for (k, &weight) in self.kernel.iter().enumerate().skip(1) {
                add_taps(dst, plane(y.saturating_sub(k), p), plane((y+k).min(height-1), p), weight);
            }
        }
        let (a, b) = (plane(y, 0), plane(y, 1));
        let mut total = 0.;
        for i in x {
            let (da, db) = (a[i] - ma[i], b[i] - mb[i]);
            total += f64::from(da*da + db*db);
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DefringeOptions, detect};

    #[test]
    fn strips_include_partial_rows_and_real_edges() {
        for (w,h) in [(1,1), (3,7), (527,259), (1025,513)] {
            let mut data = picture(w*h*4);
            for bad in [None, Some(f32::NAN), Some(f32::INFINITY)] {
                if let Some(v) = bad { data[(w*h-1)*4] = v; }
                for sigma in [0.5f32, 2., 5.] {
                    let r = blur_kernel(sigma).len()-1;
                    let mut total = 0.;
                    for x in (0..w).step_by(256) {
                        let left = x.saturating_sub(r);
                        let right = (x+256+r).min(w);
                        let mut strip = MeanStrip::new(right-left, sigma);
                        let mut next = 0;
                        for y in 0..h {
                            while next < (y+r+1).min(h) {
                                strip.push(&data[(next*w+left)*4..(next*w+right)*4]);
                                next += 1;
                            }
                            total += strip.sum(y,h,x-left..(x+256).min(w)-left);
                        }
                    }
                    let got = (total/(w*h) as f64) as f32;
                    let want = mean_deviation::<4>(&data,w,h,sigma);
                    assert!(got.to_bits() == want.to_bits() || got.is_nan() && want.is_nan());
                }
            }
        }
    }

    fn picture(n: usize) -> Vec<f32> {
        (0..n).map(|i| {
            let v = ((i as u32).wrapping_mul(2654435761) >> 12) as f32 / 1048576.;
            // Dark, negative and bright values, as an edit can leave them.
            [v, v * 1e-4, 3. * v - 0.4, v * v][i % 7 % 4]
        }).collect()
    }

    fn same<const CHANNELS: usize>(w: usize, h: usize) {
        let data = picture(w * h * CHANNELS);
        for radius in [0.5, 1.7, 2., 5.] {
            let options = DefringeOptions { radius, ..Default::default() };
            let whole = detect::<CHANNELS>(&data, w, h, &options).unwrap().mean();
            let alone = mean_deviation::<CHANNELS>(&data, w, h, options.sigma());
            assert_eq!(alone.to_bits(), whole.to_bits(), "{w}x{h} radius {radius}");
        }
    }

    #[test]
    fn the_mean_alone_has_the_bits_of_the_whole_detection() {
        // Several tasks, pieces that end inside rows, and very flat pictures.
        same::<4>(1217, 2311);
        same::<3>(1000, 1311);
        same::<4>(70_001, 31);
        same::<4>(29, 40_003);
    }

    #[test]
    fn lanes_repeat_the_plain_loops() {
        let data = picture(4 * 1003);
        let (mut a, mut b) = (vec![0.; 1003], vec![0.; 1003]);
        chroma_row::<4>(&data, &mut a, &mut b);
        let ok = Oklab::for_working_space();
        for (x, p) in data.chunks_exact(4).enumerate() {
            let lab = ok.of([p[0], p[1], p[2]]);
            assert_eq!([a[x].to_bits(), b[x].to_bits()], [lab[1].to_bits(), lab[2].to_bits()], "{x}");
        }
        for width in [1, 5, 12, 13, 40, 1003] {
            let src = &a[..width];
            for sigma in [0.5, 2., 5.] {
                let kernel = blur_kernel(sigma);
                let mut out = vec![0.; width];
                blur_row(src, &mut out, &kernel);
                for x in 0..width {
                    let mut sum = kernel[0] * src[x];
                    for (k, &w) in kernel.iter().enumerate().skip(1) {
                        sum += w * (src[x.saturating_sub(k)] + src[(x + k).min(width - 1)]);
                    }
                    assert_eq!(out[x].to_bits(), sum.to_bits(), "{width} {sigma} {x}");
                }
            }
        }
    }
}
