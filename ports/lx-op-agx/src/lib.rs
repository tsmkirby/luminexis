//! CPU port of darktable 5.6.2 `agx` (module params v7).
//!
//! Scalar f32, in the s4 Release operation order (`-O3 -ffast-math`, SSE2, no FMA).
//! Pixels are independent; `lx_par` splits them. `LX_THREADS=1` is the single loop.
//!
//! The oracle is `spikes/s4_dt_build/install/lib/darktable/plugins/libagx.dll`:
//! `commit_params` RVA `0x88e0`, `_calculate_tone_mapping_params` RVA `0x1b50`,
//! `_create_matrices` RVA `0x1700`, `process._omp_fn.0` RVA `0x22b0`. Matrix and primary helpers live in
//! `libdarktable.dll` (`mat3SSEinv` RVA `0xd08c0`, `dt_make_transposed_matrices_from_primaries_and_whitepoint`
//! RVA `0x33ab0`, `dt_rotate_and_scale_primary` RVA `0x355c0`).
//!
//! `powf`, `log2f`, `fminf`, `fmaxf`, `remainderf`, `atan2f` are the UCRT imports those DLLs tail-call; Rust's own
//! `f32` functions do not reproduce them. `sqrtf` is folded to `sqrtss` (Rust `f32::sqrt`) and `floorf` to a
//! `cvttss2si` sequence (see `floor_f`).

pub use lx_par::threads as kernel_threads;

/// UCRT math, the same imports `libagx.dll` and `libdarktable.dll` tail-call.
mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn powf(x: f32, y: f32) -> f32;
        fn log2f(x: f32) -> f32;
        fn fminf(x: f32, y: f32) -> f32;
        fn fmaxf(x: f32, y: f32) -> f32;
        fn remainderf(x: f32, y: f32) -> f32;
        fn atan2f(y: f32, x: f32) -> f32;
        fn sinf(x: f32) -> f32;
        fn cosf(x: f32) -> f32;
    }
    #[inline]
    pub fn pow(x: f32, y: f32) -> f32 { unsafe { powf(x, y) } }
    #[inline]
    pub fn log2(x: f32) -> f32 { unsafe { log2f(x) } }
    #[inline]
    pub fn min(x: f32, y: f32) -> f32 { unsafe { fminf(x, y) } }
    #[inline]
    pub fn max(x: f32, y: f32) -> f32 { unsafe { fmaxf(x, y) } }
    #[inline]
    pub fn remainder(x: f32, y: f32) -> f32 { unsafe { remainderf(x, y) } }
    #[inline]
    pub fn atan2(y: f32, x: f32) -> f32 { unsafe { atan2f(y, x) } }
    #[inline]
    pub fn sin(x: f32) -> f32 { unsafe { sinf(x) } }
    #[inline]
    pub fn cos(x: f32) -> f32 { unsafe { cosf(x) } }
}

const fn fb(bits: u32) -> f32 { f32::from_bits(bits) }

// Constants materialised in libagx.dll .rdata and read by the derived-parameter block. The comments give
// the symbol-relative offset that objdump prints (`<__FUNCTION__.10+0xNNN>`); `__FUNCTION__.10` is at VMA
// 0x23a67ec68, so e.g. +0x3a8 is VMA 0x23a67f010.
const EPSILON: f32 = fb(0x3586_37bd);        // +0x3a8, 1e-6f (_epsilon)
const ONE_MINUS_EPS: f32 = fb(0x3f7f_ffef);  // +0x3ac, 1.f - 1e-6f, folded
const INV_16_5: f32 = fb(0x3d78_3e10);       // +0x3b8, 1/16.5f
const ONE_BILLION: f32 = fb(0x4e6e_6b28);    // +0x3c4, 1e9f
const HUNDREDTH: f32 = fb(0x3c23_d70a);      // +0x3bc, 0.01f (toe/shoulder power floor)
const INV_DEFAULT_GAMMA: f32 = fb(0x3ee8_ba2e);          // +0x3b0, 1/2.2f
const NEG_DEFAULT_GAMMA_MINUS_1: f32 = fb(0xbf99_999a);  // +0x3b4, -(2.2f - 1.f)
const LUMA_R: f32 = fb(0x3e88_194d);         // +0x3fc, 0.2658180370250449f
const LUMA_G: f32 = fb(0x3f19_3552);         // +0x400, 0.59846986045365f
const LUMA_B: f32 = fb(0x3e0a_f81d);         // +0x3f8, 0.1357121025213052f
const INV_0_18: f32 = fb(0x40b1_c71c);       // +0x40c, 1/0.18f
const INV_SIX: f32 = fb(0x3e2a_aaab);        // +0x408, reciprocal used instead of /6
const FOUR: f32 = fb(0x4080_0000);           // +0x404, 4.f, the blue sextant offset
const TWO_POW_23: f32 = fb(0x4b00_0000);     // +0x334, floorf fold threshold
const ABS_MASK: u32 = 0x7fff_ffff;           // +0x338
const CLAMP_LO: f32 = fb(0xc974_2400);       // +0x3d8, -1e6f
const CLAMP_HI: f32 = fb(0x4974_2400);       // +0x3e8, 1e6f
const FLT_MAX: f32 = fb(0x7f7f_ffff);

// Params struct, `iop/agx.c:98-156` (history version 7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub look_lift: f32,
    pub look_slope: f32,
    pub look_brightness: f32,
    pub look_saturation: f32,
    pub look_original_hue_mix_ratio: f32,
    pub range_black_relative_ev: f32,
    pub range_white_relative_ev: f32,
    pub dynamic_range_scaling: f32,
    pub curve_pivot_x: f32,
    pub curve_pivot_y_linear_output: f32,
    pub curve_contrast_around_pivot: f32,
    pub curve_linear_ratio_below_pivot: f32,
    pub curve_linear_ratio_above_pivot: f32,
    pub curve_toe_power: f32,
    pub curve_shoulder_power: f32,
    pub curve_gamma: f32,
    pub auto_gamma: i32,
    pub curve_target_display_black_ratio: f32,
    pub curve_target_display_white_ratio: f32,
    pub base_primaries: i32,
    pub disable_primaries_adjustments: i32,
    pub red_inset: f32,
    pub red_rotation: f32,
    pub green_inset: f32,
    pub green_rotation: f32,
    pub blue_inset: f32,
    pub blue_rotation: f32,
    pub master_outset_ratio: f32,
    pub master_unrotation_ratio: f32,
    pub red_outset: f32,
    pub red_unrotation: f32,
    pub green_outset: f32,
    pub green_unrotation: f32,
    pub blue_outset: f32,
    pub blue_unrotation: f32,
    pub completely_reverse_primaries: i32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            look_lift: 0.0,
            look_slope: 1.0,
            look_brightness: 1.0,
            look_saturation: 1.0,
            look_original_hue_mix_ratio: 0.6,
            range_black_relative_ev: -10.0,
            range_white_relative_ev: 6.5,
            dynamic_range_scaling: 0.1,
            // `0.606060606061f` (agx.c:114), the f32 nearest 10/16.5.
            curve_pivot_x: fb(0x3f1b_26ca),
            curve_pivot_y_linear_output: 0.18,
            curve_contrast_around_pivot: 3.0,
            curve_linear_ratio_below_pivot: 0.0,
            curve_linear_ratio_above_pivot: 0.0,
            curve_toe_power: 1.5,
            curve_shoulder_power: 3.3,
            curve_gamma: 2.2,
            auto_gamma: 0,
            curve_target_display_black_ratio: 0.0,
            curve_target_display_white_ratio: 1.0,
            base_primaries: 2,
            disable_primaries_adjustments: 0,
            red_inset: 0.0,
            red_rotation: 0.0,
            green_inset: 0.0,
            green_rotation: 0.0,
            blue_inset: 0.0,
            blue_rotation: 0.0,
            master_outset_ratio: 1.0,
            master_unrotation_ratio: 1.0,
            red_outset: 0.0,
            red_unrotation: 0.0,
            green_outset: 0.0,
            green_unrotation: 0.0,
            blue_outset: 0.0,
            blue_unrotation: 0.0,
            completely_reverse_primaries: 0,
        }
    }
}

