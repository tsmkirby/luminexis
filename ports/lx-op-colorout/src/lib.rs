//! CPU port of darktable 5.6.2 `iop/colorout.c` — the output colour profile, matrix path.
//!
//! Source references are `COUT:N` for `iop/colorout.c`, `CS:N` for `common/colorspaces.c`,
//! `CIC:N` for `common/colorspaces_inline_conversions.h`, `IMGOPM:N` for
//! `develop/imageop_math.h`, `DT:N` for `common/dttypes.h`, `PIPE:N` for `develop/pixelpipe.h`,
//! `PIPEH:N` for `develop/pixelpipe_hb.h` and `LCMS:<file>:N` for the vendored lcms2 2.20, relative
//! to `spikes/s4_dt_build/src/src`. The dossier is `docs/ports/colorout.md` and the oracle fixtures
//! are `ports/fixtures/colorout`.
//!
//! # Scope
//!
//! - the params, the v2/v3 and v4 migrations, and the framework's history sizing (`COUT:136-227`);
//! - `commit_params`'s profile resolution and fallbacks (`COUT:548-763`);
//! - the matrix builder (`matrix_from_output_profile`) and the built-in profile construction;
//! - the two CPU pixel paths: the matrix pass and the tone-curve second pass (`COUT:360-486`);
//! - the Lab copy-through and the format guard (`COUT:521-546`, `imageop.c:3950-3989`).
//!
//! # Both CPU paths are bit-exact (P4-45)
//!
//! Every lane of the matrix path and of the tone-curve pass now matches the capture at tolerance 0,
//! including the extrapolation arm (`dt_iop_eval_exp` for a channel value at or above 1) that P4-41
//! could only bound. Two things had to be recovered, and neither was the arithmetic of the port:
//!
//! * the captured fit triple was missing from the fixture, because the oracle bridge's copy of this
//!   module's file-private piece struct spelled `cmatrix` as a plain `float[4][4]` instead of the
//!   real `dt_colormatrix_t`, whose `DT_ALIGNED_ARRAY` is `aligned(64)`. Every field behind it was
//!   read fourteen floats early. With the layout fixed, [`estimate_unbounded`]'s `logf(a)/logf(b)`
//!   turns out to be a reciprocal multiply, and every nonlinear built-in's triple reproduces;
//! * the PQ and HLG shapers were darktable's own `-ffast-math` sampling grid, not lcms' `pow`, and
//!   [`colorspaces::transfer_table`] transcribes it. All nine nonlinear shapers are now exact.
//!
//! # ICC processing
//!
//! The CPU ICC branch is committed with `commit_icc`, which receives resolved profiles
//! and the effective pipe mode and builds the transform through `lx-cms`.
//! The OpenCL kernel and registry lookup belong to the existing integration.
//!
//! # The mixed-TRC quirk, stated once
//!
//! `_transform_cmatrix` computes `is_linear` as the OR of the three negative sentinels, and then
//! the source's `if(is_linear || 1)` always takes the matrix-only pass (`COUT:470-486`). The
//! second pass therefore runs **only when all three LUTs are nonlinear**, so a mixed profile skips
//! all of its curves on the CPU while the CL kernel applies each nonlinear channel on its own. The
//! port reproduces the CPU behaviour, and [`Piece::branch`] states which arm a piece takes.

// The crate's only unsafe is the UCRT declaration block in `colorspaces`.
#![allow(clippy::excessive_precision)]
// The per-pixel loop is the source's `for(k = 0; k < npixels; k++)`, and `chunks_exact_mut(4)`
// states the four-lane stride the way the C does.
#![allow(clippy::chunks_exact_to_as_chunks)]
// `HistoryDecision` carries a whole 520-byte `Params`, which is exactly what the framework copies;
// boxing it would be a different allocation pattern from the source's.
#![allow(clippy::large_enum_variant)]

pub mod colorspaces;

pub use colorspaces::{
    builtin_colorants, builtin_curve, builtin_spec, curve_table16_for_residual, eval_parametric,
    mat3sseinv_pad, reversed_shaper, source_text_table16, transfer_table, transpose_3xsse, Colorants,
    CurveSpec, Intent, NotPorted, ProfileMode, ProfileType, SampledTransfer, ICC_LEN, ICC_LEN_V4,
    INVALID_MATRIX, LUT_SAMPLES, MODULE_VERSION,
};
pub use lx_par::threads as kernel_threads;

#[allow(unsafe_code)]
#[cfg(target_arch = "x86_64")]
mod wide;

mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn powf(x: f32, y: f32) -> f32;
        fn logf(x: f32) -> f32;
        fn fmaxf(x: f32, y: f32) -> f32;
        fn fminf(x: f32, y: f32) -> f32;
    }
    #[inline]
    pub fn pow(x: f32, y: f32) -> f32 {
        unsafe { powf(x, y) }
    }
    #[inline]
    pub fn log(x: f32) -> f32 {
        unsafe { logf(x) }
    }
    #[inline]
    pub fn max(x: f32, y: f32) -> f32 {
        unsafe { fmaxf(x, y) }
    }
    #[inline]
    pub fn min(x: f32, y: f32) -> f32 {
        unsafe { fminf(x, y) }
    }
}


/// The output-capable built-ins the capture covers, in registry order.
///
/// `colorspaces.c:1478-1585` registers the output-capable types; the fixture set covers twelve of
/// them, and `docs/tasks/P4-34-result.md` names the same list.
pub fn profile_types_with_fixtures() -> Vec<ProfileType> {
    vec![
        ProfileType::Srgb,
        ProfileType::AdobeRgb,
        ProfileType::LinRec709,
        ProfileType::LinRec2020,
        ProfileType::Brg,
        ProfileType::Rec709,
        ProfileType::ProphotoRgb,
        ProfileType::PqRec2020,
        ProfileType::HlgRec2020,
        ProfileType::PqP3,
        ProfileType::HlgP3,
        ProfileType::DisplayP3,
    ]
}

/// `dt_iop_colorout_params_t` (`COUT:63-68`): 32-bit type, 512-byte filename, 32-bit intent.
///
/// The s4 layout is 520 bytes, with the intent at offset 516 (`COUT:63-68` and the capture's
/// `params_size: 520`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub profile_type: i32,
    pub filename: [u8; ICC_LEN],
    pub intent: i32,
}

impl Default for Params {
    fn default() -> Self {
        // `$DEFAULT: DT_COLORSPACE_SRGB` and `$DEFAULT: DT_INTENT_PERCEPTUAL`, empty filename.
        Self { profile_type: ProfileType::Srgb as i32, filename: [0; ICC_LEN], intent: Intent::Perceptual as i32 }
    }
}

impl Params {
    pub const BYTES: usize = 520;
    /// The intent's offset in the s4 blob.
    pub const INTENT_OFFSET: usize = 4 + ICC_LEN;

