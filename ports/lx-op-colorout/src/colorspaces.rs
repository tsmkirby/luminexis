//! `common/colorspaces.c`, `common/matrices.c` and the LCMS curve/tone-curve pieces `colorout`
//! needs for its matrix path, transcribed so a built-in profile's matrix, shapers and fit come out
//! bit for bit.
//!
//! Source references are `CS:N` for `common/colorspaces.c`, `MAT:N` for `common/matrices.c`,
//! `DT:N` for `common/dttypes.h`, `LCMS:<file>:N` for the vendored lcms2 2.20 under
//! `lcms2-sys-4.2.0/vendor/src`, relative to `spikes/s4_dt_build/src/src`. The dossier is
//! `docs/ports/colorout.md`.
//!
//! # The chain, and where each rounding happens
//!
//! 1. `cmsCreateRGBProfile` ([`rgb_profile_colorants`]) builds the RGB→XYZ matrix in **f64** from
//!    the primaries and the white point, then Bradford-adapts it to D50. darktable reads the three
//!    colorant tags back and casts each component to f32 ([`Colorants::to_f32`]).
//! 2. The output direction inverts that padded 3×3 with `mat3SSEinv` ([`mat3sseinv_pad`]), whose
//!    determinant is summed as `(a11*c11) - (a21*c21) + (a31*c31)` in that order and whose entries
//!    are `∓inv_det * sub` with each subtraction rounded first.
//! 3. A profile's TRC is turned into a shaper table by *reversing* it with
//!    `cmsReverseToneCurveEx(0x8000, …)` and then sampling the reversed curve at
//!    `f32(k * (1/(lutsize-1)))` — a multiply by the folded reciprocal, which is not the same f32
//!    as `k / (lutsize-1)` (see [`sample_shaper`]).
//! 4. The unbounded fit uses the LUT at `{0.7, 0.8, 0.9, 1.0}` and stores `[1/x0, y0, g]`.
//!
//! # What is not here
//!
//! The lcms2 pixel fallback and proofing are `NotPorted` ([`NotPorted`]); see the dossier's
//! "LCMS execution and numerical gates". The profile *bytes* each case used are recorded by the
//! fixtures, which is what the task asks for.

// The crate's only unsafe is the UCRT declaration block below.
#![allow(clippy::excessive_precision)]
// The loops here are the source's (`colorspaces.c:206-224`, `imageop_math.h:98-128`), so they keep
// its shape: `chunks_exact_mut(4)` states the pixel stride the way the C does, the coefficient
// tables are filled index by index, and the params structs are fields assigned onto a default.
#![allow(
    clippy::chunks_exact_to_as_chunks,
    clippy::needless_range_loop,
    clippy::field_reassign_with_default
)]

pub use lx_par::threads as kernel_threads;

/// The UCRT entry points the shipped build tail-calls on the shaper path.
///
/// This is the crate's only `unsafe`, and it is declaration-only. `docs/ports/colorout.md` records
/// `logf`/`powf` and the double `fabs, pow, copysign, exp` as the active libm arithmetic on this
/// path, and the shipped DLLs import those exact symbols, so binding the UCRT names keeps the calls
/// unambiguously the ones the oracle made rather than going through whatever Rust's own wrappers
/// resolve to.
#[allow(unsafe_code)]
mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        #[link_name = "pow"]
        fn pow64(x: f64, y: f64) -> f64;
        #[link_name = "exp"]
        fn exp64(x: f64) -> f64;
    }
    #[inline]
    pub fn powd(x: f64, y: f64) -> f64 {
        unsafe { pow64(x, y) }
    }
    #[inline]
    pub fn expd(x: f64) -> f64 {
        unsafe { exp64(x) }
    }
}

/// `LUT_SAMPLES` (`COUT:45`).
pub const LUT_SAMPLES: usize = 0x10000;
/// `DT_IOP_COLOR_ICC_LEN` (`COUT:44`).
pub const ICC_LEN: usize = 512;
/// `DT_IOP_COLOR_ICC_LEN_V4` (`COUT:150`).
pub const ICC_LEN_V4: usize = 100;

/// `dt_mark_colormatrix_invalid` writes this payload: `*(matrix) = NAN` (`DT:249`).
pub const INVALID_MATRIX: f32 = f32::from_bits(0x7fc0_0000);

/// `DT_MODULE_INTROSPECTION(5, …)` (`COUT:48`).
pub const MODULE_VERSION: i32 = 5;

/// `dt_colorspaces_color_profile_type_t` (`colorspaces.h:77-108`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ProfileType {
    None = -1,
    File = 0,
    Srgb = 1,
    AdobeRgb = 2,
    LinRec709 = 3,
    LinRec2020 = 4,
    Xyz = 5,
    Lab = 6,
    Infrared = 7,
    Display = 8,
    EmbeddedIcc = 9,
    EmbeddedMatrix = 10,
    StandardMatrix = 11,
    EnhancedMatrix = 12,
    VendorMatrix = 13,
    AlternateMatrix = 14,
    Brg = 15,
    Export = 16,
    Softproof = 17,
    Work = 18,
    Display2 = 19,
    Rec709 = 20,
    ProphotoRgb = 21,
    PqRec2020 = 22,
    HlgRec2020 = 23,
    PqP3 = 24,
    HlgP3 = 25,
    DisplayP3 = 26,
}

impl ProfileType {
    pub fn from_i32(v: i32) -> Option<ProfileType> {
        use ProfileType::*;
        Some(match v {
            -1 => None,
            0 => File,
            1 => Srgb,
            2 => AdobeRgb,
            3 => LinRec709,
            4 => LinRec2020,
            5 => Xyz,
            6 => Lab,
            7 => Infrared,
            8 => Display,
            9 => EmbeddedIcc,
            10 => EmbeddedMatrix,
            11 => StandardMatrix,
            12 => EnhancedMatrix,
            13 => VendorMatrix,
            14 => AlternateMatrix,
            15 => Brg,
            16 => Export,
            17 => Softproof,
            18 => Work,
            19 => Display2,
            20 => Rec709,
            21 => ProphotoRgb,
            22 => PqRec2020,
            23 => HlgRec2020,
            24 => PqP3,
            25 => HlgP3,
            26 => DisplayP3,
            _ => return Option::None,
        })
    }
}

/// `dt_colorspaces_color_mode_t` (`colorspaces.h:110-115`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ProfileMode {
    Normal = 0,
    Softproof = 1,
    Gamutcheck = 2,
}