/// `tone_mapping_params_t` (agx.c:205-251), source declaration order, 124 bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneMappingParams {
    pub black_relative_ev: f32,
    pub white_relative_ev: f32,
    pub range_in_ev: f32,
    pub curve_gamma: f32,
    pub pivot_x: f32,
    pub pivot_y: f32,
    pub target_black: f32,
    pub toe_power: f32,
    pub toe_transition_x: f32,
    pub toe_transition_y: f32,
    pub toe_scale: f32,
    pub need_convex_toe: bool,
    pub toe_fallback_coefficient: f32,
    pub toe_fallback_power: f32,
    pub slope: f32,
    pub intercept: f32,
    pub target_white: f32,
    pub shoulder_power: f32,
    pub shoulder_transition_x: f32,
    pub shoulder_transition_y: f32,
    pub shoulder_scale: f32,
    pub need_concave_shoulder: bool,
    pub shoulder_fallback_coefficient: f32,
    pub shoulder_fallback_power: f32,
    pub look_lift: f32,
    pub look_slope: f32,
    pub look_power: f32,
    pub look_saturation: f32,
    pub look_original_hue_mix_ratio: f32,
    pub look_tuned: bool,
    pub restore_hue: bool,
}

/// `primaries_params_t` (agx.c:253-266).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrimariesParams {
    pub base_primaries: i32,
    pub inset: [f32; 3],
    pub rotation: [f32; 3],
    pub master_outset_ratio: f32,
    pub master_unrotation_ratio: f32,
    pub outset: [f32; 3],
    pub unrotation: [f32; 3],
}

/// `dt_iop_agx_data_t`, 184 bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub tone_mapping: ToneMappingParams,
    pub primaries: PrimariesParams,
}

/// `_set_log_mapping_params` (agx.c:803-809).
#[inline]
fn set_log_mapping_params(p: &Params, t: &mut ToneMappingParams) {
    t.white_relative_ev = p.range_white_relative_ev;
    t.black_relative_ev = p.range_black_relative_ev;
    t.range_in_ev = t.white_relative_ev - t.black_relative_ev;
}

/// `_calculate_pivot_y_at_gamma` (agx.c:773-780): `powf(CLAMPF(y, black, white), 1/gamma)`.
#[inline]
fn pivot_y_at_gamma(p: &Params, inv_gamma: f32) -> f32 {
    let base = clampf(p.curve_pivot_y_linear_output,
                      p.curve_target_display_black_ratio,
                      p.curve_target_display_white_ratio);
    crt::pow(base, inv_gamma)
}

/// `CLAMPF` (common/dttypes.h). Both lowering sites agree on the NaN case, and the port matches them: the
/// derived block uses `comiss x, lo` / `jb` (`+0x127`/`+0x12E`, branch target `+0x668` loading `lo`) and the
/// pixel loop uses `comiss a, mn` / `jb` (`+0x5BF`/`+0x5C3`, branch target `+0x67B` moving `mn` into the
/// result). `comiss` sets CF for an unordered comparison, so a NaN takes the **lower** bound at both. A NaN is
/// reachable in principle (`auto-gamma-zero` has `slope = -Inf`, `intercept = +Inf`, so the linear segment is
/// NaN at `x = 0`), but no fixture evaluates such a point: keeping the branch-free
/// `fmaxf(lo, fminf(x, hi))` form, which sends NaN to the upper bound, also passes every case.
#[inline]
fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if x >= lo {
        if x <= hi { x } else { hi }
    } else {
        lo
    }
}

/// `_adjust_pivot` (agx.c:782-801) plus `_calculate_pivot_y_at_gamma`, scheduled as one block:
/// `1/gamma` is hoisted once (`+0x1BA`, `divss xmm15,xmm9`) and shared by both pivot powers, and the
/// pivot-y clamp is the inline `comiss`/`cmpless` form.
fn adjust_pivot(p: &Params, t: &mut ToneMappingParams, inv_gamma: &mut f32) {
    // CLAMPF(pivot_x, epsilon, 1 - epsilon); the upper bound is the folded constant 0x3f7fffef.
    t.pivot_x = clampf(p.curve_pivot_x, EPSILON, ONE_MINUS_EPS);
    if p.auto_gamma != 0 {
        // +0x168 / +0x174 are the two log2f calls over the raw y and the clamped pivot, divided at +0x179.
        t.curve_gamma = if t.pivot_x > 0.0 && p.curve_pivot_y_linear_output > 0.0 {
            crt::log2(p.curve_pivot_y_linear_output) / crt::log2(t.pivot_x)
        } else {
            p.curve_gamma
        };
    } else {
        t.curve_gamma = p.curve_gamma;
    }
    *inv_gamma = 1.0 / t.curve_gamma;
    t.pivot_y = pivot_y_at_gamma(p, *inv_gamma);
}

/// `_calculate_slope_gamma_compensation` (agx.c:811-835) as the caller inlines it. Both
/// `_default_gamma * pow(...)` products fold into the `.rdata` constants `+0x3b0` (`1/2.2f`) and `+0x3b4`
/// (`-(2.2f-1)`), the two powers are multiplied at `+0x255`, then `(1/2.2f) * gamma` (`+0x1BF`, from the
/// hoisted `1/gamma` at `+0x1BA`) multiplies that at `+0x267`, so the source's two divisions become one.
#[inline]
fn slope_gamma_compensation(p: &Params, gamma: f32, pivot_y: f32) -> f32 {
    let pivot_y_at_default_gamma = pivot_y_at_gamma(p, INV_DEFAULT_GAMMA);
    let derivative_at_current_gamma = crt::pow(crt::max(EPSILON, pivot_y), gamma - 1.0);
    let derivative_at_default_gamma =
        crt::pow(crt::max(EPSILON, pivot_y_at_default_gamma), NEG_DEFAULT_GAMMA_MINUS_1);
    (derivative_at_current_gamma * derivative_at_default_gamma) * (INV_DEFAULT_GAMMA * gamma)
}

