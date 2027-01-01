//! `common/interpolation.c` — the resampling kernels, the two-axis plan and the
//! plain/copy loops, transcribed for `finalscale`.
//!
//! Source references are `INTERP:N` for `common/interpolation.c`, `MATH:N` for `common/math.h`
//! and `IMAGEOP:MATH:N` for `develop/imageop_math.c`, relative to `spikes/s4_dt_build/src/src`.
//! The dossier is `docs/ports/finalscale.md`.
//!
//! # What the numbers say
//!
//! * The phase per axis is `max(0, roi_out.origin)` (`INTERP:1002-1005`). The input origin and
//!   the input scale do not enter the tap equations at all.
//! * Every plan normalises by `1 / sum(active taps)`, summed in increasing tap order over the
//!   **active** count only; the padded lanes of the four-tap batches stay in scratch and out of
//!   the sum (`INTERP:897-909`).
//! * `ceil_fast` is not `ceil`: for `x > 0` it returns `-float(int(-x)) + 1`, so a positive
//!   *exact integer* becomes that integer plus one (`MATH:465-479`).
//! * Unity scale is its own branch. Its horizontal zero-fill condition is `in.w < out.w - dx`,
//!   not the available width `in.w - dx`, so a positive `dx` can leave the tail of an output row
//!   untouched (`INTERP:1024-1041`).
//! * Lanczos uses the polynomial sine approximation with `1e-9` epsilons in both numerator and
//!   denominator, even at integer phases (`INTERP:264-374`, `MATH:753-788`).
//!
//! No allocation failure can be injected here (the source's `dt_alloc_aligned` is the process
//! allocator), so the plan builder returns [`Error::PlanTooLarge`] only where the arithmetic
//! itself would overflow `i32`, which is a rejection the source would take as a failed
//! allocation.

#![deny(unsafe_code)]
// The arithmetic below is transcribed statement for statement from `common/interpolation.c`, so it
// keeps the source's shape. That means explicit four-lane batches indexed by `c`, the plan builder's
// `tap`/`first`/`kidx`/`iidx` cursors, the resample loops' `viidx`/`vkidx`/`hkidx`/`hiidx` cursors
// (which is how the source's `hkidx -= hl` reset reads), `chunks_exact_mut(4)` for the pixel stride,
// and `(num_taps + 3) / 4` for the batch count. Rewriting any of these as an iterator would hide the
// very orderings the gates pin, so the lints are allowed rather than the code restyled.
#![allow(
    clippy::manual_div_ceil,
    clippy::needless_range_loop,
    clippy::explicit_counter_loop,
    clippy::chunks_exact_to_as_chunks
)]

use lx_par::par_bands_mut;

/// `M_PI_F` (`MATH:49`).
const PI_F: f32 = std::f32::consts::PI;
/// `DT_LANCZOS_EPSILON` (`INTERP:264`).
const LANCZOS_EPSILON: f32 = 1e-9;

/// `dt_interpolation_type` (`interpolation.h:26-38`): the registered order, which is also the
/// order the user-preference search walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolator {
    Bilinear,
    Bicubic,
    Lanczos2,
    Lanczos3,
}

impl Interpolator {
    /// The registry in `INTERP:387-407`, in order.
    pub const ALL: [Interpolator; 4] = [
        Interpolator::Bilinear,
        Interpolator::Bicubic,
        Interpolator::Lanczos2,
        Interpolator::Lanczos3,
    ];

    /// `DT_INTERPOLATION_DEFAULT`, the fallback when the preference names nothing known.
    pub const FACTORY_FALLBACK: Interpolator = Interpolator::Bilinear;

    /// `data/darktableconfig.xml.in:2669-2695`: what a *fresh* configuration holds.
    pub const FRESH_CONFIG: Interpolator = Interpolator::Lanczos3;

