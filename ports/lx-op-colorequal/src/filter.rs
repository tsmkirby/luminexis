//! Guided chromaticity filters (`colorequal.c:470-905`), including the scale-1
//! alias: when the downsample factor is 1 the full-resolution buffers are blurred
//! in place, the regression reads those blurred values, and the hue lane of
//! `corrections` is left blurred for STEP 5.

use crate::crt::{self, clip01, gmax};
use crate::gauss::{mean_blur, narrow_blur};
use crate::lut::satweight;
use crate::parbuf::Scratch;

/// `floorf(sigma - 1.5)` clamped to [1, 4] with GLib `MIN`/`MAX`.
pub fn get_scaling(sigma: f32) -> f32 {
    gmax(1.0, crt::gmin(4.0, crt::floor(sigma - 1.5)))
}

fn ds_dim(n: i32, scaling: f32) -> i32 {
    (n as f32 / scaling) as i32
}

/// `interpolate_bilinear` (`common/fast_guided_filter.h:94-152`).
pub fn bilinear(input: &[f32], w_in: usize, h_in: usize, output: &mut [f32], w_out: usize, h_out: usize, ch: usize) {
    if w_in == 0 || h_in == 0 || w_out == 0 || h_out == 0 {
        return;
    }
    let out_sync = crate::parbuf::SyncBuf::from_mut(output);
    lx_par::par_index(h_out, 8, |i| {
        for j in 0..w_out {
            let x_in = (j as f32) / (w_out as f32) * (w_in as f32);
            let y_in = (i as f32) / (h_out as f32) * (h_in as f32);
            let mut x_prev = crt::floor(x_in) as usize;
            let mut y_prev = crt::floor(y_in) as usize;
            let mut x_next = x_prev + 1;
            let mut y_next = y_prev + 1;
            if x_prev >= w_in { x_prev = w_in - 1; }
            if x_next >= w_in { x_next = w_in - 1; }
            if y_prev >= h_in { y_prev = h_in - 1; }
            if y_next >= h_in { y_next = h_in - 1; }
            let dy_next = (y_next as f32) - y_in;
            let dy_prev = 1.0 - dy_next;
            let dx_next = (x_next as f32) - x_in;
            let dx_prev = 1.0 - dx_next;
            for c in 0..ch {
                let q_nw = input[(y_prev * w_in + x_prev) * ch + c];
                let q_ne = input[(y_prev * w_in + x_next) * ch + c];
                let q_se = input[(y_next * w_in + x_next) * ch + c];
                let q_sw = input[(y_next * w_in + x_prev) * ch + c];
                // SAFETY: each output row is written by one worker.
                unsafe {
                    *out_sync.at((i * w_out + j) * ch + c) =
                        dy_prev * (q_sw * dx_next + q_se * dx_prev) + dy_next * (q_nw * dx_next + q_ne * dx_prev);
                }
            }
        }
    });
}

fn init_covariance(uv: &[f32], scratch: &mut Scratch) -> Vec<f32> {
    let pixels = uv.len() / 2;
    let mut cov = scratch.take(pixels * 4);
    let cov_sync = crate::parbuf::SyncBuf::from_mut(&mut cov);
    lx_par::par_index(pixels, 1_024, |k| {
        let u = uv[2 * k];
        let v = uv[2 * k + 1];
        // SAFETY: each pixel writes a disjoint 4-wide covariance slot.
        unsafe {
            *cov_sync.at(4 * k) = u * u;
            *cov_sync.at(4 * k + 1) = u * v;
            *cov_sync.at(4 * k + 2) = u * v;
            *cov_sync.at(4 * k + 3) = v * v;
        }
    });
    cov
}

fn finish_covariance(uv: &[f32], cov: &mut [f32]) {
    let pixels = uv.len() / 2;
    let cov_sync = crate::parbuf::SyncBuf::from_mut(cov);
    lx_par::par_index(pixels, 1_024, |k| {
        let u = uv[2 * k];
        let v = uv[2 * k + 1];
        // SAFETY: each pixel updates a disjoint 4-wide covariance slot.
        unsafe {
            *cov_sync.at(4 * k) -= u * u;
            *cov_sync.at(4 * k + 1) -= u * v;
            *cov_sync.at(4 * k + 2) -= u * v;
            *cov_sync.at(4 * k + 3) -= v * v;
        }
    });
}

