// SPDX-License-Identifier: GPL-3.0-or-later
//! Y0U0V0 preview. A radius of two at stride 2^k adds 2 << k pixels
//! on either side. Shrinkage and the inverse transform are pointwise.
use super::*;
use crate::vst::Transform;

#[derive(Clone, Copy, Default, Debug)]
pub struct Statistics {
    count: usize,
    sums: [Pixel; BANDS],
}
impl Statistics {
    pub fn limits(&self, d: &Committed, bands: usize) -> [Pixel; BANDS] {
        let mut limits = [[0.; 4]; BANDS];
        for (i, t) in limits[..bands].iter_mut().enumerate() {
            *t = thresholds(
                d,
                bands - i - 1,
                band_variance(i).0,
                self.count,
                self.sums[i],
            );
        }
        limits
    }
}

/// Owned by one camera checkpoint. Dropped on a camera change or drag end.
#[derive(Default)]
pub struct WaveletWork {
    pyramid: Vec<Vec<f32>>,
}

#[derive(Clone, Copy)]
struct Rows {
    w: usize,
    h: usize,
    pad: usize,
    pitch: usize,
}
impl Rows {
    fn new(g: Geometry, bands: usize) -> Self {
        let pad = 1 << bands;
        Self {
            w: g.width,
            h: g.height,
            pad,
            pitch: (g.width + 2 * pad).next_multiple_of(8),
        }
    }
    fn stride(self) -> usize {
        3 * self.pitch
    }
    fn extend(self, row: &mut [f32]) {
        for plane in row.chunks_exact_mut(self.pitch) {
            let a = plane[self.pad];
            let b = plane[self.pad + self.w - 1];
            plane[..self.pad].fill(a);
            plane[self.pad + self.w..].fill(b);
        }
    }
}

impl WaveletWork {
    pub fn retained(&self) -> bool {
        !self.pyramid.is_empty()
    }

    /// Caller invalidates the work when the input or VST changes. A missing
    /// output requests just the whole-photo statistic for a windowed render.
    pub fn run(
        &mut self,
        d: &Committed,
        g: Geometry,
        input: &[Pixel],
        output: Option<&mut [Pixel]>,
        known: Option<Statistics>,
        retain: bool,
    ) -> Statistics {
        self.region(
            d,
            g,
            input,
            output,
            known,
            retain,
            [0, 0, g.width, g.height],
        )
    }