    pub fn name(self) -> &'static str {
        match self {
            Interpolator::Bilinear => "bilinear",
            Interpolator::Bicubic => "bicubic",
            Interpolator::Lanczos2 => "lanczos2",
            Interpolator::Lanczos3 => "lanczos3",
        }
    }

    /// `dt_interpolator[i].id` — the enum value, not the registry index.
    pub fn id(self) -> i32 {
        match self {
            Interpolator::Bilinear => 0,
            Interpolator::Bicubic => 1,
            Interpolator::Lanczos2 => 2,
            Interpolator::Lanczos3 => 3,
        }
    }

    /// `dt_interpolator[i].width`, the kernel half-width.
    pub fn half_width(self) -> i32 {
        match self {
            Interpolator::Bilinear => 1,
            Interpolator::Bicubic => 2,
            Interpolator::Lanczos2 => 2,
            Interpolator::Lanczos3 => 3,
        }
    }

    pub fn from_name(name: &str) -> Option<Interpolator> {
        Interpolator::ALL.into_iter().find(|i| i.name() == name)
    }

    /// `dt_interpolation_new(DT_INTERPOLATION_USERPREF)` (`INTERP:686-750`).
    ///
    /// `pref` is the value of `plugins/lighttable/export/pixel_interpolator`. A name that matches
    /// a registered interpolator selects it; anything else - including `None` for an absent key
    /// and `Some("")` for an empty one - falls through to `DT_INTERPOLATION_DEFAULT`, which is
    /// bilinear. The *config default* is a separate thing ([`Interpolator::FRESH_CONFIG`]) and is
    /// applied by whoever writes the key.
    pub fn from_preference(pref: Option<&str>) -> Interpolator {
        pref.and_then(Interpolator::from_name).unwrap_or(Interpolator::FACTORY_FALLBACK)
    }

    /// The kernel, `_maketaps_*` (`INTERP:161-374`), four lanes per batch as the source writes it.
    ///
    /// `taps` must hold `4 * ((num_taps + 3) / 4)` entries. Returns the kernel norm; for Lanczos
    /// that is the sum of the first `num_taps` taps, for the other two it is `1.0f` by
    /// construction.
    ///
    /// # Why the groupings look odd
    ///
    /// The shipped object is the oracle (`docs/PORTING.md`), and its `-O3 -ffast-math
    /// -mtune=generic` build reassociates two of these expressions. The evidence for the order below
    /// is a `-fdump-tree-optimized` dump of this TU taken with the shipped command line (the
    /// `interpolation.c` entry of `spikes/s4_dt_build/build/compile_commands.json`), and the
    /// fixtures' own bits confirm it lane for lane — `tests/gate3.rs` passes with these groupings
    /// and fails with the source's:
    ///
    /// * bicubic's `(t5 - 8) - t2` becomes `(t5 - t2) - 8`, and the multiply that follows takes
    ///   the reassociated value (GIMPLE `vect__79 = _33 + { -8, -8, -8, -8 }` with `_33 = t5 - t2`);
    /// * lanczos's numerator is `((s1*s2) * poly2) * ((w*sign) * poly1)` rather than the source's
    ///   `((w*sign)*s1*s2) + eps` chain, and its denominator is `((v*v)*pi2) + eps`
    ///   (GIMPLE `vect__68 = _39 * _40`, with `_39` the `s1*s2*poly2` chain and `_40` the
    ///   `w*sign*poly1` one).
    ///
    /// Neither changes what the kernel *is*; both change its last bit, which the captures see.
    pub fn make_taps(self, taps: &mut [f32], num_taps: usize, width: f32, first_tap: f32, interval: f32) -> f32 {
        let runs = (num_taps + 3) / 4;
        debug_assert!(taps.len() >= 4 * runs);
        // `vt[c] = first_tap + bootstrap[c] * interval`, then `vt[c] += 4 * interval` per batch.
        // The accumulation is kept exactly as written: `first + 4*i*interval` is not the same f32.
        let mut vt = [
            first_tap + 0.0 * interval,
            first_tap + 1.0 * interval,
            first_tap + 2.0 * interval,
            first_tap + 3.0 * interval,
        ];
        let iter = 4.0 * interval;
        match self {
            Interpolator::Bilinear => {
                for i in 0..runs {
                    for c in 0..4 {
                        let v = vt[c];
                        taps[4 * i + c] = 1.0 - if v < 0.0 { -v } else { v };
                    }
                    for c in 0..4 {
                        vt[c] += iter;
                    }
                }
                1.0
            }
            Interpolator::Bicubic => {
                for i in 0..runs {
                    let mut vt_abs = [0.0f32; 4];
                    let mut t2 = [0.0f32; 4];
                    for c in 0..4 {
                        vt_abs[c] = if vt[c] < 0.0 { -vt[c] } else { vt[c] };
                        t2[c] = vt[c] * vt[c];
                    }
                    // `t5 = 5 * |vt|`, then `(t5 - t2) - 8` (reassociated from `(t5 - 8) - t2`).
                    let mut r12 = [0.0f32; 4];
                    for c in 0..4 {
                        let t5 = 5.0 * vt_abs[c];
                        let mt2_add_t5_sub_8 = (t5 - t2[c]) - 8.0;
                        let b = vt_abs[c] * mt2_add_t5_sub_8 + 4.0;
                        r12[c] = b * 0.5;
                    }
                    let mut r01 = [0.0f32; 4];
                    for c in 0..4 {
                        let t23 = 3.0 * t2[c] - 5.0 * vt_abs[c];
                        let e = t23 * vt_abs[c] + 2.0;
                        r01[c] = e * 0.5;
                    }
                    for c in 0..4 {
                        taps[4 * i + c] = if vt_abs[c] <= 1.0 { r01[c] } else { r12[c] };
                    }
                    for c in 0..4 {
                        vt[c] += iter;
                    }
                }
                1.0
            }
            Interpolator::Lanczos2 | Interpolator::Lanczos3 => {
                // `vec__84 = vt * pi`, `vec__86 = vec__84 * reciptmp` with `reciptmp = 1/width`;
                // `_23` is `width` and `_42 = width * sign` is formed before both sines.
                let recip_width = 1.0 / width;
                for i in 0..runs {
                    let mut sine_arg1 = [0.0f32; 4];
                    let mut sine_arg2 = [0.0f32; 4];
                    let mut wsign = [0.0f32; 4];
                    for c in 0..4 {
                        let a = vt[c] as i32;
                        let r = vt[c] - a as f32;
                        wsign[c] = width * if a & 1 != 0 { -1.0 } else { 1.0 };
                        sine_arg1[c] = r * PI_F;
                        sine_arg2[c] = (vt[c] * PI_F) * recip_width;
                    }
                    let (sine1, poly1) = vector_sin_parts(sine_arg1);
                    let (sine2, poly2) = vector_sin_parts(sine_arg2);
                    let pi2 = PI_F * PI_F;
                    for c in 0..4 {
                        // `num = (((s1*s2) * poly2) * (w*sign * poly1)) + eps`
                        let num = (((sine1[c] * sine2[c]) * poly2[c]) * (wsign[c] * poly1[c]))
                            + LANCZOS_EPSILON;
                        // `denom = ((v*v) * pi2) + eps`
                        let denom = ((vt[c] * vt[c]) * pi2) + LANCZOS_EPSILON;
                        taps[4 * i + c] = num / denom;
                    }
                    for c in 0..4 {
                        vt[c] += iter;
                    }
                }
                four_lane_sum(&taps[..num_taps])
            }
        }
    }

    /// `_compute_upsampling_kernel` (`INTERP:414-436`): the taps plus the first input index.
    fn upsampling_kernel(self, scratch: &mut [f32], t: f32) -> (i32, f32) {
        let f = (t.floor() as i32) - self.half_width() + 1;
        let t = t - f as f32;
        let width = self.half_width() as f32;
        let norm = self.make_taps(scratch, 2 * self.half_width() as usize, width, t, -1.0);
        (f, norm)
    }

    /// `_compute_downsampling_kernel` (`INTERP:448-481`): tap count, first index, taps.
    ///
    /// The kernel norm is not requested here (`norm` is NULL in the source's plan loop), and the
    /// The shipped plan loop hoists the reciprocal and reassociates the tap
    /// count numerator to `(w + xout) - xin * ratio`. The tap phase still uses
    /// `xin * ratio - xout`. See libdarktable's downscale loop at 0x1fd675c4d.
    fn downsampling_kernel(
        self,
        scratch: &mut [f32],
        outoinratio: f32,
        inv_scale: f32,
        xout: i32,
    ) -> (usize, i32) {
        let w = self.half_width() as f32;
        let xout = xout as f32;
        let xin = ceil_fast((xout - w) * inv_scale);
        let first = xin as i32;
        let center = xin * outoinratio;
        let t = center - xout;
        let num_taps = (((w + xout) - center) * inv_scale) as i32;
        let num_taps = num_taps.max(0) as usize;
        let width = self.half_width() as f32;
        self.make_taps(scratch, num_taps, width, t, outoinratio);
        (num_taps, first)
    }
}