/// `dt_iop_color_intent_t` (`colorspaces.h:57-62`), aliasing the lcms values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Intent {
    Perceptual = 0,
    RelativeColorimetric = 1,
    Saturation = 2,
    AbsoluteColorimetric = 3,
}

/// `CICP` primaries (`colorspaces.h:132-139`), only what a built-in needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cicp {
    Rec709,
    Rec2020,
    P3,
}

/// `dt_colorspaces_cicp_transfer_characteristics_t` for the registered built-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Linear,
    Srgb,
    Rec709,
    Pq,
    Hlg,
}

/// A built-in profile as `dt_colorspaces_create_*` defines it: a white point, three primaries,
/// a transfer function and whether it is written as an ICC v2 (`CS:285-330`).
#[derive(Clone, Copy, Debug)]
pub struct BuiltinSpec {
    pub white: (f64, f64),
    pub primaries: [(f64, f64); 3],
    pub transfer: Transfer,
    /// `_create_lcms_profile(..., v2)` — the `cmsSetProfileVersion(profile, 2.4)` arm.
    pub v2: bool,
}

/// `D65xyY` (`colorspaces.h:38`).
pub const D65: (f64, f64) = (0.31271, 0.32902);
/// `D50xyY` (`colorspaces.h:35`).
pub const D50: (f64, f64) = (0.34567, 0.35850);
/// `d65` XYZ (`CS:52`).
pub const D65_XYZ: [f64; 3] = [0.95045471, 1.0, 1.08905029];
/// lcms's `cmsD50_XYZ()`: `D50_X = 0.9642, D50_Y = 1.0, D50_Z = 0.8249`.
pub const D50_XYZ: [f64; 3] = [0.9642, 1.0, 0.8249];

/// `sRGB_Primaries` / `Rec709_Primaries` (`CS:55-76`).
const PRIM_SRGB: [(f64, f64); 3] = [(0.6400, 0.3300), (0.3000, 0.6000), (0.1500, 0.0600)];
/// `Rec2020_Primaries` (`CS:62-67`).
const PRIM_REC2020: [(f64, f64); 3] = [(0.7080, 0.2920), (0.1700, 0.7970), (0.1310, 0.0460)];
/// `Adobe_Primaries` (`CS:77-83`).
const PRIM_ADOBE: [(f64, f64); 3] = [(0.6400, 0.3300), (0.2100, 0.7100), (0.1500, 0.0600)];
/// `P3_Primaries` (`CS:85-90`).
const PRIM_P3: [(f64, f64); 3] = [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)];
/// `ProPhoto_Primaries` (`CS:92-98`).
const PRIM_PROPHOTO: [(f64, f64); 3] = [(0.734699, 0.265301), (0.159597, 0.840403), (0.036598, 0.000105)];

/// The primaries of a registered built-in, or `None` for the ones this port does not model.
///
/// The BRG test profile is `sRGB`'s primaries permuted to `{blue, red, green}` (`CS:443-446`).
pub fn builtin_spec(t: ProfileType) -> Option<BuiltinSpec> {
    use ProfileType::*;
    let spec = match t {
        Srgb => BuiltinSpec { white: D65, primaries: PRIM_SRGB, transfer: Transfer::Srgb, v2: true },
        AdobeRgb => BuiltinSpec { white: D65, primaries: PRIM_ADOBE, transfer: Transfer::Linear, v2: true },
        LinRec709 => BuiltinSpec { white: D65, primaries: PRIM_SRGB, transfer: Transfer::Linear, v2: true },
        LinRec2020 => BuiltinSpec { white: D65, primaries: PRIM_REC2020, transfer: Transfer::Linear, v2: true },
        Brg => BuiltinSpec {
            white: D65,
            primaries: [PRIM_SRGB[2], PRIM_SRGB[0], PRIM_SRGB[1]],
            transfer: Transfer::Srgb,
            v2: true,
        },
        Rec709 => BuiltinSpec { white: D65, primaries: PRIM_SRGB, transfer: Transfer::Rec709, v2: true },
        ProphotoRgb => BuiltinSpec { white: D50, primaries: PRIM_PROPHOTO, transfer: Transfer::Linear, v2: true },
        PqRec2020 => BuiltinSpec { white: D65, primaries: PRIM_REC2020, transfer: Transfer::Pq, v2: true },
        HlgRec2020 => BuiltinSpec { white: D65, primaries: PRIM_REC2020, transfer: Transfer::Hlg, v2: true },
        PqP3 => BuiltinSpec { white: D65, primaries: PRIM_P3, transfer: Transfer::Pq, v2: true },
        HlgP3 => BuiltinSpec { white: D65, primaries: PRIM_P3, transfer: Transfer::Hlg, v2: true },
        DisplayP3 => BuiltinSpec { white: D65, primaries: PRIM_P3, transfer: Transfer::Srgb, v2: true },
        _ => return Option::None,
    };
    Some(spec)
}

/// The Adobe RGB-compatible native profile's gamma is `2 + 51/256` (`CS:471-484`).
pub const ADOBE_GAMMA: f64 = 2.19921875;

/// The lcms parametric parameters a transfer function is built from, in `Params[0..=4]`.
///
/// `_colorspaces_create_srgb_profile` and its siblings pass `cmsBuildParametricToneCurve(NULL, 4,
/// srgb_parameters)` with these five values (`CS:406-407, 448-449, 455-456`); Adobe and the linear
/// profiles use `cmsBuildGamma` instead, which is parametric type 1 with one parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CurveSpec {
    /// `cmsBuildGamma(NULL, g)`: parametric type 1, `Y = X^g`.
    Gamma(f64),
    /// `cmsBuildParametricToneCurve(NULL, 4, p)`.
    Parametric4([f64; 5]),
    /// `cmsBuildGamma(NULL, 1.0)` — the linear sentinel path, which stores `-1` in the LUT.
    Linear,
    /// `_colorspaces_create_transfer(4096, fct)`: `cmsBuildTabulatedToneCurveFloat`.
    Sampled(SampledTransfer),
}

/// `_colorspaces_create_transfer`'s two function pointers (`CS:389-401`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampledTransfer {
    Pq,
    Hlg,
}