/// `_scale` (agx.c:531-553) as emitted, given the two rises the inlined callers have already reduced to
/// one f32 each (toe: `+0x2FA` for `dx * slope`, `+0x30D` for `fmaxf(eps, dy)`):
/// `fminf(1e9, powf(fmaxf(eps, actual^-p - projected^-p), -1/p))`. The exponent is formed as `-1.0f / p`
/// (toe: `+0x361` loads `-1.0f`, `+0x369` divides by the power; shoulder: `+0x4CF`, `+0x4D7`); negation is
/// exact, so that is bit-identical to `-(1/p)`.
#[inline]
fn scale_of(projected_rise: f32, actual_rise: f32, power: f32) -> f32 {
    let transformed_projected_rise = crt::pow(projected_rise, -power);
    let transformed_actual_rise = crt::pow(actual_rise, -power);
    let base = crt::max(EPSILON, transformed_actual_rise - transformed_projected_rise);
    let scale_value = crt::pow(base, -1.0 / power);
    crt::min(ONE_BILLION, scale_value)
}

/// `_calculate_slope_matching_power` (agx.c:693-698): the product first, then the division
/// (toe: `+0x3A4` `mulss`, `+0x3B5` `divss`).
#[inline]
fn slope_matching_power(slope: f32, dx: f32, dy: f32) -> f32 {
    slope * dx / dy
}

/// `_calculate_fallback_curve_coefficient` (agx.c:700-705). `-ffast-math` turns
/// `dy / powf(dx, e)` into `dy * powf(dx, -e)` (toe: `powf` at `+0x3CD`, `mulss` at `+0x5A7`;
/// shoulder: `powf` at `+0x513`, `mulss` at `+0x52F`), which also changes the overflow behaviour at
/// `curve_linear_ratio_below_pivot = 1`: the source's division gives `Inf`, the emitted multiply gives the
/// finite `powf(dx, -p) * dy`.
#[inline]
fn fallback_curve_coefficient(dy: f32, dx: f32, exponent: f32) -> f32 {
    crt::pow(dx, -exponent) * dy
}

/// `_calculate_tone_mapping_params` (agx.c:837-958), RVA `0x1b50`.
pub fn calculate_tone_mapping_params(p: &Params) -> ToneMappingParams {
    let mut t = ToneMappingParams {
        black_relative_ev: 0.0,
        white_relative_ev: 0.0,
        range_in_ev: 0.0,
        curve_gamma: 0.0,
        pivot_x: 0.0,
        pivot_y: 0.0,
        target_black: 0.0,
        toe_power: 0.0,
        toe_transition_x: 0.0,
        toe_transition_y: 0.0,
        toe_scale: 0.0,
        need_convex_toe: false,
        toe_fallback_coefficient: 0.0,
        toe_fallback_power: 0.0,
        slope: 0.0,
        intercept: 0.0,
        target_white: 0.0,
        shoulder_power: 0.0,
        shoulder_transition_x: 0.0,
        shoulder_transition_y: 0.0,
        shoulder_scale: 0.0,
        need_concave_shoulder: false,
        shoulder_fallback_coefficient: 0.0,
        shoulder_fallback_power: 0.0,
        look_lift: 0.0,
        look_slope: 0.0,
        look_power: 0.0,
        look_saturation: 0.0,
        look_original_hue_mix_ratio: 0.0,
        look_tuned: false,
        restore_hue: false,
    };

    // look (agx.c:841-855)
    t.look_lift = p.look_lift;
    t.look_slope = p.look_slope;
    t.look_saturation = p.look_saturation;
    let brightness = p.look_brightness;
    // +0x81 `comiss` / +0x9F `ja`: `brightness < 1` (unordered takes the else, i.e. `1/brightness`).
    t.look_power = if brightness < 1.0 {
        1.0 / crt::max(brightness, EPSILON).sqrt()
    } else {
        1.0 / brightness
    };
    t.look_original_hue_mix_ratio = p.look_original_hue_mix_ratio;
    t.look_tuned = p.look_slope != 1.0
        || p.look_brightness != 1.0
        || p.look_lift != 0.0
        || p.look_saturation != 1.0;
    t.restore_hue = p.look_original_hue_mix_ratio != 0.0;

    // log mapping
    set_log_mapping_params(p, &mut t);
    let mut inv_gamma = 0.0f32;
    adjust_pivot(p, &mut t, &mut inv_gamma);

    // `range_adjusted_slope` (`agx.c:860-861`) as emitted: `+0x262` multiplies the folded `1/16.5f`
    // (`.rdata` `+0x3b8`) by the contrast, `+0x26C` multiplies the range in, so the two round in that order;
    // the source's `contrast * (1/16.5f * range)` order rounds differently.
    let range_adjusted_slope = (INV_16_5 * p.curve_contrast_around_pivot) * t.range_in_ev;
    let compensation_factor = slope_gamma_compensation(p, t.curve_gamma, t.pivot_y);
    t.slope = range_adjusted_slope / compensation_factor;

    // toe (agx.c:868-906)
    t.target_black = crt::pow(p.curve_target_display_black_ratio, inv_gamma);
    t.toe_power = crt::max(HUNDREDTH, p.curve_toe_power);
    let remaining_y_below_pivot = t.pivot_y - t.target_black;
    let toe_length_y = remaining_y_below_pivot * p.curve_linear_ratio_below_pivot;
    let dx_linear_below_pivot = toe_length_y / t.slope;
    t.toe_transition_x = crt::max(EPSILON, t.pivot_x - dx_linear_below_pivot);
    let dx_linear_below_pivot = t.pivot_x - t.toe_transition_x;
    let toe_dy_below_pivot = t.slope * dx_linear_below_pivot;
    t.toe_transition_y = t.pivot_y - toe_dy_below_pivot;

    // The toe's `_scale` call (`agx.c:891-895`) with the flipped limits already cancelled. The port passes the
    // projected rise as `toe_transition_x * slope` and the actual rise as the pivot-to-black run minus the
    // toe's dy. Both are the same real numbers the source produces through `1 - toe_transition_x` and
    // `1 - toe_transition_y`; substituting the literal `toe_transition_y - target_black` form also passes
    // every fixture, so the fixtures do not discriminate the association here.
    let toe_projected_rise = t.toe_transition_x * t.slope;
    let toe_scale_actual_rise = crt::max(EPSILON, remaining_y_below_pivot - toe_dy_below_pivot);
    t.toe_scale = -scale_of(toe_projected_rise, toe_scale_actual_rise, t.toe_power);

    // The convexity probe and the fallback pair read the stored transition through a separate subtraction.
    let toe_length_x = t.toe_transition_x;
    let toe_dy_transition_to_limit = crt::max(EPSILON, t.toe_transition_y - t.target_black);
    let toe_slope_transition_to_limit = toe_dy_transition_to_limit / toe_length_x;
    t.need_convex_toe = toe_slope_transition_to_limit > t.slope;
    t.toe_fallback_power = slope_matching_power(t.slope, toe_length_x, toe_dy_transition_to_limit);
    t.toe_fallback_coefficient =
        fallback_curve_coefficient(toe_dy_transition_to_limit, toe_length_x, t.toe_fallback_power);

    // intercept = toe_transition_y - slope * toe_transition_x (`agx.c:911-912`).
    t.intercept = t.toe_transition_y - (t.slope * t.toe_transition_x);

    // shoulder (agx.c:918-956)
    t.target_white = crt::pow(p.curve_target_display_white_ratio, inv_gamma);
    let remaining_y_above_pivot = t.target_white - t.pivot_y;
    let shoulder_length_y = remaining_y_above_pivot * p.curve_linear_ratio_above_pivot;
    let dx_linear_above_pivot = shoulder_length_y / t.slope;
    t.shoulder_transition_x = crt::min(ONE_MINUS_EPS, t.pivot_x + dx_linear_above_pivot);
    let dx_linear_above_pivot = t.shoulder_transition_x - t.pivot_x;
    let shoulder_dy_above_pivot = t.slope * dx_linear_above_pivot;
    t.shoulder_transition_y = t.pivot_y + shoulder_dy_above_pivot;
    t.shoulder_power = crt::max(HUNDREDTH, p.curve_shoulder_power);

    // `shoulder_transition_x < 1` is guaranteed above, so `shoulder_length_x > 0`.
    let shoulder_length_x = 1.0 - t.shoulder_transition_x;
    let shoulder_dy_transition_to_limit =
        crt::max(EPSILON, t.target_white - t.shoulder_transition_y);
    let shoulder_projected_rise = crt::max(EPSILON, shoulder_length_x) * t.slope;
    t.shoulder_scale = scale_of(shoulder_projected_rise, shoulder_dy_transition_to_limit,
                                t.shoulder_power);

    let shoulder_slope_transition_to_limit = shoulder_dy_transition_to_limit / shoulder_length_x;
    t.need_concave_shoulder = shoulder_slope_transition_to_limit > t.slope;
    t.shoulder_fallback_power =
        slope_matching_power(t.slope, shoulder_length_x, shoulder_dy_transition_to_limit);
    t.shoulder_fallback_coefficient = fallback_curve_coefficient(
        shoulder_dy_transition_to_limit, shoulder_length_x, t.shoulder_fallback_power);

    t
}