    /// Build a blob from the three fields the migration produces.
    pub fn new(profile_type: i32, filename: &str, intent: i32) -> Self {
        let mut p = Self { profile_type, filename: [0; ICC_LEN], intent };
        p.set_filename(filename);
        p
    }

    pub fn filename_str(&self) -> String {
        let n = self.filename.iter().position(|b| *b == 0).unwrap_or(ICC_LEN);
        String::from_utf8_lossy(&self.filename[..n]).to_string()
    }

    /// `dt_strlcpy_to_fixed` (`common/utility.c`): copy, then force the last byte to zero.
    pub fn set_filename(&mut self, s: &str) {
        let bytes = s.as_bytes();
        let n = bytes.len().min(ICC_LEN - 1);
        self.filename = [0; ICC_LEN];
        self.filename[..n].copy_from_slice(&bytes[..n]);
        self.filename[ICC_LEN - 1] = 0;
    }

    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut b = [0u8; Self::BYTES];
        b[0..4].copy_from_slice(&self.profile_type.to_le_bytes());
        b[4..4 + ICC_LEN].copy_from_slice(&self.filename);
        b[Self::INTENT_OFFSET..Self::INTENT_OFFSET + 4].copy_from_slice(&self.intent.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let mut filename = [0u8; ICC_LEN];
        filename.copy_from_slice(&b[4..4 + ICC_LEN]);
        Some(Self {
            profile_type: i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            filename,
            intent: i32::from_le_bytes([
                b[Self::INTENT_OFFSET],
                b[Self::INTENT_OFFSET + 1],
                b[Self::INTENT_OFFSET + 2],
                b[Self::INTENT_OFFSET + 3],
            ]),
        })
    }
}

/// What a migration produced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Migration {
    /// `legacy_params` returned 0 with these params at this version.
    Migrated(Params, i32),
    /// `legacy_params` returned 1: a version it does not recognise.
    Rejected,
}

/// The v2/v3 layout (`COUT:161-170`), 316 bytes in the s4 build.
///
/// `char iccprofile[100]; char displayprofile[100]; intent; displayintent; char
/// softproof_enabled; char softproofprofile[100]; softproofintent` — offsets 0, 100, 200, 204,
/// 208, 209, 312.
#[derive(Clone, Copy, Debug)]
pub struct ParamsV3 {
    pub iccprofile: [u8; ICC_LEN_V4],
    pub displayprofile: [u8; ICC_LEN_V4],
    pub intent: i32,
    pub displayintent: i32,
    pub softproof_enabled: i8,
    pub softproofprofile: [u8; ICC_LEN_V4],
    pub softproofintent: i32,
}

impl ParamsV3 {
    pub const BYTES: usize = 316;

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let mut icc = [0u8; ICC_LEN_V4];
        icc.copy_from_slice(&b[0..ICC_LEN_V4]);
        let mut disp = [0u8; ICC_LEN_V4];
        disp.copy_from_slice(&b[100..200]);
        let mut proof = [0u8; ICC_LEN_V4];
        proof.copy_from_slice(&b[209..309]);
        Some(Self {
            iccprofile: icc,
            displayprofile: disp,
            intent: i32::from_le_bytes([b[200], b[201], b[202], b[203]]),
            displayintent: i32::from_le_bytes([b[204], b[205], b[206], b[207]]),
            softproof_enabled: b[208] as i8,
            softproofprofile: proof,
            softproofintent: i32::from_le_bytes([b[312], b[313], b[314], b[315]]),
        })
    }

    pub fn iccprofile_str(&self) -> String {
        let n = self.iccprofile.iter().position(|b| *b == 0).unwrap_or(ICC_LEN_V4);
        String::from_utf8_lossy(&self.iccprofile[..n]).to_string()
    }
}

/// The v4 layout (`COUT:206-208`): `enum type; char filename[100]; enum intent` — 108 bytes.
#[derive(Clone, Copy, Debug)]
pub struct ParamsV4 {
    pub profile_type: i32,
    pub filename: [u8; ICC_LEN_V4],
    pub intent: i32,
}

impl ParamsV4 {
    pub const BYTES: usize = 108;

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let mut filename = [0u8; ICC_LEN_V4];
        filename.copy_from_slice(&b[4..104]);
        Some(Self {
            profile_type: i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            filename,
            intent: i32::from_le_bytes([b[104], b[105], b[106], b[107]]),
        })
    }

    pub fn filename_str(&self) -> String {
        let n = self.filename.iter().position(|b| *b == 0).unwrap_or(ICC_LEN_V4);
        String::from_utf8_lossy(&self.filename[..n]).to_string()
    }
}

/// `legacy_params` (`COUT:136-227`).
///
/// v2 and v3 share a layout, and only the output name and intent survive: the display name, both
/// display intents, the softproof flag and the proof name are dropped. Five names map to built-ins
/// and everything else becomes `FILE` with the name copied and terminated.
///
/// v1 appears only in commented-out source and returns 1, as does every version this function does
/// not name.
pub fn legacy_params(old_version: i32, old: &[u8]) -> Migration {
    match old_version {
        2 | 3 => {
            let Some(v3) = ParamsV3::from_bytes(old) else {
                return Migration::Rejected;
            };
            let name = v3.iccprofile_str();
            let (profile_type, filename) = match name.as_str() {
                "sRGB" => (ProfileType::Srgb, String::new()),
                "linear_rec709_rgb" | "linear_rgb" => (ProfileType::LinRec709, String::new()),
                "linear_rec2020_rgb" => (ProfileType::LinRec2020, String::new()),
                "adobergb" => (ProfileType::AdobeRgb, String::new()),
                "X profile" => (ProfileType::Display, String::new()),
                other => (ProfileType::File, other.to_string()),
            };
            Migration::Migrated(Params::new(profile_type as i32, &filename, v3.intent), MODULE_VERSION)
        }
        4 => {
            let Some(v4) = ParamsV4::from_bytes(old) else {
                return Migration::Rejected;
            };
            Migration::Migrated(
                Params::new(v4.profile_type, &v4.filename_str(), v4.intent),
                MODULE_VERSION,
            )
        }
        // v1 is commented out in the source ("if(old_version == 1 && new_version == 2)" has no
        // body), and every other direct request falls through to `return 1`.
        _ => Migration::Rejected,
    }
}

/// The framework's history row decision for `colorout` (`develop/develop.c:2628-2670`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HistoryDecision {
    Keep(Params),
    Defaults,
    Drop,
    /// A version the module's `legacy_params` migrated.
    Migrated(Params),
}

