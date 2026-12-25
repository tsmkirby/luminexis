// GPL-3.0-or-later. From darktable dual.c, basics.c and develop/masks/detail.c.
use crate::{markesteijn_3pass, vng::LinearInterpolation, XTrans};

/// Parameters of the dual demosaic blend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DualOptions {
    /// Darktable's dual threshold slider, in 0..=1.
    pub threshold: f32,
    /// White balance applied upstream, if enabled. Scharr uses its inverse.
    pub white_balance: Option<[f32; 3]>,
    /// Write the blend mask to lane 3 while leaving the high-detail RGB intact.
    pub show_mask: bool,
}

impl DualOptions {
    pub const DEFAULT: Self = Self {
        threshold: 0.2,
        white_balance: None,
        show_mask: false,
    };
}

impl Default for DualOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Blend Markesteijn 3-pass with color-smoothed linear VNG at full resolution.
pub fn markesteijn_3pass_dual(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
    options: DualOptions,
) {
    markesteijn_3pass(out, input, width, height, pattern);
    blend_dual(out, width, height, options, || {
        let mut low = vec![[0.0; 3]; input.len()];
        let interpolate = LinearInterpolation::<false>::new(pattern, width as i32, height as i32);
        lx_par::par_bands_mut(&mut low, width, 8, |start, band| {
            for (offset, row) in band.chunks_exact_mut(width).enumerate() {
                let y = (start + offset) as i32;
                for (x, pixel) in row.iter_mut().enumerate() {
                    *pixel = interpolate.pixel(input, y, x as i32);
                }
            }
        });
        low
    });
}

/// Blend a Bayer primary result with the twice-smoothed linear VNG4 image.
/// The caller applies the primary algorithm before entering this function.
pub fn blend_bayer_dual(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    options: DualOptions,
) {
    blend_dual(out, width, height, options, || {
        let mut rgba = vec![0.0; input.len() * 4];
        crate::vng_bayer(&mut rgba, input, width, height, filters, true);
        rgba.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect()
    });
}

fn blend_dual(
    out: &mut [f32],
    width: usize,
    height: usize,
    options: DualOptions,
    linear_low: impl FnOnce() -> Vec<[f32; 3]>,
) {
    if width < 16 || height < 16 {
        return;
    }
    if options.threshold <= 0.0 && !options.show_mask {
        return;
    }
    let mask = blend_mask(out, width, height, options);
    if options.show_mask {
        lx_par::par_bands_mut(out, 4, 4096, |start, band| {
            for (pixel, &blend) in band.chunks_exact_mut(4).zip(&mask[start..]) {
                pixel[3] = blend;
            }
        });
        return;
    }

    let mut low = linear_low();
    smooth_chroma(&mut low, width, height);
    lx_par::par_bands_mut(out, 4, 4096, |start, band| {
        for ((high, low), &blend) in band
            .chunks_exact_mut(4)
            .zip(&low[start..])
            .zip(&mask[start..])
        {
            for c in 0..3 {
                high[c] = blend * (high[c] - low[c]) + low[c];
            }
            high[3] = 0.0;
        }
    });
}