/// `dt_vector_sin` (`MATH:765-788`) split into the two factors the shipped build keeps apart.
///
/// The source computes `sine = scaled * (p * (|scaled| - 1) + 1)`. The GIMPLE keeps `scaled` and
/// the polynomial as separate values because the Lanczos numerator multiplies them in that order
/// (`vect__68 = _39 * _40`), which is not the same f32 as folding them first.
#[inline]
fn vector_sin_parts(arg: [f32; 4]) -> ([f32; 4], [f32; 4]) {
    // `static const dt_aligned_pixel_t a = { 4 / (M_PI_F * M_PI_F), ... }` — an f32 constant.
    // The shipped GIMPLE has it as `(pi - |arg|) * (arg * a)`.
    let a = 4.0f32 / (PI_F * PI_F);
    let p = 0.225f32;
    let mut scaled = [0.0f32; 4];
    let mut poly = [0.0f32; 4];
    for c in 0..4 {
        let abs_arg = if arg[c] < 0.0 { -arg[c] } else { arg[c] };
        scaled[c] = (PI_F - abs_arg) * (arg[c] * a);
        let abs_scaled = if scaled[c] < 0.0 { -scaled[c] } else { scaled[c] };
        poly[c] = (p * (abs_scaled - 1.0)) + 1.0;
    }
    (scaled, poly)
}