/// `develop.c`'s decision for one history row, with the module's own migration in the middle.
pub fn history_row(version: i32, enabled: bool, blob: &[u8]) -> (HistoryDecision, bool) {
    if version == MODULE_VERSION {
        if blob.len() < Params::BYTES {
            return (HistoryDecision::Defaults, enabled);
        }
        return (HistoryDecision::Keep(Params::from_bytes(blob).unwrap()), enabled);
    }
    if version > MODULE_VERSION {
        return (HistoryDecision::Defaults, enabled);
    }
    match legacy_params(version, blob) {
        Migration::Migrated(p, _) => (HistoryDecision::Migrated(p), enabled),
        Migration::Rejected => (HistoryDecision::Drop, false),
    }
}

/// `dt_pipe_is_*` (`PIPEH:270-313`) and the type bits (`PIPE:41-57`).
pub mod pipe {
    pub const NONE: i32 = 0;
    pub const EXPORT: i32 = 1 << 0;
    pub const FULL: i32 = 1 << 1;
    pub const PREVIEW: i32 = 1 << 2;
    pub const THUMBNAIL: i32 = 1 << 3;
    pub const PREVIEW2: i32 = 1 << 4;
    pub const CANVAS: i32 = FULL | PREVIEW2;
    pub const IMAGE: i32 = 1 << 9;
    pub const IMAGE_FINAL: i32 = 1 << 10;

    pub fn is_export(t: i32) -> bool {
        t & EXPORT != 0
    }
    pub fn is_full(t: i32) -> bool {
        t & FULL != 0
    }
    pub fn is_thumb(t: i32) -> bool {
        t & THUMBNAIL != 0
    }
    pub fn is_preview2(t: i32) -> bool {
        t & PREVIEW2 != 0
    }
}

/// `dt_colorspaces_get_matrix_from_output_profile` (`CS:245-253`) →
/// `_colorspaces_get_matrix_from_profile(prof, …, input = 0)` (`CS:108-232`).
///
/// The output direction inverts the colorant matrix, reverses all three TRCs and samples each
/// reversed curve. Returns the failure codes the source's callers distinguish:
///
/// * 1 — not a matrix shaper, or a CLUT for any intent in this direction;
/// * 2 — a missing TRC or colorant tag;
/// * 3 — zero-sum colorants, or a singular matrix;
/// * 4 — `cmsReverseToneCurveEx` failed.
///
/// A built-in is never 1 or 2, so the port's failures are `3`, `4` and [`NotPorted`].
pub fn matrix_from_output_profile(t: ProfileType) -> Result<OutputMatrix, BuildError> {
    let colorants = builtin_colorants(t).ok_or(BuildError::Code(3))?;
    if colorants.sum() == 0.0 {
        return Err(BuildError::Code(3));
    }
    let padded = colorants.padded();
    let inverted = mat3sseinv_pad(&padded).ok_or(BuildError::Code(3))?;
    let curve = builtin_curve(t).ok_or(BuildError::Code(2))?;
    let mut lut: [Option<Vec<f32>>; 3] = [None, None, None];
    for slot in lut.iter_mut() {
        *slot = reversed_shaper(t, curve, LUT_SAMPLES).map_err(BuildError::NotPorted)?;
    }
    Ok(OutputMatrix { colorants, cmatrix: inverted, lut })
}

/// Why the builder refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// `_colorspaces_get_matrix_from_profile`'s non-zero return code.
    Code(i32),
    NotPorted(NotPorted),
}

impl core::fmt::Display for BuildError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            BuildError::Code(c) => write!(f, "matrix builder returned {c}"),
            BuildError::NotPorted(n) => write!(f, "{n}"),
        }
    }
}

impl std::error::Error for BuildError {}

/// What the builder produced: the f32 colorants, the padded inverse and the three shapers.
pub struct OutputMatrix {
    pub colorants: Colorants,
    /// The padded inverse, `dt_colormatrix_t` layout, as the source stores it.
    pub cmatrix: [f32; 16],
    /// `None` for a channel whose curve was linear (the source stores `-1.0f` in `lut[k][0]`).
    pub lut: [Option<Vec<f32>>; 3],
}

/// `dt_iop_estimate_exp` (`IMGOPM:98-128`) over the four probe points, then the stored triple.
///
/// The sample values come from `_lerp_u_lut`, whose clamp is `CLAMPS(v*(n-1), 0, n-1)` and whose
/// lower tap index is clamped to `n-2`.
///
/// # The shipped lowering, recovered in P4-45
///
/// Now that the bridge records the real `unbounded_coeffs` (see `P4-41-result.md`), the triple is
/// an oracle rather than a guess, and it is `0x3ee1ae78` for the sRGB curve — a *third* value, not
/// the two P4-41 could distinguish. Two lowerings produce it, both from `-ffast-math`'s
/// `-freciprocal-math`:
///
/// * each term is `logf(y/y0) * (1/logf(x/x0))`, not a division. The third term's logarithm ratio
///   is `bd3df019 / bdd7c745`, which divides to `0x3ee157bf` and multiplies to `0x3ee157be`; with
///   the division the sum is one ulp high and `g` comes out `0x3ee1ae79`;
/// * `g *= 1.0f / cnt` is the source's own form and is kept as written. For `cnt == 3` it gives
///   the same bits as a division on all twelve built-ins, so the capture cannot separate the two
///   here, and the source text wins.
///
/// The twelve built-in shapers' triples are asserted bit for bit by `tests/gate1.rs`, which is what
/// pins both facts.
pub fn estimate_unbounded(lut: &[f32]) -> [f32; 3] {
    let x = [0.7f32, 0.8, 0.9, 1.0];
    let mut y = [0.0f32; 4];
    for i in 0..4 {
        y[i] = lerp_u_lut(lut, x[i]);
    }
    let x0 = x[3];
    let y0 = y[3];
    let mut g = 0.0f32;
    let mut cnt = 0.0f32;
    for k in 0..3 {
        let yy = y[k] / y0;
        let xx = x[k] / x0;
        if yy > 0.0 && xx > 0.0 {
            // `-ffast-math` turns `logf(a) / logf(b)` into `logf(a) * (1 / logf(b))`.
            g += crt::log(y[k] / y0) * (1.0 / crt::log(x[k] / x0));
            cnt += 1.0;
        }
    }
    if cnt != 0.0 {
        g *= 1.0 / cnt;
    } else {
        g = 1.0;
    }
    [1.0 / x0, y0, g]
}

/// `_lerp_u_lut` (`COUT:285-294`): the fitting variant, which clamps both ends and the lower tap.
pub fn lerp_u_lut(lut: &[f32], v: f32) -> f32 {
    let hi = LUT_SAMPLES as f32 - 1.0;
    let ft = crt::min(crt::max(v * hi, 0.0), hi);
    let t_lim = LUT_SAMPLES as f32 - 2.0;
    let t = if ft < t_lim { ft } else { t_lim };
    let ti = t as i32 as usize;
    let f = ft - ti as f32;
    lut[ti] * (1.0 - f) + lut[ti + 1] * f
}