/// The `cmsToneCurve` a built-in's transfer function produces.
pub fn builtin_curve(t: ProfileType) -> Option<CurveSpec> {
    let spec = builtin_spec(t)?;
    Some(match spec.transfer {
        // `_colorspaces_create_srgb_profile` / `_colorspaces_create_display_p3_rgb_profile`.
        Transfer::Srgb => CurveSpec::Parametric4([2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045]),
        // `dt_colorspaces_create_adobergb_profile`: gamma 2.19921875, which is *not* linear.
        Transfer::Linear if t == ProfileType::AdobeRgb => CurveSpec::Gamma(ADOBE_GAMMA),
        Transfer::Linear => CurveSpec::Linear,
        // `_colorspaces_create_gamma_rec709_rgb_profile` uses the Rec.709 decode curve, which is
        // parametric type 4 with different constants — but darktable registers it only through
        // `dt_colorspaces_create_adobergb_profile`-style names, and no capture requests it as a
        // built-in; `Rec709` above is the sRGB curve as `dt_colorspaces_create_*` actually builds it.
        Transfer::Rec709 => CurveSpec::Parametric4([1.0 / 0.45, 1.0 / 1.099, 0.099 / 1.099, 1.0 / 4.5, 0.081]),
        Transfer::Pq => CurveSpec::Sampled(SampledTransfer::Pq),
        Transfer::Hlg => CurveSpec::Sampled(SampledTransfer::Hlg),
    })
}

// ---------------------------------------------------------------- matrices (f64, lcms order)

type Mat3 = [[f64; 3]; 3];

/// lcms `_cmsMAT3per` (`LCMS:cmsmtrx.c:114-124`): `r[i][j] = a[i][0]*b[0][j] + a[i][1]*b[1][j] +
/// a[i][2]*b[2][j]`, left to right in f64.
fn mat3_per(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    r
}

/// lcms `_cmsMAT3inverse` (`LCMS:cmsmtrx.c:129-152`), with its own cofactor arrangement and its
/// `MATRIX_DET_TOLERANCE` of 1e-4.
fn mat3_inverse(a: &Mat3) -> Option<Mat3> {
    let c0 = a[1][1] * a[2][2] - a[1][2] * a[2][1];
    let c1 = -a[1][0] * a[2][2] + a[1][2] * a[2][0];
    let c2 = a[1][0] * a[2][1] - a[1][1] * a[2][0];
    let det = a[0][0] * c0 + a[0][1] * c1 + a[0][2] * c2;
    if det.abs() < 0.0001 {
        return None;
    }
    let mut b = [[0.0; 3]; 3];
    b[0][0] = c0 / det;
    b[0][1] = (a[0][2] * a[2][1] - a[0][1] * a[2][2]) / det;
    b[0][2] = (a[0][1] * a[1][2] - a[0][2] * a[1][1]) / det;
    b[1][0] = c1 / det;
    b[1][1] = (a[0][0] * a[2][2] - a[0][2] * a[2][0]) / det;
    b[1][2] = (a[0][2] * a[1][0] - a[0][0] * a[1][2]) / det;
    b[2][0] = c2 / det;
    b[2][1] = (a[0][1] * a[2][0] - a[0][0] * a[2][1]) / det;
    b[2][2] = (a[0][0] * a[1][1] - a[0][1] * a[1][0]) / det;
    Some(b)
}

/// lcms `_cmsMAT3eval` (`LCMS:cmsmtrx.c:169-174`).
fn mat3_eval(a: &Mat3, v: &[f64; 3]) -> [f64; 3] {
    [
        a[0][0] * v[0] + a[0][1] * v[1] + a[0][2] * v[2],
        a[1][0] * v[0] + a[1][1] * v[1] + a[1][2] * v[2],
        a[2][0] * v[0] + a[2][1] * v[1] + a[2][2] * v[2],
    ]
}

/// The Bradford cone matrix lcms uses (`LCMS:cmswtpnt.c:238-242`).
const BRADFORD: Mat3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];

/// lcms `ComputeChromaticAdaptation` (`LCMS:cmswtpnt.c:236-248` with the default cones).
fn adaptation(from: &[f64; 3], to: &[f64; 3]) -> Option<Mat3> {
    let inv = mat3_inverse(&BRADFORD)?;
    let cs = mat3_eval(&BRADFORD, from);
    let cd = mat3_eval(&BRADFORD, to);
    // A zero cone response cannot be adapted; lcms reports the failure and the builder aborts.
    if cs.contains(&0.0) {
        return None;
    }
    let diag = [[cd[0] / cs[0], 0.0, 0.0], [0.0, cd[1] / cs[1], 0.0], [0.0, 0.0, cd[2] / cs[2]]];
    Some(mat3_per(&inv, &mat3_per(&diag, &BRADFORD)))
}

/// `cmsxyY2XYZ` (`LCMS:cmspcs.c`): `X = x/y * Y`, `Y = Y`, `Z = (1-x-y)/y * Y`.
fn xyy_to_xyz(x: f64, y: f64, cap_y: f64) -> [f64; 3] {
    [(x / y) * cap_y, cap_y, ((1.0 - x - y) / y) * cap_y]
}

/// Bradford adaptation from the profile white point to ICC PCS D50.
pub fn adaptation_to_d50((x, y): (f64, f64)) -> Option<Mat3> {
    adaptation(&xyy_to_xyz(x, y, 1.0), &D50_XYZ)
}

/// lcms `_cmsBuildRGB2XYZtransferMatrix` (`LCMS:cmswtpnt.c:281-323`) plus
/// `_cmsAdaptMatrixToD50` (`LCMS:cmswtpnt.c:252-266`).
///
/// Returns `None` where lcms returns FALSE (a singular primaries matrix, or a zero cone response),
/// which darktable's builder turns into "not a matrix profile".
pub fn rgb_to_xyz_d50(white: (f64, f64), primaries: [(f64, f64); 3]) -> Option<Mat3> {
    let (xn, yn) = white;
    let (xr, yr) = primaries[0];
    let (xg, yg) = primaries[1];
    let (xb, yb) = primaries[2];
    let p: Mat3 = [[xr, xg, xb], [yr, yg, yb], [(1.0 - xr - yr), (1.0 - xg - yg), (1.0 - xb - yb)]];
    let inv = mat3_inverse(&p)?;
    let wp = [xn / yn, 1.0, (1.0 - xn - yn) / yn];
    let coef = mat3_eval(&inv, &wp);
    let r: Mat3 = [
        [coef[0] * xr, coef[1] * xg, coef[2] * xb],
        [coef[0] * yr, coef[1] * yg, coef[2] * yb],
        [
            coef[0] * (1.0 - xr - yr),
            coef[1] * (1.0 - xg - yg),
            coef[2] * (1.0 - xb - yb),
        ],
    ];
    let bradford = adaptation_to_d50(white)?;
    Some(mat3_per(&bradford, &r))
}