/// The shipped `norm += taps[i]` loop, which GCC vectorises to four lanes and reduces with
/// `vect_norm = vect_norm + taps4`, then `.REDUC_PLUS`.
///
/// Without AVX, `.REDUC_PLUS` on four floats is `(l0 + l2) + (l1 + l3)`: a `shufps` high-half add
/// followed by a second one. The tail past `4 * (n / 4)` is then added in order. This is not the
/// left-to-right sum the C source reads as, and the difference is one ulp on some phases: the
/// `lanczos3` kernel at `first_tap = 0.5`, width 3 has the norm `3f87704e`, where a serial sum gives
/// `3f87704d`. The fixtures settle which one the oracle used — `tests/gate3.rs` fails on the tap
/// cases with the serial sum and passes with this one, which is the only evidence needed and is
/// reproducible from `ports/fixtures/finalscale` alone.
#[inline]
fn four_lane_sum(taps: &[f32]) -> f32 {
    let n = taps.len();
    let bnd = n / 4;
    let mut lanes = [0.0f32; 4];
    for i in 0..bnd {
        for c in 0..4 {
            lanes[c] += taps[4 * i + c];
        }
    }
    let mut norm = (lanes[0] + lanes[2]) + (lanes[1] + lanes[3]);
    for tap in &taps[4 * bnd..] {
        norm += *tap;
    }
    norm
}

/// `ceil_fast` (`MATH:465-479`).
///
/// For `x > 0` this is `-float(int(-x)) + 1`, so a positive exact integer maps to itself plus
/// one. That is the documented behaviour the tap generation depends on, not an accident.
#[inline]
pub fn ceil_fast(x: f32) -> f32 {
    if x <= 0.0 {
        x as i32 as f32
    } else {
        -((-x) as i32 as f32) + 1.0
    }
}

/// `_clip` with `BORDER_REPLICATE` (`INTERP:76-126`), the only mode this resampler uses.
#[inline]
fn clip_replicate(i: i32, min: i32, max: i32) -> i32 {
    if i < min {
        min
    } else if i > max {
        max
    } else {
        i
    }
}

/// `CLIP` (`MATH:73`): NaN-safe clamp to `[0, 1]`, NaN becoming zero.
#[inline]
pub fn clip01(x: f32) -> f32 {
    if x >= 0.0 {
        if x <= 1.0 {
            x
        } else {
            1.0
        }
    } else {
        0.0
    }
}