/// `_lerp_lut` (`COUT:296-309`): the application variant, called only when `v < 1`.
pub fn lerp_lut(lut: &[f32], v: f32) -> f32 {
    let z = crt::max(v, 0.0);
    let ft = z * (LUT_SAMPLES as f32 - 1.0);
    let t = ft as i32 as usize;
    let f = ft - t as f32;
    lut[t] * (1.0 - f) + lut[t + 1] * f
}

/// `dt_iop_eval_exp` (`IMGOPM:132-136`): `coeff[1] * powf(x * coeff[0], coeff[2])`.
///
/// The source calls `powf`. `-ffast-math` licenses GCC to expand that to the `exp2f(y*log2f(x))`
/// identity, whose result differs in the last bit on about 1 % of inputs, so which lowering the s4
/// build emits matters. The evidence this task could obtain is the corpus itself:
/// `tests/gate2.rs::the_exp_path_lowering_is_the_one_the_capture_used` scores every `v >= 1` lane of
/// the `thread-tiles-and-lane-three` captures against each candidate through the same UCRT the DLL
/// links, and only the plain `powf` reproduces them all. So the port calls `powf`.
#[inline]
pub fn eval_exp(coeff: &[f32; 3], x: f32) -> f32 {
    coeff[1] * crt::pow(x * coeff[0], coeff[2])
}

/// Which pass `process` took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    /// `d->type == DT_COLORSPACE_LAB`: `dt_iop_image_copy_by_size`.
    LabCopy,
    /// The matrix pass alone (the `is_linear || 1` arm).
    Matrix,
    /// The matrix pass followed by the tone-curve pass.
    MatrixAndCurves,
    /// `_transform_lcms`.
    Lcms,
    /// The format guard copied `min(channels, 4)` lanes.
    FormatGuard,
}

/// The committed piece (`COUT:44-56`).
#[derive(Clone, Debug)]
pub struct Piece {
    pub profile_type: i32,
    pub mode: i32,
    /// `d->cmatrix`, the padded inverse in the source's layout.
    pub cmatrix: [f32; 16],
    /// `d->lut[k][0]` sentinels and the tables themselves.
    pub lut: [Option<Vec<f32>>; 3],
    pub unbounded: [[f32; 3]; 3],
    /// `d->xform != NULL`.
    pub has_lcms_transform: bool,
    pub process_cl_ready: bool,
    icc: Option<lx_cms::Transform>,
}

impl Piece {
    /// GPU preview data from the same RGB proofing transform used by `process`.
    pub fn proof_preview_tables(&self) -> Result<lx_cms::PreviewTables, lx_cms::Error> {
        if (self.mode != ProfileMode::Softproof as i32 && self.mode != ProfileMode::Gamutcheck as i32)
            || self.profile_type == ProfileType::Xyz as i32 || self.profile_type == ProfileType::Lab as i32 {
            return Err(lx_cms::Error::UnsupportedPreview);
        }
        self.icc.as_ref().ok_or(lx_cms::Error::UnsupportedPreview)?.preview_tables()
    }

    /// The three per-channel sentinels as `d->lut[k][0]` would hold them, so a caller can compare
    /// them without allocating the tables.
    pub fn lut_sentinels(&self) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        for k in 0..3 {
            out[k] = if self.lut[k].is_some() { 0.0 } else { -1.0 };
        }
        out
    }

    /// `dt_is_valid_colormatrix(d->cmatrix[0][0])` (`DT:237-258`): `isfinite`.
    pub fn matrix_valid(&self) -> bool {
        self.cmatrix[0].is_finite()
    }

    /// Which arm `process` will take for a given `piece->colors`.
    pub fn branch(&self, channels: usize) -> Branch {
        if channels != 4 {
            return Branch::FormatGuard;
        }
        if self.profile_type == ProfileType::Lab as i32 {
            return Branch::LabCopy;
        }
        if self.matrix_valid() {
            // `_transform_cmatrix` returns `is_linear != 0`, which is the OR of the three negative
            // sentinels: the caller applies the curves only when that is false, i.e. when all
            // three LUTs are nonlinear.
            let all_nonlinear = self.lut.iter().all(|l| l.is_some());
            if all_nonlinear {
                Branch::MatrixAndCurves
            } else {
                Branch::Matrix
            }
        } else {
            Branch::Lcms
        }
    }
}

/// `dt_iop_have_required_input_format`'s copy arm (`imageop.c:3963-3988`,
/// `dt_iop_copy_image_roi`): the format guard's `min(channels, 4)`-lane copy.
///
/// With equal extents `dt_iop_copy_image_roi` takes its `dt_iop_image_copy_by_size` fast path, a
/// contiguous copy of `samples * min(channels, 4)` floats from the start of the input. That is why
/// the capture's lane-1 row copies the first four floats and leaves the rest of the destination
/// alone, and the lane-3 row the first twelve.
pub fn format_guard_copy(input: &[f32], channels: usize, samples: usize, output: &mut [f32]) -> usize {
    let keep = channels.min(4);
    let n = (samples * keep).min(input.len()).min(output.len());
    output[..n].copy_from_slice(&input[..n]);
    n
}

/// `dt_Lab_to_linearRGB` (`CIC:210-236`) with the transposed matrix rows.
///
/// `fy = (L+16)*(1/116)`, `fx = a*(1/500) + fy`, `fz = b*(-1/200) + fy`; each `f` is cubed above
/// `0.20689655172413796f` and taken through `(116f-16)/(24389/27)` otherwise; then
/// `XYZ = d50 * inv`, and `RGB[r] = m0[r]*X + m1[r]*Y + m2[r]*Z` where `m0..m2` are the rows of the
/// **transposed** padded matrix.
#[inline]
pub fn lab_to_linear_rgb(lab: [f32; 4], m0: &[f32; 4], m1: &[f32; 4], m2: &[f32; 4]) -> [f32; 4] {
    const D50: [f32; 4] = [0.9642, 1.0, 0.8249, 0.0];
    const EPSILON: f32 = 0.20689655172413796;
    const KAPPA: f32 = 24389.0 / 27.0;
    // `coeff` is `{ 1/500, 1/116, -1/200, 1 }` and `add` is `{ 0, 16, 0, 0 }`.
    let f = [lab[1], lab[0], lab[2], lab[3]];
    let add = [0.0f32, 16.0, 0.0, 0.0];
    let coeff = [1.0f32 / 500.0, 1.0 / 116.0, -1.0 / 200.0, 1.0];
    let mut scaled = [0.0f32; 4];
    for c in 0..4 {
        scaled[c] = (f[c] + add[c]) * coeff[c];
    }
    // `inv[c] = lab_f_inv(scaled[c] + scaled[1] * add_coeff[c])` with add_coeff = {1, 0, 1, 0}.
    //
    // `lab_f_inv`'s linear branch is `(116.0f * x - 16.0f) / kappa` in the source, and the dossier
    // records what the s4 worker actually emits for the linear Lab arm: "multiply, add a negative
    // offset, then reciprocal multiply" (`libcolorout.dll` `0x363a71410–0x363a71490`). So the
    // subtraction and the division are both rewritten, and the difference shows in the last bit of
    // a nonzero fraction of lanes.
    let inv_kappa = 1.0f32 / KAPPA;
    let add_coeff = [1.0f32, 0.0, 1.0, 0.0];
    let mut inv = [0.0f32; 4];
    for c in 0..4 {
        let x = scaled[c] + scaled[1] * add_coeff[c];
        inv[c] = if x > EPSILON { (x * x) * x } else { (116.0 * x + -16.0) * inv_kappa };
    }
    let mut xyz = [0.0f32; 4];
    for c in 0..4 {
        xyz[c] = D50[c] * inv[c];
    }
    // `RGB[r] = m0[r]*X + m1[r]*Y + m2[r]*Z`, left-associated as the source writes it.
    let mut rgb = [0.0f32; 4];
    for r in 0..4 {
        rgb[r] = m0[r] * xyz[0] + m1[r] * xyz[1] + m2[r] * xyz[2];
    }
    rgb
}

