//! Young–van Vliet / Deriche IIR Gaussian, `common/gaussian.c` order 0 and
//! `dt_gaussian_mean_blur` (`common/gaussian.h:62-78`).
//!
//! Vertical forward, add backward, then horizontal forward, add backward.
//! Endpoint samples and each recursion input are `CLAMPF`'d at ±1e9. `ema2` is a
//! separate `expf(-2*alpha)`, not `ema*ema`. In-place: the vertical pass reads
//! the source and writes a temporary; the horizontal pass reads the temporary
//! and writes the source.

use crate::crt::{self, clampf};

fn params(sigma: f32) -> [f32; 8] {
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

/// In-place blur. `ch` is 1, 2 or 4. A non-positive size leaves `buf` unchanged
/// (the C helpers require a positive intermediate; a zero-size downsample is
/// undefined upstream).
pub fn mean_blur(buf: &mut [f32], width: i32, height: i32, ch: i32, sigma: f32) {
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
    let buf_sync = crate::parbuf::SyncBuf::from_mut(buf);
    let temp_sync = crate::parbuf::SyncBuf::from_mut(&mut temp);

    // The four-channel vector recurrence and lane zero of the general loop
    // pair each forward term with its feedback term; other general lanes
    // group input and feedback sums separately (gaussian.gimple:2?2339, 2909?3680).
    lx_par::par_index(wu, 16, |i| {
        // SAFETY: vertical pass reads buf and writes a disjoint column of temp.
        let buf = unsafe { buf_sync.read() };
        let temp = unsafe { temp_sync.write() };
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
                temp[offset + k] = yc;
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
                temp[offset + k] += yc;
            }
        }
    });

    lx_par::par_index(hu, 8, |j| {
        // SAFETY: horizontal pass reads temp and writes a disjoint row of buf.
        let temp = unsafe { temp_sync.read() };
        let buf = unsafe { buf_sync.write() };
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
                buf[offset + k] = yc;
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
                buf[offset + k] += yc;
            }
        }
    });
}
