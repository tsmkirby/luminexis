//! CPU port of darktable 5.6.2 `iop/gamma.c` - the display encoder.
//!
//! Source references are `GAMMA:N` for `iop/gamma.c`, `CIC:N` for
//! `common/colorspaces_inline_conversions.h`, `MATH:N` for `common/math.h` and `PIPE:N` for
//! `develop/pixelpipe.h`, relative to `spikes/s4_dt_build/src/src`. The dossier is
//! `docs/ports/gamma.md` and the oracle fixtures are `ports/fixtures/gamma`.
//!
//! # What this module is, and what it is not
//!
//! It is a **quantizer over encoded RGB**: it receives a buffer that is already in the destination
//! encoding (colorout has converted from the working profile through Lab and applied the destination
//! shaper) and writes BGR bytes, plus the three display overlays the darkroom draws over the image.
//! It is *not* an sRGB transfer stage - the working RGB → sRGB conversion belongs to colorout and to
//! LUMINEXIS's own display twin. `docs/ports/gamma.md` makes the distinction, and the fixture plan keeps
//! the twins separate for exactly that reason.
//!
//! # Scope
//!
//! - the params and the history decisions (`GAMMA:33-37,330-339`, `develop/imageop.c:1364-1414`,
//!   `develop/develop.c:2625-2704`);
//! - the format guard and the shape guard, in the source's order (`GAMMA:281-295`);
//! - `_copy_output` (`GAMMA:263-278`), the normal byte conversion;
//! - `_channel_display_monochrome` / `_channel_display_false_color` (`GAMMA:86-243`) and
//!   `_mask_display` (`GAMMA:246-261`);
//! - `_write_pixel` (`GAMMA:62-84`): the sRGB encode, the yellow composite in encoded space, and the
//!   quantizer;
//! - the dispatch and the input-cache invalidation (`GAMMA:297-329`).
//!
//! The GPU path is not ported: gamma has no module-local OpenCL kernel at all (`GAMMA:31-59`), so the
//! CPU is the whole specification. `dt_dev_pixelpipe_process_no_gamma` (`pixelpipe_hb.c:3048-3078`)
//! disables the piece for one render rather than calling the module; that is a pipeline decision and is
//! exposed here as [`Gamma::disabled_for_render`] rather than as a branch inside `process`.
//!
//! # The quantizer
//!
//! `roundf` is not `(x + 0.5) as u8`. The shipped build inlines rounding for magnitudes below 2^23 by
//! adding `0x3effffff` - the f32 predecessor of one half - to the magnitude, truncating toward zero via
//! `cvttss2si`, converting back and restoring the sign, then applying `fminf(.., 255)`. That is
//! [`quantize`], and the half-step lattice the capture records (765 rows: the nearest f32 to
//! `(n + 0.5)/255` and both neighbours, for every n) pins both halves of it:
//!
//! * the addition is an **f32 add**. Performed in double with the same constant it moves **256 of the
//!   765 rows** by one byte, because `f32 + f32` can round a sum up into the next integer where the exact
//!   sum cannot;
//! * the constant is **`0x3effffff`, not one half**. `f + 0.5` moves one row: the scaled product
//!   `0x3effffff` (0.49999997) must quantize to 0, and `0.49999997 + 0.5` rounds to exactly 1.0.
//!
//! A double-precision "round half away from zero" happens to agree on all 765 lattice rows, so the
//! lattice alone does not separate it from the shipped form; the value rows and the NaN/Inf handling do,
//! and the shipped form is the one the disassembly shows.
//!
//! # Determinism
//!
//! Every output byte is a pure function of one input pixel's four lanes and the module's flags, and the
//! loops band **pixels**, so the pool width cannot change a byte.

#![deny(unsafe_code)]
// The matrices, the Jz exponents and the D50 white are transcribed digit for digit from
// `common/colorspaces_inline_conversions.h` and `common/dttypes.h`, cast to f32 as the source does. A
// shorter literal would be a different f32 in the last bit for the Jz inverse's `p_inv` and `n_inv`,
// which the `Jz hz` sector sweep compares byte for byte, so they stay verbatim.
#![allow(clippy::excessive_precision)]
// The per-pixel loops are the source's `for(j = 0; j < buffsize; j += 4)`, and `chunks_exact_mut(4)`
// states that stride the way the C does.
#![allow(clippy::chunks_exact_to_as_chunks)]

use lx_par::par_bands_mut;

pub use lx_par::threads as kernel_threads;

/// The UCRT entry points the s4 build tail-calls on the active paths (`GAMMA:20-31`): `powf` in the
/// overlay transfer, `cosf`/`sinf` in the polar hues, `floorf` for the HSL sectors.
///
/// This is the crate's only `unsafe`, and it is declaration-only: the calls are the same imported
/// functions `libgamma.dll` links, so the transfer and the polar hues round exactly as the oracle did.
/// Calling the Rust intrinsics instead would differ in the last bit for a handful of inputs, which the
/// half-step lattice and the sector sweeps would see.
///
/// `fmaxf` and `fminf` are *not* here: Rust's `f32::max`/`min` are the same IEEE 754-2019 operations
/// (ordered, with the non-NaN operand winning for a single NaN), and being `#[inline]` they let LLVM
/// vectorise the quantizer. The normal path is fifteen times faster for it, and the byte captures -
/// including the half-step lattice - are bit-identical either way.
#[allow(unsafe_code)]
mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn powf(x: f32, y: f32) -> f32;
        fn cosf(x: f32) -> f32;
        fn sinf(x: f32) -> f32;
        fn floorf(x: f32) -> f32;
    }
    #[inline]
    pub fn pow(x: f32, y: f32) -> f32 {
        unsafe { powf(x, y) }
    }
    #[inline]
    pub fn cos(x: f32) -> f32 {
        unsafe { cosf(x) }
    }
    #[inline]
    pub fn sin(x: f32) -> f32 {
        unsafe { sinf(x) }
    }
    #[inline]
    pub fn floor(x: f32) -> f32 {
        unsafe { floorf(x) }
    }
    /// `fmaxf`, as IEEE 754-2019 `maximumNumber`: the non-NaN operand wins a single NaN.
    ///
    /// Rust's `f32::max` is that operation and is `#[inline]`, which is what lets the quantizer
    /// vectorise; the UCRT symbol would force a call per lane.
    #[inline]
    pub fn max(x: f32, y: f32) -> f32 {
        x.max(y)
    }
    /// `fminf`, likewise.
    #[inline]
    pub fn min(x: f32, y: f32) -> f32 {
        x.min(y)
    }
}