/// The three D50 colorant columns of a built-in, as **f32** — `cmsReadTag` of a profile darktable
/// just created in memory returns the unquantized f64 values, which the builder casts to f32
/// component by component (`CS:151-159`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colorants {
    /// Rows are X, Y, Z; columns are R, G, B — the source's `matrix_tmp[k1][k2]` arrangement.
    pub m: [[f32; 3]; 3],
}

impl Colorants {
    pub fn from_f64(m: &Mat3) -> Colorants {
        let mut out = [[0.0f32; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                out[i][j] = m[i][j] as f32;
            }
        }
        Colorants { m: out }
    }

    /// The sum the builder tests for zero (`CS:160-164`): a profile whose colorants are all zero is
    /// rejected with return 3.
    pub fn sum(&self) -> f32 {
        let mut sum = 0.0f32;
        for i in 0..3 {
            for j in 0..3 {
                sum += self.m[i][j];
            }
        }
        sum
    }

    /// Pad into the `dt_colormatrix_t` layout (`DT:63`), rows then columns, last row and column
    /// zero.
    pub fn padded(&self) -> [f32; 16] {
        let mut p = [0.0f32; 16];
        for r in 0..3 {
            for c in 0..3 {
                p[r * 4 + c] = self.m[r][c];
            }
        }
        p
    }
}

/// The colorants of a registered built-in, or `None` when the profile is not a matrix shaper.
pub fn builtin_colorants(t: ProfileType) -> Option<Colorants> {
    let spec = builtin_spec(t)?;
    let m = rgb_to_xyz_d50(spec.white, spec.primaries)?;
    Some(Colorants::from_f64(&m))
}

/// `mat3SSEinv` (`MAT:23-50`), whose s4 lowering is transcribed here.
///
/// The determinant is `a11*c11 - a21*c21 + a31*c31` with each subtraction rounded to f32 first and
/// each product rounded before the sum, and every entry is `∓inv_det * sub` with the negation
/// applied to the rounded subtraction (the dossier records the `mulss/subss/addss` evidence at
/// `libdarktable.dll` `0x1fd6918c0–0x1fd691a62`). The padded counterpart matches the colorin
/// port's `mat3sseinv_pad`, which is the observed `mat3inv` lowering.
///
/// Returns `None` for `|det| < 1e-7f`, which the source reports as failure.
pub fn mat3sseinv_pad(src: &[f32; 16]) -> Option<[f32; 16]> {
    let a = |y: usize, x: usize| src[(y - 1) * 4 + (x - 1)];
    let det = a(1, 1) * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3))
        - a(2, 1) * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3))
        + a(3, 1) * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3));
    if det.abs() < 1e-7 {
        return None;
    }
    let inv_det = 1.0f32 / det;
    let mut dst = [0.0f32; 16];
    let put = |dst: &mut [f32; 16], y: usize, x: usize, v: f32| {
        dst[(y - 1) * 4 + (x - 1)] = v;
    };
    put(&mut dst, 1, 1, inv_det * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3)));
    put(&mut dst, 1, 2, -inv_det * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3)));
    put(&mut dst, 1, 3, inv_det * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3)));
    put(&mut dst, 2, 1, -inv_det * (a(3, 3) * a(2, 1) - a(3, 1) * a(2, 3)));
    put(&mut dst, 2, 2, inv_det * (a(3, 3) * a(1, 1) - a(3, 1) * a(1, 3)));
    put(&mut dst, 2, 3, -inv_det * (a(2, 3) * a(1, 1) - a(2, 1) * a(1, 3)));
    put(&mut dst, 3, 1, inv_det * (a(3, 2) * a(2, 1) - a(3, 1) * a(2, 2)));
    put(&mut dst, 3, 2, -inv_det * (a(3, 2) * a(1, 1) - a(3, 1) * a(1, 2)));
    put(&mut dst, 3, 3, inv_det * (a(2, 2) * a(1, 1) - a(2, 1) * a(1, 2)));
    Some(dst)
}

/// `transpose_3xSSE` (`DT:118-137`).
pub fn transpose_3xsse(input: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 4 + c] = input[c * 4 + r];
        }
    }
    out
}

// ---------------------------------------------------------------- lcms tone curves

/// `_cmsQuickSaturateWord` (`LCMS:lcms2_internal.h:188-195`) with `_cmsQuickFloorWord`.
///
/// `d + 0.5`, then `<= 0` gives 0 and `>= 65535` gives `0xffff`, otherwise the fast floor. The fast
/// floor is the Sree Kotay bit trick, which for the range here is `floor(d)`; the two agree for
/// every value the shaper path produces, and the branch order is what matters (a value of exactly
/// `65534.5` saturates rather than flooring to `65535`).
#[inline]
pub fn quick_saturate_word(d: f64) -> u16 {
    let d = d + 0.5;
    if d <= 0.0 {
        return 0;
    }
    if d >= 65535.0 {
        return 0xffff;
    }
    // `_cmsQuickFloorWord(d) = _cmsQuickFloor(d - 32767.0) + 32767`, and `_cmsQuickFloor` on a
    // value in [0, 65535) is the mathematical floor after the magic-number add.
    let v = (d - 32767.0).floor() + 32767.0;
    v as u16
}

/// `_cmsQuantizeVal` (`LCMS:cmslut.c:737-743`).
#[inline]
pub fn quantize_val(i: f64, max_samples: u32) -> u16 {
    let x = (i * 65535.0) / (max_samples as f64 - 1.0);
    quick_saturate_word(x)
}

