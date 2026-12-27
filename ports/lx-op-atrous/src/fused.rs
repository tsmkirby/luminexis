use super::{bands, weight_exp, Band, Frame, Params};

#[derive(Default)]
pub struct Scratch {
    current: Vec<f32>,
    next: Vec<f32>,
    detail: Vec<f32>,
}

// Keep initialized storage across changes in zoom. All live samples and
// their halo are overwritten before use. Fresh zeroed allocations can
// be backed by demand-zero pages instead of a serial resize and fill.
fn plane(storage: &mut Vec<f32>, len: usize) -> &mut [f32] {
    if storage.len() < len {
        *storage = vec![0.; len];
    }
    &mut storage[..len]
}

const TAP: [f32; 5] = [1., 4., 6., 4., 1.];

fn extend<const C: usize>(row: &mut [f32], pad: usize, len: usize) {
    if pad == 0 {
        return;
    }
    let (left, rest) = row.split_at_mut(pad);
    let (pixels, right) = rest.split_at_mut(len);
    for p in left.chunks_exact_mut(C) {
        p.copy_from_slice(&pixels[..C]);
    }
    for p in right[..pad].chunks_exact_mut(C) {
        p.copy_from_slice(&pixels[len - C..]);
    }
}

// The padding belongs to the next scale. Workers can read all five rows
// without clamping individual taps, including at the image boundary.
pub(super) fn filter<const C: usize>(
    input: &[f32],
    output: &mut [f32],
    params: &Params,
    frame: Frame,
    scratch: &mut Scratch,
    opacity: Option<f32>,
) {
    let (w, h) = (frame.width, frame.height);
    assert_eq!(input.len(), w * h * 4);
    assert_eq!(output.len(), input.len());
    let levels = bands(params, frame);
    if levels.is_empty() {
        if let Some(weight) = opacity {
            lx_par::par_bands_mut(output, 4, 1024, |start, dst| {
                for (out, src) in dst
                    .chunks_exact_mut(4)
                    .zip(input[start * 4..].chunks_exact(4))
                {
                    blend_l(out, src, 0. + src[0], weight);
                }
            });
            return;
        }
        lx_par::zip_chunks_mut(input, output, 4096, |src, dst| {
            for (d, &s) in dst.iter_mut().zip(src) {
                *d = if C == 1 { s } else { 0. + s };
            }
        });
        return;
    }
    let Scratch {
        current,
        next,
        detail,
    } = scratch;
    let len = w * C;
    let stride = len + C * (2 << levels.len());
    let mut current = plane(current, stride * h);
    let mut next = plane(next, stride * h);
    lx_par::par_bands_mut(current, stride, 1, |first, rows| {
        for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
            let pixels = &input[(first + dy) * w * 4..][..w * 4];
            let data = &mut row[2 * C..][..len];
            if C == 4 {
                data.copy_from_slice(pixels);
            } else {
                for (p, x) in data.iter_mut().zip(pixels.chunks_exact(4)) {
                    *p = x[0];
                }
            }
            extend::<C>(row, 2 * C, len);
        }
    });
    let accum = if C == 4 {
        &mut *output
    } else {
        plane(detail, len * h)
    };
    for (i, &band) in levels.iter().enumerate() {
        let step = 1 << i;
        let last = i + 1 == levels.len();
        let pad = if last { 0 } else { 4 * step * C };
        let mut jobs: Vec<_> = next
            .chunks_exact_mut(stride)
            .zip(accum.chunks_exact_mut(len))
            .enumerate()
            .collect();
        // Adjacent jobs in a column of this scale share four source rows.
        if step > 1 {
            jobs.sort_unstable_by_key(|(y, _)| (y % step, *y));
        }
        lx_par::par_bands_mut(&mut jobs, 1, 1, |_, jobs| {
            for (y, (row, out)) in jobs {
                let rows: [&[f32]; 5] = std::array::from_fn(|j| {
                    let sy = (*y + j * step).saturating_sub(2 * step).min(h - 1);
                    &current[sy * stride..][..stride]
                });
                let dst = &mut row[pad..][..len];
                let mut start = 0;
                #[cfg(target_arch = "x86_64")]
                if std::arch::is_x86_feature_detected!("avx2") {
                    // SAFETY: every source row has 4*step*C extra samples.
                    start = unsafe { wide::<C>(dst, out, &rows, step * C, band, i == 0, last) };
                }
                for x in (start..len).step_by(C) {
                    scalar::<C>(
                        &rows,
                        x,
                        step * C,
                        band,
                        &mut dst[x..],
                        &mut out[x..],
                        i == 0,
                        last,
                    );
                }
                extend::<C>(row, pad, len);
            }
        });
        std::mem::swap(&mut current, &mut next);
    }
    if C == 1 {
        lx_par::par_pixels2_mut(
            &mut detail[..len * h],
            output,
            1024,
            |start, values, pixels| {
                for ((p, &l), src) in pixels
                    .chunks_exact_mut(4)
                    .zip(values.iter())
                    .zip(input[start * 4..].chunks_exact(4))
                {
                    if let Some(weight) = opacity {
                        blend_l(p, src, l, weight);
                    } else {
                        p[0] = l;
                        p[1..].copy_from_slice(&src[1..]);
                    }
                }
            },
        );
    }
}

