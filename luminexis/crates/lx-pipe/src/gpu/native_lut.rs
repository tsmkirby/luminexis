//! Serial native-Rust adjustment LUTs for colorequal.
//!
//! The port's `commit_params` calls the compiled-C `lx_colorequal_luts` (OpenMP
//! inlined into one translation unit). ADR-002 keeps that binary test-only.
//! This is the same radial-basis solve transcribed as a serial loop: Cholesky
//! of A'A, then the cosine kernel. The OpenMP outlining is what moves the
//! tables by about a ulp; the pixel twin uploads these tables.

const NODES: usize = 8;
const LUT_ELEM: usize = 512;
const M_PI_F: f32 = 3.14159265358979323846;
const ANGLE_SHIFT: f32 = 20.0;

#[link(name = "ucrt")]
unsafe extern "C" {
    fn expf(x: f32) -> f32;
    fn cosf(x: f32) -> f32;
    fn sqrtf(x: f32) -> f32;
    fn ceilf(x: f32) -> f32;
    fn fmaxf(x: f32, y: f32) -> f32;
}

fn expf_r(x: f32) -> f32 { unsafe { expf(x) } }

#[link(name = "ucrt")]
unsafe extern "C" {
    fn powf(x: f32, y: f32) -> f32;
    fn exp2f(x: f32) -> f32;
}

pub fn powf_ucrt(x: f32, y: f32) -> f32 { unsafe { powf(x, y) } }
pub fn exp2f_ucrt(x: f32) -> f32 { unsafe { exp2f(x) } }
fn cosf_r(x: f32) -> f32 { unsafe { cosf(x) } }
fn sqrtf_r(x: f32) -> f32 { unsafe { sqrtf(x) } }
fn ceilf_r(x: f32) -> f32 { unsafe { ceilf(x) } }
fn fmaxf_r(x: f32, y: f32) -> f32 { unsafe { fmaxf(x, y) } }

fn deg2rad(deg: f32) -> f32 { deg * M_PI_F / 180.0 }

fn hue_node(k: usize, hue_shift: f32) -> f32 {
    deg2rad((k as f32) * 360.0 / (NODES as f32) + hue_shift + ANGLE_SHIFT)
}

fn cosine_coeffs(l: f32, c: f32) -> f32 { expf_r(-l * l / c) }

/// Saturation, hue, brightness. Each is 512 samples. Hue is not clipped.
pub fn native_adjustment_luts(
    saturation: [f32; NODES],
    hue_deg: [f32; NODES],
    brightness: [f32; NODES],
    hue_shift: f32,
    smoothing_hue: f32,
) -> [[f32; LUT_ELEM]; 3] {
    let mut hue = hue_deg;
    for v in &mut hue {
        *v = deg2rad(*v);
    }
    let sat = rbf(saturation, M_PI_F, hue_shift, true);
    let hue_lut = rbf(hue, (1.0 / smoothing_hue) * M_PI_F, hue_shift, false);
    let bright = rbf(brightness, M_PI_F, hue_shift, true);
    [sat, hue_lut, bright]
}

fn rbf(mut nodes: [f32; NODES], smoothing: f32, hue_shift: f32, clip: bool) -> [f32; LUT_ELEM] {
    let m = ceilf_r(3.0 * sqrtf_r(smoothing)) as i32;
    let mut a = [0.0f32; NODES * NODES];
    for i in 0..NODES {
        for j in 0..NODES {
            let mut sum = 0.0f32;
            for l in 0..m {
                let lf = l as f32;
                sum += cosine_coeffs(lf, smoothing)
                    * cosf_r(lf * (hue_node(i, hue_shift) - hue_node(j, hue_shift)).abs());
            }
            a[i * NODES + j] = expf_r(sum);
        }
    }
    pseudo_solve(&mut a, &mut nodes);
    let mut lut = [0.0f32; LUT_ELEM];
    for i in 0..LUT_ELEM {
        let hue = deg2rad((i as f32) * 360.0 / (LUT_ELEM as f32)) - M_PI_F;
        let mut acc = 0.0f32;
        for k in 0..NODES {
            let mut result = 0.0f32;
            for l in 0..m {
                let lf = l as f32;
                result += cosine_coeffs(lf, smoothing)
                    * cosf_r(lf * (hue - hue_node(k, hue_shift)).abs());
            }
            acc += nodes[k] * expf_r(result);
        }
        lut[i] = if clip { fmaxf_r(0.0, acc) } else { acc };
    }
    lut
}