/// `_get_primaries_params` (agx.c:960-1002). `disable` wins over `complete reverse`.
pub fn get_primaries_params(p: &Params) -> PrimariesParams {
    let mut primaries = PrimariesParams {
        base_primaries: p.base_primaries,
        inset: [p.red_inset, p.green_inset, p.blue_inset],
        rotation: [p.red_rotation, p.green_rotation, p.blue_rotation],
        master_outset_ratio: p.master_outset_ratio,
        master_unrotation_ratio: p.master_unrotation_ratio,
        outset: [0.0; 3],
        unrotation: [0.0; 3],
    };
    if p.disable_primaries_adjustments != 0 {
        for i in 0..3 {
            primaries.inset[i] = 0.0;
            primaries.rotation[i] = 0.0;
            primaries.outset[i] = 0.0;
            primaries.unrotation[i] = 0.0;
        }
    } else if p.completely_reverse_primaries != 0 {
        for i in 0..3 {
            primaries.outset[i] = primaries.inset[i];
            primaries.unrotation[i] = primaries.rotation[i];
            primaries.master_outset_ratio = 1.0;
            primaries.master_unrotation_ratio = 1.0;
        }
    } else {
        primaries.outset[0] = p.red_outset;
        primaries.outset[1] = p.green_outset;
        primaries.outset[2] = p.blue_outset;
        primaries.unrotation[0] = p.red_unrotation;
        primaries.unrotation[1] = p.green_unrotation;
        primaries.unrotation[2] = p.blue_unrotation;
    }
    primaries
}

/// `commit_params` (agx.c:2692-2703).
pub fn commit_params(p: &Params) -> Data {
    Data {
        tone_mapping: calculate_tone_mapping_params(p),
        primaries: get_primaries_params(p),
    }
}

// --- profiles -----------------------------------------------------------------------------------
// `matrix_in`, `matrix_out` and their stored transposed copies, `primaries` xy and the white xy, all as
// captured from the live LCMS tags for the s4 work profile (`ports/fixtures/work_profile_rec2020.json`,
// identical values in every fixture).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileId {
    LinRec2020,
    LinRec709,
    Srgb,
    AdobeRgb,
    DisplayP3,
}

#[derive(Clone, Copy)]
pub struct Profile {
    pub id: ProfileId,
    /// `matrix_in_transposed`, 3x3. Rows are the stored rows.
    pub matrix_in_transposed: [[f32; 3]; 3],
    pub matrix_out_transposed: [[f32; 3]; 3],
    pub primaries: [[f32; 2]; 3],
    pub whitepoint: [f32; 2],
}