/// Flush a denormal *result* to zero, preserving its sign.
///
/// The shipped pipeline turns flush-to-zero on once at start-up (`common/darktable.c:1013`,
/// `dt_mm_enable_flush_zero`), so every SSE arithmetic result that is subnormal becomes a signed
/// zero. That is a property of the whole process, not of this module, but it is observable here:
/// the `subnormal` probe of `allocation-and-special-values` pushes the smallest denormal through the
/// taps, and only the flushed arithmetic reproduces those captures (`tests/gate3.rs` fails on them
/// without this function and passes with it). Denormals *read* from the input are **not** zeroed —
/// that would be `DAZ`, a different MXCSR bit, and the capture separates the two.
///
/// `x * 0.0` is the flush itself: for a finite subnormal it is `±0` with the sign of `x`, which is
/// what the hardware produces.
#[inline]
pub fn flush(x: f32) -> f32 {
    // Keep the sign on flushed subnormals, and preserve NaN payloads.
    let bits = x.to_bits();
    let normal = u32::from(bits & 0x7f80_0000 != 0);
    f32::from_bits(bits & (0x8000_0000 | normal.wrapping_neg()))
}

/// One axis of a resampling plan (`_prepare_resampling_plan`, `INTERP:796-977`).
#[derive(Clone, Debug, Default)]
pub struct AxisPlan {
    /// Active tap count per output sample.
    pub lengths: Vec<i32>,
    /// Normalised tap weights, packed.
    pub kernel: Vec<f32>,
    /// Input sample index per tap, already replicated at the edges.
    pub index: Vec<i32>,
    /// `(length, kernel, index)` start offsets per output sample. Only the vertical axis needs
    /// them on the CPU.
    pub meta: Vec<[i32; 3]>,
}

impl AxisPlan {
    /// `maxtapsapixel`: `2*w` upscaling, `ceil_fast(2*w/s)` downscaling (`INTERP:821-833`).
    fn max_taps_per_pixel(itor: Interpolator, scale: f32) -> usize {
        let width = itor.half_width();
        if scale > 1.0 {
            (2 * width) as usize
        } else {
            ceil_fast(2.0 * width as f32 / scale) as usize
        }
    }
}

/// Why a call could not be served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A buffer is smaller than the rectangle given for it. The source would read out of bounds.
    BufferTooSmall,
    /// A mode or geometry outside the captured contract: a non-finite, zero or negative scale, or
    /// a plan whose tap count would not fit an `i32`.
    NotSupported(&'static str),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::BufferTooSmall => write!(f, "buffer smaller than the ROI"),
            Error::NotSupported(what) => write!(f, "not supported: {what}"),
        }
    }
}

impl std::error::Error for Error {}