/// `DT_2PI_F` (`MATH:60`).
const DT_2PI_F: f32 = 6.283_185_5;

/// The f32 predecessor of one half, the constant the shipped `roundf` adds (`0x3effffff`).
const ROUND_ADJUST: f32 = f32::from_bits(0x3eff_ffff);

/// 2^23, above which the inlined `roundf` bypasses its adjustment.
const ROUND_BYPASS: f32 = f32::from_bits(0x4b00_0000);

/// `dt_iop_gamma_params_t` (`GAMMA:33-37`): two floats, eight bytes, **unused by processing**.
///
/// The introspection declares them with no default (both zero); nothing on the processing path reads
/// them. They are carried so a history blob round-trips byte for byte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub gamma: f32,
    pub linear: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self { gamma: 0.0, linear: 0.0 }
    }
}

impl Params {
    pub const BYTES: usize = 8;

    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut b = [0u8; Self::BYTES];
        b[0..4].copy_from_slice(&self.gamma.to_le_bytes());
        b[4..8].copy_from_slice(&self.linear.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        Some(Self {
            gamma: f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            linear: f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
        })
    }
}

/// The module's history version (`DT_MODULE_INTROSPECTION(1, …)`, `GAMMA:31`).
pub const MODULE_VERSION: i32 = 1;

/// What the framework's history reader decides about one row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HistoryDecision {
    /// The row is used as written.
    Keep(Params),
    /// The row is replaced with the module's defaults. `GAMMA` has no `legacy_params` at all, so an
    /// older version cannot be migrated and `develop/imageop.c:1364-1414` takes the default path.
    Defaults,
    /// The row is dropped.
    Drop,
}

/// The framework's row decision for a `gamma` row (`develop/imageop.c:1364-1414`,
/// `develop/develop.c:2625-2704`).
///
/// Three rules, all of which the capture exercises:
///
/// * a blob whose version is **older** than the module's and which has no migration is dropped - gamma
///   has no `legacy_params`, so every v0 row goes;
/// * a blob whose version is **newer** than the module's installs the module defaults;
/// * a row at the current version is copied through, and because gamma is *hidden and default-enabled*
///   (`GAMMA:330-339`) the framework forces it enabled even when the row said disabled. The capture
///   separates that (`always_on_rule_fired`) from the module's own repair, which gamma does not have.
pub fn history_row(version: i32, enabled: bool, blob: &[u8]) -> (HistoryDecision, bool) {
    if version < MODULE_VERSION {
        // No migration exists: the framework skips the row.
        return (HistoryDecision::Drop, false);
    }
    if version > MODULE_VERSION {
        // A future version: use the module's defaults.
        return (HistoryDecision::Defaults, true);
    }
    let params = Params::from_bytes(blob).unwrap_or_default();
    // Hidden, default-enabled, one instance: the row is forced on whatever it said.
    let _ = enabled;
    (HistoryDecision::Keep(params), true)
}

/// `DT_DEV_PIXELPIPE_DISPLAY_*` (`PIPE:68-94`).
pub mod display {
    /// `DT_DEV_PIXELPIPE_DISPLAY_MASK`.
    pub const MASK: i32 = 1 << 0;
    /// `DT_DEV_PIXELPIPE_DISPLAY_CHANNEL`.
    pub const CHANNEL: i32 = 1 << 1;
    /// `DT_DEV_PIXELPIPE_DISPLAY_OUTPUT`.
    pub const OUTPUT: i32 = 1 << 2;
    /// `DT_DEV_PIXELPIPE_DISPLAY_ANY`, which deliberately includes `OUTPUT`.
    pub const ANY: i32 = 0xff << 2;

    /// The ordinal channel selectors, shifted three bits (`PIPE:74-92`).
    pub mod channel {
        pub const L: i32 = 1 << 3;
        pub const A: i32 = 2 << 3;
        pub const B: i32 = 3 << 3;
        pub const R: i32 = 4 << 3;
        pub const G: i32 = 5 << 3;
        pub const B_CHANNEL: i32 = 6 << 3;
        pub const GRAY: i32 = 7 << 3;
        pub const LCH_C: i32 = 8 << 3;
        pub const LCH_H: i32 = 9 << 3;
        pub const HSL_H: i32 = 10 << 3;
        pub const HSL_S: i32 = 11 << 3;
        pub const HSL_L: i32 = 12 << 3;
        pub const JZ_JZ: i32 = 13 << 3;
        pub const JZ_CZ: i32 = 14 << 3;
        pub const JZ_HZ: i32 = 15 << 3;
        pub const PASSTHRU: i32 = 16 << 3;
    }
}

