//! `apply_toneequalizer` (`TE:778-801`) and `display_luminance_mask` (`TE:946-987`).
//!
//! # The lookup, from the DLL
//!
//! `apply_toneequalizer._omp_fn.0` (`0x1f0ff7750-0x1f0ff79dd`) is the authority:
//!
//! ```text
//! log2f(luminance[k])
//! minss  0.0f             ; fast_clamp(x, -8, 0) is min then max, bounds as second operand
//! maxss  -8.0f
//! addss  8.0f             ; (exposure - DT_TONEEQ_MIN_EV)
//! mulss  10000.0f         ; * lutres
//! ```
//!
//! and then the rounding is **not** a `roundf` call — there is no `roundf` in the DLL's import
//! table. GCC inlines it for `-ffast-math` as (`0x1f0ff79b6-0x1f0ff79d8`):
//!
//! ```text
//! m = x & 0x7fffffff            ; |x|
//! if (m >= 0x5f000000) keep x   ; 9.2e18: too big for cvttss2si
//! t = cvttss2si(m + 0.49999997f)   ; the added constant is 0x3effffff, i.e. just under 0.5
//! r = cvtsi2ss(t) | (x & 0x80000000)  ; sign restored
//! ```
//!
//! i.e. round-half-away-from-zero with a tie that goes *down* at an exact half, because the added
//! constant is one ulp below 0.5. [`round_half_away`] spells that.
//!
//! # Four lanes
//!
//! The gain multiplies **all four** lanes: `movups -0x10(%r12)` loads the RGBA quad,
//! `shufps $0x0` broadcasts the gain, `mulps`, `movups` stores (`0x1f0ff786a-0x1f0ff787e`). Alpha
//! is scaled like RGB. Only the GUI mask-display path keeps alpha separate, and that path is not
//! this one (Sol's review, correction 4).

use crate::{crt, LUT_RESOLUTION};

/// `fast_clamp(log2f(luminance), -8.0f, 0.0f)`, in the DLL's order.
#[inline]
fn lut_exposure(luminance: f32) -> f32 {
    crt::maxss(
        crt::minss(crt::log2(luminance), crate::MAX_EV),
        crate::MIN_EV,
    )
}

/// `roundf` as GCC inlines it under `-ffast-math`: magnitude plus `0x3effffff`, truncate, sign
/// restored, with the `0x5f000000` bypass for values too large to convert.
#[inline]
pub fn round_half_away(x: f32) -> f32 {
    const HALF_UNDER: f32 = f32::from_bits(0x3eff_ffff);
    const TOO_BIG: f32 = f32::from_bits(0x5f00_0000);
    let sign = x.to_bits() & 0x8000_0000;
    let mag = f32::from_bits(x.to_bits() & 0x7fff_ffff);
    if mag >= TOO_BIG {
        return x;
    }
    let t = (mag + HALF_UNDER) as i32 as f32;
    f32::from_bits(t.to_bits() | sign)
}

/// The `(unsigned)roundf(...)` LUT index for a luminance value.
#[inline]
pub fn lut_index(luminance: f32) -> usize {
    let exposure = lut_exposure(luminance);
    let scaled = (exposure - crate::MIN_EV) * LUT_RESOLUTION as f32;
    round_half_away(scaled) as usize
}

/// `apply_toneequalizer` (`TE:778-801`): the LUT gain times all four lanes.
///
/// The source notes the index cannot leave the table because `exposure` is clamped to `[-8, 0]`
/// and the table is allocated inclusively at both ends (`DT_TONEEQ_USE_LUT` block, `TE:772-800`).
/// The clamp is kept as a guard rather than a behaviour.
///
/// The source spells the loop as `DT_OMP_FOR()`, so the port bands it the same way. Every output
/// lane is a pure function of its own pixel, so the band boundary cannot change a value — which
/// `thread_invariance` pins by comparing `LX_THREADS=1` against the pool over this exact function.
pub fn apply_toneequalizer(
    input: &[f32],
    luminance: &[f32],
    output: &mut [f32],
    npixels: usize,
    lut: &[f32],
) {
    let _pass = crate::profile::Pass::new("lut");
    // One group is one RGBA pixel, so a band is always a whole image row at worst.
    lx_par::par_bands_mut(&mut output[..npixels * 4], 4, 8, |k0, band| {
        let n = band.len() / 4;
        for ((px, src), &lum) in band
            .chunks_exact_mut(4)
            .zip(input[k0 * 4..(k0 + n) * 4].chunks_exact(4))
            .zip(&luminance[k0..k0 + n])
        {
            let correction = lut[lut_index(lum).min(crate::LUT_LEN - 1)];
            for c in 0..4 {
                px[c] = correction * src[c];
            }
        }
    });
}

/// `display_luminance_mask` (`TE:946-987`): the GUI diagnostic — greyscale, with the input's
/// alpha copied through.
///
/// `sqrtf` here is `sqrtss` (`0x1f0ff76xx`), which is correctly rounded, so `f32::sqrt` is the
/// same value. `fminf`/`fmaxf` are the `minss`/`maxss` pair with their unordered rule.
pub fn display_luminance_mask(
    input: &[f32],
    luminance: &[f32],
    output: &mut [f32],
    roi_in: &crate::Roi,
    roi_out: &crate::Roi,
) {
    let offset_x = if roi_in.x < roi_out.x {
        (-roi_in.x + roi_out.x) as usize
    } else {
        0
    };
    let offset_y = if roi_in.y < roi_out.y {
        (-roi_in.y + roi_out.y) as usize
    } else {
        0
    };
    let in_width = roi_in.width.max(0) as usize;
    let out_width = roi_in.width.min(roi_out.width).max(0) as usize;
    let out_height = roi_in.height.min(roi_out.height).max(0) as usize;
    for i in 0..out_height {
        for j in 0..out_width {
            let v = luminance[(i + offset_y) * in_width + (j + offset_x)];
            // sqrtf(fminf(fmaxf(v - 0.00390625f, 0.f) / 0.99609375f, 1.f))
            let inner = crt::maxss(v - 0.003_906_25, 0.0) / 0.996_093_75;
            let intensity = crt::minss(inner, 1.0).sqrt();
            let index = (i * out_width + j) * 4;
            for c in 0..3 {
                output[index + c] = intensity;
            }
            output[index + 3] = input[((i + offset_y) * in_width + (j + offset_x)) * 4 + 3];
        }
    }
}