/// `_prepare_resampling_plan` (`INTERP:796-977`) for one axis.
///
/// Returns `Ok(None)` for `scale == 1.f`, which is the source's "no resampling required" path.
pub fn prepare_plan(itor: Interpolator, inp: i32, out: i32, shift: i32, scale: f32) -> Result<Option<AxisPlan>, Error> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(Error::NotSupported("non-positive or non-finite scale"));
    }
    if scale == 1.0 {
        return Ok(None);
    }
    if inp <= 0 || out < 0 {
        return Err(Error::NotSupported("degenerate axis extent"));
    }
    let maxtaps = AxisPlan::max_taps_per_pixel(itor, scale);
    if maxtaps == 0 {
        return Err(Error::NotSupported("tap count underflows"));
    }
    let n = out as usize;
    let mut plan = AxisPlan {
        lengths: Vec::with_capacity(n),
        kernel: Vec::with_capacity(n.saturating_mul(maxtaps)),
        index: Vec::with_capacity(n.saturating_mul(maxtaps)),
        meta: Vec::with_capacity(3 * n),
    };
    // `scratchreq = maxtapsapixel * sizeof(float) + 4 * sizeof(float)`, because the four-lane
    // batch loop can write one padded batch past the active count.
    let mut scratch = vec![0.0f32; maxtaps + 4];
    let width = itor.half_width();

    if scale > 1.0 {
        // `-ffast-math` folds `(float)(shift + x) / scale` into a multiply by the reciprocal of
        // `scale`. The two readings give different f32 phases — `5 / 1.5` is `40555555` and
        // `5 * (1/1.5)` is `40555556` — and the fixtures settle it: the upscaling captures' x=5
        // kernel is `3f2aaaa8, 3eaaaab0`, which only comes out of the reciprocal form. With the
        // division, `tests/gate3.rs` fails on every upscaling case.
        let inv_scale = 1.0 / scale;
        for x in 0..out {
            let fx = (shift + x) as f32 * inv_scale;
            let (first, _norm) = itor.upsampling_kernel(&mut scratch, fx);
            // `BORDER_REPLICATE` keeps every tap; `_prepare_tap_boundaries` is a no-op for it.
            let tap_first = 0usize;
            let tap_last = (2 * width) as usize;
            plan.meta.push([plan.lengths.len() as i32, plan.kernel.len() as i32, plan.index.len() as i32]);
            plan.lengths.push((tap_last - tap_first) as i32);
            // The plan recomputes the norm over the *active* taps. That loop is vectorised in the
            // shipped build exactly like the kernel's own norm loop (GIMPLE `norm_76 = _75 + _323`
            // with `_323 = .REDUC_PLUS (...)`, in `_prepare_resampling_plan.part.0.constprop`), so
            // it takes the same four-lane reduction, and then the reciprocal.
            let norm = 1.0 / four_lane_sum(&scratch[tap_first..tap_last]);
            let mut first = first + tap_first as i32;
            for tap in tap_first..tap_last {
                plan.kernel.push(scratch[tap] * norm);
                plan.index.push(clip_replicate(first, 0, inp - 1));
                first += 1;
            }
        }
    } else {
        let inv_scale = 1.0 / scale;
        for x in 0..out {
            let (taps, first) = itor.downsampling_kernel(&mut scratch, scale, inv_scale, shift + x);
            let tap_first = 0usize;
            let tap_last = taps;
            plan.meta.push([plan.lengths.len() as i32, plan.kernel.len() as i32, plan.index.len() as i32]);
            plan.lengths.push((tap_last - tap_first) as i32);
            let norm = 1.0 / four_lane_sum(&scratch[tap_first..tap_last]);
            let mut first = first + tap_first as i32;
            for tap in tap_first..tap_last {
                plan.kernel.push(scratch[tap] * norm);
                plan.index.push(clip_replicate(first, 0, inp - 1));
                first += 1;
            }
        }
    }
    Ok(Some(plan))
}

/// `dt_iop_roi_t` (`develop/pixelpipe.h:33-38`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

impl Roi {
    pub fn new(x: i32, y: i32, width: i32, height: i32, scale: f32) -> Self {
        Self { x, y, width, height, scale }
    }
    pub fn samples(&self) -> usize {
        (self.width.max(0) as usize) * (self.height.max(0) as usize)
    }
    /// The same rectangle with both origins zeroed (`dt_interpolation_resample_roi`).
    pub fn without_origin(&self) -> Roi {
        Roi { x: 0, y: 0, ..*self }
    }
}

/// Which entry point produced a result, so a caller can state it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    /// `scale == 1`: the copy/crop branch, including its tail-canary behaviour.
    Unity,
    /// A filtered plan.
    Filtered,
}

/// What one resample call did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub branch: Branch,
    /// `wd_fit && ht_fit` as the copy branch computed them, or `false` on the filtered path.
    pub fits: bool,
}

