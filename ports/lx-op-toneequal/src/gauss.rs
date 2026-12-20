//! Young–van Vliet / Deriche IIR Gaussian, `common/gaussian.c` order 0 and
//! `dt_gaussian_mean_blur` (`common/gaussian.h:62-78`).
//!
//! Vertical forward, add backward, then horizontal forward, add backward.
//! Endpoint samples and each recursion input are clamped to the supplied channel bounds. `ema2` is a
//! separate `expf(-2*alpha)`, not `ema*ema`. In-place: the vertical pass reads
//! the source and writes a temporary; the horizontal pass reads the temporary
//! and writes the source.

// Adapted from the GPL-3.0-or-later lx-op-colorequal/src/gauss.rs port of the same
// shipped Gaussian object (GIMPLE 2–2339, 2340–2540, 2909–3680).
use crate::crt;

fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if a >= mn {
        if a <= mx {
            a
        } else {
            mx
        }
    } else {
        mn
    }
}

fn params(sigma: f32) -> [f32; 8] {
    // `_compute_gauss_params`, `DT_IOP_GAUSSIAN_ZERO` (`gaussian.c:29-87`).
    let alpha = 1.695 / sigma;
    let ema = crt::exp(-alpha);
    let ema2 = crt::exp(-2.0 * alpha);
    let b1 = -2.0 * ema;
    let b2 = ema2;
    // gaussian.gimple:2444–2540, the emitted coefficient association.
    let k = (1.0 - ema) * (1.0 - ema) / (-((-2.0 * alpha) * ema) - ema2 + 1.0);
    let a0 = k;
    let a1 = k * ((alpha - 1.0) * ema);
    let a2 = k * ((alpha + 1.0) * ema);
    let a3 = -k * ema2;
    let coefp = (a0 + a1) / (b1 + (1.0 + b2));
    let coefn = (a2 + a3) / (b1 + (1.0 + b2));
    [a0, a1, a2, a3, b1, b2, coefp, coefn]
}

/// In-place blur. `ch` is 1, 2 or 4. A non-positive size leaves `buf` unchanged
/// (the C helpers require a positive intermediate; a zero-size downsample is
/// undefined upstream).
pub fn blur(
    buf: &mut [f32],
    width: i32,
    height: i32,
    ch: i32,
    sigma: f32,
    min: &[f32; 4],
    max: &[f32; 4],
) {
    let _pass = crate::profile::Pass::new("gaussian");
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

    let [a0, a1, a2, a3, b1, b2, coefp, coefn] = params(sigma);

    // The four-channel vector recurrence and lane zero of the general loop
    // pair each forward term with its feedback term; other general lanes
    // group input and feedback sums separately (gaussian.gimple:2–2339, 2909–3680).
    let mut transposed = vec![0.0; n];
    crate::boxfilter::transpose(buf, &mut transposed, wu, hu, cu);
    let mut vertical = vec![0.0; n];
    scan(
        &transposed,
        &mut vertical,
        hu,
        cu,
        min,
        max,
        [a0, a1, a2, a3, b1, b2, coefp, coefn],
    );
    crate::boxfilter::transpose(&vertical, &mut transposed, hu, wu, cu);
    scan(
        &transposed,
        &mut buf[..n],
        wu,
        cu,
        min,
        max,
        [a0, a1, a2, a3, b1, b2, coefp, coefn],
    );
}

fn scan(
    input: &[f32],
    output: &mut [f32],
    wu: usize,
    cu: usize,
    min: &[f32; 4],
    max: &[f32; 4],
    coeffs: [f32; 8],
) {
    let [a0, a1, a2, a3, b1, b2, coefp, coefn] = coeffs;
    lx_par::par_bands_mut(output, wu * cu, 8, |start, band| {
        for (local, row) in band.chunks_exact_mut(wu * cu).enumerate() {
            let j = start + local;
            let mut xp = [0.0f32; 4];
            let mut yb = [0.0f32; 4];
            let mut yp = [0.0f32; 4];
            let row0 = j * wu * cu;
            for k in 0..cu {
                xp[k] = clampf(input[row0 + k], min[k], max[k]);
                yb[k] = xp[k] * coefp;
                yp[k] = yb[k];
            }
            for i in 0..wu {
                let offset = (j * wu + i) * cu;
                for k in 0..cu {
                    let xc = clampf(input[offset + k], min[k], max[k]);
                    let yc = if cu == 4 || k == 0 {
                        (a0 * xc - b1 * yp[k]) + (a1 * xp[k] - b2 * yb[k])
                    } else {
                        (a0 * xc + a1 * xp[k]) - (b1 * yp[k] + b2 * yb[k])
                    };
                    row[i * cu + k] = yc;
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
                xn[k] = clampf(input[edge + k], min[k], max[k]);
                xa[k] = xn[k];
                yn[k] = xn[k] * coefn;
                ya[k] = yn[k];
            }
            for i in (0..wu).rev() {
                let offset = (j * wu + i) * cu;
                for k in 0..cu {
                    let xc = clampf(input[offset + k], min[k], max[k]);
                    let yc = if cu == 4 || k == 0 {
                        (a2 * xn[k] - b1 * yn[k]) + (a3 * xa[k] - b2 * ya[k])
                    } else {
                        (a2 * xn[k] + a3 * xa[k]) - (b1 * yn[k] + b2 * ya[k])
                    };
                    xa[k] = xn[k];
                    xn[k] = xc;
                    ya[k] = yn[k];
                    yn[k] = yc;
                    row[i * cu + k] += yc;
                }
            }
        }
    });
}