    pub fn region(
        &mut self,
        d: &Committed,
        g: Geometry,
        input: &[Pixel],
        mut output: Option<&mut [Pixel]>,
        known: Option<Statistics>,
        retain: bool,
        rect: [usize; 4],
    ) -> Statistics {
        let [left, top, w, h] = rect;
        assert!(
            w > 0
                && h > 0
                && w <= g.width
                && h <= g.height
                && left <= g.width - w
                && top <= g.height - h
        );
        assert_eq!(input.len(), g.width.checked_mul(g.height).unwrap());
        assert!(output.as_ref().is_none_or(|out| out.len() == w * h));
        let bands = levels(g);
        if bands == 0 || g.width.min(g.height) < 1 << bands {
            if let Some(out) = output {
                for (row, src) in out
                    .chunks_exact_mut(w)
                    .zip(input.chunks_exact(g.width).skip(top))
                {
                    row.copy_from_slice(&src[left..left + w]);
                }
            }
            return Statistics::default();
        }
        let vst = Vst::new(
            d,
            (g.roi_scale / g.input_scale).min(1.),
            g.temperature,
            g.processed_maximum,
            true,
        );
        assert!(matches!(vst.transform, Transform::Yuv { .. }));
        let r = Rows::new(g, bands);
        let len = r.stride().checked_mul(r.h).unwrap();
        let crop = rect != [0, 0, r.w, r.h];
        let target = if crop {
            Rows {
                w,
                h,
                pad: 0,
                pitch: w,
            }
        } else {
            r
        };
        let kept_len = target.stride() * h;
        let keep = retain && (bands + 1) * kept_len * 4 <= 768 << 20;
        if crop && !keep {
            let mut full = vec![[0.; 4]; input.len()];
            let result = self.run(d, g, input, Some(&mut full), known, false);
            lx_par::par_bands_mut(output.unwrap(), w, 1, |y, rows| {
                for (row, src) in rows
                    .chunks_exact_mut(w)
                    .zip(full.chunks_exact(g.width).skip(top + y))
                {
                    row.copy_from_slice(&src[left..left + w]);
                }
            });
            return result;
        }
        let compact = |plane: &[f32]| {
            let mut data = vec![0.; kept_len];
            lx_par::par_bands_mut(&mut data, w, 1, |first, rows| {
                for (i, row) in rows.chunks_exact_mut(w).enumerate() {
                    let at = (top * 3 + first + i) * r.pitch + r.pad + left;
                    row.copy_from_slice(&plane[at..at + w]);
                }
            });
            data
        };
        let mut stats = known.unwrap_or(Statistics {
            count: input.len(),
            ..Default::default()
        });
        let simd = lx_vmath::available();
        let time = std::env::var_os("LX_NOISE_PROFILE").map(|_| std::time::Instant::now());
        if self.pyramid.is_empty()
            && !keep
            && known.is_some()
            && !crop
            && let Some(dst) = output.as_deref_mut()
        {
            stream(r, &vst, input, dst, &stats.limits(d, bands)[..bands], simd);
            if let Some(t) = time {
                eprintln!("noise streamed {}x{} {:?}", r.w, r.h, t.elapsed());
            }
            return stats;
        }
        if self.pyramid.is_empty() {
            let mut a = vec![0.; len];
            let mut b = vec![0.; len];
            lx_par::par_bands_mut(&mut a, r.stride(), 1, |first, rows| {
                for (dy, row) in rows.chunks_exact_mut(r.stride()).enumerate() {
                    let start = (first + dy) * r.w;
                    let src = &input[start..start + r.w];
                    forward_row(r, &vst, src, row, simd);
                }
            });
            if let Some(t) = time {
                eprintln!("noise {}x{} forward {:?}", r.w, r.h, t.elapsed());
            }
            for band in 0..bands {
                let step = 1 << band;
                let (variance, inv) = band_variance(band);
                let filter_row = |y: usize, row: &mut [f32]| {
                    let starts = std::array::from_fn(|j| {
                        (y + j * step).saturating_sub(2 * step).min(r.h - 1) * r.stride() + r.pad
                    });
                    blur_row(r, &a, row, starts, step, inv, simd);
                };
                lx_par::par_bands_mut(&mut b, r.stride(), 1, |first, rows| {
                    for (dy, row) in rows.chunks_exact_mut(r.stride()).enumerate() {
                        filter_row(first + dy, row);
                    }
                });
                if let Some(t) = time {
                    eprintln!("noise band {band} blur {:?}", t.elapsed());
                }
                if known.is_none() {
                    // Independent channels, with the exact serial ordering in
                    // each. Large photos lose many small terms in f32.
                    lx_par::par_bands_mut(&mut stats.sums[band][..3], 1, 1, |first, sums| {
                        for (dc, sum) in sums.iter_mut().enumerate() {
                            for start in 0..step {
                                for y in (start..r.h).step_by(step) {
                                    let at = y * r.stride() + (first + dc) * r.pitch + r.pad;
                                    for (&u, &v) in a[at..at + r.w].iter().zip(&b[at..at + r.w]) {
                                        let diff = u - v;
                                        *sum += diff * diff;
                                    }
                                }
                            }
                        }
                    });
                }
                if let Some(t) = time {
                    eprintln!("noise band {band} statistics {:?}", t.elapsed());
                }
                if keep && crop {
                    self.pyramid.push(compact(&a));
                    std::mem::swap(&mut a, &mut b);
                } else if keep {
                    self.pyramid.push(a);
                    a = b;
                    b = if band + 1 < bands {
                        vec![0.; len]
                    } else {
                        Vec::new()
                    };
                } else {
                    if let Some(out) = output.as_deref_mut() {
                        let limit = thresholds(
                            d,
                            bands - band - 1,
                            variance,
                            stats.count,
                            stats.sums[band],
                        );
                        synthesize(
                            r,
                            &vst,
                            &[&a, &b],
                            &[limit],
                            out,
                            band == 0,
                            band + 1 == bands,
                            simd,
                        );
                    }
                    std::mem::swap(&mut a, &mut b);
                }
            }
            if keep {
                self.pyramid.push(if crop { compact(&a) } else { a });
            }
        }
        if !self.pyramid.is_empty() {
            assert_eq!(self.pyramid.len(), bands + 1);
            assert!(self.pyramid.iter().all(|p| p.len() == kept_len));
            let planes: Vec<_> = self.pyramid.iter().map(Vec::as_slice).collect();
            synthesize(
                target,
                &vst,
                &planes,
                &stats.limits(d, bands)[..bands],
                output.unwrap(),
                true,
                true,
                simd,
            );
        }
        if let Some(t) = time {
            eprintln!("noise total {:?} retained {}", t.elapsed(), self.retained());
        }
        stats
    }
}

