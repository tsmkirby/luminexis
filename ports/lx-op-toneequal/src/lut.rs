//! The radial-basis solve and correction LUT, transcribed from the shipped
//! GCC lowering (TE:1199-1295, TE:1379-1392, CHOL:248-340).
//! See `cref/toneequal.gimple` and `docs/tasks/P4-67-result.md` for evidence.

use crate::{CHANNELS, LUT_LEN, PIXEL_CHAN};

/// `commit_params`'s solve (`TE:1626-1638`): the eight radial-basis coefficients from nine
/// linear band gains.
///
/// The source ignores the solve's return value on the headless path, so a singular smoothing
/// still copies the first eight slots of `factors`; this returns them either way, which is what
/// the DLL does.
pub fn solve_factors(gains: &[f32; CHANNELS], sigma: f32) -> [f32; PIXEL_CHAN] {
    solve_factors_checked(gains, sigma).0
}

/// The solve's status, for the tests that probe singular smoothing.
pub fn solve_factors_checked(gains: &[f32; CHANNELS], sigma: f32) -> ([f32; PIXEL_CHAN], bool) {
    let original = core::array::from_fn(|i| gains[i]);
    let a = interpolation_matrix(sigma);
    let mut square = [[0.0; PIXEL_CHAN]; PIXEL_CHAN];
    let mut y = [0.0; PIXEL_CHAN];
    for i in 0..PIXEL_CHAN {
        let t: [f32; CHANNELS] = core::array::from_fn(|k| a[k][i] * gains[k]);
        y[i] = sum9(t);
        for j in 0..=i {
            let t: [f32; CHANNELS] = core::array::from_fn(|k| a[k][i] * a[k][j]);
            // pseudo_solve._omp_fn.0.constprop: four-lane, two-lane, scalar tail.
            square[i][j] = if j < (i + 1) / 4 * 4 {
                sum9(t)
            } else if j < (i + 1) / 2 * 2 {
                (((t[3] + t[4]) + t[7]) + ((t[1] + t[2]) + t[8])) + (t[0] + (t[5] + t[6]))
            } else {
                // Packed lanes [4,3,2,0] + [8,7,6,5], then horizontal reduction.
                (((t[4] + t[8]) + (t[2] + t[6])) + ((t[3] + t[7]) + (t[0] + t[5]))) + t[1]
            };
        }
    }
    if square[0][0] <= 0.0 {
        return (original, false);
    }
    let mut l = [[0.0; PIXEL_CHAN]; PIXEL_CHAN];
    for i in 0..PIXEL_CHAN {
        for j in 0..=i {
            let t = |k: usize| l[i][k] * l[j][k];
            let (mut sum, start) = if j >= 4 {
                ((t(0) + t(2)) + (t(1) + t(3)), 4)
            } else {
                (0.0, 0)
            };
            for k in start..j {
                sum += t(k);
            }
            let value = square[i][j] - sum;
            if i == j {
                if value < 0.0 {
                    return (original, false);
                }
                l[i][j] = value.sqrt();
            } else {
                if l[j][j] == 0.0 {
                    return (original, false);
                }
                l[i][j] = value / l[j][j];
            }
        }
    }
    let mut b = [0.0; PIXEL_CHAN];
    for i in 0..PIXEL_CHAN {
        if l[i][i] == 0.0 {
            return (original, false);
        }
        let mut sum = y[i];
        let start = if i >= 4 {
            let t = |k: usize| -(l[i][k] * b[k]);
            sum += (t(0) + t(2)) + (t(1) + t(3));
            4
        } else {
            0
        };
        for j in start..i {
            sum -= l[i][j] * b[j];
        }
        b[i] = sum / l[i][i];
    }
    for i in (0..PIXEL_CHAN).rev() {
        let mut sum = b[i];
        for j in (i + 1..PIXEL_CHAN).rev() {
            sum -= l[j][i] * y[j];
        }
        y[i] = sum / l[i][i];
    }
    (y, true)
}

// Nine products in the four-channel SLP tree (GIMPLE 9310–9425).
fn sum9(t: [f32; CHANNELS]) -> f32 {
    (t[8] + (t[4] + t[5])) + (((t[0] + t[1]) + t[6]) + ((t[2] + t[3]) + t[7]))
}
/// `build_interpolation_matrix` (`TE:1379-1392`): the 9x8 matrix the solve consumes.
pub fn interpolation_matrix(sigma: f32) -> [[f32; PIXEL_CHAN]; CHANNELS] {
    // commit_params GIMPLE 29761-29835: reciprocal of sigma squared,
    // opposite signed distances, then multiplication by reciprocal.
    let reciprocal = 0.5 / (sigma * sigma);
    core::array::from_fn(|i| {
        core::array::from_fn(|j| {
            if i == 0 && j == 0 {
                return 1.0;
            }
            let param = crate::CENTERS_PARAMS[i];
            let center = crate::CENTERS_OPS[j];
            crate::crt::exp(reciprocal * ((param - center) * (center - param)))
        })
    })
}

/// `compute_correction_lut` (`TE:1224-1243`): the 80,001-entry gain table over -8..0 EV.
pub fn correction_lut(sigma: f32, factors: &[f32; PIXEL_CHAN]) -> Vec<f32> {
    // Shipped compute_correction_lut._omp_fn.0 (GIMPLE 8087-8257).
    let reciprocal = 1.0 / ((sigma * sigma) * 2.0);
    let offsets = crate::CENTERS_OPS.map(|center| 8.0 + center);
    (0..LUT_LEN)
        .map(|j| {
            let x = j as f32 * 0.0001;
            let mut terms = [0.0; PIXEL_CHAN];
            terms[0] = crate::crt::exp(-(x * x * reciprocal)) * factors[0];
            for i in 1..PIXEL_CHAN {
                let radius = x - offsets[i];
                let exponent = (offsets[i] - x) * (reciprocal * radius);
                terms[i] = crate::crt::exp(exponent) * factors[i];
            }
            let result = ((terms[6] + terms[7]) + (terms[4] + terms[5]))
                + ((terms[2] + terms[3]) + (terms[0] + terms[1]));
            crate::guided::fast_clamp(result, 0.25, 4.0)
        })
        .collect()
}