fn scalar<const C: usize>(
    rows: &[&[f32]; 5],
    x: usize,
    s: usize,
    b: Band,
    dst: &mut [f32],
    out: &mut [f32],
    first: bool,
    last: bool,
) {
    let center = &rows[2][x + 2 * s..];
    let mut sums = [0.; 4];
    let mut weights = [0.; 4];
    for j in 0..5 {
        for i in 0..5 {
            let p = &rows[j][x + i * s..];
            let mut sq = [0.; 4];
            for c in 0..C {
                let d = center[c] - p[c];
                sq[c] = d * d;
            }
            let chroma = weight_exp(-b.sharpness * (sq[1] + sq[2]));
            let weight = [
                weight_exp((-0.5 * b.sharpness) * (sq[0] + sq[0])),
                chroma,
                chroma,
                weight_exp(0. * (sq[3] + sq[3])),
            ];
            for c in 0..C {
                let w = TAP[j] * TAP[i] * (1. / 256.) * weight[c];
                weights[c] += w;
                sums[c] += w * p[c];
            }
        }
    }
    for c in 0..C {
        let base = sums[c] / weights[c];
        let d = center[c] - base;
        let amount = (d + b.threshold[c]).min(0.) + (d - b.threshold[c]).max(0.);
        out[c] = (if first { 0. } else { out[c] }) + b.boost[c] * amount;
        if last {
            out[c] += base;
        } else {
            dst[c] = base;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn wide<const C: usize>(
    dst: &mut [f32],
    out: &mut [f32],
    rows: &[&[f32]; 5],
    s: usize,
    b: Band,
    first: bool,
    last: bool,
) -> usize {
    use lx_vmath::lanes::{f, fmax, fmin, F};
    use std::arch::x86_64::*;
    macro_rules! repeat {
        ($a:expr) => {
            if C == 1 {
                f($a[0])
            } else {
                F(_mm256_setr_ps(
                    $a[0], $a[1], $a[2], $a[3], $a[0], $a[1], $a[2], $a[3],
                ))
            }
        };
    }
    let sharp = [-0.5 * b.sharpness, -b.sharpness, -b.sharpness, 0.];
    let k = repeat!(sharp);
    let threshold = repeat!(b.threshold);
    let boost = repeat!(b.boost);
    let end = out.len() & !7;
    for x in (0..end).step_by(8) {
        let center = F(_mm256_loadu_ps(rows[2].as_ptr().add(x + 2 * s)));
        let (mut sum, mut weights) = (f(0.), f(0.));
        for j in 0..5 {
            for i in 0..5 {
                let p = F(_mm256_loadu_ps(rows[j].as_ptr().add(x + i * s)));
                let d = center - p;
                let sq = d * d;
                // Swap a and b inside each Lab pixel. L and alpha double.
                let other = if C == 4 {
                    F(_mm256_permute_ps::<0xd8>(sq.0))
                } else {
                    sq
                };
                let scaled = k * (sq + other) * f((0x402d_f854_i32 - 0x3f80_0000) as f32);
                let bits = _mm256_add_epi32(
                    _mm256_cvttps_epi32(scaled.0),
                    _mm256_set1_epi32(0x3f80_0000),
                );
                let weight = F(_mm256_castsi256_ps(_mm256_max_epi32(
                    bits,
                    _mm256_setzero_si256(),
                )));
                let w = f(TAP[j] * TAP[i] * (1. / 256.)) * weight;
                weights = weights + w;
                sum = sum + w * p;
            }
        }
        let base = sum / weights;
        let d = center - base;
        let amount = fmin(d + threshold, f(0.)) + fmax(d - threshold, f(0.));
        let ptr = out.as_mut_ptr().add(x);
        let prev = if first {
            f(0.)
        } else {
            F(_mm256_loadu_ps(ptr))
        };
        let mut result = prev + boost * amount;
        if last {
            result = result + base;
        } else {
            _mm256_storeu_ps(dst.as_mut_ptr().add(x), base.0);
        }
        _mm256_storeu_ps(ptr, result.0);
    }
    end
}

// Same normalization, arithmetic order and mask alpha as lx_blend::lab
// mode 0x1a. Keep even the power-of-two round trip for subnormal inputs.
#[inline(always)]
fn blend_l(p: &mut [f32], src: &[f32], l: f32, weight: f32) {
    p[0] = ((src[0] * 0.01) * (1. - weight) + (l * 0.01) * weight) * 100.;
    p[1] = (src[1] * (1. / 128.)) * 128.;
    p[2] = (src[2] * (1. / 128.)) * 128.;
    p[3] = weight;
}