/// Least squares `A x = y` via Cholesky of A'A. On failure `y` is left as it was.
fn pseudo_solve(a: &mut [f32], y: &mut [f32; NODES]) {
    let n = NODES;
    let mut a_square = [0.0f32; NODES * NODES];
    let mut y_square = [0.0f32; NODES];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = 0.0f32;
            for k in 0..n {
                sum += a[k * n + i] * a[k * n + j];
            }
            a_square[i * n + j] = sum;
        }
    }
    for i in 0..n {
        let mut sum = 0.0f32;
        for k in 0..n {
            sum += a[k * n + i] * y[k];
        }
        y_square[i] = sum;
    }
    if solve_hermitian(&a_square, &mut y_square) {
        *y = y_square;
    }
}

fn solve_hermitian(a: &[f32], y: &mut [f32; NODES]) -> bool {
    let n = NODES;
    let mut l = [0.0f32; NODES * NODES];
    let mut x = [0.0f32; NODES];
    if !choleski(a, &mut l) {
        return false;
    }
    for i in 0..n {
        let mut sum = y[i];
        for j in 0..i {
            sum -= l[i * n + j] * x[j];
        }
        let diag = l[i * n + i];
        if diag == 0.0 {
            return false;
        }
        x[i] = sum / diag;
    }
    for i in (0..n).rev() {
        let mut sum = x[i];
        let mut j = n;
        while j > i + 1 {
            j -= 1;
            sum -= l[j * n + i] * y[j];
        }
        let diag = l[i * n + i];
        if diag == 0.0 {
            return false;
        }
        y[i] = sum / diag;
    }
    true
}

fn choleski(a: &[f32], l: &mut [f32]) -> bool {
    let n = NODES;
    if a[0] <= 0.0 {
        return false;
    }
    let mut valid = true;
    for i in 0..n {
        for j in 0..=i {
            let mut sum = 0.0f32;
            for k in 0..j {
                sum += l[i * n + k] * l[j * n + k];
            }
            if i == j {
                let temp = a[i * n + i] - sum;
                if temp < 0.0 {
                    valid = false;
                    l[i * n + j] = f32::NAN;
                } else {
                    l[i * n + j] = sqrtf_r(a[i * n + i] - sum);
                }
            } else {
                let temp = l[j * n + j];
                if temp == 0.0 {
                    valid = false;
                    l[i * n + j] = f32::NAN;
                } else {
                    l[i * n + j] = (a[i * n + j] - sum) / temp;
                }
            }
        }
    }
    valid
}

/// Young–van Vliet order-0 coefficients. `expf` is UCRT, matching the port.
pub fn gauss_coeffs(sigma: f32) -> [f32; 8] {
    let alpha = 1.695 / sigma;
    let ema = expf_r(-alpha);
    let ema2 = expf_r(-2.0 * alpha);
    let b1 = -2.0 * ema;
    let b2 = ema2;
    let k = (1.0 - ema) * (1.0 - ema) / (1.0 + (2.0 * alpha * ema) - ema2);
    let a0 = k;
    let a1 = k * (alpha - 1.0) * ema;
    let a2 = k * (alpha + 1.0) * ema;
    let a3 = -k * ema2;
    let coefp = (a0 + a1) / (1.0 + b1 + b2);
    let coefn = (a2 + a3) / (1.0 + b1 + b2);
    [a0, a1, a2, a3, b1, b2, coefp, coefn]
}

/// Logistic saturation weights. The double `exp` is UCRT, then narrowed.
pub fn satweights(contrast: f32) -> Vec<f32> {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn exp(x: f64) -> f64;
    }
    const SAT: i32 = 4096;
    let n = (2 * SAT + 1) as usize;
    let mut w = vec![0.0f32; n];
    let factor = -60.0 - 40.0 * (contrast as f64);
    for i in -SAT..=SAT {
        let val = 0.5 / (SAT as f64) * (i as f64);
        w[(i + SAT) as usize] = (1.0 / (1.0 + unsafe { exp(factor * val) })) as f32;
    }
    w
}