/// The `channel_display` preference (`GAMMA:297`): only the exact string "false color" selects the
/// false-colour switch; everything else takes the monochrome arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelDisplay {
    FalseColor,
    Monochrome,
}

/// Everything `process` reads from the pipe and the preferences.
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    /// `piece->pipe->mask_display`.
    pub mask_display: i32,
    /// `dt_conf_is_equal("channel_display", "false color")`.
    pub channel_display: ChannelDisplay,
    /// `CLIP(dt_conf_get_float("darkroom/ui/develop_mask_mix"))`, default 0.3. Already clipped, because
    /// `dt_conf_get_float` clamps against the config's own bounds and the source then applies `CLIP`.
    pub mask_mix: f32,
}

impl Default for Ctx {
    fn default() -> Self {
        Self { mask_display: 0, channel_display: ChannelDisplay::Monochrome, mask_mix: 0.3 }
    }
}

/// Which branch `process` took, so a caller can state it (`GAMMA:297-323`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    /// `_copy_output`: the normal BGR byte conversion.
    Bytes,
    /// `_channel_display_monochrome`.
    ChannelMonochrome,
    /// `_channel_display_false_color`.
    ChannelFalseColor,
    /// `_mask_display`.
    Mask,
    /// The format guard copied `min(channels, 4)` float lanes instead of writing bytes.
    FormatGuard,
    /// A valid four-channel input whose ROI sizes differ: the function returns without writing.
    ShapeMismatch,
}

/// `dt_iop_roi_t`, the two extents the guards read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roi {
    pub width: i32,
    pub height: i32,
}

impl Roi {
    pub fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }
    pub fn samples(&self) -> usize {
        (self.width.max(0) as usize) * (self.height.max(0) as usize)
    }
}

/// The result of one `process` call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub branch: Branch,
    /// `GAMMA:328-329`: any nonzero display flag drops the module's own input cache line.
    pub input_cache_invalidated: bool,
    /// `dt_iop_set_module_trouble_message` from the format guard.
    pub trouble: bool,
}

impl Outcome {
    fn new(branch: Branch, ctx: &Ctx) -> Self {
        Self { branch, input_cache_invalidated: ctx.mask_display != 0, trouble: false }
    }
}