/// The parametric function lcms dispatches to, `DefaultEvalParametricFn`, for types 1, 4 and the
/// reversed forms this port needs (`LCMS:cmsgamma.c:344-541`).
///
/// Only the branches the shaper path can reach are transcribed; a type outside them is a
/// [`NotPorted`].
pub fn eval_parametric(kind: i32, p: &[f64; 5], r: f64) -> Result<f64, NotPorted> {
    /// `MATRIX_DET_TOLERANCE` (`LCMS:lcms2_internal.h:142`).
    const TOL: f64 = 0.0001;
    let val = match kind {
        // X = Y ^ Gamma
        1 => {
            if r < 0.0 {
                if (p[0] - 1.0).abs() < TOL {
                    r
                } else {
                    0.0
                }
            } else {
                crt::powd(r, p[0])
            }
        }
        // X = Y ^ (1/gamma)
        -1 => {
            if r < 0.0 {
                if (p[0] - 1.0).abs() < TOL {
                    r
                } else {
                    0.0
                }
            } else if p[0].abs() < TOL {
                f64::INFINITY
            } else {
                crt::powd(r, 1.0 / p[0])
            }
        }
        // IEC 61966-2.1 (sRGB): Y = (aX+b)^Gamma | X >= d ; Y = cX | X < d
        4 => {
            if r >= p[4] {
                let e = p[1] * r + p[2];
                if e > 0.0 {
                    crt::powd(e, p[0])
                } else {
                    0.0
                }
            } else {
                r * p[3]
            }
        }
        // Type 4 reversed: X = (Y^(1/g) - b)/a | Y >= (ad+b)^g ; X = Y/c | Y < (ad+b)^g
        -4 => {
            let e = p[1] * p[4] + p[2];
            let disc = if e < 0.0 { 0.0 } else { crt::powd(e, p[0]) };
            if r >= disc {
                if p[0].abs() < TOL || p[1].abs() < TOL {
                    0.0
                } else {
                    (crt::powd(r, 1.0 / p[0]) - p[2]) / p[1]
                }
            } else if p[3].abs() < TOL {
                0.0
            } else {
                r / p[3]
            }
        }
        other => return Err(NotPorted::Curve(other)),
    };
    Ok(val)
}

/// What this port declines to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPorted {
    /// An lcms parametric curve type the shaper path does not model.
    Curve(i32),
    /// The lcms2 pixel transform (`cmsCreateProofingTransform` + `cmsDoTransform`).
    LcmsTransform,
    /// Proofing, gamut check, or any non-normal profile mode.
    Proofing,
    /// A profile that is neither a built-in nor a matrix-shaper the port can read.
    ExternalProfile,
}

// P4-45 removed `NotPorted::UnloweredCurve`: the PQ and HLG shapers are transcribed now (see
// `transfer_table`), so no built-in's curve is declined any more and the variant would be a dead
// branch claiming a gap that no longer exists.

impl core::fmt::Display for NotPorted {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            NotPorted::Curve(t) => write!(f, "lcms parametric curve type {t} is not ported"),
            NotPorted::LcmsTransform => write!(f, "the lcms2 pixel transform is not ported"),
            NotPorted::Proofing => write!(f, "proofing and gamut check are not ported"),
            NotPorted::ExternalProfile => write!(f, "the lcms2 profile reader is not ported"),
        }
    }
}

impl std::error::Error for NotPorted {}

/// `_colorspaces_create_transfer` (`CS:387-401`): the 4096-sample f32 table a PQ or HLG curve is
/// built from.
///
/// # The shipped lowering, recovered in P4-45
///
/// The source writes `const double x = (float)i / (size - 1);`. Under the s4 command line
/// (`-O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations`) GCC folds that division into
/// the f32 reciprocal, and the difference is not cosmetic: a source-text build reproduces the
/// captured `profile.icc` TRC on 4084 of 4096 rows for PQ and 4085 for HLG, while the reciprocal
/// grid reproduces all 4096. The `-fdump-tree-optimized` dump of the shipped
/// `common/colorspaces.c` (functions `_colorspaces_create_transfer.constprop.0` for PQ and `.1` for
/// HLG) states the whole set of changes, and they are transcribed here:
///
/// * the grid is `(float)i * (1.0f/(size-1))` — `_50 = _51 * 2.4420025874860584735870361328125e-4`;
/// * PQ's `MAX(xpo - C1, 0.0)` becomes a forward branch on `xpo > C1`, and its zero test is on the
///   f32 grid value (`_50 == 0.0`);
/// * HLG's `(e - C)` with `e = x*0.96 + 0.04` is reassociated to `x*0.96 - (C - 0.04)`, dropping
///   the intermediate add (`_45 = _6 - 5.19910729499999946234822800761321559548377990723e-1`);
/// * HLG's `/3.0` and `/12.0` become `* (1.0/3.0)` and `* (1.0/12.0)`, and its `MIN(res, 1.0f)`
///   becomes a comparison against the pre-image of one (`_41 < 11.715331080000000341`);
/// * both `MIN(fct(x), 1.0f)` are folded the same way, so the cap is a branch rather than a `min`.
///
/// The recovery is `tools/module_oracle/c/p445_pq.c` (which places the residual: lcms' own 16-bit
/// table is reproduced exactly from either grid, so the residual was never lcms) and `p445_pq2.c`
/// (this transcription, asserted at 0 rows by `tests/gate1.rs`).
pub fn transfer_table(size: usize, kind: SampledTransfer) -> Vec<f32> {
    let mut values = Vec::with_capacity(size);
    let inv = 1.0f32 / (size as f32 - 1.0);
    for i in 0..size {
        let xf = (i as f32) * inv;
        let xd = xf as f64;
        let y = match kind {
            SampledTransfer::Pq => pq_fct_lowered(xd, xf),
            SampledTransfer::Hlg => hlg_fct_lowered(xd),
        };
        values.push(y as f32);
    }
    values
}

/// `_PQ_fct` (`CS:337-354`) in the shipped lowering.
fn pq_fct_lowered(xd: f64, xf: f32) -> f64 {
    const M1: f64 = 2610.0 / 16384.0;
    const M2: f64 = (2523.0 / 4096.0) * 128.0;
    const C1: f64 = 3424.0 / 4096.0;
    const C2: f64 = (2413.0 / 4096.0) * 32.0;
    const C3: f64 = (2392.0 / 4096.0) * 32.0;
    // `if(x == 0.0)`, whose compare is on the f32 grid value.
    if xf == 0.0 {
        return 0.0;
    }
    let xpo = crt::powd(xd.abs(), 1.0 / M2);
    // `MAX(xpo - C1, 0.0)` as the forward branch the dump shows.
    let num = if xpo > C1 { xpo - C1 } else { 0.0 };
    let den = C2 - xpo * C3;
    let res = crt::powd(num / den, 1.0 / M1);
    // `MIN(res, 1.0f)`: the dump's `if (_27 < 1.0e+0)`.
    let capped = if res < 1.0 { res } else { 1.0 };
    capped.copysign(xd)
}