static REC2020: Profile = Profile {
    id: ProfileId::LinRec2020,
    matrix_in_transposed: [
        [fb(0x3f2c_68d8), fb(0x3e8e_de67), fb(0xbafd_52fa)],
        [fb(0x3e29_a6d4), fb(0x3f2c_e390), fb(0x3cf5_9ba4)],
        [fb(0x3e00_0d09), fb(0x3d3a_d3c1), fb(0x3f4b_fe72)],
    ],
    matrix_out_transposed: [
        [fb(0x3fd2_d919), fb(0xbf2e_bff7), fb(0x3cf3_20b1)],
        [fb(0xbec9_8954), fb(0x3fd2_e4df), fb(0xbd80_e9c0)],
        [fb(0xbe71_a27b), fb(0x3c51_edd2), fb(0x3fa0_7f4d)],
    ],
    primaries: [
        [fb(0x3f35_0125), fb(0x3e95_fdb4)],
        [fb(0x3e42_c6f0), fb(0x3f46_7e68)],
        [fb(0x3e04_59c0), fb(0x3d41_19b4)],
    ],
    whitepoint: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

static REC709: Profile = Profile {
    id: ProfileId::LinRec709,
    matrix_in_transposed: [
        [fb(0x3edf_4039), fb(0x3e63_d244), fb(0x3c64_1a8c)],
        [fb(0x3ec5_2eee), fb(0x3f37_8798), fb(0x3dc6_d0ee)],
        [fb(0x3e12_78f1), fb(0x3d78_3d6e), fb(0x3f36_c21e)],
    ],
    matrix_out_transposed: [
        [fb(0x4048_974e), fb(0xbf7a_8ec5), fb(0x3d93_6463)],
        [fb(0xbfcf_024d), fb(0x3ff5_4363), fb(0xbe6a_8441)],
        [fb(0xbefb_3bf8), fb(0x3d08_f639), fb(0x3fb3_f097)],
    ],
    primaries: [
        [fb(0x3f26_0016), fb(0x3ea9_6615)],
        [fb(0x3ea4_70d5), fb(0x3f19_0de7)],
        [fb(0x3e1f_a29f), fb(0x3d87_462a)],
    ],
    whitepoint: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

static SRGB: Profile = Profile {
    id: ProfileId::Srgb,
    matrix_in_transposed: REC709.matrix_in_transposed,
    matrix_out_transposed: REC709.matrix_out_transposed,
    primaries: REC709.primaries,
    whitepoint: REC709.whitepoint,
};

static ADOBE: Profile = Profile {
    id: ProfileId::AdobeRgb,
    matrix_in_transposed: [
        [fb(0x3f1c_17ea), fb(0x3e9f_49fd), fb(0x3c9f_7c87)],
        [fb(0x3e52_34a4), fb(0x3f20_2ca0), fb(0x3d79_5c81)],
        [fb(0x3e18_c2f3), fb(0x3d81_7307), fb(0x3f3e_9af9)],
    ],
    matrix_out_transposed: [
        [fb(0x3ffb_341f), fb(0xbf7a_8ec5), fb(0x3ceb_34f2)],
        [fb(0xbf1c_54b1), fb(0x3ff5_4365), fb(0xbe10_1545)],
        [fb(0xbeae_c90a), fb(0x3d08_f636), fb(0x3fac_b541)],
    ],
    primaries: [
        [fb(0x3f26_0017), fb(0x3ea9_6616)],
        [fb(0x3e6b_b2f5), fb(0x3f33_999b)],
        [fb(0x3e1f_a2a0), fb(0x3d87_462b)],
    ],
    whitepoint: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

static DISPLAY_P3: Profile = Profile {
    id: ProfileId::DisplayP3,
    matrix_in_transposed: [
        [fb(0x3f03_dea1), fb(0x3e76_f9e1), fb(0xba89_a3b2)],
        [fb(0x3e95_7f14), fb(0x3f31_374b), fb(0x3d2b_8ac6)],
        [fb(0x3e20_de92), fb(0x3d88_51e6), fb(0x3f48_b8cb)],
    ],
    matrix_out_transposed: [
        [fb(0x4019_db40), fb(0xbf57_9b99), fb(0x3d45_73ad)],
        [fb(0xbf7d_6c42), fb(0x3fe6_4038), fb(0xbdc7_7e5e)],
        [fb(0xbecb_9706), fb(0x3c83_6714), fb(0x3fa3_12ad)],
    ],
    primaries: [
        [fb(0x3f2e_5c5c), fb(0x3ea3_4749)],
        [fb(0x3e91_b10c), fb(0x3f2c_b4a8)],
        [fb(0x3e1f_a29f), fb(0x3d87_462a)],
    ],
    whitepoint: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

pub const WORK_REC2020: &Profile = &REC2020;
pub const WORK_REC709: &Profile = &REC709;

/// `_agx_get_base_profile` (agx.c:401-481) with the s4 profile list: WORK returns the pipe's own entry,
/// the four named profiles resolve to their list entry, and anything unusable falls back to linear Rec2020.
pub fn base_profile_of(d: &Data, pipe_work: &'static Profile) -> &'static Profile {
    base_profile(d.primaries.base_primaries, pipe_work)
}

fn base_profile(base_primaries: i32, pipe_work: &'static Profile) -> &'static Profile {
    match base_primaries {
        1 => pipe_work,
        3 => &DISPLAY_P3,
        4 => &ADOBE,
        5 => &SRGB,
        // 0 (export) and 2 (Rec2020) both land on the linear Rec2020 list entry in the fixtures.
        _ => &REC2020,
    }
}

// --- matrix helpers -----------------------------------------------------------------------------

/// Padded 4x4, only the 3x3 is meaningful. Row-major, matching `dt_colormatrix_t`.
pub type Mat = [[f32; 4]; 4];

pub const fn identity() -> Mat {
    let mut m = [[0.0; 4]; 4];
    m[0][0] = 1.0;
    m[1][1] = 1.0;
    m[2][2] = 1.0;
    m
}

fn mat_from_3(m: &[[f32; 3]; 3]) -> Mat {
    let mut o = [[0.0; 4]; 4];
    let mut r = 0;
    while r < 3 {
        let mut c = 0;
        while c < 3 {
            o[r][c] = m[r][c];
            c += 1;
        }
        r += 1;
    }
    o
}

/// `dt_colormatrix_mul`, dttypes.h:205-217. The accumulator's `+ 0` is dropped by `-ffast-math`, leaving
/// `(t0 + t1) + t2`, which is the DLL's `mulps`/`addps` schedule (no FMA; baseline SSE2).
fn mat_mul(m1: &Mat, m2: &Mat) -> Mat {
    let mut dst = [[0.0; 4]; 4];
    for k in 0..3 {
        for i in 0..4 {
            let t0 = m1[k][0] * m2[0][i];
            let t1 = m1[k][1] * m2[1][i];
            let t2 = m1[k][2] * m2[2][i];
            dst[k][i] = (t0 + t1) + t2;
        }
    }
    dst
}

/// `dt_apply_transposed_color_matrix`, colorspaces_inline_conversions.h:121-127.
#[inline]
fn apply(m: &Mat, inp: [f32; 3]) -> [f32; 3] {
    let mut o = [0.0; 3];
    for r in 0..3 {
        let a = m[0][r] * inp[0];
        let b = m[1][r] * inp[1];
        let c = m[2][r] * inp[2];
        o[r] = (a + b) + c;
    }
    o
}

/// `mat3SSEinv` (libdarktable RVA `0xd08c0`) as scheduled: the determinant accumulates as
/// `(t10 + t20) + a00*c00`, the test is a strict `abs(det) < 1e-7` (`comiss`, so a NaN det inverts), and a
/// failed inversion leaves the destination untouched — the caller's zero-filled buffer therefore stays zero.
fn mat3_inv(src: &Mat) -> Option<Mat> {
    let a00 = src[0][0]; let a01 = src[0][1]; let a02 = src[0][2];
    let a10 = src[1][0]; let a11 = src[1][1]; let a12 = src[1][2];
    let a20 = src[2][0]; let a21 = src[2][1]; let a22 = src[2][2];
    let c00 = a22 * a11 - a21 * a12;
    let t10 = (a21 * a02 - a22 * a01) * a10;
    let t20 = (a12 * a01 - a11 * a02) * a20;
    let det = (t10 + t20) + a00 * c00;
    let abs_det = fb(det.to_bits() & 0x7fff_ffff);
    if abs_det < 1e-7 {
        return None;
    }
    let inv = 1.0 / det;
    let mut d = [[0.0; 4]; 4];
    d[0][0] = c00 * inv;
    d[0][1] = (a21 * a02 - a22 * a01) * inv;
    d[0][2] = (a12 * a01 - a11 * a02) * inv;
    d[1][0] = (a20 * a12 - a22 * a10) * inv;
    d[1][1] = (a22 * a00 - a20 * a02) * inv;
    d[1][2] = (a10 * a02 - a12 * a00) * inv;
    d[2][0] = (a21 * a10 - a20 * a11) * inv;
    d[2][1] = (a20 * a01 - a21 * a00) * inv;
    d[2][2] = (a11 * a00 - a10 * a01) * inv;
    Some(d)
}

/// `_sanitizeY` (colorspaces.c:2561-2575).
#[inline]
fn sanitize_y(y: f32) -> f32 {
    if y < f32::from_bits(0x3400_0000) && y >= 0.0 {
        f32::from_bits(0x3400_0000)
    } else if y < 0.0 && y > -f32::from_bits(0x3400_0000) {
        -f32::from_bits(0x3400_0000)
    } else {
        y
    }
}

/// `dt_make_transposed_matrices_from_primaries_and_whitepoint` (colorspaces.c:2577-2602).
fn matrix_from_primaries(primaries: [[f32; 2]; 3], whitepoint: [f32; 2]) -> Mat {
    let mut pm = [[0.0; 4]; 4];
    for i in 0..3 {
        let y = sanitize_y(primaries[i][1]);
        pm[i][0] = primaries[i][0] / y;
        pm[i][1] = 1.0;
        pm[i][2] = ((1.0 - primaries[i][0]) - y) / y;
    }
    let inv = mat3_inv(&pm).unwrap_or([[0.0; 4]; 4]);
    let y = sanitize_y(whitepoint[1]);
    let xyz_white = [whitepoint[0] / y, 1.0, ((1.0 - whitepoint[0]) - y) / y];
    let scale = apply(&inv, xyz_white);
    let mut out = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = scale[i] * pm[i][j];
        }
    }
    out
}

/// One edge hit of `_intersect_line_segments` (custom_primaries.c:31-48), in the form
/// `dt_rotate_and_scale_primary` actually emits: `(B.y - A.y) * cos - (B.x - A.x) * sin`.
#[inline]
fn edge_t(ax: f32, ay: f32, bx: f32, by: f32, wx: f32, wy: f32, cos_a: f32, sin_a: f32) -> f32 {
    let den = (by - ay) * cos_a - (bx - ax) * sin_a;
    if den == 0.0 {
        return FLT_MAX;
    }
    let num = (wx - ax) * (ay - by) - (wy - ay) * (ax - bx);
    let t = num / den;
    if t >= 0.0 { t } else { FLT_MAX }
}

/// `_find_distance_to_edge` (custom_primaries.c:50-74): three unrolled edges, each hit `minss`'d in.
fn distance_to_edge(profile: &Profile, cos_a: f32, sin_a: f32) -> f32 {
    let wx = profile.whitepoint[0];
    let wy = profile.whitepoint[1];
    let p = profile.primaries;
    let mut best = FLT_MAX;
    let edges = [(0usize, 1usize), (1, 2), (2, 0)];
    for (i, j) in edges {
        let t = edge_t(p[i][0], p[i][1], p[j][0], p[j][1], wx, wy, cos_a, sin_a);
        if t < best {
            best = t;
        }
    }
    best
}

/// `dt_rotate_and_scale_primary` (custom_primaries.c:76-94). libdarktable merges the source's separate
/// `cosf`/`sinf` into `sincosf`; the products stay `(scaling * distance) * cos`.
fn rotate_and_scale(profile: &Profile, scaling: f32, rotation: f32, index: usize) -> [f32; 2] {
    let dx = profile.primaries[index][0] - profile.whitepoint[0];
    let dy = profile.primaries[index][1] - profile.whitepoint[1];
    let angle = crt::atan2(dy, dx) + rotation;
    let cos_a = crt::cos(angle);
    let sin_a = crt::sin(angle);
    let distance = distance_to_edge(profile, cos_a, sin_a);
    let dx_new = (scaling * distance) * cos_a;
    let dy_new = (scaling * distance) * sin_a;
    [dx_new + profile.whitepoint[0], dy_new + profile.whitepoint[1]]
}

/// `_create_matrices` (agx.c:1222-1324, RVA `0x1700`). Returns the matrices in the argument order used by
/// `process`: `(rendering_to_xyz_transposed, pipe_to_base, base_to_rendering, rendering_to_pipe)`.
pub fn create_matrices(params: &PrimariesParams, pipe_work: &Profile, base: &Profile)
    -> (Mat, Mat, Mat, Mat) {
    let (rendering_to_xyz, pipe_to_base, base_to_rendering, rendering_to_pipe, _) =
        create_matrices_checked(params, pipe_work, base);
    (rendering_to_xyz, pipe_to_base, base_to_rendering, rendering_to_pipe)
}

/// The matrices plus whether the *outbound* inversion failed. `mat3SSEinv` writes nothing on failure
/// (`abs(det) < 1e-7`), and `_create_matrices` ignores the return code (`agx.c:1252,1319`), so
/// `rendering_to_base` there is whatever `_create_matrices`'s caller left in that stack slot. The
/// `rendering_to_pipe` derived from it is therefore undefined, not a defined zero: see
/// `docs/tasks/P4-09-result.md`. This function reports the failure so callers can tell the two apart.
pub fn create_matrices_checked(params: &PrimariesParams, pipe_work: &Profile, base: &Profile)
    -> (Mat, Mat, Mat, Mat, bool) {
    // pipe -> XYZ -> base, then its inverse.
    let pipe_to_base = mat_mul(&mat_from_3(&pipe_work.matrix_in_transposed),
                               &mat_from_3(&base.matrix_out_transposed));
    // `base_to_pipe_transposed` is left uninitialised in the source; AgX ignores the return value and only
    // ever reads it after a successful inversion, so a zeroed stand-in is the defined substitute.
    let base_to_pipe = mat3_inv(&pipe_to_base).unwrap_or([[0.0; 4]; 4]);

    let mut inset_and_rotated = [[0.0f32; 2]; 3];
    for i in 0..3 {
        inset_and_rotated[i] = rotate_and_scale(base, 1.0 - params.inset[i], params.rotation[i], i);
    }
    let rendering_to_xyz = matrix_from_primaries(inset_and_rotated, base.whitepoint);
    let base_to_rendering = mat_mul(&rendering_to_xyz, &mat_from_3(&base.matrix_out_transposed));

    let mut outset_and_unrotated = [[0.0f32; 2]; 3];
    for i in 0..3 {
        let scaling = 1.0 - params.master_outset_ratio * params.outset[i];
        outset_and_unrotated[i] = rotate_and_scale(
            base, scaling, params.master_unrotation_ratio * params.unrotation[i], i);
    }
    let outset_to_xyz = matrix_from_primaries(outset_and_unrotated, base.whitepoint);
    let tmp = mat_mul(&outset_to_xyz, &mat_from_3(&base.matrix_out_transposed));
    let (rendering_to_base, outbound_singular) = match mat3_inv(&tmp) {
        Some(m) => (m, false),
        None => ([[0.0; 4]; 4], true),
    };
    let rendering_to_pipe = mat_mul(&rendering_to_base, &base_to_pipe);
    (rendering_to_xyz, pipe_to_base, base_to_rendering, rendering_to_pipe, outbound_singular)
}

// --- per-pixel maths ----------------------------------------------------------------------------

/// `floorf` as `-O3 -ffast-math` folds it (`+0x9DB`/`+0x9F9`): `fabsf(x) < 2^23` takes the
/// `cvttss2si` / `cvtsi2ss` / `cmpnless` sequence (predicate 6, i.e. `f > x`, so an exact integer is
/// left alone), everything else is returned unchanged.
#[inline]
fn floor_f(x: f32) -> f32 {
    let a = fb(x.to_bits() & ABS_MASK);
    if TWO_POW_23 <= a {
        return x;
    }
    let i = x as i32;
    let f = i as f32;
    let sub = if f > x { 1.0 } else { 0.0 };
    f - sub
}

/// `_apply_log_encoding` (agx.c:678-690) with the pixel loop's hoisted `1/0.18` and `1/range_in_ev`.
#[inline]
fn apply_log_encoding(x: f32, inv_range_in_ev: f32, black_relative_ev: f32) -> f32 {
    let x_relative = crt::max(EPSILON, x * INV_0_18);
    let mapped = (crt::log2(crt::max(x_relative, 0.0)) - black_relative_ev) * inv_range_in_ev;
    clampf(mapped, 0.0, 1.0)
}

/// `_scaled_sigmoid` (agx.c:563-571) = `scale * _sigmoid(slope*(x-tx)/scale, power) + ty`, where `_sigmoid`
/// (agx.c:556-560) is `u / powf(1 + powf(u, power), 1/power)`. As emitted:
/// `u = slope*(x - tx)/scale`, `z = powf(u, power)`, then `(u * scale) * powf(1 + z, -1/power) + ty`. The
/// division by the outer `powf` became a multiply by its reciprocal (fast-math; the `-0.0` xorps at `+0x815`
/// negates `1/power`), and the `scale *` is carried into the product with `u` (`+0x803`).
#[inline]
fn scaled_sigmoid(x: f32, scale: f32, slope: f32, power: f32,
                  transition_x: f32, transition_y: f32) -> f32 {
    let u = slope * (x - transition_x) / scale;
    let z = crt::pow(u, power);
    let neg_inv_power = -(1.0 / power);
    ((u * scale) * crt::pow(1.0 + z, neg_inv_power)) + transition_y
}

/// `_fallback_toe` (agx.c:575-582).
#[inline]
fn fallback_toe(x: f32, slope_coefficient: f32, slope_power: f32, target_black: f32) -> f32 {
    if x < 0.0 {
        target_black
    } else {
        target_black + crt::max(0.0, slope_coefficient * crt::pow(x, slope_power))
    }
}

/// `_fallback_shoulder` (agx.c:584-592).
#[inline]
fn fallback_shoulder(x: f32, coefficient: f32, power: f32, target_white: f32) -> f32 {
    if x >= 1.0 {
        target_white
    } else {
        target_white - crt::max(0.0, coefficient * crt::pow(1.0 - x, power))
    }
}

/// `_apply_curve` (agx.c:594-618) plus its `CLAMPF`, which the outlined loop folds into an ordered
/// `comiss`/`cmovb` pair (`+0x5BF`..`+0x5DD`): a `result` below `target_black` becomes `target_black`, one
/// above `target_white` becomes `target_white`, and an unordered (`NaN`) result takes the lower bound, since
/// `comiss` sets CF for NaN too and the `jb` at `+0x5C3` fires first.
#[inline]
fn apply_curve(x: f32, t: &ToneMappingParams) -> f32 {
    let result = if x < t.toe_transition_x {
        if t.need_convex_toe {
            fallback_toe(x, t.toe_fallback_coefficient, t.toe_fallback_power, t.target_black)
        } else {
            scaled_sigmoid(x, t.toe_scale, t.slope, t.toe_power,
                           t.toe_transition_x, t.toe_transition_y)
        }
    } else if x <= t.shoulder_transition_x {
        t.slope * x + t.intercept
    } else if t.need_concave_shoulder {
        fallback_shoulder(x, t.shoulder_fallback_coefficient,
                          t.shoulder_fallback_power, t.target_white)
    } else {
        scaled_sigmoid(x, t.shoulder_scale, t.slope, t.shoulder_power,
                       t.shoulder_transition_x, t.shoulder_transition_y)
    };
    clampf(result, t.target_black, t.target_white)
}

/// `_lerp_hue` (agx.c:621-638). `remainderf` is the x87 `fprem1` loop in the DLL; `DT_FMA` is not fused
/// (`common/darktable.h:297-301`, no fast-FMA build), so the multiply-add stays `(1-mix)*d + original`.
#[inline]
fn lerp_hue(original_hue: f32, processed_hue: f32, mix: f32) -> f32 {
    let shortest_distance = crt::remainder(processed_hue - original_hue, 1.0);
    let mixed_hue = (1.0 - mix) * shortest_distance + original_hue;
    mixed_hue - floor_f(mixed_hue)
}

/// `_apply_slope_lift` (agx.c:640-648) with the emitted re-association: `m = slope / (1 + lift)` is hoisted
/// (`+0xA6F`), then `x + lift` (`+0xA66`) is multiplied by it (`+0xA77`).
#[inline]
fn apply_slope_lift(x: f32, slope: f32, lift: f32) -> f32 {
    let m = slope / (1.0 + lift);
    (x + lift) * m
}

/// `_agx_look` (agx.c:650-677). RGB only; the fourth lane keeps whatever the curve left there.
#[inline]
fn agx_look(px: &mut [f32; 3], t: &ToneMappingParams, rendering_to_xyz: &Mat) {
    let slope = t.look_slope;
    let lift = t.look_lift;
    let power = t.look_power;
    let sat = t.look_saturation;
    for k in 0..3 {
        let v = apply_slope_lift(px[k], slope, lift);
        px[k] = if v > 0.0 { crt::pow(v, power) } else { v };
    }
    let luma = apply(rendering_to_xyz, *px)[1];
    for k in 0..3 {
        px[k] = luma + sat * (px[k] - luma);
    }
}

/// `_compress_into_gamut` (agx.c:707-771) as `-ffast-math` reassociated it in the outlined loop. Each of the
/// two compensated-luminance expressions is distributed over the input terms and regrouped, so the rounding
/// differs from the source's `max_opp - opp_y + in_y`:
///   y_comp = ((max_opp + b*LB) - (o.g*LG + o.r*LR)) + ((LR*r + LG*g) - o.b*LB)      [ +0x307..+0x3DF ]
///   y_new  = ((ro.b*LB + max_inv) - (oo.g*LG + oo.r*LR)) + ((LR*ro + LG*go) - oo.b*LB)  [ +0x40E..+0x4D4 ]
/// The weights are the `.rdata` constants at `+0x3f8` (`0.1357…`, blue), `+0x3fc` (`0.2658…`, red) and
/// `+0x400` (`0.5985…`, green).
#[inline]
fn compress_into_gamut(px: &mut [f32; 3]) {
    let [r, g, b] = *px;
    // `max3f`/`min3f` (dttypes.h:266-274): fmaxf(fmaxf(r, g), b).
    let max_rgb = crt::max(crt::max(r, g), b);
    let opponent = [max_rgb - r, max_rgb - g, max_rgb - b];
    let max_opponent = crt::max(crt::max(opponent[0], opponent[1]), opponent[2]);

    let y_compensate_negative = {
        let t1 = b * LUMA_B + max_opponent;
        let t2 = opponent[1] * LUMA_G + opponent[0] * LUMA_R;
        let d = (LUMA_R * r + LUMA_G * g) - opponent[2] * LUMA_B;
        (t1 - t2) + d
    };

    let min_rgb = crt::min(crt::min(r, g), b);
    let offset = crt::max(-min_rgb, 0.0);
    let rgb_offset = [r + offset, g + offset, b + offset];

    let max_of_rgb_offset = crt::max(crt::max(rgb_offset[0], rgb_offset[1]), rgb_offset[2]);
    let oo = [
        max_of_rgb_offset - rgb_offset[0],
        max_of_rgb_offset - rgb_offset[1],
        max_of_rgb_offset - rgb_offset[2],
    ];
    let max_inverse_rgb_offset = crt::max(crt::max(oo[0], oo[1]), oo[2]);
    let y_new = {
        let t1 = rgb_offset[2] * LUMA_B + max_inverse_rgb_offset;
        let t2 = oo[1] * LUMA_G + oo[0] * LUMA_R;
        let d = (LUMA_R * rgb_offset[0] + LUMA_G * rgb_offset[1]) - oo[2] * LUMA_B;
        (t1 - t2) + d
    };

    let luminance_ratio = if y_new > y_compensate_negative && y_new > EPSILON {
        y_compensate_negative / y_new
    } else {
        1.0
    };
    for k in 0..3 {
        px[k] = luminance_ratio * rgb_offset[k];
    }
}

/// `_dt_RGB_2_Hue` (colorspaces_inline_conversions.h:614-628).
#[inline]
fn rgb_2_hue(rgb: [f32; 3], max: f32, delta: f32) -> f32 {
    let hue = if rgb[0] == max {
        (rgb[1] - rgb[2]) / delta
    } else if rgb[1] == max {
        2.0 + (rgb[2] - rgb[0]) / delta
    } else {
        FOUR + (rgb[0] - rgb[1]) / delta
    };
    // Hue is turned into a sextant with a multiply by 1/6 (`+0x408`), then wrapped.
    let hue = hue * INV_SIX;
    hue - floor_f(hue)
}

/// `dt_RGB_2_HSV` (colorspaces_inline_conversions.h:721-744).
#[inline]
fn rgb_2_hsv(rgb: [f32; 3]) -> [f32; 3] {
    let min = crt::min(crt::min(rgb[0], rgb[1]), rgb[2]);
    let max = crt::max(crt::max(rgb[0], rgb[1]), rgb[2]);
    let delta = max - min;
    let v = max;
    let (s, h) = if fb(max.to_bits() & ABS_MASK) > EPSILON && fb(delta.to_bits() & ABS_MASK) > EPSILON {
        (delta / max, rgb_2_hue(rgb, max, delta))
    } else {
        (0.0, 0.0)
    };
    [h, s, v]
}

/// `_dt_Hue_2_RGB` (colorspaces_inline_conversions.h:631-680).
#[inline]
fn hue_2_rgb(h: f32, c: f32, m: f32) -> [f32; 3] {
    let hh = h * 6.0;
    let i = floor_f(hh);
    let f = hh - i;
    let fc = f * c;
    let top = c + m;
    let inc = fc + m;
    let dec = top - fc;
    let idx = i as i64;
    match idx {
        0 => [top, inc, m],
        1 => [dec, top, m],
        2 => [m, top, inc],
        3 => [m, dec, top],
        4 => [inc, m, top],
        _ => [top, m, dec],
    }
}

/// `dt_HSV_2_RGB` (colorspaces_inline_conversions.h:747-753).
#[inline]
fn hsv_2_rgb(hsv: [f32; 3]) -> [f32; 3] {
    let c = hsv[1] * hsv[2];
    let m = hsv[2] - c;
    hue_2_rgb(hsv[0], c, m)
}

/// `_agx_tone_mapping` (agx.c:1057-1101).
#[inline]
fn agx_tone_mapping(rgb: &mut [f32; 3], t: &ToneMappingParams, rendering_to_xyz: &Mat,
                    inv_range_in_ev: f32) {
    // The hue record is zeroed once and only filled when `restore_hue`; the second `dt_RGB_2_HSV`
    // overwrites it, so `S` and `V` always come from the post-curve pixel.
    let mut hsv = [0.0f32; 3];
    if t.restore_hue {
        hsv = rgb_2_hsv(*rgb);
    }
    let h_before = hsv[0];

    let mut transformed = [0.0f32; 3];
    for k in 0..3 {
        let log_value = apply_log_encoding(rgb[k], inv_range_in_ev, t.black_relative_ev);
        transformed[k] = apply_curve(log_value, t);
    }

    if t.look_tuned {
        agx_look(&mut transformed, t, rendering_to_xyz);
    }

    for k in 0..3 {
        transformed[k] = crt::pow(crt::max(0.0, transformed[k]), t.curve_gamma);
    }

    if t.restore_hue {
        hsv = rgb_2_hsv(transformed);
        hsv[0] = lerp_hue(h_before, hsv[0], t.look_original_hue_mix_ratio);
        *rgb = hsv_2_rgb(hsv);
    } else {
        *rgb = transformed;
    }
}

/// Sanitiser of `process` (agx.c:1378-1384), as the loop's SIMD prologue emits it (`+0x290`..`+0x2F9`):
/// an integer NaN test (`0x7f800000 - abs_bits`, arithmetic-shifted to a mask, so only `abs_bits >
/// 0x7f800000` is replaced — infinities survive), then the branch-free clamp to +/-1e6.
#[inline]
fn sanitise(component: f32) -> f32 {
    if component.is_nan() {
        0.0
    } else {
        clampf(component, CLAMP_LO, CLAMP_HI)
    }
}

/// `process` (agx.c:1326-1414) over `pixels` RGBA f32 pixels. `pipe_work` is the pipe's work profile
/// (`dt_ioppr_get_pipe_work_profile_info`), which selects the base profile and the pointer-identity branch.
pub fn process(d: &Data, pipe_work: &'static Profile, input: &[f32], pixels: usize, out: &mut [f32]) {
    let n = pixels.saturating_mul(4);
    if input.len() < n || out.len() < n {
        return;
    }
    let base = base_profile(d.primaries.base_primaries, pipe_work);
    let (rendering_to_xyz, pipe_to_base, base_to_rendering, rendering_to_pipe) =
        create_matrices(&d.primaries, pipe_work, base);
    // `pipe_work_profile == base_profile`, agx.c:1374.
    let base_working_same_profile = core::ptr::eq(pipe_work, base);

    let t = &d.tone_mapping;
    // Hoisted reciprocals (see the loop prologue at +0x2A0).
    let inv_range_in_ev = 1.0 / t.range_in_ev;

    lx_par::par_bands_mut(&mut out[..n], 4, 1_024, |i0, band| {
        for (i, dst) in band.chunks_exact_mut(4).enumerate() {
            let k = (i0 + i) * 4;
            let mut sanitised_in = [0.0f32; 4];
            for c in 0..4 {
                sanitised_in[c] = sanitise(input[k + c]);
            }
            let px = [sanitised_in[0], sanitised_in[1], sanitised_in[2]];

            let mut base_rgb = if base_working_same_profile {
                px
            } else {
                apply(&pipe_to_base, px)
            };
            compress_into_gamut(&mut base_rgb);

            let mut rendering = apply(&base_to_rendering, base_rgb);
            agx_tone_mapping(&mut rendering, t, &rendering_to_xyz, inv_range_in_ev);

            let rgb = apply(&rendering_to_pipe, rendering);
            dst[0] = rgb[0];
            dst[1] = rgb[1];
            dst[2] = rgb[2];
            dst[3] = sanitised_in[3];
        }
    });
}