/// `CLAMP` (`MATH:73`), used on the mask mix by `dt_conf_get_float`.
#[inline]
pub fn clip(x: f32) -> f32 {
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

/// The shipped build's inlined `roundf` (`GAMMA:75-78`, constants at `0x377fc7120-0x377fc7140`).
///
/// Below 2^23 the magnitude takes `+ 0x3effffff` and a truncation toward zero; above it the value is
/// returned unrounded, which is what `cvttss2si` would have produced anyway. A NaN passes through, and
/// the caller's `fminf` then decides.
///
/// Two properties the half-step lattice pins, and which a looser model gets wrong:
///
/// * the adjustment is a **constant just under one half**, so an f32 product that lands exactly on a
///   half step rounds up - which `+ 0.5` also does, but a *double-precision* `m + 0.5` does not for the
///   `n = 128` rows, where 255x is 128.5 exactly and the tie must go to 129;
/// * the addition itself is an **f32 add**. Written in double it moves 256 of the 765 rows by one byte,
///   because `f32 + f32` can round the sum up into the next integer where the exact sum cannot.
#[inline]
pub fn roundf_shipped(x: f32) -> f32 {
    let m = x.abs();
    if m < ROUND_BYPASS {
        // `m + 0x3effffff` is itself an f32 add, so a value just under a half rounds up into 1.0 and
        // an exact half lands on the same integer the C library's roundf would give.
        let adjusted = m + ROUND_ADJUST;
        let truncated = adjusted as i32 as f32;
        if x < 0.0 {
            -truncated
        } else {
            truncated
        }
    } else {
        x
    }
}

/// `out[j + 2 - c] = (uint8_t)(fminf(roundf(255.0f * fmaxf(in[j + c], 0.0f)), 255.0f))`
/// (`GAMMA:274-277`), for one channel.
#[inline]
pub fn quantize(v: f32) -> u8 {
    let scaled = 255.0 * crt::max(v, 0.0);
    let rounded = roundf_shipped(scaled);
    let clamped = crt::min(rounded, 255.0);
    // The C cast truncates; after `fminf` the value is in [0, 255], and a NaN has already become +0
    // through `fmaxf`.
    clamped as u8
}

/// `_write_pixel`'s transfer (`GAMMA:71-74`): the sRGB encode with no early clamp.
#[inline]
fn transfer(x: f32) -> f32 {
    if x <= 0.003_130_8 {
        12.92 * x
    } else {
        (1.0 + 0.055) * crt::pow(x, 1.0 / 2.4) - 0.055
    }
}

/// `_write_pixel` (`GAMMA:62-84`) for one pixel, writing bytes 0..2 in BGR.
///
/// The three inputs are **linear Rec.709**; the composite is in *encoded* space against yellow, which
/// is why a display overlay is not the same thing as encoding and blending.
#[inline]
fn write_pixel(pixel: [f32; 3], alpha: f32) -> [u8; 3] {
    const YELLOW: [f32; 3] = [1.0, 1.0, 0.0];
    let mut out = [0u8; 3];
    for c in 0..3 {
        let e = transfer(pixel[c]);
        // `roundf(255.0f * (pixel[c] * (1.0f - alpha) + mask_color[c] * alpha))`
        let mixed = e * (1.0 - alpha) + YELLOW[c] * alpha;
        let value = roundf_shipped(255.0 * mixed);
        let clamped = crt::min(crt::max(value, 0.0), 255.0);
        out[2 - c] = clamped as u8;
    }
    out
}

/// `_write_pixel` for the case its three inputs are the *same* value.
///
/// Both replicated overlays - `_channel_display_monochrome` (`GAMMA:115-119`) and `_mask_display`
/// (`GAMMA:256-261`) - pass `{gray, gray, gray}`, so the `powf` and the composite would be evaluated
/// three times on one input. Hoisting it is bit-identical by construction (a pure function of one
/// value), and it is what makes those two branches affordable: the transfer is the whole cost.
#[inline]
fn write_pixel_gray(gray: f32, alpha: f32) -> [u8; 3] {
    const YELLOW: [f32; 3] = [1.0, 1.0, 0.0];
    let e = transfer(gray);
    let mut out = [0u8; 3];
    for c in 0..3 {
        let mixed = e * (1.0 - alpha) + YELLOW[c] * alpha;
        let value = roundf_shipped(255.0 * mixed);
        let clamped = crt::min(crt::max(value, 0.0), 255.0);
        out[2 - c] = clamped as u8;
    }
    out
}

/// `max3f` (`common/dttypes.h:266-269`).
#[inline]
fn max3f(p: [f32; 3]) -> f32 {
    crt::max(crt::max(p[0], p[1]), p[2])
}

/// `_normalize_color` (`GAMMA:88-96`): scale by `norm / max3f`, with no zero-peak guard.
#[inline]
fn normalize_color(pixel: [f32; 3], norm: f32) -> [f32; 3] {
    let peak = max3f(pixel);
    let factor = norm / peak;
    [pixel[0] * factor, pixel[1] * factor, pixel[2] * factor]
}

/// `dt_Lab_to_XYZ` with the D50 white of `CIC:144`.
fn lab_to_xyz(lab: [f32; 3]) -> [f32; 3] {
    const D50: [f32; 3] = [0.9642, 1.0, 0.8249];
    const EPSILON: f32 = 0.206_896_55; // cbrtf(216.0f/24389.0f)
    const KAPPA: f32 = 24389.0 / 27.0;

    // `f` is `{ Lab[1], Lab[0], Lab[2] }`, `offset` is `{0, 16, 0}`, `coeff` is
    // `{1/500, 1/116, -1/200}`, and `add_coeff` is `{1, 0, 1}` (`CIC:192-206`).
    let f = [lab[1], lab[0], lab[2]];
    let offset = [0.0, 16.0, 0.0];
    let coeff = [1.0 / 500.0, 1.0 / 116.0, -1.0 / 200.0];
    let add_coeff = [1.0, 0.0, 1.0];
    let mut scaled = [0.0f32; 3];
    for c in 0..3 {
        scaled[c] = (f[c] + offset[c]) * coeff[c];
    }
    let mut inv = [0.0f32; 3];
    for c in 0..3 {
        let x = scaled[c] + scaled[1] * add_coeff[c];
        inv[c] = if x > EPSILON { x * x * x } else { (116.0 * x - 16.0) / KAPPA };
    }
    [D50[0] * inv[0], D50[1] * inv[1], D50[2] * inv[2]]
}

/// `dt_XYZ_to_Rec709_D50` (`CIC:542-548`), the pre-transposed D50 matrix.
fn xyz_to_rec709_d50(xyz: [f32; 3]) -> [f32; 3] {
    const M: [[f32; 3]; 3] = [
        [3.133_856_1, -0.978_768_4, 0.071_945_3],
        [-1.616_866_7, 1.916_141_5, -0.228_991_4],
        [-0.490_614_6, 0.033_454_0, 1.405_242_7],
    ];
    apply_transposed(M, xyz)
}

/// `dt_XYZ_to_Rec709_D65` (`CIC:401-411`), the D65 matrix the Jz polar hue needs.
fn xyz_to_rec709_d65(xyz: [f32; 3]) -> [f32; 3] {
    const M: [[f32; 3]; 3] = [
        [3.240_454_2, -0.969_266_0, 0.055_643_4],
        [-1.537_138_5, 1.876_010_8, -0.204_025_9],
        [-0.498_531_4, 0.041_556_0, 1.057_225_2],
    ];
    apply_transposed(M, xyz)
}

/// `dt_apply_transposed_color_matrix` (`CIC:121-128`): `out[r] = m[0][r]*in[0] + m[1][r]*in[1] + m[2][r]*in[2]`,
/// left-associated as the source writes it.
#[inline]
fn apply_transposed(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0f32; 3];
    for r in 0..3 {
        out[r] = m[0][r] * v[0] + m[1][r] * v[1] + m[2][r] * v[2];
    }
    out
}

/// `dt_LCH_2_Lab` (`CIC:797-803`).
fn lch_to_lab(lch: [f32; 3]) -> [f32; 3] {
    let h = DT_2PI_F * lch[2];
    [lch[0], crt::cos(h) * lch[1], crt::sin(h) * lch[1]]
}

/// `_dt_Hue_2_RGB` (`CIC:630-676`) with the `i_idx` switch's default arm (which the source reaches
/// for a sector outside 0..5 and which leaves `RGB[0..3]` as the last arm set them, i.e. sector 5).
fn hue_to_rgb(hue: f32, c: f32, min: f32) -> [f32; 3] {
    let h = hue * 6.0;
    let i = crt::floor(h);
    let f = h - i;
    let fc = f * c;
    let top = c + min;
    let inc = fc + min;
    let dec = top - fc;
    // `(size_t)i` on a negative or huge float has no portable result; the source only ever calls this
    // with a hue in [0, 1) for the HSL arm, and the capture's sector sweep stays inside that.
    match i as i64 {
        0 => [top, inc, min],
        1 => [dec, top, min],
        2 => [min, top, inc],
        3 => [min, dec, top],
        4 => [inc, min, top],
        _ => [top, min, dec],
    }
}

