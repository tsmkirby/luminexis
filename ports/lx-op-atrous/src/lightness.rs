//! L-only wavelet decomposition for the uniform Lab L blend.
use super::{bands, weight_exp, Frame, Params};

#[derive(Default)]
pub struct LightnessScratch {
    current: Vec<f32>,
    next: Vec<f32>,
}

const TAP: [f32; 5] = [1., 4., 6., 4., 1.];

fn coarse(
    row: &mut [f32],
    src: &[f32],
    width: usize,
    height: usize,
    y: usize,
    step: usize,
    sharp: f32,
) {
    let pad = 2 * step;
    let stride = src.len() / height;
    let center = &src[y * stride + pad..][..width];
    let rows: [&[f32]; 5] = std::array::from_fn(|j| {
        let sy = (y + j * step).saturating_sub(pad).min(height - 1);
        &src[sy * stride..][..stride]
    });
    let mut start = 0;
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: the five rows include 2 * step replicated pixels on each side.
        start = unsafe { wide(row, center, &rows, step, sharp) };
    }
    for x in start..width {
        let (mut sum, mut weights) = (0., 0.);
        for j in 0..5 {
            for i in 0..5 {
                let p = rows[j][x + i * step];
                let d = center[x] - p;
                let sq = d * d;
                let w = TAP[j] * TAP[i] * (1. / 256.) * weight_exp((-0.5 * sharp) * (sq + sq));
                weights += w;
                sum += w * p;
            }
        }
        row[x] = sum / weights;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn wide(
    out: &mut [f32],
    center: &[f32],
    rows: &[&[f32]; 5],
    step: usize,
    sharp: f32,
) -> usize {
    use lx_vmath::lanes::{f, F};
    use std::arch::x86_64::*;
    let end = out.len() & !7;
    for x in (0..end).step_by(8) {
        let c = F(_mm256_loadu_ps(center.as_ptr().add(x)));
        let (mut sum, mut weights) = (f(0.), f(0.));
        for j in 0..5 {
            for i in 0..5 {
                let p = F(_mm256_loadu_ps(rows[j].as_ptr().add(x + i * step)));
                let d = c - p;
                let sq = d * d;
                let v = f(-0.5 * sharp) * (sq + sq);
                // Same truncation, overflow and sign clamp as weight_exp.
                let scaled = v * f((0x402d_f854_i32 - 0x3f80_0000) as f32);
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
        _mm256_storeu_ps(out.as_mut_ptr().add(x), (sum / weights).0);
    }
    end
}

/// Retain the input chroma. The caller still applies the normal Lab blend.
pub fn process_lightness(
    input: &[f32],
    output: &mut [f32],
    params: &Params,
    frame: Frame,
    scratch: &mut LightnessScratch,
) {
    let (w, h) = (frame.width, frame.height);
    assert_eq!(input.len(), w * h * 4);
    assert_eq!(output.len(), input.len());
    let levels = bands(params, frame);
    if levels.is_empty() {
        output.copy_from_slice(input);
        return;
    }
    let LightnessScratch { current, next } = scratch;
    let stride = w + (2 << levels.len());
    current.resize(stride * h, 0.);
    next.resize(stride * h, 0.);
    lx_par::par_bands_mut(current, stride, 1, |first, rows| {
        for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
            let pixels = &input[(first + dy) * w * 4..];
            for x in 0..w {
                row[x + 2] = pixels[x * 4];
            }
            row[..2].fill(pixels[0]);
            row[w + 2..w + 4].fill(pixels[(w - 1) * 4]);
        }
    });
    for (i, band) in levels.iter().enumerate() {
        let step = 1 << i;
        let last = i + 1 == levels.len();
        let pad = if last { 0 } else { 4 * step };
        lx_par::par_bands_mut(next, stride, 1, |first, rows| {
            for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
                coarse(
                    &mut row[pad..pad + w],
                    current,
                    w,
                    h,
                    first + dy,
                    step,
                    band.sharpness,
                );
                let (a, b) = (row[pad], row[pad + w - 1]);
                row[..pad].fill(a);
                row[pad + w..2 * pad + w].fill(b);
            }
        });
        lx_par::par_bands_mut(output, w * 4, 1, |first, rows| {
            for (dy, row) in rows.chunks_exact_mut(w * 4).enumerate() {
                let y = first + dy;
                let src = &current[y * stride + 2 * step..][..w];
                let base = &next[y * stride + pad..][..w];
                for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                    let detail = src[x] - base[x];
                    let amount =
                        (detail + band.threshold[0]).min(0.) + (detail - band.threshold[0]).max(0.);
                    pixel[0] = (if i == 0 { 0. } else { pixel[0] }) + band.boost[0] * amount;
                    if last {
                        pixel[0] += base[x];
                        let k = (y * w + x) * 4;
                        pixel[1..].copy_from_slice(&input[k + 1..k + 4]);
                    }
                }
            }
        });
        std::mem::swap(current, next);
    }
}

#[test]
fn matches_four_channels() {
    let mut scratch = LightnessScratch::default();
    for (w, h) in [(67, 53), (1025, 1024), (11, 9)] {
        let frame = Frame {
            width: w,
            height: h,
            full_width: 6032,
            full_height: 4032,
            scale: 1.,
            input_scale: 1.,
        };
        let mut input: Vec<_> = (0..w * h * 4).map(|i| (i % 197) as f32 * 0.4).collect();
        input[4] = -0.;
        input[8] = f32::NAN;
        let mut reference = vec![0.; input.len()];
        let mut actual = reference.clone();
        let mut params = Params::default();
        params.y[0][2] = 0.7;
        super::process(&input, &mut reference, &params, frame);
        process_lightness(&input, &mut actual, &params, frame, &mut scratch);
        for i in (0..input.len()).step_by(4) {
            assert_eq!(
                reference[i].to_bits(),
                actual[i].to_bits(),
                "pixel {}",
                i / 4
            );
        }
    }
}