fn forward_row(r: Rows, vst: &Vst, src: &[Pixel], row: &mut [f32], simd: bool) {
    let mut x = 0;
    #[cfg(target_arch = "x86_64")]
    if simd {
        x = unsafe { vectors::forward(r, vst, src, row) };
    }
    for i in x..r.w {
        let p = vst.forward(src[i]);
        for c in 0..3 {
            row[c * r.pitch + r.pad + i] = p[c];
        }
    }
    r.extend(row);
}
fn blur_row(
    r: Rows,
    a: &[f32],
    row: &mut [f32],
    starts: [usize; 5],
    step: usize,
    inv: f32,
    simd: bool,
) {
    let mut x = 0;
    #[cfg(target_arch = "x86_64")]
    if simd {
        x = unsafe { vectors::blur(r, a, row, starts, step, inv) };
    }
    for i in x..r.w {
        scalar(r, a, row, starts, step, inv, i);
    }
    r.extend(row);
}

// Advance a strip through the pyramid. Level k lags its input by
// radius rows, so all five taps have arrived. In the input ring their
// logical times range from now - 2*radius to now. Two strips are enough
// even at step 64. Real image edges clamp before ring addressing.
fn stream(r: Rows, vst: &Vst, input: &[Pixel], out: &mut [Pixel], limits: &[Pixel], simd: bool) {
    const STRIP: usize = 1 << (BANDS + 1);
    const RING: usize = 2 * STRIP;
    let stride = r.stride();
    let mut levels: Vec<_> = (0..=limits.len())
        .map(|_| vec![0.; RING * stride])
        .collect();
    let profile = std::env::var_os("LX_NOISE_PROFILE").is_some();
    let mut costs = [std::time::Duration::ZERO; BANDS + 1];
    let halo = 2 * ((1 << limits.len()) - 1);
    for base in (0..r.h + halo).step_by(STRIP) {
        let now = profile.then(std::time::Instant::now);
        let end = (base + STRIP).min(r.h);
        if base < end {
            let start = base % RING * stride;
            let rows = &mut levels[0][start..start + (end - base) * stride];
            lx_par::par_bands_mut(rows, stride, 1, |first, rows| {
                for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
                    let at = (base + first + dy) * r.w;
                    forward_row(r, vst, &input[at..at + r.w], row, simd);
                }
            });
        }
        if let Some(t) = now {
            costs[0] += t.elapsed();
        }
        let mut delay = 0;
        for (band, t) in limits.iter().enumerate() {
            let now = profile.then(std::time::Instant::now);
            let step = 1 << band;
            let radius = 2 * step;
            let lag = delay + radius;
            let first = base.saturating_sub(lag);
            let end = (base + STRIP - lag).min(r.h);
            if first >= end {
                delay = lag;
                continue;
            }
            let (earlier, later) = levels.split_at_mut(band + 1);
            let a = &earlier[band];
            let offset = (first + lag) % RING * stride;
            let b = &mut later[0][offset..offset + (end - first) * stride];
            let dest = &mut out[first * r.w..end * r.w];
            let inv = band_variance(band).1;
            let filter = |(dy, (row, dst)): (usize, (&mut [f32], &mut [Pixel]))| {
                let y = first + dy;
                let starts = std::array::from_fn(|j| {
                    let yy = (y + j * step).saturating_sub(radius).min(r.h - 1);
                    (yy + delay) % RING * stride + r.pad
                });
                blur_row(r, a, row, starts, step, inv, simd);
                let at = starts[2] - r.pad;
                synthesize_row(
                    r,
                    vst,
                    &[&a[at..at + stride], row],
                    std::slice::from_ref(t),
                    dst,
                    r.pad,
                    band == 0,
                    band + 1 == limits.len(),
                    simd,
                );
            };
            if lx_par::threads() == 1 {
                b.chunks_exact_mut(stride)
                    .zip(dest.chunks_exact_mut(r.w))
                    .enumerate()
                    .for_each(filter);
            } else {
                b.par_chunks_exact_mut(stride)
                    .zip(dest.par_chunks_exact_mut(r.w))
                    .enumerate()
                    .for_each(filter);
            }
            delay = lag;
            if let Some(t) = now {
                costs[band + 1] += t.elapsed();
            }
        }
    }
    if profile {
        eprintln!("noise forward and fused band costs {costs:?}");
    }
}