/// Why a call could not be served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A buffer is smaller than the ROI describes. The source would read out of bounds.
    BufferTooSmall,
    /// The piece has no committed CPU transform for the selected branch.
    NotPorted(NotPorted),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::BufferTooSmall => write!(f, "buffer smaller than the ROI"),
            Error::NotPorted(n) => write!(f, "{n}"),
        }
    }
}

impl std::error::Error for Error {}

/// The result of one `process` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub branch: Branch,
    /// `piece->colors`, as the format guard read it.
    pub channels: usize,
}

/// `process` (`COUT:521-546`) on a full LabA buffer.
///
/// `input` is `width * height * channels` floats and `output` is `width * height * 4`. The matrix
/// pass writes **zero** in lane 3 for finite input, which every matrix-path capture records
/// (`lane3.distinct == 0`); the Lab copy writes all four lanes.
pub fn process(piece: &Piece, input: &[f32], output: &mut [f32], channels: usize, samples: usize) -> Result<Outcome, Error> {
    let need_in = samples * channels;
    let need_out = samples * 4;
    if input.len() < need_in || output.len() < need_out {
        return Err(Error::BufferTooSmall);
    }
    let branch = piece.branch(channels);
    match branch {
        Branch::FormatGuard => {
            format_guard_copy(&input[..need_in], channels, samples, output);
        }
        Branch::LabCopy => {
            for i in 0..samples {
                output[i * 4..i * 4 + 4].copy_from_slice(&input[i * 4..i * 4 + 4]);
            }
        }
        Branch::Lcms => {
            let transform = piece.icc.as_ref().ok_or(Error::NotPorted(NotPorted::LcmsTransform))?;
            lx_par::par_bands_mut(&mut output[..need_out], 4, 1024, |i, band| {
                transform.apply_serial(&input[i * 4..i * 4 + band.len()], band).expect("whole pixel band");
                if piece.mode == ProfileMode::Gamutcheck as i32 {
                    for pixel in band.chunks_exact_mut(4) {
                        if pixel[..3].iter().any(|&v| v < 0.0) {
                            pixel.copy_from_slice(&[0.0, 1.0, 1.0, 0.0]);
                        }
                    }
                }
            });
        }
        Branch::Matrix | Branch::MatrixAndCurves => {
            let t = transpose_3xsse(&piece.cmatrix);
            let m = [[t[0], t[1], t[2], t[3]], [t[4], t[5], t[6], t[7]], [t[8], t[9], t[10], t[11]]];
            let curves = branch == Branch::MatrixAndCurves;
            // darktable writes this stage with non-temporal stores. They only pay off
            // when the picture does not fit the processor's caches.
            const STRIP: usize = 1024 * 4;
            let stream = need_out * 4 > 64 << 20;
            lx_par::par_bands_mut(&mut output[..need_out], 4, 1024, |i0, band| {
                let src = &input[i0 * 4..][..band.len()];
                if !stream {
                    return render(piece, &m, curves, src, band);
                }
                let mut strip = [0.0; STRIP];
                for (src, dst) in src.chunks(STRIP).zip(band.chunks_mut(STRIP)) {
                    let strip = &mut strip[..src.len()];
                    render(piece, &m, curves, src, strip);
                    lx_vmath::stream_copy(strip, dst);
                }
            });
        }
    }
    Ok(Outcome { branch, channels })
}

/// [`process`] on four-lane pixels without a second picture. Strips leave the
/// buffer through a small copy.
pub fn process_in_place(piece: &Piece, pixels: &mut [f32]) -> Result<Outcome, Error> {
    const STRIP: usize = 1024 * 4;
    let branch = piece.branch(4);
    let mut strips: Vec<&mut [f32]> = pixels.chunks_mut(STRIP).collect();
    let error = std::sync::OnceLock::new();
    lx_par::par_bands_mut(&mut strips, 1, 1, |_, batch| {
        let mut source = [0.0; STRIP];
        for strip in batch {
            let source = &mut source[..strip.len()];
            source.copy_from_slice(strip);
            if let Err(e) = process(piece, source, strip, 4, source.len() / 4) {
                let _ = error.set(e);
                return;
            }
        }
    });
    match error.into_inner() {
        Some(error) => Err(error),
        None => Ok(Outcome { branch, channels: 4 }),
    }
}

fn render(piece: &Piece, m: &[[f32; 4]; 3], curves: bool, src: &[f32], dst: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: `available` includes the check for AVX2 and FMA.
    let done = if lx_vmath::available() { unsafe { wide::render(piece, m, curves, src, dst) } } else { 0 };
    #[cfg(not(target_arch = "x86_64"))]
    let done = 0;
    scalar(piece, m, curves, &src[done..], &mut dst[done..]);
}

fn scalar(piece: &Piece, m: &[[f32; 4]; 3], curves: bool, src: &[f32], dst: &mut [f32]) {
    for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let mut rgb = lab_to_linear_rgb([src[0], src[1], src[2], src[3]], &m[0], &m[1], &m[2]);
        // `_process_fastpath_apply_tonecurves` runs only when all three channels
        // have a curve. The matrix-only pass leaves the lanes as they are.
        if curves {
            for c in 0..3 {
                // `_transform_cmatrix_tonecurve`'s per-channel sentinel test.
                if let Some(lut) = piece.lut[c].as_ref() {
                    rgb[c] = if rgb[c] < 1.0 { lerp_lut(lut, rgb[c]) } else { eval_exp(&piece.unbounded[c], rgb[c]) };
                }
            }
        }
        // `copy_pixel_nontemporal(out + 4*k, rgb)` writes four lanes; the fourth is the
        // zero the `d50[3] == 0` chain leaves in `RGB[3]`.
        dst.copy_from_slice(&rgb);
    }
}