/// `Sigma` comes from `cov` (plus `eps` on the diagonal). The `a` coefficients
/// come from `coeff`, which is `cov` itself in the prefilter and the
/// correction/UV correlations in the guide. `tu`/`tv` are per-pixel targets;
/// when `tu` is `None` the target is the UV sample (prefilter).
fn solve_ab(cov: &[f32], coeff: &[f32], uv: &[f32], tu: Option<&[f32]>, tv: Option<&[f32]>, eps: f32, scratch: &mut Scratch) -> (Vec<f32>, Vec<f32>) {
    let pixels = uv.len() / 2;
    let mut a = scratch.take(pixels * 4);
    let mut b = scratch.take(pixels * 2);
    let thresh = 4.0 * f32::EPSILON;
    let a_sync = crate::parbuf::SyncBuf::from_mut(&mut a);
    let b_sync = crate::parbuf::SyncBuf::from_mut(&mut b);
    lx_par::par_index(pixels, 1_024, |k| {
        let q0 = coeff[4 * k];
        let q1 = coeff[4 * k + 1];
        let q2 = coeff[4 * k + 2];
        let q3 = coeff[4 * k + 3];
        let s0 = cov[4 * k] + eps;
        let s1 = cov[4 * k + 1];
        let s2 = cov[4 * k + 2];
        let s3 = cov[4 * k + 3] + eps;
        let det = s0 * s3 - s1 * s2;
        let (a0, a1, a2, a3) = if det.abs() > thresh {
            let reciprocal = 1.0 / det;
            let i0 = s3 * reciprocal;
            let i1 = -(s1 * reciprocal);
            let i2 = -(s2 * reciprocal);
            let i3 = s0 * reciprocal;
            (q0 * i0 + q1 * i1, q0 * i2 + q1 * i3, q2 * i0 + q3 * i1, q2 * i2 + q3 * i3)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        let u = uv[2 * k];
        let v = uv[2 * k + 1];
        let t0 = match tu {
            Some(t) => t[k],
            None => u,
        };
        let t1 = match tv {
            Some(t) => t[k],
            None => v,
        };
        // SAFETY: each pixel writes disjoint a and b slots.
        unsafe {
            *a_sync.at(4 * k) = a0;
            *a_sync.at(4 * k + 1) = a1;
            *a_sync.at(4 * k + 2) = a2;
            *a_sync.at(4 * k + 3) = a3;
            *b_sync.at(2 * k) = if tu.is_none() { u * (1.0 - a0) - a1 * v } else { (t0 - a1 * v) - a0 * u };
            *b_sync.at(2 * k + 1) = t1 - (a2 * u + a3 * v);
        }
    });
    (a, b)
}

/// `_prefilter_chromaticity`. `uv` is updated in place. When not resized, the
/// blend baseline is the already-blurred UV.
pub fn prefilter(uv: &mut [f32], saturation: &[f32], width: i32, height: i32, sigma: f32, eps: f32, sat_shift: f32, weights: &[f32], scratch: &mut Scratch) {
    let scaling = get_scaling(sigma);
    let gsigma = gmax(0.2, sigma / scaling);
    let ds_w = ds_dim(width, scaling);
    let ds_h = ds_dim(height, scaling);
    if ds_w <= 0 || ds_h <= 0 {
        return;
    }
    let resized = width != ds_w || height != ds_h;
    let pixels = (width as usize) * (height as usize);

    let (a, b) = if resized {
        let mut ds = scratch.take((ds_w as usize) * (ds_h as usize) * 2);
        bilinear(uv, width as usize, height as usize, &mut ds, ds_w as usize, ds_h as usize, 2);
        let (a, b) = prefilter_ab(&mut ds, ds_w, ds_h, gsigma, eps, scratch);
        let mut af = scratch.take(pixels * 4);
        let mut bf = scratch.take(pixels * 2);
        bilinear(&a, ds_w as usize, ds_h as usize, &mut af, width as usize, height as usize, 4);
        bilinear(&b, ds_w as usize, ds_h as usize, &mut bf, width as usize, height as usize, 2);
        for done in [ds, a, b] { scratch.give(done); }
        (af, bf)
    } else {
        prefilter_ab(uv, width, height, gsigma, eps, scratch)
    };
    apply_prefilter(uv, saturation, &a, &b, sat_shift, weights);
    scratch.give(a);
    scratch.give(b);
}

fn prefilter_ab(ds_uv: &mut [f32], w: i32, h: i32, gsigma: f32, eps: f32, scratch: &mut Scratch) -> (Vec<f32>, Vec<f32>) {
    let mut cov = init_covariance(ds_uv, scratch);
    mean_blur(ds_uv, scratch, w, h, 2, gsigma);
    mean_blur(&mut cov, scratch, w, h, 4, gsigma);
    finish_covariance(ds_uv, &mut cov);
    let (mut a, mut b) = solve_ab(&cov, &cov, ds_uv, None, None, eps, scratch);
    scratch.give(cov);
    mean_blur(&mut a, scratch, w, h, 4, gsigma);
    mean_blur(&mut b, scratch, w, h, 2, gsigma);
    (a, b)
}

fn apply_prefilter(uv: &mut [f32], saturation: &[f32], a: &[f32], b: &[f32], sat_shift: f32, weights: &[f32]) {
    let pixels = saturation.len();
    let uv_sync = crate::parbuf::SyncBuf::from_mut(uv);
    lx_par::par_index(pixels, 1_024, |k| {
        // SAFETY: each pixel reads and writes its own UV pair.
        unsafe {
            let u = *uv_sync.at(2 * k);
            let v = *uv_sync.at(2 * k + 1);
            let delta0 = ((a[4 * k] * u + b[2 * k]) - u) + a[4 * k + 1] * v;
            let delta1 = ((a[4 * k + 2] * u + b[2 * k + 1]) + a[4 * k + 3] * v) - v;
            let w = satweight(weights, saturation[k] - sat_shift);
            *uv_sync.at(2 * k) = delta0 * w + u;
            *uv_sync.at(2 * k + 1) = delta1 * w + v;
        }
    });
}

/// `_guide_with_chromaticity`. When not resized, `corrections` (both lanes) and
/// `b_corrections` are blurred in place before the regression, so the hue lane
/// that STEP 5 reads has been through the Gaussian.
pub fn guide(
    uv: &mut [f32],
    corrections: &mut [f32],
    saturation: &[f32],
    b_corrections: &mut [f32],
    gradients: &[f32],
    width: i32,
    height: i32,
    sigma: f32,
    eps: f32,
    bright_shift: f32,
    sat_shift: f32,
    weights: &[f32],
    scratch: &mut Scratch,
) {
    let scaling = get_scaling(sigma);
    let gsigma = gmax(0.2, sigma / scaling);
    let ds_w = ds_dim(width, scaling);
    let ds_h = ds_dim(height, scaling);
    if ds_w <= 0 || ds_h <= 0 {
        return;
    }
    let resized = width != ds_w || height != ds_h;
    let pixels = (width as usize) * (height as usize);

    let (a, b) = if resized {
        let dsn = (ds_w as usize) * (ds_h as usize);
        let mut ds_uv = scratch.take(dsn * 2);
        let mut ds_corr = scratch.take(dsn * 2);
        let mut ds_b = scratch.take(dsn);
        bilinear(uv, width as usize, height as usize, &mut ds_uv, ds_w as usize, ds_h as usize, 2);
        bilinear(corrections, width as usize, height as usize, &mut ds_corr, ds_w as usize, ds_h as usize, 2);
        bilinear(b_corrections, width as usize, height as usize, &mut ds_b, ds_w as usize, ds_h as usize, 1);
        let (a, b) = guide_ab(&mut ds_uv, &mut ds_corr, &mut ds_b, ds_w, ds_h, gsigma, eps, scratch);
        let mut af = scratch.take(pixels * 4);
        let mut bf = scratch.take(pixels * 2);
        bilinear(&a, ds_w as usize, ds_h as usize, &mut af, width as usize, height as usize, 4);
        bilinear(&b, ds_w as usize, ds_h as usize, &mut bf, width as usize, height as usize, 2);
        for done in [ds_uv, ds_corr, ds_b, a, b] { scratch.give(done); }
        (af, bf)
    } else {
        guide_ab(uv, corrections, b_corrections, width, height, gsigma, eps, scratch)
    };
    apply_guide(uv, corrections, saturation, b_corrections, gradients, &a, &b, bright_shift, sat_shift, weights);
    scratch.give(a);
    scratch.give(b);
}

/// Replace the saturation and brightness corrections by the regression of them on UV.
fn apply_guide(
    uv: &[f32], corrections: &mut [f32], saturation: &[f32], b_corrections: &mut [f32], gradients: &[f32],
    a: &[f32], b: &[f32], bright_shift: f32, sat_shift: f32, weights: &[f32],
) {
    let pixels = b_corrections.len();
    let corr_sync = crate::parbuf::SyncBuf::from_mut(corrections);
    let b_sync = crate::parbuf::SyncBuf::from_mut(b_corrections);
    lx_par::par_index(pixels, 1_024, |k| {
        let u = uv[2 * k];
        let v = uv[2 * k + 1];
        let cv0 = (a[4 * k] * u + a[4 * k + 1] * v) + (b[2 * k] - 1.0);
        let cv1 = (a[4 * k + 2] * u + a[4 * k + 3] * v) + b[2 * k + 1];
        let gradient_weight = 1.0 - clip01(gradients[k]);
        // SAFETY: each pixel writes its own saturation-correction lane and brightness lane.
        unsafe {
            *corr_sync.at(2 * k + 1) = 1.0 + cv0 * satweight(weights, saturation[k] - sat_shift);
            *b_sync.at(k) = (cv1 * gradient_weight) * satweight(weights, saturation[k] - bright_shift);
        }
    });
}

fn guide_ab(ds_uv: &mut [f32], ds_corr: &mut [f32], ds_b: &mut [f32], w: i32, h: i32, gsigma: f32, eps: f32, scratch: &mut Scratch) -> (Vec<f32>, Vec<f32>) {
    let mut cov = init_covariance(ds_uv, scratch);
    let corr = products(ds_uv, ds_corr, ds_b, scratch);
    mean_blur(ds_uv, scratch, w, h, 2, gsigma);
    mean_blur(&mut cov, scratch, w, h, 4, gsigma);
    finish_covariance(ds_uv, &mut cov);
    let ab = regress(ds_uv, &cov, corr, ds_corr, ds_b, w, h, gsigma, eps, scratch);
    scratch.give(cov);
    ab
}

/// Products of UV with the saturation and brightness corrections.
fn products(ds_uv: &[f32], ds_corr: &[f32], ds_b: &[f32], scratch: &mut Scratch) -> Vec<f32> {
    let pixels = ds_b.len();
    let mut corr = scratch.take(pixels * 4);
    {
        let corr_sync = crate::parbuf::SyncBuf::from_mut(&mut corr);
        lx_par::par_index(pixels, 1_024, |k| {
            let u = ds_uv[2 * k];
            let v = ds_uv[2 * k + 1];
            let sat = ds_corr[2 * k + 1];
            // SAFETY: each pixel writes a disjoint 4-wide correlation slot.
            unsafe {
                *corr_sync.at(4 * k) = u * sat;
                *corr_sync.at(4 * k + 1) = v * sat;
                *corr_sync.at(4 * k + 2) = u * ds_b[k];
                *corr_sync.at(4 * k + 3) = v * ds_b[k];
            }
        });
    }
    corr
}

/// Smooth the corrections and their products with UV, then solve for the
/// coefficients. `ds_uv` is the blurred UV and `cov` its finished covariance.
fn regress(
    ds_uv: &[f32], cov: &[f32], mut corr: Vec<f32>, ds_corr: &mut [f32], ds_b: &mut [f32],
    w: i32, h: i32, gsigma: f32, eps: f32, scratch: &mut Scratch,
) -> (Vec<f32>, Vec<f32>) {
    let pixels = ds_b.len();
    mean_blur(ds_corr, scratch, w, h, 2, gsigma);
    narrow_blur(ds_b, scratch, w, h, 0.1 * gsigma);
    mean_blur(&mut corr, scratch, w, h, 4, gsigma);
    let corr_sync = crate::parbuf::SyncBuf::from_mut(&mut corr);
    lx_par::par_index(pixels, 1_024, |k| {
        let u = ds_uv[2 * k];
        let v = ds_uv[2 * k + 1];
        let sat = ds_corr[2 * k + 1];
        // SAFETY: each pixel updates a disjoint 4-wide correlation slot.
        unsafe {
            *corr_sync.at(4 * k) -= u * sat;
            *corr_sync.at(4 * k + 1) -= v * sat;
            *corr_sync.at(4 * k + 2) -= u * ds_b[k];
            *corr_sync.at(4 * k + 3) -= v * ds_b[k];
        }
    });
    let mut t_sat = scratch.take(pixels);
    let t_sync = crate::parbuf::SyncBuf::from_mut(&mut t_sat);
    lx_par::par_index(pixels, 1_024, |k| {
        // SAFETY: each pixel writes its own saturation target.
        unsafe {
            *t_sync.at(k) = ds_corr[2 * k + 1];
        }
    });
    let (mut a, mut b) = solve_ab(cov, &corr, ds_uv, Some(&t_sat), Some(ds_b), eps, scratch);
    for done in [corr, t_sat] { scratch.give(done); }
    mean_blur(&mut a, scratch, w, h, 4, gsigma);
    mean_blur(&mut b, scratch, w, h, 2, gsigma);
    (a, b)
}

/// The part of [`guide`] that the corrections do not change.
pub(crate) struct GuideFront {
    w: i32,
    h: i32,
    gsigma: f32,
    /// UV at filter size, its blur, and its finished covariance.
    uv: Vec<f32>,
    mean: Vec<f32>,
    cov: Vec<f32>,
    /// Full-size UV, when the filter runs on a smaller picture.
    full_uv: Option<Vec<f32>>,
}

/// `None` where [`guide`] would leave the corrections alone.
pub(crate) fn guide_front(uv: Vec<f32>, width: i32, height: i32, sigma: f32, scratch: &mut Scratch) -> Option<GuideFront> {
    let scaling = get_scaling(sigma);
    let gsigma = gmax(0.2, sigma / scaling);
    let (w, h) = (ds_dim(width, scaling), ds_dim(height, scaling));
    if w <= 0 || h <= 0 {
        return None;
    }
    let (uv, full_uv) = if width != w || height != h {
        let mut small = vec![0.0; (w as usize) * (h as usize) * 2];
        bilinear(&uv, width as usize, height as usize, &mut small, w as usize, h as usize, 2);
        (small, Some(uv))
    } else {
        (uv, None)
    };
    let mut cov = init_covariance(&uv, scratch);
    let mut mean = uv.clone();
    mean_blur(&mut mean, scratch, w, h, 2, gsigma);
    mean_blur(&mut cov, scratch, w, h, 4, gsigma);
    finish_covariance(&mean, &mut cov);
    cov.shrink_to_fit();
    Some(GuideFront { w, h, gsigma, uv, mean, cov, full_uv })
}

/// The rest of [`guide`], for one set of corrections.
pub(crate) fn guide_finish(
    front: &GuideFront, corrections: &mut [f32], saturation: &[f32], b_corrections: &mut [f32], gradients: &[f32],
    width: i32, height: i32, eps: f32, bright_shift: f32, sat_shift: f32, weights: &[f32], scratch: &mut Scratch,
) {
    let GuideFront { w, h, gsigma, uv, mean, cov, full_uv } = front;
    let (w, h, gsigma) = (*w, *h, *gsigma);
    let (a, b) = if full_uv.is_some() {
        let (wf, hf, ws, hs) = (width as usize, height as usize, w as usize, h as usize);
        let mut ds_corr = scratch.take(ws * hs * 2);
        let mut ds_b = scratch.take(ws * hs);
        bilinear(corrections, wf, hf, &mut ds_corr, ws, hs, 2);
        bilinear(b_corrections, wf, hf, &mut ds_b, ws, hs, 1);
        let corr = products(uv, &ds_corr, &ds_b, scratch);
        let (a, b) = regress(mean, cov, corr, &mut ds_corr, &mut ds_b, w, h, gsigma, eps, scratch);
        let mut af = scratch.take(wf * hf * 4);
        let mut bf = scratch.take(wf * hf * 2);
        bilinear(&a, ws, hs, &mut af, wf, hf, 4);
        bilinear(&b, ws, hs, &mut bf, wf, hf, 2);
        for done in [ds_corr, ds_b, a, b] { scratch.give(done); }
        (af, bf)
    } else {
        let corr = products(uv, corrections, b_corrections, scratch);
        regress(mean, cov, corr, corrections, b_corrections, w, h, gsigma, eps, scratch)
    };
    // Without resizing, `guide` applies the coefficients to the blurred UV.
    let uv = full_uv.as_ref().unwrap_or(mean);
    apply_guide(uv, corrections, saturation, b_corrections, gradients, &a, &b, bright_shift, sat_shift, weights);
    scratch.give(a);
    scratch.give(b);
}