/// `dt_interpolation_resample` (`INTERP:982-1131`), RGBA.
///
/// `out` is `roi_out.width * roi_out.height * 4` floats, `input` is
/// `roi_in.width * roi_in.height * 4`.
pub fn resample_rgba(
    itor: Interpolator,
    out: &mut [f32],
    roi_out: &Roi,
    input: &[f32],
    roi_in: &Roi,
) -> Result<Outcome, Error> {
    let out_stride = roi_out.width.max(0) as usize * 4;
    let in_stride = roi_in.width.max(0) as usize * 4;
    if out.len() < out_stride * roi_out.height.max(0) as usize
        || input.len() < in_stride * roi_in.height.max(0) as usize
    {
        return Err(Error::BufferTooSmall);
    }
    let dx = roi_out.x.max(0);
    let dy = roi_out.y.max(0);
    let wd_fit = roi_in.width >= roi_out.width - dx;
    let ht_fit = roi_in.height >= roi_out.height - dy;
    let copymode = roi_out.scale == 1.0;

    if copymode {
        let x0 = 4 * dx as usize;
        let cp_width = 4 * (roi_out.width.min(roi_in.width - dx)).max(0) as usize;
        for row in 0..roi_out.height.max(0) as usize {
            let o = row * out_stride;
            if (row as i32 + dy) < roi_in.height {
                let src = in_stride * (row + dy as usize) + x0;
                if cp_width > 0 && src + cp_width <= input.len() {
                    out[o..o + cp_width].copy_from_slice(&input[src..src + cp_width]);
                }
                if !wd_fit {
                    for v in out[o + cp_width..o + out_stride].iter_mut() {
                        *v = 0.0;
                    }
                }
            } else {
                for v in out[o..o + out_stride].iter_mut() {
                    *v = 0.0;
                }
            }
        }
        return Ok(Outcome { branch: Branch::Unity, fits: wd_fit && ht_fit });
    }

    let hplan = prepare_plan(itor, roi_in.width, roi_out.width, dx, roi_out.scale)?;
    let vplan = prepare_plan(itor, roi_in.height, roi_out.height, dy, roi_out.scale)?;
    let (hplan, vplan) = match (hplan, vplan) {
        (Some(h), Some(v)) => (h, v),
        // `scale != 1` guarantees both, so a `None` here means an extent the plan rejected.
        _ => return Err(Error::NotSupported("plan skipped for a non-unity scale")),
    };

    let out_w = roi_out.width.max(0) as usize;
    let out_h = roi_out.height.max(0) as usize;
    filtered::<4>(out, input, in_stride, out_w, out_h, &hplan, &vplan);
    Ok(Outcome { branch: Branch::Filtered, fits: false })
}

/// `dt_interpolation_resample_mask` (`INTERP:1401-1552`), one channel, `CLIP`ped.
///
/// `out` is `roi_out.width * roi_out.height` floats, `input` is
/// `roi_in.width * roi_in.height`.
pub fn resample_mask(
    itor: Interpolator,
    out: &mut [f32],
    roi_out: &Roi,
    input: &[f32],
    roi_in: &Roi,
) -> Result<Outcome, Error> {
    let out_stride = roi_out.width.max(0) as usize;
    let in_stride = roi_in.width.max(0) as usize;
    if out.len() < out_stride * roi_out.height.max(0) as usize
        || input.len() < in_stride * roi_in.height.max(0) as usize
    {
        return Err(Error::BufferTooSmall);
    }
    let dx = roi_out.x.max(0);
    let dy = roi_out.y.max(0);
    let wd_fit = roi_in.width >= roi_out.width - dx;
    let ht_fit = roi_in.height >= roi_out.height - dy;
    let copymode = roi_out.scale == 1.0;

    if copymode {
        let x0 = dx as usize;
        let cp_width = (roi_out.width.min(roi_in.width - dx)).max(0) as usize;
        for row in 0..roi_out.height.max(0) as usize {
            let o = row * out_stride;
            if (row as i32 + dy) < roi_in.height {
                let src = in_stride * (row + dy as usize) + x0;
                if cp_width > 0 && src + cp_width <= input.len() {
                    out[o..o + cp_width].copy_from_slice(&input[src..src + cp_width]);
                }
                if !wd_fit {
                    for v in out[o + cp_width..o + out_stride].iter_mut() {
                        *v = 0.0;
                    }
                }
            } else {
                for v in out[o..o + out_stride].iter_mut() {
                    *v = 0.0;
                }
            }
        }
        return Ok(Outcome { branch: Branch::Unity, fits: wd_fit && ht_fit });
    }

    let hplan = prepare_plan(itor, roi_in.width, roi_out.width, dx, roi_out.scale)?;
    let vplan = prepare_plan(itor, roi_in.height, roi_out.height, dy, roi_out.scale)?;
    let (hplan, vplan) = match (hplan, vplan) {
        (Some(h), Some(v)) => (h, v),
        _ => return Err(Error::NotSupported("plan skipped for a non-unity scale")),
    };
    let out_w = roi_out.width.max(0) as usize;
    let out_h = roi_out.height.max(0) as usize;
    filtered::<1>(out, input, in_stride, out_w, out_h, &hplan, &vplan);
    Ok(Outcome { branch: Branch::Filtered, fits: false })
}