/// `dt_HSL_2_RGB` (`CIC:705-717`).
fn hsl_to_rgb(hsl: [f32; 3]) -> [f32; 3] {
    let l = hsl[2];
    let c = if l < 0.5 { l * hsl[1] } else { (1.0 - l) * hsl[1] };
    let m = l - c;
    hue_to_rgb(hsl[0], 2.0 * c, m)
}

/// `dt_JzCzhz_2_JzAzBz` (`CIC:903-909`).
fn jzczhz_to_jzazbz(v: [f32; 3]) -> [f32; 3] {
    let h = DT_2PI_F * v[2];
    [v[0], crt::cos(h) * v[1], crt::sin(h) * v[1]]
}

/// `dt_JzAzBz_2_XYZ` (`CIC:911-974`).
fn jzazbz_to_xyz(jzazbz: [f32; 3]) -> [f32; 3] {
    const B: f32 = 1.15;
    const G: f32 = 0.66;
    const C1: f32 = 0.835_937_5;
    const C2: f32 = 18.851_563;
    const C3: f32 = 18.687_5;
    const N_INV: f32 = 1.0 / 0.159_301_758;
    const P_INV: f32 = 1.0 / 134.034_375;
    const D: f32 = -0.56;
    const D0: f32 = 1.629_549_953_282_156_6e-11;
    const AI_TRANS: [[f32; 3]; 3] = [
        [1.0, 1.0, 1.0],
        [0.138_605_043_271_539_3, -0.138_605_043_271_539_3, -0.096_019_242_026_319_0],
        [0.058_047_316_156_118_9, -0.058_047_316_156_118_9, -0.811_891_896_056_039_0],
    ];
    const MI_TRANS: [[f32; 3]; 3] = [
        [1.924_226_435_787_606_7, 0.350_316_762_094_999_1, -0.090_982_810_982_847_5],
        [-1.004_792_312_595_365_7, 0.726_481_193_931_655_2, -0.312_728_290_523_073_9],
        [0.037_651_404_030_618_0, -0.065_384_422_948_085_0, 1.522_766_561_305_260_3],
    ];

    let mut iz = jzazbz[0] + D0;
    iz = crt::max(iz / (1.0 + D - D * iz), 0.0);
    let mut lms = apply_transposed(AI_TRANS, [iz, jzazbz[1], jzazbz[2]]);
    for v in lms.iter_mut() {
        *v = crt::max(*v, 0.0);
        *v = crt::pow(*v, P_INV);
    }
    // The source deliberately keeps this loop non-vectorisable so the compiler emits a real division
    // instead of the packed approximate reciprocal (`CIC:949-955`).
    for v in lms.iter_mut() {
        *v = (C1 - *v) / (C3 * *v - C2);
    }
    for v in lms.iter_mut() {
        *v = crt::max(*v, 0.0);
        *v = 10000.0 * crt::pow(*v, N_INV);
    }
    let xyz = apply_transposed(MI_TRANS, lms);
    let x0 = (xyz[0] + (B - 1.0) * xyz[2]) / B;
    let x1 = (xyz[1] + (G - 1.0) * x0) / G;
    [x0, x1, xyz[2]]
}

/// `_channel_display_false_color`'s switch (`GAMMA:132-242`), one pixel.
///
/// The selector is `channel & ANY & ~OUTPUT` compared as an ordinal, so `OUTPUT` alone never matches and
/// the default arm is the monochrome fallback. `channel` is already the *masked* selector.
fn false_color_pixel(selector: i32, lane1: f32) -> [f32; 3] {
    use display::channel as ch;
    let mut pixel = [lane1, lane1, lane1];
    match selector {
        ch::A => {
            // `value = fminf(fmaxf(lane1 * 256 - 128, -56), 56)`, Lab `{79 - value*(11/56), value, 0}`.
            let value = crt::min(crt::max(lane1 * 256.0 - 128.0, -56.0), 56.0);
            let lab = [79.0 - value * (11.0 / 56.0), value, 0.0];
            pixel = normalize_color(xyz_to_rec709_d50(lab_to_xyz(lab)), 0.75);
        }
        ch::B => {
            let value = crt::min(crt::max(lane1 * 256.0 - 128.0, -65.0), 65.0);
            let lab = [60.0 + value * (2.0 / 65.0), 0.0, value];
            pixel = normalize_color(xyz_to_rec709_d50(lab_to_xyz(lab)), 0.75);
        }
        ch::R => pixel = [lane1, 0.0, 0.0],
        ch::G => pixel = [0.0, lane1, 0.0],
        ch::B_CHANNEL => pixel = [0.0, 0.0, lane1],
        // The chroma channels share one arm: `{0.5, 0.5*(1 - lane1), 0.5}`.
        ch::LCH_C | ch::HSL_S | ch::JZ_CZ => pixel = [0.5, 0.5 * (1.0 - lane1), 0.5],
        ch::LCH_H => {
            let lab = lch_to_lab([65.0, 37.0, lane1]);
            pixel = normalize_color(xyz_to_rec709_d50(lab_to_xyz(lab)), 0.75);
        }
        ch::HSL_H => {
            pixel = normalize_color(hsl_to_rgb([lane1, 0.5, 0.5]), 0.75);
        }
        ch::JZ_HZ => {
            let xyz = jzazbz_to_xyz(jzczhz_to_jzazbz([0.011, 0.01, lane1]));
            pixel = normalize_color(xyz_to_rec709_d65(xyz), 0.75);
        }
        // L, gray, HSL l, Jz and every unmatched selector fall back to monochrome.
        _ => {}
    }
    pixel
}

