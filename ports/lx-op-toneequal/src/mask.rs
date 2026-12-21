//! The luminance estimators (`common/luminance_mask.h:37-291`) and `compute_luminance_mask`
//! (`TE:863-937`).
//!
//! # Association, from the DLL
//!
//! Each estimator is its own outlined `DT_OMP_FOR` body — `luminance_mask._omp_fn.0..6` at
//! `0x1f0ff5e30`, `:60b0`, `:6510`, `:68a0`, `:6bd0`, `:6ec0`, `:7180`, dispatched through the
//! jump table at `.rdata 0x1f100c040` in `method` order. Reading those bodies against the source
//! turns up four things the literal text does not say, and each one moves the result:
//!
//! 1. **The three-channel sum is `(p2 + p0) + p1`, not `((p0 + p1) + p2)`.** GCC reassociates
//!    under `-ffast-math` to fold the third lane in first. It does the same for the absolute norm
//!    and for the squared norm. [`estimator`] follows the DLL.
//! 2. **The exposure boost is folded into the estimator's constant.** MEAN divides by three, so
//!    the DLL multiplies by `0x3eaaaaab * exposure_boost` (`0.33333334f`, hoisted at
//!    `0x1f100db58`). LIGHTNESS folds `0.5f`. NORM_POWER multiplies the numerator before the
//!    divide. VALUE, NORM_1, NORM_2 and GEOMEAN multiply after.
//! 3. **GEOMEAN's `powf(lum, 1/3f)` became `cbrtf`.** `-ffast-math` rewrites the one-third power
//!    as a cube root, which is the only reason `cbrtf` is in the module's import table at all.
//!    Its argument is `(|p2| * |p0|) * |p1|`, again not the source's order.
//! 4. **Nothing is interpolated.** The estimator reads only lanes 0..2 and writes one value per
//!    pixel; lane 3 is untouched by this stage and only reaches the output through
//!    `apply_toneequalizer`'s four-lane multiply.
//!
//! `linear_contrast` (`LUM:71-76`) is `MAX((pixel - fulcrum) * contrast + fulcrum, MIN_FLOAT)`,
//! which the DLL spells as `subss; mulss; addss; maxss`, so a NaN becomes `MIN_FLOAT`.
//!
use crate::crt;
use crate::{Error, details, method};
use lx_par::par_bands_mut;

/// `linear_contrast` (`LUM:71-76`).
#[inline]
pub fn linear_contrast(pixel: f32, fulcrum: f32, contrast: f32) -> f32 {
    crt::maxss((pixel - fulcrum) * contrast + fulcrum, crate::MIN_FLOAT)
}

/// One pixel's luminance before `linear_contrast`.
///
/// Returns `None` for a `method` outside 0..6, which is the source's `default: break`: the
/// estimator writes nothing at all there, so the mask keeps whatever it held.
#[inline]
fn estimator(m: i32, p: [f32; 4], exposure_boost: f32) -> Option<f32> {
    let v = match m {
        method::MEAN => {
            // `(p2 + p0) + p1`, scaled by `(1/3 rounded) * exposure_boost`.
            let lum = (p[2] + p[0]) + p[1];
            lum * (f32::from_bits(0x3eaa_aaab) * exposure_boost)
        }
        method::LIGHTNESS => {
            let max_rgb = crt::maxss(crt::maxss(p[0], p[1]), p[2]);
            let min_rgb = crt::minss(crt::minss(p[0], p[1]), p[2]);
            // `(max + min) * (0.5f * exposure_boost)`
            (max_rgb + min_rgb) * (0.5 * exposure_boost)
        }
        method::VALUE => {
            let lum = crt::maxss(crt::maxss(p[0], p[1]), p[2]);
            lum * exposure_boost
        }
        method::NORM_1 => {
            // `(|p2| + |p0|) + |p1|`
            let lum = (crt::fabs(p[2]) + crt::fabs(p[0])) + crt::fabs(p[1]);
            lum * exposure_boost
        }
        method::NORM_2 => {
            // `(p2*p2 + p0*p0) + p1*p1`, one rounding per square, then `sqrtss`.
            let sum = (p[2] * p[2] + p[0] * p[0]) + p[1] * p[1];
            sum.sqrt() * exposure_boost
        }
        method::NORM_POWER => {
            let a0 = crt::fabs(p[0]);
            let a1 = crt::fabs(p[1]);
            let a2 = crt::fabs(p[2]);
            // numerator `((|p2|^3 + |p0|^3) + |p1|^3)`; `|p|^3` is `|p| * (p*p)`.
            let numerator = (a2 * (p[2] * p[2]) + a0 * (p[0] * p[0])) + a1 * (p[1] * p[1]);
            // denominator `((p0^2 + p2^2) + p1^2)`
            let denominator = (p[0] * p[0] + p[2] * p[2]) + p[1] * p[1];
            (exposure_boost * numerator) / denominator
        }
        method::GEOMEAN => {
            // `cbrtf((|p2| * |p0|) * |p1|) * exposure_boost`
            let lum = (crt::fabs(p[2]) * crt::fabs(p[0])) * crt::fabs(p[1]);
            crt::cbrt(lum) * exposure_boost
        }
        _ => return None,
    };
    Some(v)
}