/// Lab to linear RGB over the shared pool, with the transposed matrix of
/// [`lab_to_linear_rgb`]. The fourth lane is copied.
pub fn lab_to_linear(m: &[[f32; 4]; 3], input: &[f32], output: &mut [f32]) {
    let n = input.len().min(output.len()) / 4 * 4;
    lx_par::par_bands_mut(&mut output[..n], 4, 1024, |i0, band| {
        let src = &input[i0 * 4..][..band.len()];
        #[cfg(target_arch = "x86_64")]
        // SAFETY: `available` includes the check for AVX2 and FMA.
        let done = if lx_vmath::available() { unsafe { wide::working(m, src, band) } } else { 0 };
        #[cfg(not(target_arch = "x86_64"))]
        let done = 0;
        linear_scalar(m, &src[done..], &mut band[done..]);
    });
}

fn linear_scalar(m: &[[f32; 4]; 3], src: &[f32], dst: &mut [f32]) {
    for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let rgb = lab_to_linear_rgb([src[0], src[1], src[2], src[3]], &m[0], &m[1], &m[2]);
        dst.copy_from_slice(&[rgb[0], rgb[1], rgb[2], src[3]]);
    }
}

/// The profile-resolution outcomes `commit_params` can reach (`COUT:548-763`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// The matrix path, with `profile`'s colourants. `substituted` records `COUT:646-657`: the
    /// requested type was not found and the built-in sRGB replaced it *before* the matrix attempt,
    /// so the matrix arm is still the one that runs.
    Matrix { profile: ProfileType, substituted: bool },
    /// Output is Lab: `process` is a four-lane copy and no transform is built.
    LabIdentity,
    /// `force_lcms2`, a proofing mode, or a profile the matrix builder rejects: the source builds
    /// `cmsCreateProofingTransform` and the CPU takes `_transform_lcms`. The ICC commit builds the transform.
    Lcms { profile: ProfileType, substituted: bool },
}

/// `commit_params`'s resolution order (`COUT:548-763`), minus the parts that need a live profile
/// registry.
///
/// `found` is whether `dt_colorspaces_get_profile` matched the requested type; `force_lcms2` is
/// the `plugins/lighttable/export/force_lcms2` preference, whose installed default is false
/// (`data/darktableconfig.xml.in:2545-2552`).
pub fn resolve(req: ProfileType, found: bool, force_lcms2: bool) -> Resolution {
    // `if(out_profile) {...} else { output = sRGB; "missing output profile has been replaced by
    // sRGB" }` — the substitution happens before anything else, so the requested type only survives
    // as a log line.
    let effective = if found { req } else { ProfileType::Srgb };
    let substituted = !found && req != ProfileType::Srgb;
    if effective == ProfileType::Lab {
        return Resolution::LabIdentity;
    }
    // `d->mode != DT_PROFILE_NORMAL || force_lcms2 || dt_colorspaces_get_matrix_from_output_profile(...)`:
    // any of the three sends it to the lcms arm. This registry helper handles normal mode;
    // the resolved-profile ICC commit handles proofing modes.
    let matrix_ok = !force_lcms2 && builtin_colorants(effective).is_some();
    if matrix_ok {
        Resolution::Matrix { profile: effective, substituted }
    } else {
        Resolution::Lcms { profile: effective, substituted }
    }
}

/// Commit a built-in output profile the way `commit_params` + `dt_ioppr_set_pipe_output_profile_info`
/// leave the piece.
///
/// `found` is the registry lookup's answer, and it is not the same for all twelve built-ins: XYZ and
/// Lab are registered for output only under `allow_lab_output` (`CS:1563-1573`), whose installed
/// default is false (`darktableconfig.xml.in`). With the default, an XYZ request finds nothing and
/// takes `COUT:648-656`'s sRGB substitution.
pub fn commit(t: ProfileType, intent: Intent) -> Result<Piece, BuildError> {
    commit_requested(t, output_registered(t), intent)
}

/// Whether `dt_colorspaces_get_profile(t, "", OUT|DISPLAY|DISPLAY2)` can match, with
/// `allow_lab_output = false`.
///
/// The output-capable registrations are `CS:1478-1585`; XYZ and Lab sit there too but with
/// `dt_conf_get_bool("allow_lab_output") ? ++out_pos : -1`, and the default is false.
pub fn output_registered(t: ProfileType) -> bool {
    !matches!(t, ProfileType::Xyz | ProfileType::Lab | ProfileType::File)
}

/// The same, with `commit_params`'s registry lookup spelled out.
///
/// `dt_colorspaces_get_profile(out_type, out_filename, OUT|DISPLAY|DISPLAY2)` (`COUT:637-657`) can
/// miss, and `COUT:648-656` then substitutes the built-in sRGB profile *for the matrix and the
/// curves* while `d->type` keeps the requested type — it is assigned at `COUT:621`, before the
/// lookup. So a requested profile that is registered for input only (XYZ and Lab are, under
/// `allow_lab_output = false`, `CS:1563-1573`) still reaches the matrix path, with sRGB's inverse
/// and shapers, and reports `piece.type == 5` or `6`. P4-45's re-capture is where that became
/// visible: the XYZ rows carry sRGB's `0x4048974e` inverse and a zero `lut[0][0]`, and their pixel
/// buffers are byte-identical to the sRGB rows'.
///
/// Lab is the exception the source special-cases at `COUT:621-627`: it returns before the lookup, so
/// it is a four-lane copy and has no matrix at all.
pub fn commit_requested(requested: ProfileType, found: bool, intent: Intent) -> Result<Piece, BuildError> {
    // `COUT:621-627`: the Lab test is on `out_type`, i.e. the *requested* type, and it runs before
    // the registry lookup, so a Lab request is a copy whether or not the profile was found.
    if requested == ProfileType::Lab {
        return Ok(commit_lab());
    }
    let effective = if found { requested } else { ProfileType::Srgb };
    let mut piece = commit_matrix(effective, intent)?;
    if !found {
        // The substitution keeps `d->type` as the requested profile while the matrix, the shapers
        // and the fit all come from sRGB.
        piece.profile_type = requested as i32;
    }
    Ok(piece)
}