/// `_mask_display` (`GAMMA:246-261`), one pixel: the grey mix, replicated, blended with lane 3.
#[inline]
fn mask_display_pixel(px: [f32; 4], mix: f32) -> [f32; 3] {
    let p = 0.3 * px[0] + 0.59 * px[1] + 0.11 * px[2];
    // `interpolatef(mix, in[j+3], p)` is `mix * (b - c) + c`.
    let gray = mix * (px[3] - p) + p;
    [gray, gray, gray]
}

/// How a `process` call is driven: the three guards plus the branch.
///
/// `input` is `roi_in`, `output` is `roi_out`, and `channels` is `piece->colors`. The output buffer's
/// byte 3 is *not* written, which the capture pins with a `0xA5` canary in every row.
pub fn process(
    input: &[f32],
    roi_in: &Roi,
    channels: usize,
    output: &mut [u8],
    roi_out: &Roi,
    ctx: &Ctx,
) -> Result<Outcome, Error> {
    // (GAMMA:288) `dt_iop_have_required_input_format(4, …)`: the format guard runs **first**, and it
    // returns early for anything that is not a four-channel buffer.
    if channels != 4 {
        // (imageop.c:3969) `dt_iop_copy_image_roi(ovoid, ivoid, MIN(ch, req_ch), roi_in, roi_out)`,
        // which with equal extents is a contiguous copy of `samples * min(channels, 4)` floats from
        // local (0,0). The capture's `out.bin` for these rows is that float scratch, so the port writes
        // the lanes into `output` as little-endian bytes and zero-fills whatever the copy did not reach.
        let keep = channels.min(4);
        let copy = roi_in.samples().min(roi_out.samples()) * keep;
        if input.len() < roi_in.samples() * channels || output.len() < copy * 4 {
            return Err(Error::BufferTooSmall);
        }
        // The shared helper copies `copy` float lanes from local (0,0) and zero-fills the rest of the
        // destination, which the capture records as the float scratch's bytes.
        for i in 0..copy {
            output[i * 4..i * 4 + 4].copy_from_slice(&input[i].to_le_bytes());
        }
        for b in output[copy * 4..].iter_mut() {
            *b = 0;
        }
        return Ok(Outcome {
            branch: Branch::FormatGuard,
            input_cache_invalidated: ctx.mask_display != 0,
            trouble: true,
        });
    }

    // (GAMMA:292-293) "this module also expects the same size of input image as the output image".
    if roi_in.width != roi_out.width || roi_in.height != roi_out.height {
        return Ok(Outcome {
            branch: Branch::ShapeMismatch,
            input_cache_invalidated: ctx.mask_display != 0,
            trouble: false,
        });
    }

    let samples = roi_out.samples();
    if input.len() < samples * 4 || output.len() < samples * 4 {
        return Err(Error::BufferTooSmall);
    }
    let input = &input[..samples * 4];
    let output = &mut output[..samples * 4];

    // (GAMMA:296-300)
    let masked = ctx.mask_display;
    let fcolor = ctx.channel_display == ChannelDisplay::FalseColor;
    let alpha = if masked & display::MASK != 0 { 1.0 } else { 0.0 };

    let channel_branch = (masked & display::CHANNEL != 0) && (masked & display::ANY != 0);
    let selector = masked & display::ANY & !display::OUTPUT;
    let mix = clip(ctx.mask_mix);

    let branch = if channel_branch {
        if fcolor { Branch::ChannelFalseColor } else { Branch::ChannelMonochrome }
    } else if masked & display::MASK != 0 {
        Branch::Mask
    } else {
        Branch::Bytes
    };

    // Every branch writes bytes 0..2 of its own pixel, so the loop walks whole pixels and lane 3 is
    // never touched - which is the capture's `byte3_all_preserved`.
    par_bands_mut(output, 4, 1024, |i0, band| {
        for (i, dst) in band.chunks_exact_mut(4).enumerate() {
            let s = (i0 + i) * 4;
            let px = [input[s], input[s + 1], input[s + 2], input[s + 3]];
            let bgr = match branch {
                Branch::Bytes => {
                    // `_copy_output` reads the three colour lanes directly.
                    normal_bgr(px)
                }
                Branch::ChannelMonochrome => {
                    // `{in[j+1]}*4` into every lane, then `_write_pixel`.
                    write_pixel_gray(px[1], px[3] * alpha)
                }
                Branch::ChannelFalseColor => {
                    let pixel = false_color_pixel(selector, px[1]);
                    write_pixel(pixel, px[3] * alpha)
                }
                Branch::Mask => {
                    let [gray, _, _] = mask_display_pixel(px, mix);
                    write_pixel_gray(gray, px[3] * alpha)
                }
                Branch::FormatGuard | Branch::ShapeMismatch => unreachable!("handled above"),
            };
            dst[0] = bgr[0];
            dst[1] = bgr[1];
            dst[2] = bgr[2];
        }
    });

    Ok(Outcome::new(branch, ctx))
}

/// `_copy_output`'s per-pixel body (`GAMMA:270-278`).
#[inline]
fn normal_bgr(px: [f32; 4]) -> [u8; 3] {
    let mut out = [0u8; 3];
    for c in 0..3 {
        out[2 - c] = quantize(px[c]);
    }
    out
}

/// Why a call could not be served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A buffer is smaller than the ROI it is given describes. The source would read out of bounds.
    BufferTooSmall,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::BufferTooSmall => write!(f, "buffer smaller than the ROI"),
        }
    }
}

impl std::error::Error for Error {}