fn blend_mask(high: &[f32], width: usize, height: usize, options: DualOptions) -> Vec<f32> {
    let back = options
        .white_balance
        .map_or([1.0; 3], |wb| wb.map(|c| 1.0 / c));
    let mut luma = vec![0.0; width * height];
    lx_par::par_bands_mut(&mut luma, 1, 4096, |start, band| {
        for (value, pixel) in band.iter_mut().zip(high[start * 4..].chunks_exact(4)) {
            let r = (pixel[0] * back[0]).max(0.0);
            let g = (pixel[1] * back[1]).max(0.0);
            let b = (pixel[2] * back[2]).max(0.0);
            *value = ((r + g + b) * (1.0 / 3.0)).sqrt();
        }
    });

    let threshold = 0.005 * options.threshold.powf(1.1);
    let inverse = (16.0f64 / f64::from(threshold).max(1e-7)) as f32;
    let mut response = vec![0.0; width * height];
    lx_par::par_bands_mut(&mut response, width, 8, |start, band| {
        for (offset, row) in band.chunks_exact_mut(width).enumerate() {
            let y = (start + offset).clamp(1, height - 2);
            for (x, value) in row.iter_mut().enumerate() {
                let p = y * width + x.clamp(1, width - 2);
                let nw = luma[p - width - 1];
                let ne = luma[p - width + 1];
                let sw = luma[p + width - 1];
                let se = luma[p + width + 1];
                let gx = (47.0 / 255.0) * ((nw + sw) - (ne + se))
                    + (162.0 / 255.0) * (luma[p - 1] - luma[p + 1]);
                let gy = (47.0 / 255.0) * ((nw + ne) - (sw + se))
                    + (162.0 / 255.0) * (luma[p - width] - luma[p + width]);
                // The shipped DLL calls hypotf, which widens its two inputs.
                let (gx, gy) = (f64::from(gx), f64::from(gy));
                let magnitude = (gx * gx + gy * gy).sqrt() as f32;
                let gradient = (magnitude * (1.0 / 16.0)).clamp(0.0, 1.0);
                let exponent = 16.0 - inverse * gradient;
                let bits =
                    (0x3f800000 as f32 + exponent * ((0x402df854 - 0x3f800000) as f32)) as i32;
                *value = (1.0 / (1.0 + f32::from_bits(bits.max(0) as u32))).clamp(0.0, 1.0);
            }
        }
    });
    smooth_detail_mask(&response, width, height)
}

fn smooth_chroma(low: &mut [[f32; 3]], width: usize, height: usize) {
    let mut difference = vec![0.0; low.len()];
    for _ in 0..2 {
        for c in [0, 2] {
            lx_par::par_bands_mut(&mut difference, 1, 4096, |start, band| {
                for (diff, p) in band.iter_mut().zip(&low[start..]) {
                    *diff = p[c] - p[1];
                }
            });
            lx_par::par_bands_mut(low, width, 8, |start, band| {
                for (offset, row) in band.chunks_exact_mut(width).enumerate() {
                    let y = start + offset;
                    if y == 0 || y == height - 1 {
                        continue;
                    }
                    for (x, p) in row.iter_mut().enumerate().take(width - 1).skip(1) {
                        let base = (y - 1) * width + x - 1;
                        let taps: [f32; 9] =
                            std::array::from_fn(|i| difference[base + i / 3 * width + i % 3]);
                        p[c] = (median9(taps) + p[1]).max(0.0);
                    }
                }
            });
        }
    }
}

#[inline]
fn median9(mut taps: [f32; 9]) -> f32 {
    #[inline]
    fn compare(taps: &mut [f32; 9], a: usize, b: usize) {
        let (left, right) = (taps[a], taps[b]);
        let swap = left > right;
        taps[a] = if swap { right } else { left };
        taps[b] = if swap { left } else { right };
    }

    // Fixed comparator indices keep the nine samples in registers.
    compare(&mut taps, 1, 2);
    compare(&mut taps, 4, 5);
    compare(&mut taps, 7, 8);
    compare(&mut taps, 0, 1);
    compare(&mut taps, 3, 4);
    compare(&mut taps, 6, 7);
    compare(&mut taps, 1, 2);
    compare(&mut taps, 4, 5);
    compare(&mut taps, 7, 8);
    compare(&mut taps, 0, 3);
    compare(&mut taps, 5, 8);
    compare(&mut taps, 4, 7);
    compare(&mut taps, 3, 6);
    compare(&mut taps, 1, 4);
    compare(&mut taps, 2, 5);
    compare(&mut taps, 4, 7);
    compare(&mut taps, 4, 2);
    compare(&mut taps, 6, 4);
    compare(&mut taps, 4, 2);
    taps[4]
}
/// Normalized sigma-2 Gaussian taps indexed by absolute row and column offsets.
pub fn dual_gaussian_coefficients() -> [f32; 25] {
    let mut kernel = [[0.0; 9]; 9];
    let mut sum = 0.0;
    let inv = -0.125f32;
    for y in -4i32..=4 {
        for x in -4i32..=4 {
            let r = (x * x + y * y) as f32;
            if r <= 20.25 {
                let val = (inv * r).exp();
                kernel[(y + 4) as usize][(x + 4) as usize] = val;
            }
        }
    }
    for y in -4i32..=4 {
        let r = &kernel[(y + 4) as usize];
        if y * y + 16 <= 20 {
            sum += r[0];
        }
        if y * y + 9 <= 20 {
            sum += r[1];
        }
        sum = (r[4] + sum) + 2.0 * (r[3] + r[2]);
        if y * y + 9 <= 20 {
            sum += r[7];
        }
        if y * y + 16 <= 20 {
            sum += r[8];
        }
    }
    let scale = 1.0 / sum;
    core::array::from_fn(|i| kernel[4 + i / 5][4 + i % 5] * scale)
}

