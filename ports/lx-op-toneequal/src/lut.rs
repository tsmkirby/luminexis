//! The radial-basis solve and the correction LUT (`TE:1199-1295`, `:1224-1243`).
//!
//! # What decided this shape
//!
//! Both halves are the darktable source, compiled (`src/gcc/solve_like.c`):
//!
//! - the solve is `build_interpolation_matrix` (`TE:1379-1392`) + `pseudo_solve`
//!   (`CHOL:288-340`). `_transpose_dot_matrix` vectorises into `mulps`/`addps` plus a horizontal
//!   reduction, so `A'`'s lower triangle is a function of that translation unit's vectoriser —
//!   the same finding P4-11 recorded for `colorequal`'s LUTs.
//! - the LUT is `compute_correction_lut` (`TE:1224-1243`), and GCC rewrites it: the exponent's
//!   argument becomes `(float)j * 1e-4f - (8 + center)` with the offset folded at compile time,
//!   the Gaussian denominator's reciprocal is hoisted, and the eight products are reduced as
//!   `((t0+t1)+(t2+t3)) + ((t4+t5)+(t6+t7))` (`compute_correction_lut._omp_fn.0`,
//!   `0x1f0ff7ad0-0x1f0ff7c50`). Those are optimiser identities; compiling the source
//!   reproduces them without re-deriving them by hand.
//!
//! What is *not* here: `centers_ops`, `centers_params`, `MIN_FLOAT` and the LUT length are Rust
//! constants in `lib.rs`, read from the DLL's `.rdata`, and the compiled source uses the same
//! values because it is the same source.

use crate::{CHANNELS, LUT_LEN, PIXEL_CHAN};
use crate::native::load_gomp;

/// `commit_params`'s solve (`TE:1626-1638`): the eight radial-basis coefficients from nine
/// linear band gains.
///
/// The source ignores the solve's return value on the headless path, so a singular smoothing
/// still copies the first eight slots of `factors`; this returns them either way, which is what
/// the DLL does.
pub fn solve_factors(gains: &[f32; CHANNELS], sigma: f32) -> [f32; PIXEL_CHAN] {
    let mut out = [0.0f32; PIXEL_CHAN];
    let mut ok = 0i32;
    load_gomp();
    unsafe { crate::native::lx_toneequal_factors(gains.as_ptr(), sigma, out.as_mut_ptr(), &mut ok) };
    out
}

/// The solve's status, for the tests that probe singular smoothing (`commit_params` discards it).
pub fn solve_factors_checked(gains: &[f32; CHANNELS], sigma: f32) -> ([f32; PIXEL_CHAN], bool) {
    let mut out = [0.0f32; PIXEL_CHAN];
    let mut ok = 0i32;
    load_gomp();
    unsafe { crate::native::lx_toneequal_factors(gains.as_ptr(), sigma, out.as_mut_ptr(), &mut ok) };
    (out, ok != 0)
}

/// `build_interpolation_matrix` (`TE:1379-1392`): the 9x8 matrix the solve consumes.
pub fn interpolation_matrix(sigma: f32) -> [[f32; PIXEL_CHAN]; CHANNELS] {
    let mut flat = [0.0f32; CHANNELS * PIXEL_CHAN];
    load_gomp();
    unsafe { crate::native::lx_toneequal_matrix(sigma, flat.as_mut_ptr()) };
    core::array::from_fn(|i| core::array::from_fn(|j| flat[i * PIXEL_CHAN + j]))
}

/// `compute_correction_lut` (`TE:1224-1243`): the 80,001-entry gain table over -8..0 EV.
pub fn correction_lut(sigma: f32, factors: &[f32; PIXEL_CHAN]) -> Vec<f32> {
    let mut lut = vec![0.0f32; LUT_LEN];
    load_gomp();
    unsafe { crate::native::lx_toneequal_correction_lut(lut.as_mut_ptr(), sigma, factors.as_ptr()) };
    lut
}