/// `dt_dev_pixelpipe_process_no_gamma` (`pixelpipe_hb.c:3048-3078`): the explicit no-gamma render
/// disables this piece for that render, so the pixels pass through unconverted.
///
/// The module itself has no entry for this - the capture's `no_gamma.txt` says so, and the decision
/// belongs to the pipeline - so the port exposes it as this flag rather than as a branch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gamma {
    pub params: Params,
    /// `true` while a no-gamma render is in flight.
    pub disabled_for_render: bool,
}

impl Gamma {
    pub fn new(params: Params) -> Self {
        Self { params, disabled_for_render: false }
    }
    /// Whether `process` will run at all for the current render.
    pub fn active(&self) -> bool {
        !self.disabled_for_render
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_are_eight_unused_bytes() {
        let p = Params { gamma: 2.4, linear: 0.003_130_8 };
        let b = p.to_bytes();
        assert_eq!(b.len(), 8);
        assert_eq!(Params::from_bytes(&b), Some(p));
        assert_eq!(Params::from_bytes(&b[..7]), None);
        assert_eq!(Params::default(), Params { gamma: 0.0, linear: 0.0 });
    }

    #[test]
    fn the_quantizer_matches_the_shipped_rounding() {
        // The half-step lattice: the nearest f32 to (n+0.5)/255 must give n+1, and its two neighbours
        // must give n and n+1 respectively. Two wrong readings of `roundf` show up here: `v + 0.5f`
        // moves the `0x3effffff` row, and doing the `+ 0x3effffff` add in double moves 256 rows.
        let mut rows = 0;
        for n in 0..255u32 {
            let target = (n as f64 + 0.5) / 255.0;
            let v = target as f32;
            let lo = f32::from_bits(v.to_bits() - 1);
            let mid = v;
            let hi = f32::from_bits(v.to_bits() + 1);
            assert_eq!(quantize(lo), n as u8, "n {n} below the half step");
            assert_eq!(quantize(mid), (n + 1) as u8, "n {n} at the half step");
            assert_eq!(quantize(hi), (n + 1) as u8, "n {n} above the half step");
            rows += 3;
        }
        assert_eq!(rows, 765);

        // The two wrong readings, stated so a future "simplification" cannot pass.
        let mut naive_half = 0;
        let mut double_add = 0;
        for n in 0..255u32 {
            let v = ((n as f64 + 0.5) / 255.0) as f32;
            for x in [f32::from_bits(v.to_bits() - 1), v, f32::from_bits(v.to_bits() + 1)] {
                let scaled = 255.0f32 * x.max(0.0);
                let want = quantize(x);
                if ((scaled + 0.5) as i32).min(255) as u8 != want {
                    naive_half += 1;
                }
                let as_double = (f64::from(scaled.abs()) + f64::from(ROUND_ADJUST)).trunc();
                if (as_double.min(255.0)) as u8 != want {
                    double_add += 1;
                }
            }
        }
        assert!(naive_half > 0, "the `+ 0.5` reading must be distinguishable");
        assert_eq!(double_add, 256, "so must the double-precision add");
    }

    #[test]
    fn the_quantizer_handles_the_captures_specials() {
        // The plan's value sweep, from `ordinary-byte-encode_bytes`'s `out_byte_census`.
        assert_eq!(quantize(-0.25), 0);
        assert_eq!(quantize(-1.0), 0);
        assert_eq!(quantize(-0.0), 0);
        assert_eq!(quantize(0.0), 0);
        assert_eq!(quantize(f32::NAN), 0, "fmaxf(NaN, 0) is 0 on x86");
        assert_eq!(quantize(f32::INFINITY), 255);
        assert_eq!(quantize(f32::NEG_INFINITY), 0);
        assert_eq!(quantize(1.0), 255);
        assert_eq!(quantize(0.5), 128);
        // 0.99999994 * 255 is 254.99998 and rounds to 255.
        assert_eq!(quantize(f32::from_bits(0x3f7f_ffff)), 255);
        // 1 and its two neighbours are all 255 by saturation.
        assert_eq!(quantize(1.000_000_1), 255);
        // The 0.0031308 neighbours: 255x is 0.798 in every case, so each quantizes to one byte and
        // their quarter and half values to zero. That is the capture's `[0, 0, 1]` BGR row, three times.
        assert_eq!(quantize(f32::from_bits(0x3b4d_2e1b)), 1);
        assert_eq!(quantize(f32::from_bits(0x3b4d_2e1c)), 1);
        assert_eq!(quantize(f32::from_bits(0x3b4d_2e1d)), 1);
        assert_eq!(quantize(f32::from_bits(0x3acd_2e1c)), 0);
        assert_eq!(quantize(f32::from_bits(0x3a4d_2e1c)), 0);
    }

    #[test]
    fn the_bgr_order_is_a_swap_not_a_copy() {
        // Three distinct lanes, so a copy would be visibly wrong.
        let mut out = [0xA5u8; 4];
        let px = [0.2f32, 0.5, 0.8, 0.75];
        let ctx = Ctx::default();
        let o = process(&px, &Roi::new(1, 1), 4, &mut out, &Roi::new(1, 1), &ctx).unwrap();
        assert_eq!(o.branch, Branch::Bytes);
        assert_eq!(out[0], quantize(0.8), "byte 0 is blue");
        assert_eq!(out[1], quantize(0.5), "byte 1 is green");
        assert_eq!(out[2], quantize(0.2), "byte 2 is red");
        assert_eq!(out[3], 0xA5, "byte 3 is the caller's");
    }

    #[test]
    fn the_dispatch_order_is_channel_then_mask_then_bytes() {
        let px = [0.2f32, 0.5, 0.8, 0.6];
        let run = |flags: i32, pref: ChannelDisplay| {
            let mut out = [0u8; 4];
            let ctx = Ctx { mask_display: flags, channel_display: pref, mask_mix: 0.3 };
            process(&px, &Roi::new(1, 1), 4, &mut out, &Roi::new(1, 1), &ctx).unwrap()
        };
        // CHANNEL without ANY is not the channel branch; with OUTPUT it is.
        assert_eq!(run(display::CHANNEL, ChannelDisplay::Monochrome).branch, Branch::Bytes);
        assert_eq!(
            run(display::CHANNEL | display::OUTPUT, ChannelDisplay::Monochrome).branch,
            Branch::ChannelMonochrome
        );
        // MASK alone is the mask branch.
        assert_eq!(run(display::MASK, ChannelDisplay::Monochrome).branch, Branch::Mask);
        // CHANNEL plus ANY plus MASK is still the channel branch (it wins), and MASK sets alpha to 1.
        assert_eq!(
            run(display::CHANNEL | display::ANY | display::MASK, ChannelDisplay::Monochrome).branch,
            Branch::ChannelMonochrome
        );
        // No flags at all is the byte conversion.
        assert_eq!(run(0, ChannelDisplay::Monochrome).branch, Branch::Bytes);
        // Any nonzero flag invalidates the input cache line.
        assert!(run(display::CHANNEL, ChannelDisplay::Monochrome).input_cache_invalidated);
        assert!(!run(0, ChannelDisplay::Monochrome).input_cache_invalidated);
    }

    #[test]
    fn a_mask_selector_of_zero_keeps_the_monochrome_fallback() {
        // CHANNEL plus ANY with no selector: `channel & ANY & ~OUTPUT` is 0, so the switch's default arm
        // runs. The capture's `CHANNEL plus OUTPUT without a channel selector` row shows the same
        // neutral result.
        let px = [0.2f32, 0.5, 0.8, 0.6];
        let ctx = Ctx {
            mask_display: display::CHANNEL | display::OUTPUT,
            channel_display: ChannelDisplay::FalseColor,
            mask_mix: 0.3,
        };
        let mut got = [0u8; 4];
        process(&px, &Roi::new(1, 1), 4, &mut got, &Roi::new(1, 1), &ctx).unwrap();
        let mut mono = [0u8; 4];
        let mono_ctx = Ctx { channel_display: ChannelDisplay::Monochrome, ..ctx };
        process(&px, &Roi::new(1, 1), 4, &mut mono, &Roi::new(1, 1), &mono_ctx).unwrap();
        assert_eq!(got, mono, "an unmatched false-colour selector is the monochrome arm");
    }

    #[test]
    fn the_format_guard_runs_before_the_shape_guard() {
        let ctx = Ctx::default();
        // One channel, matching extents: the guard copies one float lane per sample.
        let input = [0.5f32, 0.25];
        let mut out = [0xA5u8; 8];
        let o = process(&input, &Roi::new(2, 1), 1, &mut out, &Roi::new(2, 1), &ctx).unwrap();
        assert_eq!(o.branch, Branch::FormatGuard);
        assert!(o.trouble, "the guard sets the module's trouble message");
        assert_eq!(out[0..4], 0.5f32.to_le_bytes());
        assert_eq!(out[4..8], 0.25f32.to_le_bytes());

        // Four channels with mismatched extents: the shape guard returns without writing.
        let input = [0.5f32; 8];
        let mut out = [0xA5u8; 8];
        let o = process(&input, &Roi::new(1, 2), 4, &mut out, &Roi::new(2, 1), &ctx).unwrap();
        assert_eq!(o.branch, Branch::ShapeMismatch);
        assert_eq!(out, [0xA5u8; 8], "the output is untouched");
        assert!(!o.trouble);
    }

    #[test]
    fn the_history_rules_are_the_framework_rules() {
        let blob = Params { gamma: 1.0, linear: 2.0 }.to_bytes();
        // An older row has no migration, so it is dropped.
        assert_eq!(history_row(0, true, &blob).0, HistoryDecision::Drop);
        assert!(!history_row(0, true, &blob).1, "a dropped row is not enabled");
        // A future row installs the defaults.
        assert_eq!(history_row(2, false, &blob).0, HistoryDecision::Defaults);
        assert!(history_row(2, false, &blob).1, "the defaults arrive enabled");
        // A current row is carried through, and forced enabled because gamma is hidden default-on.
        let (decision, enabled) = history_row(1, false, &blob);
        assert_eq!(decision, HistoryDecision::Keep(Params { gamma: 1.0, linear: 2.0 }));
        assert!(enabled, "the always-on rule fires");
        assert!(history_row(1, true, &blob).1);
    }

    #[test]
    fn the_normalize_has_no_zero_peak_guard() {
        // `factor = 0.75 / 0` is +Inf, and `0 * Inf` is NaN: the source has no guard, and the port
        // reproduces the NaN rather than substituting a zero.
        let p = normalize_color([0.0, 0.0, 0.0], 0.75);
        assert!(p.iter().all(|v| v.is_nan()), "0 * (0.75/0) is NaN, not a guarded zero");
        // A negative peak scales everything by a negative factor rather than clipping first.
        let q = normalize_color([-1.0, -2.0, -0.5], 0.75);
        assert_eq!(q, [1.5, 3.0, 0.75], "peak is -0.5 and the factor is -1.5");
    }

    #[test]
    fn a_no_gamma_render_disables_the_piece() {
        let mut g = Gamma::new(Params::default());
        assert!(g.active());
        g.disabled_for_render = true;
        assert!(!g.active());
    }
}