/// Darktable's sigma-two single-channel detail-mask blur.
pub fn smooth_detail_mask(input: &[f32], w: usize, h: usize) -> Vec<f32> {
    let k = dual_gaussian_coefficients();
    #[inline(always)]
    fn taps(k: &[f32], at: impl Fn(isize, isize) -> f32) -> f32 {
        let axis = |a: isize| (at(-a, 0) + at(0, -a)) + (at(0, a) + at(a, 0));
        let diag = |a: isize| (at(-a, -a) + at(-a, a)) + (at(a, -a) + at(a, a));
        let mixed = |a: isize, b: isize| {
            ((at(-a, -b) + at(-a, b)) + (at(-b, -a) + at(-b, a)))
                + ((at(b, -a) + at(b, a)) + (at(a, -b) + at(a, b)))
        };
        // GIMPLE 6090â€“6393: pairwise symmetric tap groups and
        // reassociated sum of the 13 weighted terms.
        let t0 = k[14] * mixed(4, 2);
        let t1 = k[9] * mixed(4, 1);
        let t2 = k[4] * axis(4);
        let t3 = k[18] * diag(3);
        let t4 = k[13] * mixed(3, 2);
        let t5 = k[8] * mixed(3, 1);
        let t6 = k[3] * axis(3);
        let t7 = k[12] * diag(2);
        let t8 = k[7] * mixed(2, 1);
        let t9 = k[2] * axis(2);
        let t10 = k[6] * diag(1);
        let t11 = k[1] * axis(1);
        let t12 = k[0] * at(0, 0);
        (t10 + (t4 + (t12 + (t2 + t6))))
            + (((t1 + (t9 + t11)) + t5) + (t8 + (t0 + (t3 + t7))))
    }
    let mut out = vec![0.0; w * h];
    lx_par::par_bands_mut(&mut out, w.max(1), 4, |y0, band| {
        for (local, row) in band.chunks_exact_mut(w.max(1)).enumerate() {
            let y = y0 + local;
            let border = |x: usize| {
                    let mut v = 0.0;
                    for yy in y.saturating_sub(4)..=(y + 4).min(h - 1) {
                        for xx in x.saturating_sub(4)..=(x + 4).min(w - 1) {
                            v += input[yy * w + xx] * k[5 * y.abs_diff(yy) + x.abs_diff(xx)];
                        }
                    }
                    v.clamp(0.0, 1.0)
            };
            if y < 4 || y + 4 >= h || w < 9 {
                for (x, dst) in row.iter_mut().enumerate() { *dst = border(x); }
                continue;
            }
            for x in 0..4 {
                row[x] = border(x);
                row[w - 1 - x] = border(w - 1 - x);
            }
            // Give the vectorizer fixed, bounds-checked source windows.
            // Each 8-wide group needs four extra taps on either side.
            let mut x = 4;
            while x + 12 <= w {
                let rows: [&[f32; 16]; 9] = std::array::from_fn(|r| {
                    let start = (y + r - 4) * w + x - 4;
                    input[start..start + 16].try_into().unwrap()
                });
                for (lane, dst) in row[x..x + 8].iter_mut().enumerate() {
                    let at = |dy: isize, dx: isize| rows[(4 + dy) as usize][lane + (4 + dx) as usize];
                    *dst = taps(&k, at).clamp(0.0, 1.0);
                }
                x += 8;
            }
            for x in x..w - 4 {
                let at = |dy: isize, dx: isize| {
                    input[((y as isize + dy) as usize) * w + (x as isize + dx) as usize]
                };
                row[x] = taps(&k, at).clamp(0.0, 1.0);
            }
        }
    });
    out
}