fn commit_matrix(t: ProfileType, intent: Intent) -> Result<Piece, BuildError> {
    let _ = intent;
    let built = matrix_from_output_profile(t)?;
    let mut unbounded = [[-1.0f32; 3]; 3];
    for k in 0..3 {
        if built.lut[k].is_some() {
            unbounded[k] = estimate_unbounded(built.lut[k].as_ref().unwrap());
        }
    }
    Ok(Piece {
        profile_type: t as i32,
        mode: ProfileMode::Normal as i32,
        cmatrix: built.cmatrix,
        lut: built.lut,
        unbounded,
        has_lcms_transform: false,
        process_cl_ready: true,
        icc: None,
    })
}

/// Commit the Lab identity, whose piece carries nothing but the invalid matrix sentinel.
pub fn commit_lab() -> Piece {
    let mut cmatrix = [0.0f32; 16];
    cmatrix[0] = INVALID_MATRIX;
    Piece {
        profile_type: ProfileType::Lab as i32,
        mode: ProfileMode::Normal as i32,
        cmatrix,
        lut: [None, None, None],
        unbounded: [[0.0; 3]; 3],
        has_lcms_transform: false,
        process_cl_ready: true,
        icc: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_are_520_bytes_with_the_intent_at_516() {
        let mut p = Params { profile_type: 1, filename: [0; ICC_LEN], intent: 3 };
        p.set_filename("x.icc");
        let b = p.to_bytes();
        assert_eq!(b.len(), 520);
        assert_eq!(u32::from_le_bytes([b[516], b[517], b[518], b[519]]), 3);
        assert_eq!(Params::from_bytes(&b), Some(p));
        assert_eq!(p.filename_str(), "x.icc");
        assert_eq!(Params::from_bytes(&b[..519]), None);
    }

    #[test]
    fn a_filename_is_terminated_at_511_bytes() {
        let long = "a".repeat(600);
        let mut p = Params::default();
        p.set_filename(&long);
        assert_eq!(p.filename[511], 0);
        assert_eq!(p.filename_str().len(), 511);
    }

    #[test]
    fn the_v2_v3_migration_maps_five_names_and_forwards_the_intent() {
        let mut blob = [0u8; ParamsV3::BYTES];
        let name = b"sRGB";
        blob[..name.len()].copy_from_slice(name);
        blob[200..204].copy_from_slice(&2i32.to_le_bytes());
        blob[204..208].copy_from_slice(&3i32.to_le_bytes());
        blob[208] = 1;
        match legacy_params(3, &blob) {
            Migration::Migrated(p, v) => {
                assert_eq!(v, MODULE_VERSION);
                assert_eq!(p.profile_type, ProfileType::Srgb as i32);
                assert_eq!(p.filename_str(), "");
                assert_eq!(p.intent, 2, "only the output intent survives");
            }
            other => panic!("{other:?}"),
        }
        for (name, want) in [
            ("linear_rec709_rgb", ProfileType::LinRec709),
            ("linear_rgb", ProfileType::LinRec709),
            ("linear_rec2020_rgb", ProfileType::LinRec2020),
            ("adobergb", ProfileType::AdobeRgb),
            ("X profile", ProfileType::Display),
        ] {
            let mut blob = [0u8; ParamsV3::BYTES];
            blob[..name.len()].copy_from_slice(name.as_bytes());
            match legacy_params(2, &blob) {
                Migration::Migrated(p, _) => assert_eq!(p.profile_type, want as i32, "{name}"),
                other => panic!("{name}: {other:?}"),
            }
        }
        // Anything else becomes FILE with the name copied.
        let mut blob = [0u8; ParamsV3::BYTES];
        blob[..8].copy_from_slice(b"file.icc");
        match legacy_params(2, &blob) {
            Migration::Migrated(p, _) => {
                assert_eq!(p.profile_type, ProfileType::File as i32);
                assert_eq!(p.filename_str(), "file.icc");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_v4_migration_widens_and_the_v1_request_is_rejected() {
        let mut blob = [0u8; ParamsV4::BYTES];
        blob[0..4].copy_from_slice(&19i32.to_le_bytes());
        blob[4..11].copy_from_slice(b"disp.ic");
        blob[104..108].copy_from_slice(&1i32.to_le_bytes());
        match legacy_params(4, &blob) {
            Migration::Migrated(p, v) => {
                assert_eq!(v, MODULE_VERSION);
                assert_eq!(p.profile_type, 19);
                assert_eq!(p.filename_str(), "disp.ic");
                assert_eq!(p.intent, 1);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(legacy_params(1, &blob), Migration::Rejected);
        assert_eq!(legacy_params(0, &blob), Migration::Rejected);
        assert_eq!(legacy_params(6, &blob), Migration::Rejected);
    }

    #[test]
    fn the_history_row_keeps_migrates_or_drops() {
        let mut b = Params::default().to_bytes();
        b[516..520].copy_from_slice(&2i32.to_le_bytes());
        assert_eq!(history_row(5, true, &b).0, HistoryDecision::Keep(Params::from_bytes(&b).unwrap()));
        assert_eq!(history_row(6, true, &b).0, HistoryDecision::Defaults);
        assert_eq!(history_row(1, true, &b), (HistoryDecision::Drop, false));
        let mut v3 = [0u8; ParamsV3::BYTES];
        v3[..4].copy_from_slice(b"sRGB");
        assert!(matches!(history_row(3, false, &v3).0, HistoryDecision::Migrated(_)));
    }

    #[test]
    fn a_mixed_profile_runs_only_the_matrix_pass_on_the_cpu() {
        let mut p = commit_lab();
        p.profile_type = ProfileType::Srgb as i32;
        p.cmatrix = [0.0; 16];
        p.cmatrix[0] = 1.0;
        // One channel nonlinear: still the matrix-only arm (`is_linear || 1`).
        p.lut = [Some(vec![0.0; LUT_SAMPLES]), None, None];
        assert_eq!(p.branch(4), Branch::Matrix);
        // All three nonlinear: the second pass runs.
        p.lut = [
            Some(vec![0.0; LUT_SAMPLES]),
            Some(vec![0.0; LUT_SAMPLES]),
            Some(vec![0.0; LUT_SAMPLES]),
        ];
        assert_eq!(p.branch(4), Branch::MatrixAndCurves);
        // Every channel linear: the matrix alone.
        p.lut = [None, None, None];
        assert_eq!(p.branch(4), Branch::Matrix);
    }

    #[test]
    fn lab_is_a_copy_and_a_bad_lane_count_is_the_format_guard() {
        let lab = commit_lab();
        assert_eq!(lab.branch(4), Branch::LabCopy);
        assert_eq!(lab.branch(1), Branch::FormatGuard);
        assert!(!lab.matrix_valid());
        let mut out = [0.0f32; 12];
        let input = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let n = format_guard_copy(&input, 1, 8, &mut out);
        assert_eq!(n, 8, "min(1,4) lanes of 8 samples");
        assert_eq!(out[..8], input);
    }

    #[test]
    fn the_matrix_pass_writes_zero_in_lane_three() {
        let piece = commit(ProfileType::LinRec2020, Intent::Perceptual).unwrap();
        let input = [50.0f32, 10.0, -5.0, 0.75];
        let mut out = [1.0f32; 4];
        let o = process(&piece, &input, &mut out, 4, 1).unwrap();
        assert_eq!(o.branch, Branch::Matrix);
        assert_eq!(out[3].to_bits(), 0, "lane 3 is the d50[3]=0 chain's zero");
    }

    #[test]
    fn a_missing_profile_falls_back_to_the_built_in_srgb() {
        // A missing profile is replaced by sRGB *before* the matrix attempt, so the matrix arm still
        // runs — on sRGB's colourants — and the substitution is recorded.
        assert_eq!(
            resolve(ProfileType::File, false, false),
            Resolution::Matrix { profile: ProfileType::Srgb, substituted: true }
        );
        assert_eq!(
            resolve(ProfileType::Srgb, true, false),
            Resolution::Matrix { profile: ProfileType::Srgb, substituted: false }
        );
        assert_eq!(resolve(ProfileType::Lab, true, false), Resolution::LabIdentity);
        // force_lcms2 sends every matrix profile to the lcms arm, which the port declines.
        assert_eq!(
            resolve(ProfileType::Srgb, true, true),
            Resolution::Lcms { profile: ProfileType::Srgb, substituted: false }
        );
    }
}



/// Commit the ICC branch after resolving the output profile and the pipe's effective mode.
/// In a full pipe, proofing uses a serialized temporary proof profile and the relative intent.
pub fn commit_icc(profile_type: ProfileType, profile: &lx_cms::Profile, intent: Intent,
    mode: ProfileMode, proof: Option<&lx_cms::Profile>) -> Result<Piece, lx_cms::Error> {
    use lx_cms::{Flags, Format, Profile, Transform};
    if profile_type == ProfileType::Lab { return Ok(commit_lab()); }
    let cms_intent = match intent {
        Intent::Perceptual => lx_cms::Intent::Perceptual,
        Intent::RelativeColorimetric => lx_cms::Intent::RelativeColorimetric,
        Intent::Saturation => lx_cms::Intent::Saturation,
        Intent::AbsoluteColorimetric => lx_cms::Intent::AbsoluteColorimetric,
    };
    let proof = if mode == ProfileMode::Normal { None } else {
        proof.and_then(|p| p.temporary().ok())
    };
    let mut flags = Flags::NONE;
    if proof.is_some() {
        flags = Flags::SOFT_PROOFING | Flags::NO_CACHE | Flags::BLACK_POINT_COMPENSATION;
        if mode == ProfileMode::Gamutcheck { flags = flags | Flags::GAMUT_CHECK; }
    }
    let format = if profile_type == ProfileType::Xyz { Format::XyzA } else { Format::Rgba };
    let build = |profile: &Profile| Transform::proofing(&Profile::lab(), Format::LabA, profile, format,
        cms_intent, flags, proof.as_ref(), lx_cms::Intent::RelativeColorimetric, None);
    let transform = match build(profile) {
        Ok(transform) => transform,
        Err(_) if mode == ProfileMode::Normal => {
            // COUT:712-733: normal-mode retry uses the sRGB matrix path.
            let mut piece = commit_matrix(ProfileType::Srgb, intent).map_err(|_| lx_cms::Error::Transform)?;
            piece.profile_type = profile_type as i32;
            return Ok(piece);
        }
        Err(_) => build(&Profile::darktable_srgb_output())?,
    };
    let mut piece = commit_lab();
    piece.profile_type = profile_type as i32;
    piece.mode = mode as i32;
    piece.has_lcms_transform = true;
    piece.process_cl_ready = false;
    piece.unbounded = [[-1.0, 0.0, 0.0]; 3];
    piece.icc = Some(transform);
    Ok(piece)
}

/// Build the existing Lab-to-display soft proof with explicitly selected print settings.
pub fn commit_print_proof(
    display: &lx_cms::Profile,
    printer: &lx_cms::Profile,
    intent: lx_cms::Intent,
    black_point_compensation: bool,
) -> Result<Piece, lx_cms::Error> {
    use lx_cms::{Flags, Format, Profile, Transform};
    let reference = printer.temporary()?;
    let mut flags = Flags::SOFT_PROOFING | Flags::NO_CACHE;
    if black_point_compensation {
        flags = flags | Flags::BLACK_POINT_COMPENSATION;
    }
    let transform = Transform::proofing(
        &Profile::lab(), Format::LabA, display, Format::Rgba,
        intent, flags, Some(&reference), lx_cms::Intent::RelativeColorimetric, None,
    )?;
    let mut piece = commit_lab();
    piece.profile_type = ProfileType::Srgb as i32;
    piece.mode = ProfileMode::Softproof as i32;
    piece.has_lcms_transform = true;
    piece.process_cl_ready = false;
    piece.unbounded = [[-1.0, 0.0, 0.0]; 3];
    piece.icc = Some(transform);
    Ok(piece)
}

/// Every lane of the eight-pixel path must return the scalar path's bits.
#[test]
fn eight_pixels_match_one_by_one() {
    for (case, kind) in [ProfileType::Srgb, ProfileType::LinRec2020, ProfileType::AdobeRgb, ProfileType::DisplayP3,
        ProfileType::ProphotoRgb].into_iter().enumerate() {
        let piece = commit(kind, Intent::RelativeColorimetric).unwrap();
        let t = transpose_3xsse(&piece.cmatrix);
        let m: [[f32; 4]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| t[r * 4 + c]));
        let mut input = lx_vmath::testing::Random::new(case as u64).pixels(1 << 16);
        for (i, px) in input.chunks_exact_mut(4).enumerate() {
            // Ordinary colours in Lab's own range, beside the raw special values.
            if i % 16 > 1 { px[0] *= 110.0; px[1] = px[1] * 200.0 - 100.0; px[2] = px[2] * 200.0 - 100.0; }
        }
        let (mut fast, mut reference) = (vec![1.0; input.len()], vec![2.0; input.len()]);
        for curves in [false, true] {
            render(&piece, &m, curves, &input, &mut fast);
            scalar(&piece, &m, curves, &input, &mut reference);
            lx_vmath::testing::assert_same(&input, &fast, &reference, &format!("{kind:?}, curves {curves}"));
        }
        process(&piece, &input, &mut reference, 4, input.len() / 4).unwrap();
        fast.copy_from_slice(&input);
        process_in_place(&piece, &mut fast).unwrap();
        lx_vmath::testing::assert_same(&input, &fast, &reference, "in place");
        lab_to_linear(&m, &input, &mut fast);
        linear_scalar(&m, &input, &mut reference);
        lx_vmath::testing::assert_same(&input, &fast, &reference, "working RGB");
    }
}