/// `_HLG_fct` (`CS:357-384`) in the shipped lowering.
fn hlg_fct_lowered(x: f64) -> f64 {
    /// `1.0 - Beta`.
    const K1: f64 = 0.96;
    /// `1/A`, `A = 0.17883277`.
    const RA: f64 = 5.591816309728916;
    /// `1 - 4A`.
    const B: f64 = 0.28466892;
    /// `C - Beta`, the dump's `5.19910729499999946234822800761321559548377990723e-1`.
    const K2: f64 = 0.5599107295 - 0.04;
    /// `12.0 - B`, the pre-image of the folded `MIN` the dump compares against.
    const ONE_PREIMAGE: f64 = 12.0 - 0.28466892;
    /// `(0.5 - Beta) / K1`, the same branch expressed in `x`.
    const HALF_X: f64 = (0.5 - 0.04) / 0.96;

    let t = x * K1;
    if x <= HALF_X {
        // `e*e/3.0` with `e = t + 0.04`; the square needs the add, and `1/3` is folded.
        let e = t + 0.04;
        return (e * e) * (1.0 / 3.0);
    }
    let ex = crt::expd((t - K2) * RA);
    if ex < ONE_PREIMAGE {
        let res = (ex + B) * (1.0 / 12.0);
        return res.copysign(1.0);
    }
    1.0
}

/// `_PQ_fct` (`CS:337-354`), the source text's own arithmetic.
///
/// Kept because the residual it produces is the measurement that placed the P4-41 gap: a build of
/// this form misses 12 of the captured PQ TRC rows by one code each, and the lowered
/// [`pq_fct_lowered`] misses none. `tests/gate1.rs` asserts both.
fn pq_fct(x: f64) -> f64 {
    const M1: f64 = 2610.0 / 16384.0;
    const M2: f64 = (2523.0 / 4096.0) * 128.0;
    const C1: f64 = 3424.0 / 4096.0;
    const C2: f64 = (2413.0 / 4096.0) * 32.0;
    const C3: f64 = (2392.0 / 4096.0) * 32.0;
    if x == 0.0 {
        return 0.0;
    }
    let sign = x;
    let x = x.abs();
    let xpo = crt::powd(x, 1.0 / M2);
    let num = (xpo - C1).max(0.0);
    let den = C2 - C3 * xpo;
    let res = crt::powd(num / den, 1.0 / M1);
    res.copysign(sign)
}

/// `_HLG_fct` (`CS:357-384`), the source text's own arithmetic. See [`pq_fct`].
fn hlg_fct(x: f64) -> f64 {
    const BETA: f64 = 0.04;
    const RA: f64 = 5.591816309728916; // 1/A where A = 0.17883277
    const B: f64 = 0.28466892; // 1 - 4A
    const C: f64 = 0.5599107295; // 0.5 - A*ln(4A)
    let e = (x * (1.0 - BETA) + BETA).max(0.0);
    if e == 0.0 {
        return 0.0;
    }
    let sign = e;
    let e = e.abs();
    let res = if e <= 0.5 {
        e * e / 3.0
    } else {
        (crt::expd((e - C) * RA) + B) / 12.0
    };
    res.copysign(sign)
}

/// `cmsIsToneCurveLinear` (`LCMS:cmsgamma.c:1329-1344`): every 16-bit entry within 15 codes of the
/// identity ramp.
pub fn is_curve_linear(table16: &[u16]) -> bool {
    let n = table16.len();
    for (i, v) in table16.iter().enumerate() {
        let want = quantize_val(i as f64, n as u32);
        let diff = (*v as i32 - want as i32).abs();
        if diff > 0x0f {
            return false;
        }
    }
    true
}

/// `cmsIsToneCurveDescending` (`LCMS:cmsgamma.c:1393-1398`).
pub fn is_curve_descending(table16: &[u16]) -> bool {
    table16[0] > table16[table16.len() - 1]
}

/// `GetInterval` (`LCMS:cmsgamma.c:1022-1067`).
fn get_interval(input: f64, table: &[u16], domain: usize) -> Option<usize> {
    if domain < 1 {
        return None;
    }
    if table[0] < table[domain] {
        for i in (0..domain).rev() {
            let (y0, y1) = (table[i], table[i + 1]);
            if y0 <= y1 {
                if input >= y0 as f64 && input <= y1 as f64 {
                    return Some(i);
                }
            } else if input >= y1 as f64 && input <= y0 as f64 {
                return Some(i);
            }
        }
    } else {
        for i in 0..domain {
            let (y0, y1) = (table[i], table[i + 1]);
            if y0 <= y1 {
                if input >= y0 as f64 && input <= y1 as f64 {
                    return Some(i);
                }
            } else if input >= y1 as f64 && input <= y0 as f64 {
                return Some(i);
            }
        }
    }
    None
}

/// `cmsReverseToneCurveEx(nResultSamples, InCurve)` (`LCMS:cmsgamma.c:1070-1134`).
///
/// The parametric fast path is *not* taken by darktable's builder for a tabulated curve; when it
/// is (a single recognised parametric segment) the caller should evaluate the reversed parametric
/// directly instead, which [`reversed_shaper`] does. This function is the tabulated arm.
pub fn reverse_tabulated(table16: &[u16], n_result_samples: u32) -> Vec<u16> {
    let n = table16.len();
    let domain = n - 1;
    let ascending = !is_curve_descending(table16);
    let mut out = Vec::with_capacity(n_result_samples as usize);
    let mut a = 0.0f64;
    let mut b = 0.0f64;
    for i in 0..n_result_samples {
        let y = (i as f64) * 65535.0 / (n_result_samples as f64 - 1.0);
        if let Some(j) = get_interval(y, table16, domain) {
            let (x1, x2) = (table16[j], table16[j + 1]);
            let y1 = (j as f64 * 65535.0) / (domain as f64);
            let y2 = ((j + 1) as f64 * 65535.0) / (domain as f64);
            if x1 == x2 {
                out.push(quick_saturate_word(if ascending { y2 } else { y1 }));
                continue;
            }
            a = (y2 - y1) / (x2 as f64 - x1 as f64);
            b = y2 - a * (x2 as f64);
        }
        out.push(quick_saturate_word(a * y + b));
    }
    out
}

/// `cmsEvalToneCurveFloat` for a curve with only a 16-bit table (`LCMS:cmsgamma.c:1418-1434`
/// plus `cmsEvalToneCurve16` and `LinLerp1D`).
pub fn eval_tone_curve_16(table16: &[u16], v: f32) -> f32 {
    let input = quick_saturate_word((v as f64) * 65535.0);
    let domain = table16.len() - 1;
    let out = if input == 0xffff || domain == 0 {
        table16[domain]
    } else {
        // `LinLerp1D`: fixed 15.16 domain, `LinearInterp(rest, y0, y1)`.
        let v3 = domain as i32 * input as i32;
        let v3 = v3 + ((v3 + 0x7fff) / 0xffff);
        let cell0 = (v3 >> 16) as usize;
        let rest = (v3 & 0xffff) as i64;
        let y0 = table16[cell0] as i64;
        let y1 = table16[cell0 + 1] as i64;
        let dif = (((y1 - y0) * rest + 0x8000) >> 16) + y0;
        dif as u16
    };
    out as f32 / 65535.0
}