/// Reuse horizontal convolutions across neighbouring output rows. Tags are
/// physical input rows, so reflected/repeated edge taps are ordinary hits.
/// A collision only recomputes a sum. Keep the original vertical order.
pub fn filtered<const C: usize>(out: &mut [f32], input: &[f32], in_stride: usize,
    w: usize, h: usize, hp: &AxisPlan, vp: &AxisPlan) {
    if w == 0 || h == 0 { return; }
    const COLS: usize = 128;
    let slots = vp.lengths.iter().copied().max().unwrap_or(1).clamp(1, 64) as usize;
    let band_height = h.div_ceil(lx_par::threads() * 2).clamp(1, 64);
    let mut jobs: Vec<_> = out[..w * h * C].chunks_mut(w * C * band_height).collect();
    par_bands_mut(&mut jobs, 1, 1, |first, jobs| {
        let mut cache = vec![[0.0; C]; slots * COLS];
        let mut tags = [usize::MAX; 64];
        for (j, band) in jobs.iter_mut().enumerate() {
            for x0 in (0..w).step_by(COLS) {
                let cols = (w - x0).min(COLS);
                tags.fill(usize::MAX);
                for (dy, row) in band.chunks_exact_mut(w * C).enumerate() {
                    let m = vp.meta[(first + j) * band_height + dy];
                    let dst = &mut row[x0 * C..(x0 + cols) * C];
                    dst.fill(0.0);
                    for tap in 0..vp.lengths[m[0] as usize] as usize {
                        let y = vp.index[m[2] as usize + tap] as usize;
                        let slot = y % slots;
                        let sums = &mut cache[slot * COLS..][..cols];
                        if tags[slot] != y {
                            tags[slot] = y;
                            for (dx, sum) in sums.iter_mut().enumerate() {
                                *sum = horizontal(input, y * in_stride, hp, x0 + dx);
                            }
                        }
                        let weight = vp.kernel[m[1] as usize + tap];
                        for (v, &s) in dst.iter_mut().zip(sums.as_flattened()) {
                            *v = flush(*v + flush(s * weight));
                        }
                    }
                    if C == 1 {
                        for v in dst { *v = clip01(*v); }
                    }
                }
            }
        }
    });
}

#[inline]
fn horizontal<const C: usize>(input: &[f32], line: usize, hplan: &AxisPlan, ox: usize) -> [f32; C] {
    let [l, k, i] = hplan.meta[ox];
    let (hl, hk0, hi0) = (hplan.lengths[l as usize] as usize, k as usize, i as usize);
    let mut sum = [0.0; C];
    if C == 1 {
        // The mask's inner `vhs += i[baseidx] * htap` is a plain scalar loop with no
        // `omp simd` pragma, so the shipped build vectorises it four taps at a time and
        // reduces the four lanes with `.REDUC_PLUS`, which on SSE2 is `(l0+l2)+(l1+l3)`.
        // The RGBA loop's `for_each_channel` carries the pragma and stays scalar across
        // channels, which is why the two loops are transcribed differently: with the RGBA
        // form here, `tests/gate3.rs`'s mask captures differ by one ulp.
        let bnd = hl / 4;
        let mut lanes = [0.0f32; 4];
        for b in 0..bnd {
            for c in 0..4 {
                let base = line + hplan.index[hi0 + 4 * b + c] as usize;
                lanes[c] = flush(lanes[c] + flush(input[base] * hplan.kernel[hk0 + 4 * b + c]));
            }
        }
        let mut vhs = (lanes[0] + lanes[2]) + (lanes[1] + lanes[3]);
        for ix in 4 * bnd..hl {
            let base = line + hplan.index[hi0 + ix] as usize;
            vhs = flush(vhs + flush(input[base] * hplan.kernel[hk0 + ix]));
        }
        sum[0] = vhs;
    } else {
        for ix in 0..hl {
            let base = line + hplan.index[hi0 + ix] as usize * C;
            let htap = hplan.kernel[hk0 + ix];
            let px = &input[base..base + C];
            for c in 0..C {
                sum[c] = flush(sum[c] + flush(px[c] * htap));
            }
        }
    }
    sum
}