const K: [f32; 5] = [1., 4., 6., 4., 1.];
fn scalar(r: Rows, a: &[f32], b: &mut [f32], starts: [usize; 5], step: usize, inv: f32, x: usize) {
    let read = |at: usize| [a[at], a[at + r.pitch], a[at + 2 * r.pitch], 0.];
    let center = read(starts[2] + x);
    let mut sum = [0.; 4];
    for (start, ky) in starts.into_iter().zip(K) {
        let taps: [Pixel; 5] = std::array::from_fn(|j| {
            let p = read(start + x + j * step - 2 * step);
            let e = (squared_difference(center, p) * inv * 0.02 - 9.).max(0.);
            let bits = (1065353216. - e * 8388608.) as u32;
            let w = K[j] * ky / 256. * f32::from_bits(bits);
            let w = if w < f32::MIN_POSITIVE { 0. } else { w };
            [p[0] * w, p[1] * w, p[2] * w, w]
        });
        for c in 0..4 {
            let [a, b, d, e, f] = taps.map(|p| p[c]);
            sum[c] += ((a + b) + f) + (d + e);
        }
    }
    for c in 0..3 {
        b[r.pad + x + c * r.pitch] = sum[c] / sum[3];
    }
}

fn synthesize(
    r: Rows,
    vst: &Vst,
    planes: &[&[f32]],
    limits: &[Pixel],
    out: &mut [Pixel],
    first: bool,
    last: bool,
    simd: bool,
) {
    lx_par::par_bands_mut(out, r.w, 1, |y, rows| {
        for (dy, row) in rows.chunks_exact_mut(r.w).enumerate() {
            synthesize_row(
                r,
                vst,
                planes,
                limits,
                row,
                (y + dy) * r.stride() + r.pad,
                first,
                last,
                simd,
            );
        }
    });
}
fn synthesize_row(
    r: Rows,
    vst: &Vst,
    planes: &[&[f32]],
    limits: &[Pixel],
    row: &mut [Pixel],
    at: usize,
    first: bool,
    last: bool,
    simd: bool,
) {
    let mut x = 0;
    #[cfg(target_arch = "x86_64")]
    if simd {
        x = unsafe { vectors::synthesize(r, vst, planes, limits, row, at, first, last) };
    }
    for (i, p) in row.iter_mut().enumerate().skip(x) {
        if first {
            *p = [0.; 4];
        }
        for c in 0..3 {
            let pos = at + i + c * r.pitch;
            for (pair, t) in planes.windows(2).zip(limits) {
                let d = pair[0][pos] - pair[1][pos];
                p[c] += (d + t[c]).min(0.) + (d - t[c]).max(0.);
            }
            if last {
                p[c] += planes.last().unwrap()[pos];
            }
        }
        if last {
            *p = vst.inverse(*p);
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod vectors {
    use super::*;
    use lx_vmath::lanes::*;
    use std::arch::x86_64::*;
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn forward(r: Rows, v: &Vst, src: &[Pixel], row: &mut [f32]) -> usize {
        let Transform::Yuv {
            to_yuv: m,
            forward_scale: s,
            ..
        } = &v.transform
        else {
            unreachable!()
        };
        for (i, q) in src.as_flattened().as_chunks::<32>().0.iter().enumerate() {
            let p = load(q);
            let [a, b, d] = each3!(c=>max(p[c]+v.b,f(0.)).powf(v.exponent[c])*s[c]);
            for c in 0..3 {
                let y = (d * m[c][2] + b * m[c][1]) + a * m[c][0];
                unsafe {
                    _mm256_storeu_ps(&mut row[c * r.pitch + r.pad + 8 * i], y.0);
                }
            }
        }
        r.w / 8 * 8
    }

    #[inline(always)]
    unsafe fn read(a: &[f32], i: usize, pitch: usize) -> [F; 3] {
        each3!(c=>F(unsafe{_mm256_loadu_ps(a.as_ptr().add(i+c*pitch))}))
    }
    #[inline(always)]
    unsafe fn tap(a: &[f32], i: usize, pitch: usize, center: [F; 3], k: f32, inv: f32) -> [F; 4] {
        let p = unsafe { read(a, i, pitch) };
        let [x, y, z] = each3!(c=>{let d=center[c]-p[c]; d*d});
        let e = max(((x + y + z) * inv) * 0.02 - 9., f(0.));
        let bits = max(1065353216. - e * 8388608., f(0.));
        let w = F(unsafe { _mm256_castsi256_ps(_mm256_cvttps_epi32(bits.0)) }) * k;
        let w = w.and(w.ge(f(f32::MIN_POSITIVE)));
        [p[0] * w, p[1] * w, p[2] * w, w]
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn blur(
        r: Rows,
        a: &[f32],
        b: &mut [f32],
        starts: [usize; 5],
        step: usize,
        inv: f32,
    ) -> usize {
        // Each row carries 2*largest_step replicated pixels on either side.
        // All loads, including the last eight lanes, stay in that plane.
        for x in (0..r.w / 8 * 8).step_by(8) {
            let center = unsafe { read(a, starts[2] + x, r.pitch) };
            let mut sum = [f(0.); 4];
            for j in 0..5 {
                let i = starts[j] + x;
                let k = K[j] / 256.;
                unsafe {
                    let l = tap(a, i - 2 * step, r.pitch, center, k, inv);
                    let m = tap(a, i - step, r.pitch, center, k * 4., inv);
                    let n = tap(a, i, r.pitch, center, k * 6., inv);
                    let o = tap(a, i + step, r.pitch, center, k * 4., inv);
                    let p = tap(a, i + 2 * step, r.pitch, center, k, inv);
                    for c in 0..4 {
                        sum[c] = sum[c] + (((l[c] + m[c]) + p[c]) + (n[c] + o[c]));
                    }
                }
            }
            for c in 0..3 {
                unsafe {
                    _mm256_storeu_ps(&mut b[c * r.pitch + r.pad + x], (sum[c] / sum[3]).0);
                }
            }
        }
        r.w / 8 * 8
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn synthesize(
        r: Rows,
        v: &Vst,
        planes: &[&[f32]],
        limits: &[Pixel],
        row: &mut [Pixel],
        at: usize,
        first: bool,
        last: bool,
    ) -> usize {
        let Transform::Yuv {
            to_rgb: m,
            inverse_scale: s,
            wb,
            ..
        } = &v.transform
        else {
            unreachable!()
        };
        for (i, q) in row
            .as_flattened_mut()
            .as_chunks_mut::<32>()
            .0
            .iter_mut()
            .enumerate()
        {
            let mut sum = if first { [f(0.); 4] } else { load(q) };
            let mut prev = unsafe { read(planes[0], at + 8 * i, r.pitch) };
            for (&plane, t) in planes[1..].iter().zip(limits) {
                let next = unsafe { read(plane, at + 8 * i, r.pitch) };
                for c in 0..3 {
                    let d = prev[c] - next[c];
                    sum[c] = sum[c] + (min(d + t[c], f(0.)) + max(d - t[c], f(0.)));
                }
                prev = next;
            }
            if last {
                let [a, b, d] = each3!(c=>sum[c]+prev[c]);
                let [red, green, blue] = each3!(c=>{
                    let x=max((b*m[c][1]+a*m[c][0])+d*m[c][2],f(0.));
                    let z=(x+max(x*x+v.bias*wb[c],f(0.)).sqrt())*s[c];
                    z.powf(v.inverse_exponent[c])-v.b
                });
                sum = [red, green, blue, f(-v.b)];
            }
            store(sum, q);
        }
        r.w / 8 * 8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_matches_serial_and_window() {
        let mut p = crate::Params::default();
        p.coefficients.a = [0.00012; 3];
        p.coefficients.b = [0.000003; 3];
        let d = crate::commit(
            &p,
            None,
            crate::Camera {
                maker: "",
                model: "",
                iso: 800.,
                highlight_preservation_ev: 0.,
            },
        );
        let mut g = Geometry::full_frame(663, 541);
        g.full_width = 8288;
        g.temperature = [2., 1., 1.4];
        let mut input: Vec<Pixel> = (0..g.width * g.height)
            .map(|i| std::array::from_fn(|c| ((i * 37 + c * 113) % 127) as f32 / 300.))
            .collect();
        input[0][0] = f32::NAN;
        input[1][2] = -0.;
        let mut expected = input.clone();
        wavelets(&d, g, &input, &mut expected);
        let mut work = WaveletWork::default();
        let mut out = input.clone();
        let stats = work.run(&d, g, &input, Some(&mut out), None, true);
        assert_eq!(out, expected);
        work.run(&d, g, &input, Some(&mut out), Some(stats), true);
        assert_eq!(out, expected);
        let vst = Vst::new(&d, 1., g.temperature, g.processed_maximum, true);
        for simd in [false, lx_vmath::available()] {
            stream(
                Rows::new(g, levels(g)),
                &vst,
                &input,
                &mut out,
                &stats.limits(&d, levels(g))[..levels(g)],
                simd,
            );
            assert!(out == expected, "stream mismatch, simd={simd}");
        }
        // A row-wise f64 estimate is attractive, but test its effect at
        // the same thresholds against the shipped sequential reduction.
        let rows = Rows::new(g, levels(g));
        let mut wide = stats;
        for (i, pair) in work.pyramid.windows(2).enumerate() {
            for c in 0..3 {
                wide.sums[i][c] = (0..g.height)
                    .map(|y| {
                        let pos = y * rows.stride() + c * rows.pitch + rows.pad;
                        (pos..pos + g.width)
                            .map(|j| {
                                let diff = pair[0][j] - pair[1][j];
                                f64::from(diff * diff)
                            })
                            .sum::<f64>()
                    })
                    .sum::<f64>() as f32;
            }
        }
        work.run(&d, g, &input, Some(&mut out), Some(wide), true);
        let max = out
            .as_flattened()
            .iter()
            .zip(expected.as_flattened())
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        eprintln!("f64 reduction versus serial max {max:e}");
        let halo = 2 * ((1 << levels(g)) - 1);
        let w = g.width - 48;
        let h = g.height - 20;
        let crop: Vec<_> = input
            .chunks_exact(g.width)
            .skip(10)
            .take(h)
            .flat_map(|row| row[24..24 + w].iter().copied())
            .collect();
        let mut part = crop.clone();
        WaveletWork::default().run(
            &d,
            Geometry {
                width: w,
                height: h,
                ..g
            },
            &crop,
            Some(&mut part),
            Some(stats),
            false,
        );
        for y in halo..h - halo {
            let offset = (10 + y) * g.width + 24;
            assert_eq!(
                &part[y * w + halo..y * w + w - halo],
                &expected[offset + halo..offset + w - halo]
            );
        }
    }
}