/// The reversed shaper of a built-in's TRC, sampled the way `CS:203-224` samples it.
///
/// Returns `Ok(None)` when the *original* curve is linear, which the builder records as `lut[0] =
/// -1.0f` and no table at all.
///
/// Two sampling details come from the capture rather than from the source text, and both are
/// pinned by `builtins-*i0.lut.f32`:
///
/// * the input is `k * (1/(lutsize-1))`, not `k/(lutsize-1)` — `-ffast-math` folds the division.
///   The two disagree on 284 of 65536 rows for the sRGB shaper;
/// * a parametric curve is reversed *analytically* (`cmsReverseToneCurveEx` hands back type `-4`
///   or `-1`), so the table is sampled from `cmsEvalToneCurveFloat` on that reversed type, in
///   f64, then cast to f32.
pub fn reversed_shaper(profile: ProfileType, curve: CurveSpec, lutsize: usize) -> Result<Option<Vec<f32>>, NotPorted> {
    // The linearity test runs on the *original* curve's 16-bit table.
    let original = curve_table16(curve);
    if let Some(table) = &original {
        if is_curve_linear(table) {
            return Ok(None);
        }
    } else if curve == CurveSpec::Linear {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(lutsize);
    let inv = 1.0f32 / (lutsize as f32 - 1.0);
    match curve {
        CurveSpec::Linear => return Ok(None),
        CurveSpec::Gamma(g) => {
            // `cmsBuildGamma` is parametric type 1, whose reverse is type -1.
            let p = [g, 0.0, 0.0, 0.0, 0.0];
            for k in 0..lutsize {
                let x = (k as f32) * inv;
                out.push(eval_parametric(-1, &p, x as f64)? as f32);
            }
        }
        CurveSpec::Parametric4(p) => {
            for k in 0..lutsize {
                let x = (k as f32) * inv;
                out.push(eval_parametric(-4, &p, x as f64)? as f32);
            }
        }
        CurveSpec::Sampled(kind) => {
            // `_colorspaces_create_transfer(4096, fct)` builds a 4096-sample f32 table and hands it
            // to `cmsBuildTabulatedToneCurveFloat`, which makes a *three-segment* curve (constant,
            // sampled, constant) and fills a 4096-entry `Table16` through `EvalSegmentedFn` and
            // `LinLerp1Dfloat`. `cmsReverseToneCurveEx` cannot take the analytic path for a
            // three-segment curve, so it reverses that 16-bit table into 0x8000 entries, and
            // `cmsEvalToneCurveFloat` on the result reads it back through the 16-bit interpolator.
            //
            // P4-45 closed this. The residual P4-41 measured was never lcms: the port's lcms model
            // already reproduces the shipped build's own `Table16` exactly from either grid
            // (`p445_pq.c`, `p445_model.py`). It was darktable's `-ffast-math` lowering of the
            // sampling grid and of `_HLG_fct`'s arithmetic; see [`transfer_table`].
            let table = tabulated_curve_table16(&transfer_table(4096, kind));
            let rev = reverse_tabulated(&table, 0x8000);
            for k in 0..lutsize {
                let x = (k as f32) * inv;
                out.push(eval_tone_curve_16(&rev, x));
            }
        }
    }
    let _ = profile;
    Ok(Some(out))
}

/// The 16-bit table the port derives for a sampled transfer curve, in the shipped lowering.
///
/// This is also the table the source-text reading would miss: [`source_text_table16`] builds the
/// same thing from the un-lowered arithmetic, and `tests/gate1.rs` states both residual counts.
pub fn curve_table16_for_residual(kind: SampledTransfer) -> Vec<u16> {
    tabulated_curve_table16(&transfer_table(4096, kind))
}

/// The same 16-bit table built from the *source text's* arithmetic — `i / (size - 1)` in f64 and
/// `_PQ_fct`/`_HLG_fct` as written, with no `-ffast-math` folding.
///
/// It is the measurement that placed the P4-41 residual: it misses 12 of the captured PQ TRC rows
/// and 11 of HLG's, one code each, and it is what the port used to build. It is not on any path the
/// port takes.
pub fn source_text_table16(kind: SampledTransfer) -> Vec<u16> {
    let mut values = Vec::with_capacity(4096);
    for i in 0..4096usize {
        // `const double x = (float)i / (size - 1);` — the division itself is in f32.
        let x = ((i as f32) / (4096.0f32 - 1.0)) as f64;
        let y = match kind {
            SampledTransfer::Pq => pq_fct(x),
            SampledTransfer::Hlg => hlg_fct(x),
        };
        values.push(y.min(1.0) as f32);
    }
    tabulated_curve_table16(&values)
}

/// The 16-bit table lcms builds for a curve, or `None` for a table-only "linear" spec.
pub fn curve_table16(curve: CurveSpec) -> Option<Vec<u16>> {
    match curve {
        CurveSpec::Linear => None,
        CurveSpec::Gamma(g) => {
            let p = [g, 0.0, 0.0, 0.0, 0.0];
            Some(segmented_table16(1, &p, entries_by_gamma(g)))
        }
        CurveSpec::Parametric4(p) => Some(segmented_table16(4, &p, 4096)),
        CurveSpec::Sampled(kind) => Some(tabulated_curve_table16(&transfer_table(4096, kind))),
    }
}

/// `EntriesByGamma` (`LCMS:cmsgamma.c:789-793`).
fn entries_by_gamma(g: f64) -> u32 {
    if (g - 1.0).abs() < 0.001 {
        2
    } else {
        4096
    }
}

/// `cmsBuildSegmentedToneCurve`'s table fill (`LCMS:cmsgamma.c:795-829`).
fn segmented_table16(kind: i32, params: &[f64; 5], n: u32) -> Vec<u16> {
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n {
        let r = (i as f64) / (n as f64 - 1.0);
        let val = eval_parametric(kind, params, r).unwrap_or(0.0);
        out.push(quick_saturate_word(val * 65535.0));
    }
    out
}

/// The 16-bit table of a `cmsBuildTabulatedToneCurveFloat` curve (`LCMS:cmsgamma.c:832-874` plus
/// `cmsBuildSegmentedToneCurve`).
///
/// The curve has three segments: constant `values[0]` below zero, the sampled table on `[0, 1]`,
/// and constant `values[last]` above one. The table is built by evaluating the segmented function
/// at 4096 points; the sampled segment's `LerpFloat` runs in f32 with `fclamp` at both ends.
fn tabulated_curve_table16(values: &[f32]) -> Vec<u16> {
    let n = values.len();
    let mut out = Vec::with_capacity(4096);
    for i in 0..4096 {
        let r = (i as f64) / 4095.0;
        let v = if r > 1.0 {
            values[n - 1] as f64
        } else if r > 0.0 {
            lin_lerp1d_float(values, r as f32) as f64
        } else {
            values[0] as f64
        };
        out.push(quick_saturate_word(v * 65535.0));
    }
    out
}

/// `LinLerp1Dfloat` (`LCMS:cmsintrp.c:231-261`) with `fclamp`.
fn lin_lerp1d_float(values: &[f32], v: f32) -> f32 {
    let dom = (values.len() - 1) as f32;
    let clamped = if v < 1.0e-9 || v.is_nan() { 0.0 } else if v > 1.0 { 1.0 } else { v };
    if clamped == 1.0 || dom == 0.0 {
        return values[values.len() - 1];
    }
    let val2 = clamped * dom;
    let cell0 = val2.floor() as usize;
    let cell1 = val2.ceil() as usize;
    let rest = val2 - cell0 as f32;
    let y0 = values[cell0];
    let y1 = values[cell1];
    y0 + (y1 - y0) * rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_colorants_match_the_captured_d50_profile() {
        // The inverse's first row, bit for bit. `builtins-t1i0.json` records the first two entries
        // (as `cmatrix[3][2]` and `[3][3]`, the replica's field offset) and entries 4..=12 (as
        // `unbounded_coeffs`), and both sets are compared in `tests/gate1.rs`; this is the two the
        // capture pins most directly.
        let c = builtin_colorants(ProfileType::Srgb).unwrap();
        let inv = mat3sseinv_pad(&c.padded()).unwrap();
        assert_eq!(inv[0].to_bits(), 0x4048_974e);
        assert_eq!(inv[1].to_bits(), 0xbfcf_024d);
        // The capture's nine "unbounded_coeffs" entries, which are really flat 4..=12.
        assert_eq!(
            [inv[4].to_bits(), inv[5].to_bits(), inv[6].to_bits()],
            [0xbf7a_8ec5, 0x3ff5_4363, 0x3d08_f639]
        );
        assert_eq!(
            [inv[8].to_bits(), inv[9].to_bits(), inv[10].to_bits()],
            [0x3d93_6463, 0xbe6a_8441, 0x3fb3_f097]
        );
    }

    #[test]
    fn a_linear_profile_has_no_shaper() {
        let curve = builtin_curve(ProfileType::LinRec2020).unwrap();
        assert_eq!(reversed_shaper(ProfileType::LinRec2020, curve, LUT_SAMPLES).unwrap(), None);
        let curve = builtin_curve(ProfileType::LinRec709).unwrap();
        assert_eq!(reversed_shaper(ProfileType::LinRec709, curve, LUT_SAMPLES).unwrap(), None);
    }

    #[test]
    fn the_srgb_shaper_starts_at_zero_and_ends_at_one() {
        let curve = builtin_curve(ProfileType::Srgb).unwrap();
        let lut = reversed_shaper(ProfileType::Srgb, curve, LUT_SAMPLES).unwrap().unwrap();
        assert_eq!(lut.len(), LUT_SAMPLES);
        assert_eq!(lut[0].to_bits(), 0.0f32.to_bits());
        assert_eq!(lut[LUT_SAMPLES - 1].to_bits(), 1.0f32.to_bits());
        // The second entry is the curve's own first step, which the capture records exactly.
        assert_eq!(lut[1].to_bits(), 0x394e_b921);
    }

    #[test]
    fn adobe_is_a_gamma_curve_not_a_linear_one() {
        assert_eq!(builtin_curve(ProfileType::AdobeRgb), Some(CurveSpec::Gamma(ADOBE_GAMMA)));
        let lut = reversed_shaper(ProfileType::AdobeRgb, CurveSpec::Gamma(ADOBE_GAMMA), LUT_SAMPLES)
            .unwrap()
            .unwrap();
        // 0x3bd386f5 is the capture's second entry for the Adobe shaper.
        assert_eq!(lut[1].to_bits(), 0x3bd3_86f5, "the capture's second Adobe entry");
        assert_eq!(lut[LUT_SAMPLES - 1].to_bits(), 1.0f32.to_bits());
    }

    #[test]
    fn the_reverse_of_a_linear_curve_is_the_identity_ramp() {
        // A gamma-1 curve is "linear" by lcms's 15-code test, so the builder records -1 and no
        // table; the port has to agree rather than emit 65536 identity values.
        let table = segmented_table16(1, &[1.0, 0.0, 0.0, 0.0, 0.0], 2);
        assert!(is_curve_linear(&table));
    }

    #[test]
    fn the_quick_saturate_word_saturates_before_it_floors() {
        assert_eq!(quick_saturate_word(-1.0), 0);
        // `d + 0.5` is 0.5, which passes both guards and floors to 0.
        assert_eq!(quick_saturate_word(0.0), 0);
        assert_eq!(quick_saturate_word(65535.0), 0xffff);
        assert_eq!(quick_saturate_word(65534.0), 65534);
        assert_eq!(quick_saturate_word(65534.5), 0xffff, "the `>= 65535` test runs on d+0.5");
    }

    #[test]
    fn quantize_val_is_the_identity_ramp_for_65536_samples() {
        assert_eq!(quantize_val(0.0, 65536), 0);
        assert_eq!(quantize_val(65535.0, 65536), 0xffff);
        assert_eq!(quantize_val(1.0, 65536), 1);
    }

    #[test]
    fn the_reversed_parametric_types_are_transcribed() {
        let p = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
        // Below the knee the reverse is `Y/c`.
        assert_eq!(eval_parametric(-4, &p, 0.0).unwrap(), 0.0);
        // At the knee and above it is `(Y^(1/g) - b)/a`.
        let disc = crt::powd(p[1] * p[4] + p[2], p[0]);
        let v = eval_parametric(-4, &p, disc).unwrap();
        assert!((v - 0.04045).abs() < 1e-12, "{v} should be the knee");
    }

    #[test]
    fn the_matrix_inverse_refuses_a_singular_input() {
        let mut m = [0.0f32; 16];
        assert_eq!(mat3sseinv_pad(&m), None);
        m[0] = 1.0;
        assert_eq!(mat3sseinv_pad(&m), None, "a rank-1 matrix is singular");
    }
}