/// `luminance_mask` (`LUM:243-282`): one value per pixel from four-lane pixels.
///
/// Returns `false` for an out-of-range `method`, leaving `output` untouched — the source's
/// `default: break`.
///
/// Eight arguments because the source's signature has eight (`exposure_boost`, `fulcrum` and
/// `contrast_boost` are the three that `compute_luminance_mask` varies per `details` branch);
/// bundling them would obscure that correspondence.
#[allow(clippy::too_many_arguments)]
pub fn luminance_mask(
    input: &[f32],
    width: usize,
    height: usize,
    m: i32,
    exposure_boost: f32,
    fulcrum: f32,
    contrast_boost: f32,
    output: &mut [f32],
) -> bool {
    let _pass = crate::profile::Pass::new("estimator");
    let n = width * height;
    if output.len() < n || input.len() < n * 4 {
        return false;
    }
    if !(method::MEAN..=method::GEOMEAN).contains(&m) {
        return false;
    }
    // Rows are independent and every value is a pure function of its own pixel, so a band
    // boundary cannot change a result.
    par_bands_mut(&mut output[..n], width.max(1), 8, |j0, band| {
        let start = j0 * width;
        let pixels = &input[start * 4..(start + band.len()) * 4];
        if m == method::NORM_2 {
            for (p, lum) in pixels.chunks_exact(4).zip(band) {
                let sum = (p[2] * p[2] + p[0] * p[0]) + p[1] * p[1];
                *lum = linear_contrast(sum.sqrt() * exposure_boost, fulcrum, contrast_boost);
            }
        } else {
            for (p, lum) in pixels.chunks_exact(4).zip(band) {
                if let Some(raw) = estimator(m, [p[0], p[1], p[2], p[3]], exposure_boost) {
                    *lum = linear_contrast(raw, fulcrum, contrast_boost);
                }
            }
        }
    });
    true
}

/// `compute_luminance_mask` (`TE:863-937`): the estimator, then the `details` refinement.
///
/// The five branches are the source's `switch`, including its `default:` — an unknown `details`
/// value behaves like NONE (unblurred, no contrast boost) rather than erroring, because that is
/// what the module does.
///
/// The quantise bounds are `exp2f(-14.0f)` and `4.0f` in every filter branch (`TE:889-929`), and
/// `d->scale` is passed through; it is 0 for every piece the CPU path builds.
pub fn compute_luminance_mask(
    input: &[f32],
    width: usize,
    height: usize,
    d: &crate::Data,
    luminance: &mut [f32],
) -> Result<(), Error> {
    compute_luminance_mask_with_team(
        input,
        width,
        height,
        d,
        luminance,
        crate::native::FIXTURE_TEAM,
    )
}

pub(crate) fn compute_luminance_mask_with_team(
    input: &[f32],
    width: usize,
    height: usize,
    d: &crate::Data,
    luminance: &mut [f32],
    team: usize,
) -> Result<(), Error> {
    let quantize_min = crate::exp2(-14.0);
    let quantize_max = 4.0f32;
    let unbuffered = |lum: &mut [f32]| -> Result<(), Error> {
        if luminance_mask(
            input,
            width,
            height,
            d.method,
            d.exposure_boost,
            0.0,
            1.0,
            lum,
        ) {
            Ok(())
        } else {
            Err(Error::NotPorted("luminance estimator outside 0..6"))
        }
    };
    let buffered = |lum: &mut [f32]| -> Result<(), Error> {
        if luminance_mask(
            input,
            width,
            height,
            d.method,
            d.exposure_boost,
            crate::CONTRAST_FULCRUM,
            d.contrast_boost,
            lum,
        ) {
            Ok(())
        } else {
            Err(Error::NotPorted("luminance estimator outside 0..6"))
        }
    };

    match d.details {
        details::NONE => unbuffered(luminance)?,
        details::AVG_GUIDED => {
            unbuffered(luminance)?;
            if !crate::guided::fast_surface_blur_with_team(
                luminance,
                width,
                height,
                d.radius.max(0) as usize,
                d.feathering,
                d.iterations,
                crate::guided::Blending::Geomean,
                d.scale,
                d.quantization,
                quantize_min,
                quantize_max,
                team,
            ) {
                return Err(Error::DegenerateGeometry);
            }
        }
        details::GUIDED => {
            buffered(luminance)?;
            if !crate::guided::fast_surface_blur_with_team(
                luminance,
                width,
                height,
                d.radius.max(0) as usize,
                d.feathering,
                d.iterations,
                crate::guided::Blending::Linear,
                d.scale,
                d.quantization,
                quantize_min,
                quantize_max,
                team,
            ) {
                return Err(Error::DegenerateGeometry);
            }
        }
        details::AVG_EIGF => {
            unbuffered(luminance)?;
            if !crate::guided::fast_eigf_surface_blur_with_team(
                luminance,
                width,
                height,
                d.radius.max(0) as f32,
                d.feathering,
                d.iterations,
                crate::guided::Blending::Geomean,
                d.scale,
                d.quantization,
                quantize_min,
                quantize_max,
                team,
            ) {
                return Err(Error::DegenerateGeometry);
            }
        }
        details::EIGF => {
            buffered(luminance)?;
            if !crate::guided::fast_eigf_surface_blur_with_team(
                luminance,
                width,
                height,
                d.radius.max(0) as f32,
                d.feathering,
                d.iterations,
                crate::guided::Blending::Linear,
                d.scale,
                d.quantization,
                quantize_min,
                quantize_max,
                team,
            ) {
                return Err(Error::DegenerateGeometry);
            }
        }
        // The source's `default:` — no blur, no contrast boost.
        _ => unbuffered(luminance)?,
    }
    Ok(())
}
