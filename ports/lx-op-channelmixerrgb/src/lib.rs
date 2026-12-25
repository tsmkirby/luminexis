//! CPU port of darktable 5.6.2 `iop/channelmixerrgb.c` — the "color calibration" module.
//!
//! The C source is the specification, and this port keeps its f32 precision and operation
//! order rather than tidying anything up. Where the compiler that built the shipped plugin
//! re-associated an expression (`-O3 -ffast-math -fno-finite-math-only` plus the module's own
//! `#pragma GCC optimize` at channelmixerrgb.c:24-35), the re-associated form is written out
//! explicitly and the original is named in a comment, because a plain transcription of the
//! source text does not reproduce the captured bits.
//!
//! # Scope
//!
//! * `commit_params` (channelmixerrgb.c:3047-3165), including the white-balance resolve
//!   through `common/illuminants.h` and the `CAMERA` locus classifier.
//! * `legacy_params` (channelmixerrgb.c:261-385) for history versions 1 and 2.
//! * `process` (channelmixerrgb.c:2114-2292) and `_loop_switch` (channelmixerrgb.c:648-983).
//!
//! Not ported, and reported as [`Error::NotPorted`] instead of approximated:
//!
//! * `DT_ADAPTATION_FULL_BRADFORD`. The shipped plugin compiles `downscale_vector`'s divides
//!   into one `rcpps` reciprocal plus a Newton step on the packed divisor
//!   (`libchannelmixerrgb.dll` VMA `0x2860269e8`-`0x286026a66`), which no expression in the
//!   source text describes. The capture's residual against a faithful transcription is a few
//!   ULP, but the gate is tolerance 0, so the arm refuses rather than answer something that
//!   is not darktable. See `docs/tasks/P4-29-result.md`.
//! * the OpenCL path (`process_cl`), the colour-checker profiling and ΔE validation paths, the
//!   AI white-balance detectors (`AI_ACTIVATED` is off in s4) and all of the GUI.
//!
//! Per-pixel work runs on `lx-par` bands of whole pixels, and every lane is a pure function of
//! its own input pixel plus the committed piece, so a band boundary cannot change a result.

use lx_par::par_bands_mut;

#[cfg(target_arch = "x86_64")]
mod wide;

mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn powf(x: f32, y: f32) -> f32;
        fn sqrtf(x: f32) -> f32;
        fn fmaxf(x: f32, y: f32) -> f32;
        fn fminf(x: f32, y: f32) -> f32;
        fn expf(x: f32) -> f32;
    }
    #[inline]
    pub fn pow(x: f32, y: f32) -> f32 {
        unsafe { powf(x, y) }
    }
    #[inline]
    pub fn sqrt(x: f32) -> f32 {
        unsafe { sqrtf(x) }
    }
    #[inline]
    pub fn max(x: f32, y: f32) -> f32 {
        // Strict order needs no call. Ties (whose zero sign the UCRT decides)
        // and NaN go to the runtime.
        #[cfg(all(windows, target_arch = "x86_64"))]
        if x > y { return x; } else if y > x { return y; }
        unsafe { fmaxf(x, y) }
    }
    #[inline]
    pub fn min(x: f32, y: f32) -> f32 {
        // Strict order needs no call. Ties (whose zero sign the UCRT decides)
        // and NaN go to the runtime.
        #[cfg(all(windows, target_arch = "x86_64"))]
        if x < y { return x; } else if y < x { return y; }
        unsafe { fminf(x, y) }
    }
    #[inline]
    pub fn exp(x: f32) -> f32 {
        unsafe { expf(x) }
    }
}
/// Workers for this call, as `lx-par` reports them (`LX_THREADS` is honoured per call).
pub use lx_par::threads as kernel_threads;

/// `common/math.h:30`: `norm can't be < to 2^(-16)`.
pub const NORM_MIN: f32 = 1.52587890625e-05;
/// `channelmixerrgb.c:72`.
pub const INVERSE_SQRT_3: f32 = 0.5773502691896258;
/// `channelmixerrgb.c:76-84` introspection bounds.
pub const COLOR_MIN: f32 = -2.0;
pub const COLOR_MAX: f32 = 2.0;
pub const TEMP_MIN: f32 = 1667.0;
pub const TEMP_MAX: f32 = 25000.0;
pub const GAMUT_MAX: f32 = 12.0;

/// `common/colorspaces.h:35`, `static const cmsCIExyY D50xyY = {0.34567, 0.35850, 1.0}`.
pub const D50_XY: [f32; 2] = [0.34567, 0.35850];
/// `common/colorspaces_inline_conversions.h:145`.
pub const D50_XYZ: [f32; 3] = [0.9642, 1.0, 0.8249];
/// `channelmixerrgb.c:668`, the D50 chromaticity in CIE L\*u\*v\* u'v'.
const D50_UV: [f32; 2] = [0.20915914598542354, 0.488075320769787];

/// `channelmixerrgb.c:86-90`: the saturation algorithm stored in params.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Version {
    V1 = 0,
    V2 = 1,
    V3 = 2,
}

impl Version {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Version::V1),
            1 => Some(Version::V2),
            2 => Some(Version::V3),
            _ => None,
        }
    }
}

/// `common/chromatic_adaptation.h:25-34`. The numeric values are not the UI order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Adaptation {
    LinearBradford = 0,
    Cat16 = 1,
    FullBradford = 2,
    Xyz = 3,
    Rgb = 4,
    /// The sentinel; `process` leaves the buffer untouched for it.
    Last = 5,
}

impl Adaptation {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Adaptation::LinearBradford),
            1 => Some(Adaptation::Cat16),
            2 => Some(Adaptation::FullBradford),
            3 => Some(Adaptation::Xyz),
            4 => Some(Adaptation::Rgb),
            5 => Some(Adaptation::Last),
            _ => None,
        }
    }
}

/// `common/illuminants.h:25-41`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Illuminant {
    Pipe = 0,
    A = 1,
    D = 2,
    E = 3,
    F = 4,
    Led = 5,
    Bb = 6,
    Custom = 7,
    /// 8 and 9 are the AI detectors, which are compiled out of s4.
    DetectSurfaces = 8,
    DetectEdges = 9,
    Camera = 10,
}

impl Illuminant {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Illuminant::Pipe),
            1 => Some(Illuminant::A),
            2 => Some(Illuminant::D),
            3 => Some(Illuminant::E),
            4 => Some(Illuminant::F),
            5 => Some(Illuminant::Led),
            6 => Some(Illuminant::Bb),
            7 => Some(Illuminant::Custom),
            8 => Some(Illuminant::DetectSurfaces),
            9 => Some(Illuminant::DetectEdges),
            10 => Some(Illuminant::Camera),
            _ => None,
        }
    }
}

/// `illuminants.h:86-98`.
pub const FLUORESCENT: [[f32; 2]; 12] = [
    [0.31310, 0.33727],
    [0.37208, 0.37529],
    [0.40910, 0.39430],
    [0.44018, 0.40329],
    [0.31379, 0.34531],
    [0.37790, 0.38835],
    [0.31292, 0.32933],
    [0.34588, 0.35875],
    [0.37417, 0.37281],
    [0.34609, 0.35986],
    [0.38052, 0.37713],
    [0.43695, 0.40441],
];

/// `illuminants.h:108-117`.
pub const LED: [[f32; 2]; 9] = [
    [0.4560, 0.4078],
    [0.4357, 0.4012],
    [0.3756, 0.3723],
    [0.3422, 0.3502],
    [0.3118, 0.3236],
    [0.4474, 0.4066],
    [0.4557, 0.4211],
    [0.4560, 0.4548],
    [0.3781, 0.3775],
];

// ---------------------------------------------------------------------------------------
// Parameters and history
// ---------------------------------------------------------------------------------------

/// `dt_iop_channelmixer_rgb_params_t` (channelmixerrgb.c:91-115), history version 3.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub red: [f32; 4],
    pub green: [f32; 4],
    pub blue: [f32; 4],
    pub saturation: [f32; 4],
    pub lightness: [f32; 4],
    pub grey: [f32; 4],
    pub normalize_r: bool,
    pub normalize_g: bool,
    pub normalize_b: bool,
    pub normalize_sat: bool,
    pub normalize_light: bool,
    pub normalize_grey: bool,
    pub illuminant: Illuminant,
    pub illum_fluo: i32,
    pub illum_led: i32,
    pub adaptation: Adaptation,
    pub x: f32,
    pub y: f32,
    pub temperature: f32,
    pub gamut: f32,
    pub clip: bool,
    pub version: Version,
}

impl Default for Params {
    /// `introspection_linear` defaults, then `init`'s identity mixer (`channelmixerrgb.c:72-115`;
    /// DLL `0x2860396a0` and `0x28602f8d0`): every array element and flag starts at zero, and
    /// `init` then writes 1 to the red/green/blue diagonals.
    fn default() -> Self {
        Self {
            red: [1.0, 0.0, 0.0, 0.0],
            green: [0.0, 1.0, 0.0, 0.0],
            blue: [0.0, 0.0, 1.0, 0.0],
            saturation: [0.0; 4],
            lightness: [0.0; 4],
            grey: [0.0; 4],
            normalize_r: false,
            normalize_g: false,
            normalize_b: false,
            normalize_sat: false,
            normalize_light: false,
            normalize_grey: false,
            illuminant: Illuminant::D,
            illum_fluo: 2,
            illum_led: 4,
            adaptation: Adaptation::Cat16,
            x: 0.333,
            y: 0.333,
            temperature: 5003.0,
            gamut: 1.0,
            clip: true,
            version: Version::V3,
        }
    }
}

/// The serialised size of the current layout: 160 bytes, four-byte aligned.
pub const PARAMS_BYTES: usize = 160;
/// The v1/v2 layout is the same 156-byte prefix without `version` (channelmixerrgb.c:296-364).
pub const PARAMS_LEGACY_BYTES: usize = 156;
/// The current history version (`DT_MODULE_INTROSPECTION(3, …)`, channelmixerrgb.c:70).
pub const HISTORY_VERSION: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// `legacy_params` returned 1: no migration exists for that version.
    UnsupportedHistoryVersion(i32),
    ShortParams { need: usize, got: usize },
    NotPorted(&'static str),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::UnsupportedHistoryVersion(v) => write!(f, "history version {v} is not supported"),
            Error::ShortParams { need, got } => write!(f, "need {need} bytes, got {got}"),
            Error::NotPorted(what) => write!(f, "not ported: {what}"),
        }
    }
}

impl std::error::Error for Error {}

fn read_f32(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn write_f32(b: &mut [u8], off: usize, v: f32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn read_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn write_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn read_array(b: &[u8], off: usize) -> [f32; 4] {
    [read_f32(b, off), read_f32(b, off + 4), read_f32(b, off + 8), read_f32(b, off + 12)]
}

fn write_array(b: &mut [u8], off: usize, v: &[f32; 4]) {
    for (i, x) in v.iter().enumerate() {
        write_f32(b, off + i * 4, *x);
    }
}

impl Params {
    /// Unpack a history-version-3 blob. The offsets are the deployed ABI: arrays at
    /// 0/16/32/48/64/80, the six flags at 96/100/104/108/112/116, the four enums at
    /// 120/124/128/132, the five floats at 136/140/144/148/152 and `version` at 156.
    pub fn from_bytes(b: &[u8]) -> Result<Self, Error> {
        if b.len() < PARAMS_BYTES {
            return Err(Error::ShortParams { need: PARAMS_BYTES, got: b.len() });
        }
        let d = Params::default();
        Ok(Self {
            red: read_array(b, 0),
            green: read_array(b, 16),
            blue: read_array(b, 32),
            saturation: read_array(b, 48),
            lightness: read_array(b, 64),
            grey: read_array(b, 80),
            normalize_r: read_i32(b, 96) != 0,
            normalize_g: read_i32(b, 100) != 0,
            normalize_b: read_i32(b, 104) != 0,
            normalize_sat: read_i32(b, 108) != 0,
            normalize_light: read_i32(b, 112) != 0,
            normalize_grey: read_i32(b, 116) != 0,
            illuminant: Illuminant::from_i32(read_i32(b, 120)).unwrap_or(d.illuminant),
            illum_fluo: read_i32(b, 124),
            illum_led: read_i32(b, 128),
            adaptation: Adaptation::from_i32(read_i32(b, 132)).unwrap_or(d.adaptation),
            x: read_f32(b, 136),
            y: read_f32(b, 140),
            temperature: read_f32(b, 144),
            gamut: read_f32(b, 148),
            clip: read_i32(b, 152) != 0,
            version: Version::from_i32(read_i32(b, 156)).unwrap_or(d.version),
        })
    }

    pub fn to_bytes(&self) -> [u8; PARAMS_BYTES] {
        let mut b = [0u8; PARAMS_BYTES];
        write_array(&mut b, 0, &self.red);
        write_array(&mut b, 16, &self.green);
        write_array(&mut b, 32, &self.blue);
        write_array(&mut b, 48, &self.saturation);
        write_array(&mut b, 64, &self.lightness);
        write_array(&mut b, 80, &self.grey);
        write_i32(&mut b, 96, self.normalize_r as i32);
        write_i32(&mut b, 100, self.normalize_g as i32);
        write_i32(&mut b, 104, self.normalize_b as i32);
        write_i32(&mut b, 108, self.normalize_sat as i32);
        write_i32(&mut b, 112, self.normalize_light as i32);
        write_i32(&mut b, 116, self.normalize_grey as i32);
        write_i32(&mut b, 120, self.illuminant as i32);
        write_i32(&mut b, 124, self.illum_fluo);
        write_i32(&mut b, 128, self.illum_led);
        write_i32(&mut b, 132, self.adaptation as i32);
        write_f32(&mut b, 136, self.x);
        write_f32(&mut b, 140, self.y);
        write_f32(&mut b, 144, self.temperature);
        write_f32(&mut b, 148, self.gamut);
        write_i32(&mut b, 152, self.clip as i32);
        write_i32(&mut b, 156, self.version as i32);
        b
    }
}

/// The `legacy_params` result: `*new_version` and `*new_params_size`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Migration {
    pub new_version: i32,
    pub new_size: usize,
}

/// `legacy_params` (channelmixerrgb.c:261-385) for history versions 1 and 2.
///
/// Both old layouts are the 156-byte prefix of the current one. The migration copies that
/// prefix, swaps the saturation coefficients for red and blue "to put them in natural order",
/// records `CHANNELMIXERRGB_V_1` ("say that these params were created with legacy code") and
/// returns success with size 160 and version 3. Version 1 also forces `normalize_grey = TRUE`:
/// `commit_params` used to normalise grey unconditionally, so a stored `FALSE` never meant
/// anything and forcing `TRUE` is what keeps old edits.
pub fn legacy_params(old: &[u8], old_version: i32) -> Result<(Params, Migration), Error> {
    let (bytes, migration) = legacy_param_bytes(old, old_version)?;
    Ok((Params::from_bytes(&bytes)?, migration))
}

/// Migrate a history blob without normalizing pre-existing parameter words.
pub fn legacy_param_bytes(old: &[u8], old_version: i32) -> Result<([u8; PARAMS_BYTES], Migration), Error> {
    if old_version != 1 && old_version != 2 {
        return Err(Error::UnsupportedHistoryVersion(old_version));
    }
    if old.len() < PARAMS_LEGACY_BYTES {
        return Err(Error::ShortParams { need: PARAMS_LEGACY_BYTES, got: old.len() });
    }
    let mut b = [0u8; PARAMS_BYTES];
    b[..PARAMS_LEGACY_BYTES].copy_from_slice(&old[..PARAMS_LEGACY_BYTES]);
    if old_version == 1 {
        write_i32(&mut b, 116, 1);
    }
    let red = read_i32(&b, 48);
    let blue = read_i32(&b, 56);
    write_i32(&mut b, 48, blue);
    write_i32(&mut b, 56, red);
    write_i32(&mut b, 156, Version::V1 as i32);
    Ok((b, Migration { new_version: HISTORY_VERSION, new_size: PARAMS_BYTES }))
}

// ---------------------------------------------------------------------------------------
// Pipeline environment
// ---------------------------------------------------------------------------------------

/// `develop/develop.h:154-163`. `D65coeffs` and `as_shot` are `double` in darktable because
/// `temperature.c` derives them in f64.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chroma {
    /// `coeffs actually set by temperature`; lane 3 is usually 0 for an RGB sensor.
    pub wb_coeffs: [f32; 4],
    pub d65_coeffs: [f64; 4],
    pub as_shot: [f64; 4],
    pub late_correction: bool,
}

impl Default for Chroma {
    fn default() -> Self {
        Self { wb_coeffs: [1.0; 4], d65_coeffs: [1.0; 4], as_shot: [1.0; 4], late_correction: false }
    }
}

/// The `dt_image_t` fields `find_temperature_from_raw_coeffs` reads
/// (`common/illuminants.h:389-452`).
#[derive(Clone, Copy, Debug)]
pub struct CameraImage {
    /// `img->wb_coeffs`, the raw as-shot coefficients.
    pub wb_coeffs: [f32; 4],
    /// `img->adobe_XYZ_to_CAM`, row-major 4×3 in `[0, 1]` (rawspeed divides cameras.xml by
    /// 10000 when it fills this in, `imageio_rawspeed.cc:265-275`).
    pub adobe_xyz_to_cam: [[f32; 3]; 4],
    /// `img->d65_color_matrix`, row-major 3×3; NaN when the file carries none.
    pub d65_color_matrix: [f32; 9],
    /// `DT_IMAGE_4BAYER`: validate four coefficients instead of three.
    pub four_bayer: bool,
    /// `dt_image_is_matrix_correction_supported`.
    pub matrix_correction_supported: bool,
}

impl CameraImage {
    /// The Nikon Z 6 II's `cameras.xml` colour matrix, as rawspeed hands it to darktable.
    pub fn nikon_z6_2(wb_coeffs: [f32; 4]) -> Self {
        Self {
            wb_coeffs,
            adobe_xyz_to_cam: [
                [9943.0 / 10000.0, -3269.0 / 10000.0, -839.0 / 10000.0],
                [-5323.0 / 10000.0, 13269.0 / 10000.0, 2259.0 / 10000.0],
                [-1198.0 / 10000.0, 2083.0 / 10000.0, 7557.0 / 10000.0],
                [0.0, 0.0, 0.0],
            ],
            d65_color_matrix: [f32::NAN; 9],
            four_bayer: false,
            matrix_correction_supported: true,
        }
    }
}

/// Everything `commit_params` and `process` read from the pipeline.
#[derive(Clone, Copy, Debug)]
pub struct CommitContext {
    pub chroma: Chroma,
    pub image: Option<CameraImage>,
}

impl CommitContext {
    /// A pipeline that is already D65-corrected and has no RAW metadata: the state every
    /// synthetic fixture was captured in.
    pub fn synthetic() -> Self {
        Self { chroma: Chroma::default(), image: None }
    }
}

/// `dt_dev_equal_chroma` (develop/develop.c:4004-4009): `feqf` within 1e-5, three lanes.
fn equal_chroma(f: &[f32; 4], d: &[f64; 4]) -> bool {
    for k in 0..3 {
        let diff = f[k] - d[k] as f32;
        if !(diff.abs() < 0.00001) {
            return false;
        }
    }
    true
}

/// `_get_white_balance_coeff` (channelmixerrgb.c:615-646).
///
/// Starts at a no-op and becomes `D65coeffs / wb_coeffs` when a valid D65 daylight was
/// recorded and the user has changed the white balance. The source's `gboolean` return is
/// ignored at both call sites, so only the array is modelled.
pub fn white_balance_coeff(chroma: &Chroma, matrix_correction_supported: bool) -> [f32; 4] {
    let mut custom_wb = [1.0f32; 4];
    if !matrix_correction_supported {
        return custom_wb;
    }
    let unchanged = if chroma.late_correction {
        equal_chroma(&chroma.wb_coeffs, &chroma.as_shot)
    } else {
        equal_chroma(&chroma.wb_coeffs, &chroma.d65_coeffs)
    };
    if unchanged {
        return custom_wb;
    }
    let valid_chroma =
        chroma.d65_coeffs[0] > 0.0 && chroma.d65_coeffs[1] > 0.0 && chroma.d65_coeffs[2] > 0.0;
    let changed_chroma =
        chroma.wb_coeffs[0] > 1.0 || chroma.wb_coeffs[1] > 1.0 || chroma.wb_coeffs[2] > 1.0;
    if valid_chroma && changed_chroma {
        for k in 0..4 {
            custom_wb[k] = (chroma.d65_coeffs[k] / chroma.wb_coeffs[k] as f64) as f32;
        }
    }
    custom_wb
}

/// `illuminant_xy_to_XYZ` (illuminants.h:182-186). Y is 1 by definition for an illuminant.
///
/// The source writes `(1.f - x - y) / y`; `-ffast-math` reassociates the subtraction, and the
/// installed plugin emits `1 - (x + y)` (DLL `commit_params` at `0x286033f31`, `addss` then
/// `subss`). The difference is one ULP in Z for some chromaticities, which propagates into the
/// committed illuminant, so the re-associated form is what is written here.
#[inline]
pub fn illuminant_xy_to_xyz(x: f32, y: f32) -> [f32; 3] {
    [x / y, 1.0, (1.0 - (x + y)) / y]
}

/// `CCT_to_xy_daylight` (illuminants.h:138-152). Valid for 4000–25000 K; outside that it
/// leaves `(0, 0)` so the caller can fall through to the black-body model.
///
/// The source writes a chain of divisions by `t`; `-O3 -ffast-math` hoists `1/t` into one
/// reciprocal and multiplies by it (DLL `commit_params` at `0x2860345cc`: one `divss` into
/// `xmm8`, then `mulss`/`addss`/`mulss`/`addss`/`mulss`/`addss`). That is not the same rounding
/// as four chained divides and it changes the committed illuminant, so it is what is written.
pub fn cct_to_xy_daylight(t: f32) -> (f32, f32) {
    let mut x = 0.0f32;
    if (4000.0..=7000.0).contains(&t) {
        let inv = 1.0 / t;
        x = ((((-4.6070e9f32 * inv) + 2.9678e6) * inv + 0.09911e3) * inv) + 0.244063;
    } else if t > 7000.0 && t <= 25000.0 {
        let inv = 1.0 / t;
        x = ((((-2.0064e9f32 * inv) + 1.9018e6) * inv + 0.24748e3) * inv) + 0.237040;
    }
    let y = ((-3.0 * x + 2.87) * x) - 0.275;
    (x, y)
}

/// `CCT_to_xy_blackbody` (illuminants.h:156-178). Same division hoisting as the daylight model.
pub fn cct_to_xy_blackbody(t: f32) -> (f32, f32) {
    let mut x = 0.0f32;
    if (1667.0..=4000.0).contains(&t) {
        let inv = 1.0 / t;
        x = ((((-0.2661239e9f32 * inv) - 0.2343589e6) * inv + 0.8776956e3) * inv) + 0.179910;
    } else if t > 4000.0 && t <= 25000.0 {
        let inv = 1.0 / t;
        x = ((((-3.0258469e9f32 * inv) + 2.1070379e6) * inv + 0.2226347e3) * inv) + 0.240390;
    }
    let y = if (1667.0..=2222.0).contains(&t) {
        (((-1.1063814 * x - 1.34811020) * x + 2.18555832) * x) - 0.20219683
    } else if t > 2222.0 && t <= 4000.0 {
        (((-0.9549476 * x - 1.37418593) * x + 2.09137015) * x) - 0.16748867
    } else if t > 4000.0 && t <= 25000.0 {
        (((3.0817580 * x - 5.87338670) * x + 3.75112997) * x) - 0.37001483
    } else {
        0.0
    };
    (x, y)
}

/// `xy_to_uv` (illuminants.h:500-510), the CIE 1960 Yuv transform.
pub fn xy_to_uv(xy: [f32; 2]) -> [f32; 2] {
    let denom = (12.0 * xy[1] + 2.9088) - 1.882 * xy[0];
    let u = (f64::from(5.5932 * xy[0]) + 1.9116 * f64::from(xy[1])) as f32;
    let v = 7.8972 * xy[1];
    [u / denom, v / denom]
}

/// `dt_fast_hypotf` (common/math.h:391-394) under `__FAST_MATH__`.
#[inline]
fn fast_hypotf(x: f32, y: f32) -> f32 {
    crt::sqrt(x * x + y * y)
}

/// `illuminant_to_xy` (illuminants.h:227-322).
///
/// `Some` is the source's `TRUE`. `None` is its `FALSE`: no valid chromaticity was found, so
/// the caller keeps the `x`/`y` it already had. The `switch` fall-throughs are transcribed as
/// fall-through chains: `D` → `BB` → `CAMERA` → `custom`, and so on.
pub fn illuminant_to_xy(
    illuminant: Illuminant,
    img: Option<&CameraImage>,
    custom_wb: [f32; 4],
    t: f32,
    fluo: i32,
    led: i32,
) -> Option<(f32, f32)> {
    match illuminant {
        Illuminant::Pipe => Some((D50_XY[0], D50_XY[1])),
        Illuminant::E => Some((1.0 / 3.0, 1.0 / 3.0)),
        Illuminant::A => Some((0.44757, 0.40745)),
        Illuminant::F => {
            if fluo >= FLUORESCENT.len() as i32 || fluo < 0 {
                return None;
            }
            let c = FLUORESCENT[fluo as usize];
            nonzero(c)
        }
        Illuminant::Led => {
            if led >= LED.len() as i32 || led < 0 {
                return None;
            }
            let c = LED[led as usize];
            nonzero(c)
        }
        Illuminant::D => {
            let (x, y) = cct_to_xy_daylight(t);
            if x != 0.0 && y != 0.0 {
                return Some((x, y));
            }
            from_blackbody(img, custom_wb, t)
        }
        Illuminant::Bb => from_blackbody(img, custom_wb, t),
        Illuminant::Camera => img.and_then(|i| find_temperature_from_raw_coeffs(i, Some(custom_wb))),
        Illuminant::Custom | Illuminant::DetectEdges | Illuminant::DetectSurfaces => None,
    }
}

fn nonzero(c: [f32; 2]) -> Option<(f32, f32)> {
    if c[0] != 0.0 && c[1] != 0.0 {
        Some((c[0], c[1]))
    } else {
        None
    }
}

/// The `BB` case plus the `CAMERA` fall-through it shares with `D` (illuminants.h:291-311).
fn from_blackbody(img: Option<&CameraImage>, custom_wb: [f32; 4], t: f32) -> Option<(f32, f32)> {
    let (x, y) = cct_to_xy_blackbody(t);
    if x != 0.0 && y != 0.0 {
        return Some((x, y));
    }
    img.and_then(|i| find_temperature_from_raw_coeffs(i, Some(custom_wb)))
}

/// `xy_to_CCT` (illuminants.h:119-135). Valid from 3000 K upwards; below that the caller
/// switches to [`cct_reverse_lookup`].
pub fn xy_to_cct(x: f32, y: f32) -> f32 {
    if x < f32::MAX {
        // The shipped classifier multiplies precomputed reciprocals and pairs
        // the third term with the constant before the final addition.
        let n = (x - 0.3366) / (0.1735 - y);
        let first = 6253.80338 * crt::exp(n * (1.0_f32 / 0.92159));
        let second = 28.70599 * crt::exp(n * (1.0_f32 / 0.20039));
        let third = 0.00004 * crt::exp(n * (1.0_f32 / 0.07125));
        (third - 949.86315) + (first + second)
    } else {
        // Called with coordinates flagged as invalid.
        0.0
    }
}

/// `CCT_reverse_lookup` (illuminants.h:540-580): the closest point on the planckian locus,
/// brute-forced over `1 << 16` samples with a quartic temperature spacing.
///
/// The source folds the search with `pair_min`, which keeps the incumbent on a tie
/// (`if(n.radius < r.radius) return n;`), so an ascending serial scan is the same answer and
/// cannot depend on the thread count.
pub fn cct_reverse_lookup(x: f32, y: f32) -> f32 {
    const T_MIN: f32 = 1667.0;
    const T_RANGE: f32 = 25000.0 - 1667.0;
    const LUT_SAMPLES: usize = 1 << 16;
    let mut best_radius = f32::MAX;
    let mut best_temperature = 0.0f32;
    for i in 0..LUT_SAMPLES {
        let position = i as f32 * (1.0 / (LUT_SAMPLES as f32 - 1.0));
        let square = position * position;
        let step = square * square;
        let t = T_MIN + step * T_RANGE;
        let inv = 1.0 / t;
        let (bx, by) = if step >= (4000.0 - T_MIN) / T_RANGE {
            let x = if step <= (7000.0 - T_MIN) / T_RANGE {
                ((-4.607e9 * inv + 2.9678e6) * inv + 99.11) * inv + 0.244063
            } else {
                ((-2.0064e9 * inv + 1.9018e6) * inv + 247.48) * inv + 0.23704
            };
            (x, (-3.0 * x + 2.87) * x - 0.275)
        } else {
            let x = ((-2.661239e8 * inv - 2.343589e5) * inv + 877.6956) * inv + 0.17991;
            let (a, b, c, d) = if step <= (2222.0 - T_MIN) / T_RANGE {
                (-1.1063814, -1.3481102, 2.18555832, -0.20219683)
            } else {
                (-0.9549476, -1.37418593, 2.09137015, -0.16748867)
            };
            (x, ((a * x + b) * x + c) * x + d)
        };
        let radius = fast_hypotf(bx - x, by - y);
        if radius < best_radius {
            best_radius = radius;
            best_temperature = t;
        }
    }
    best_temperature
}

/// `_check_if_close_to_daylight` (channelmixerrgb.c:1215-1285).
///
/// Returns `(temperature, illuminant, adaptation)`. The classifier always selects CAT16
/// ("CAT16 is more accurate no matter the illuminant"); the illuminant becomes `BB` or `D`
/// when the CIE 1960 uv distance to that model is under 0.005, and `CUSTOM` otherwise.
pub fn check_if_close_to_daylight(x: f32, y: f32) -> (f32, Illuminant, Adaptation) {
    let mut t = xy_to_cct(x, y);
    if t < 3000.0 && t > 1667.0 {
        t = cct_reverse_lookup(x, y);
    }
    let uv_ref = xy_to_uv([x, y]);
    let (dx, dy) = illuminant_to_xy(Illuminant::D, None, [1.0; 4], t, 0, 0)
        .unwrap_or((0.0, 0.0));
    let uv_test = xy_to_uv([dx, dy]);
    let delta_daylight = fast_hypotf(uv_test[0] - uv_ref[0], uv_test[1] - uv_ref[1]);
    let (bx, by) = illuminant_to_xy(Illuminant::Bb, None, [1.0; 4], t, 0, 0)
        .unwrap_or((dx, dy));
    let uv_test = xy_to_uv([bx, by]);
    let delta_bb = fast_hypotf(uv_test[0] - uv_ref[0], uv_test[1] - uv_ref[1]);
    let illuminant = if delta_bb < 0.005 || delta_daylight < 0.005 {
        if delta_bb < delta_daylight {
            Illuminant::Bb
        } else {
            Illuminant::D
        }
    } else {
        Illuminant::Custom
    };
    (t, illuminant, Adaptation::Cat16)
}

/// `matrice_pseudoinverse` (illuminants.h:353-385). `inp` is a `size × 3` row-major matrix.
pub fn matrice_pseudoinverse(inp: &[[f32; 3]], size: usize) -> Vec<[f32; 3]> {
    let mut work = [[0.0f32; 6]; 3];
    for i in 0..3 {
        for j in 0..6 {
            work[i][j] = if j == i + 3 { 1.0 } else { 0.0 };
        }
        for j in 0..3 {
            for k in 0..size {
                work[i][j] += inp[k][i] * inp[k][j];
            }
        }
    }
    for i in 0..3 {
        let num = work[i][i];
        let recip = lx_op_demosaic_rcd::intel_sse_reciprocal_refined(num);
        for j in 0..6 {
            if size == 3 {
                // Two rcpps instructions with the same estimate and Newton
                // step at 0x286023ea7 in the shipped Windows plugin.
                work[i][j] *= recip;
            } else {
                work[i][j] /= num;
            }
        }
        for k in 0..3 {
            if k == i {
                continue;
            }
            let num = work[k][i];
            for j in 0..6 {
                work[k][j] -= work[i][j] * num;
            }
        }
    }
    let mut out = vec![[0.0f32; 3]; size];
    for i in 0..size {
        for j in 0..3 {
            let a = work[j][3] * inp[i][0];
            let b = work[j][4] * inp[i][1];
            let c = work[j][5] * inp[i][2];
            // The shipped three-row inversion vectorizes different pairs in
            // different lanes before adding the remaining product.
            out[i][j] = if size == 3 && !matches!((i, j), (0, 2) | (1, 0)) {
                (a + c) + b
            } else {
                (a + b) + c
            };
        }
    }
    out
}

/// `WB_coeffs_to_illuminant_xy` (illuminants.h:325-352).
///
/// Simulates the white point — "(1, 1, 1) in camera space" — through the transposed
/// `CAM_to_XYZ`, then adapts that D65-referenced white to the pipeline's D50.
pub fn wb_coeffs_to_illuminant_xy(cam_to_xyz: &[[f32; 3]], wb: &[f32; 4]) -> (f32, f32) {
    let scale = |row: usize| cam_to_xyz[row].map(|value| value * (1.0 / wb[row]));
    let [r, g, b] = [scale(0), scale(1), scale(2)];
    let xyz = [r[0] + (g[0] + b[0]), (r[1] + g[1]) + b[1], (r[2] + b[2]) + g[2]];
    // The matrix's white point is D65; the pipeline's is D50.
    const D65_LMS: [f32; 3] = [0.941238, 1.040633, 1.088932];
    const D50_LMS: [f32; 3] = [0.996078, 1.020646, 0.818155];
    let lms = xyz_to_bradford_lms(xyz);
    let mut adapted = [0.0f32; 3];
    for k in 0..3 {
        // bradford_adapt_D50(..., full = FALSE): linear, so `p` is not used here.
        adapted[k] = (D50_LMS[k] * (1.0 / D65_LMS[k])) * lms[k];
    }
    let xyz = bradford_lms_to_xyz(adapted);
    let sum_over_y = (xyz[0] + xyz[2]) / xyz[1] + 1.0;
    (xyz[0] / (sum_over_y * xyz[1]), 1.0 / sum_over_y)
}

/// `find_temperature_from_raw_coeffs` (illuminants.h:389-452).
///
/// `custom_wb` scales the raw coefficients, which lets white balances that do not use the
/// input matrix's reference still resolve.
pub fn find_temperature_from_raw_coeffs(
    img: &CameraImage,
    custom_wb: Option<[f32; 4]>,
) -> Option<(f32, f32)> {
    if !img.matrix_correction_supported {
        return None;
    }
    let num_coeffs = if img.four_bayer { 4 } else { 3 };
    for k in 0..num_coeffs {
        // dt_isnormal rejects zero, subnormals, NaN and Inf, and accepts negatives.
        if !img.wb_coeffs[k].is_normal() || img.wb_coeffs[k] == 0.0 {
            return None;
        }
    }
    let mut wb = img.wb_coeffs;
    if let Some(custom) = custom_wb {
        for k in 0..4 {
            wb[k] *= custom[k];
        }
    }
    // The embedded matrix outranks the standard one, to stay in sync with colorin.
    let xyz_to_cam = if img.d65_color_matrix[0].is_finite() {
        let mut m = [[0.0f32; 3]; 4];
        for k in 0..3 {
            for i in 0..3 {
                m[k][i] = img.d65_color_matrix[k * 3 + i];
            }
        }
        m
    } else {
        img.adobe_xyz_to_cam
    };
    if !xyz_to_cam[0][0].is_finite() {
        return None;
    }
    // The input matrices define XYZ → CAM, so they have to be inverted.
    let cam_to_xyz = matrice_pseudoinverse(&xyz_to_cam, 3);
    if !cam_to_xyz[0][0].is_finite() {
        return None;
    }
    Some(wb_coeffs_to_illuminant_xy(&cam_to_xyz, &wb))
}

// ---------------------------------------------------------------------------------------
// Colour matrices
// ---------------------------------------------------------------------------------------

/// The padded 4×4 `dt_colormatrix_t`, row-major (`common/dttypes.h:63`).
pub type Matrix = [[f32; 4]; 4];

pub const XYZ_TO_BRADFORD_LMS: Matrix = [
    [0.8951, 0.2664, -0.1614, 0.0],
    [-0.7502, 1.7135, 0.0367, 0.0],
    [0.0389, -0.0685, 1.0296, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

pub const BRADFORD_LMS_TO_XYZ: Matrix = [
    [0.9870, -0.1471, 0.1600, 0.0],
    [0.4323, 0.5184, 0.0493, 0.0],
    [-0.0085, 0.0400, 0.9685, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

pub const XYZ_TO_CAT16_LMS: Matrix = [
    [0.401288, 0.650173, -0.051461, 0.0],
    [-0.250268, 1.204414, 0.045854, 0.0],
    [-0.002079, 0.048952, 0.953127, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

pub const CAT16_LMS_TO_XYZ: Matrix = [
    [1.862068, -1.011255, 0.149187, 0.0],
    [0.38752, 0.621447, -0.008974, 0.0],
    [-0.015841, -0.034123, 1.049964, 0.0],
    [0.0, 0.0, 0.0, 0.0],
];

/// `dt_colormatrix_mul` (common/dttypes.h:204-215):
/// `dst[k][i] = Σ_j m1[k][j] · m2[j][i]`, accumulated over `j = 0..2` in ascending order.
pub fn colormatrix_mul(m1: &Matrix, m2: &Matrix) -> Matrix {
    let mut dst = [[0.0f32; 4]; 4];
    for k in 0..3 {
        for i in 0..4 {
            let mut sum = 0.0f32;
            for j in 0..3 {
                sum += m1[k][j] * m2[j][i];
            }
            dst[k][i] = sum;
        }
    }
    dst
}

/// `dt_colormatrix_transpose` (common/dttypes.h:218-228).
pub const fn colormatrix_transpose(src: &Matrix) -> Matrix {
    let mut dst = [[0.0f32; 4]; 4];
    let mut c = 0;
    while c < 4 {
        let mut r = 0;
        while r < 4 {
            dst[r][c] = src[c][r];
            r += 1;
        }
        c += 1;
    }
    dst
}

/// `dt_apply_transposed_color_matrix` as `_loop_switch` inlines it
/// (`libchannelmixerrgb.dll` `0x2860262f4` and the other forward sites).
///
/// The shipped object broadcasts each input lane (`shufps` imm `0x55`, `0x00`, `0xaa`),
/// `mulps` by matrix rows 1, 0 and 2, then `addps` twice:
/// `(M[1]·in[1] + M[0]·in[0]) + M[2]·in[2]`. There is no FMA. The first add is commutative
/// for finite values, so this is the per-lane result of that packed sequence. The final
/// XYZ→RGB site uses a different pairing; see [`apply_transposed_back`].
#[inline]
pub fn apply_transposed(m: &Matrix, v: &[f32; 4]) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for r in 0..4 {
        let a = m[0][r] * v[0];
        let b = m[1][r] * v[1];
        let c = m[2][r] * v[2];
        out[r] = (b + a) + c;
    }
    out
}

/// The final XYZ→RGB multiply only (`0x286026625` with clip off, `0x2860269e9` with clip on).
///
/// Same three `mulps`, but the adds are `M[0]·in[0] + (M[1]·in[1] + M[2]·in[2])`.
/// That pairing is not the forward sites' order, and a single association cannot serve both.
#[inline]
fn apply_transposed_back(m: &Matrix, v: &[f32; 4]) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for r in 0..4 {
        let a = m[0][r] * v[0];
        let b = m[1][r] * v[1];
        let c = m[2][r] * v[2];
        out[r] = a + (b + c);
    }
    out
}

/// `convert_XYZ_to_bradford_LMS` (chromatic_adaptation.h:60-64).
#[inline]
pub fn xyz_to_bradford_lms(xyz: [f32; 3]) -> [f32; 3] {
    const M: Matrix = colormatrix_transpose(&XYZ_TO_BRADFORD_LMS);
    let out = apply_transposed(&M, &[xyz[0], xyz[1], xyz[2], 0.0]);
    [out[0], out[1], out[2]]
}

/// `convert_bradford_LMS_to_XYZ` (chromatic_adaptation.h:72-76).
#[inline]
pub fn bradford_lms_to_xyz(lms: [f32; 3]) -> [f32; 3] {
    const M: Matrix = colormatrix_transpose(&BRADFORD_LMS_TO_XYZ);
    let out = apply_transposed(&M, &[lms[0], lms[1], lms[2], 0.0]);
    [out[0], out[1], out[2]]
}

/// `convert_XYZ_to_CAT16_LMS` (chromatic_adaptation.h:111-115).
#[inline]
pub fn xyz_to_cat16_lms(xyz: [f32; 3]) -> [f32; 3] {
    const M: Matrix = colormatrix_transpose(&XYZ_TO_CAT16_LMS);
    let out = apply_transposed(&M, &[xyz[0], xyz[1], xyz[2], 0.0]);
    [out[0], out[1], out[2]]
}

/// `convert_CAT16_LMS_to_XYZ` (chromatic_adaptation.h:123-127).
#[inline]
pub fn cat16_lms_to_xyz(lms: [f32; 3]) -> [f32; 3] {
    const M: Matrix = colormatrix_transpose(&CAT16_LMS_TO_XYZ);
    let out = apply_transposed(&M, &[lms[0], lms[1], lms[2], 0.0]);
    [out[0], out[1], out[2]]
}

/// `convert_any_XYZ_to_LMS` (chromatic_adaptation.h:177-204). `XYZ`, `RGB` and `LAST` are a
/// pass-through.
#[inline]
pub fn convert_any_xyz_to_lms(xyz: [f32; 3], kind: Adaptation) -> [f32; 3] {
    match kind {
        Adaptation::FullBradford | Adaptation::LinearBradford => xyz_to_bradford_lms(xyz),
        Adaptation::Cat16 => xyz_to_cat16_lms(xyz),
        _ => xyz,
    }
}

/// `convert_any_LMS_to_XYZ` (chromatic_adaptation.h:141-173).
#[inline]
pub fn convert_any_lms_to_xyz(lms: [f32; 3], kind: Adaptation) -> [f32; 3] {
    match kind {
        Adaptation::FullBradford | Adaptation::LinearBradford => bradford_lms_to_xyz(lms),
        Adaptation::Cat16 => cat16_lms_to_xyz(lms),
        _ => lms,
    }
}

// ---------------------------------------------------------------------------------------
// The committed piece
// ---------------------------------------------------------------------------------------

/// The serialised size of `dt_iop_channelmixer_rbg_data_t`; the DLL zeroes `0xc0` bytes.
pub const PIECE_BYTES: usize = 192;

/// `dt_iop_channelmixer_rbg_data_t` (channelmixerrgb.c:195-208), the committed piece.
///
/// The layout is the deployed ABI, verified against the captured `commit_data_hex`:
/// `MIX` at 0 (a full padded 4×4 of which `commit_params` fills only the leading 3×3),
/// `saturation` 64, `lightness` 80, `grey` 96, `illuminant` 112, `p` 128, `gamut` 132,
/// `apply_grey` 136, `clip` 140, `adaptation` 144, `illuminant_type` 148, `version` 152,
/// with the struct padded out to 192 bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub mix: Matrix,
    pub saturation: [f32; 4],
    pub lightness: [f32; 4],
    pub grey: [f32; 4],
    /// The illuminant in the selected LMS/XYZ representation, Y-normalised.
    pub illuminant: [f32; 4],
    /// Bradford exponent `powf(0.818155f / illuminant[2], 0.0834f)`.
    pub p: f32,
    /// `1 / params.gamut`, or 0 when the slider is 0.
    pub gamut: f32,
    pub apply_grey: bool,
    pub clip: bool,
    pub adaptation: Adaptation,
    pub illuminant_type: Illuminant,
    pub version: Version,
}

impl Piece {
    pub fn to_bytes(&self) -> [u8; PIECE_BYTES] {
        let mut b = [0u8; PIECE_BYTES];
        for (r, row) in self.mix.iter().enumerate() {
            write_array(&mut b, r * 16, row);
        }
        write_array(&mut b, 64, &self.saturation);
        write_array(&mut b, 80, &self.lightness);
        write_array(&mut b, 96, &self.grey);
        write_array(&mut b, 112, &self.illuminant);
        write_f32(&mut b, 128, self.p);
        write_f32(&mut b, 132, self.gamut);
        write_i32(&mut b, 136, self.apply_grey as i32);
        write_i32(&mut b, 140, self.clip as i32);
        write_i32(&mut b, 144, self.adaptation as i32);
        write_i32(&mut b, 148, self.illuminant_type as i32);
        write_i32(&mut b, 152, self.version as i32);
        b
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, Error> {
        if b.len() < PIECE_BYTES {
            return Err(Error::ShortParams { need: PIECE_BYTES, got: b.len() });
        }
        let mut mix = [[0.0f32; 4]; 4];
        for (r, row) in mix.iter_mut().enumerate() {
            *row = read_array(b, r * 16);
        }
        Ok(Self {
            mix,
            saturation: read_array(b, 64),
            lightness: read_array(b, 80),
            grey: read_array(b, 96),
            illuminant: read_array(b, 112),
            p: read_f32(b, 128),
            gamut: read_f32(b, 132),
            apply_grey: read_i32(b, 136) != 0,
            clip: read_i32(b, 140) != 0,
            adaptation: Adaptation::from_i32(read_i32(b, 144)).unwrap_or(Adaptation::Last),
            illuminant_type: Illuminant::from_i32(read_i32(b, 148)).unwrap_or(Illuminant::Custom),
            version: Version::from_i32(read_i32(b, 152)).unwrap_or(Version::V3),
        })
    }
}

/// `commit_params` (channelmixerrgb.c:3047-3165).
pub fn commit_params(p: &Params, ctx: &CommitContext) -> Piece {
    let mut norm_r = 1.0f32;
    if p.normalize_r {
        norm_r = p.red[0] + p.red[1] + p.red[2];
    }
    let mut norm_g = 1.0f32;
    if p.normalize_g {
        norm_g = p.green[0] + p.green[1] + p.green[2];
    }
    let mut norm_b = 1.0f32;
    if p.normalize_b {
        norm_b = p.blue[0] + p.blue[1] + p.blue[2];
    }
    let mut norm_sat = 0.0f32;
    if p.normalize_sat {
        norm_sat = (p.saturation[0] + p.saturation[1] + p.saturation[2]) / 3.0;
    }
    let mut norm_light = 0.0f32;
    if p.normalize_light {
        norm_light = (p.lightness[0] + p.lightness[1] + p.lightness[2]) / 3.0;
    }
    let mut norm_grey = p.grey[0] + p.grey[1] + p.grey[2];
    let apply_grey = p.grey[0] != 0.0 || p.grey[1] != 0.0 || p.grey[2] != 0.0;
    if !p.normalize_grey || norm_grey == 0.0 {
        norm_grey = 1.0;
    }

    let mut mix = [[0.0f32; 4]; 4];
    let mut saturation = [0.0f32; 4];
    let mut lightness = [0.0f32; 4];
    let mut grey = [0.0f32; 4];
    for i in 0..3 {
        // No zero guard on the row sums, unlike the UI preview at channelmixerrgb.c:4200-4217.
        mix[0][i] = p.red[i] / norm_r;
        mix[1][i] = p.green[i] / norm_g;
        mix[2][i] = p.blue[i] / norm_b;
        saturation[i] = -p.saturation[i] + norm_sat;
        lightness[i] = p.lightness[i] - norm_light;
        grey[i] = p.grey[i] / norm_grey;
    }
    if p.version == Version::V1 {
        // For the v1 algorithm the red and blue saturation coefficients act in reverse.
        saturation[0] = -p.saturation[2] + norm_sat;
        saturation[2] = -p.saturation[0] + norm_sat;
    }
    // "just in case compiler feels clever and uses SSE 4×1 dot product"
    saturation[3] = 0.0;
    lightness[3] = 0.0;
    grey[3] = 0.0;

    let mut adaptation = p.adaptation;
    let clip = p.clip;
    let gamut = if p.gamut == 0.0 { p.gamut } else { 1.0 / p.gamut };

    let mut x = p.x;
    let mut y = p.y;
    let matrix_ok = ctx.image.map_or(true, |i| i.matrix_correction_supported);
    let custom_wb = white_balance_coeff(&ctx.chroma, matrix_ok);
    if let Some((ix, iy)) =
        illuminant_to_xy(p.illuminant, ctx.image.as_ref(), custom_wb, p.temperature, p.illum_fluo, p.illum_led)
    {
        x = ix;
        y = iy;
    }
    if p.illuminant == Illuminant::Camera {
        // x and y are resolved on the fly for CAMERA, so the adaptation has to be too.
        let (_, _, cat) = check_if_close_to_daylight(x, y);
        adaptation = cat;
    }

    let xyz = illuminant_xy_to_xyz(x, y);
    let lms = convert_any_xyz_to_lms(xyz, adaptation);

    Piece {
        mix,
        saturation,
        lightness,
        grey,
        illuminant: [lms[0], lms[1], lms[2], 0.0],
        // Blue compensation: (the illuminant's blue / the reference D50 blue)^0.0834.
        p: crt::pow(0.818155 / lms[2], 0.0834),
        gamut,
        apply_grey,
        clip,
        adaptation,
        illuminant_type: p.illuminant,
        version: p.version,
    }
}

// ---------------------------------------------------------------------------------------
// The pixel loop
// ---------------------------------------------------------------------------------------

/// `downscale_vector` (common/math.h:343-350).
#[inline]
fn downscale(v: &mut [f32; 4], scaling: f32) {
    // NaN produces FALSE, so an invalid scale falls back to the floor.
    let valid = scaling > NORM_MIN;
    for c in 0..3 {
        v[c] = if valid { v[c] / (scaling + NORM_MIN) } else { v[c] / NORM_MIN };
    }
}

/// `upscale_vector` (common/math.h:354-361).
#[inline]
fn upscale(v: &mut [f32; 4], scaling: f32) {
    let valid = scaling > NORM_MIN;
    for c in 0..3 {
        v[c] = if valid { v[c] * (scaling + NORM_MIN) } else { v[c] * NORM_MIN };
    }
}

/// `1/3` as the f32 gcc hoists for every `/ 3.0f` in this module (`0x3eaaaaab`).
const ONE_THIRD: f32 = 1.0 / 3.0;

/// `1 / INVERSE_SQRT_3` in f32. gcc hoists this for the v3 ratio scale (`0x3fddb3d8`, rva `0x212cc`).
const SQRT3: f32 = 1.0 / INVERSE_SQRT_3;

/// `scalar_product` as the pixel loop emits it (`0x28602612e`, and the grey dot at `0x286026266`).
///
/// Two packed products in lanes 0 and 1, the third in a scalar, then
/// `(p2 + p0) + p1` via `movshdup` / `addss` / `addss`. Not the source's running `acc +=`.
#[inline]
fn scalar_product(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let p0 = a[0] * b[0];
    let p1 = a[1] * b[1];
    let p2 = a[2] * b[2];
    (p2 + p0) + p1
}

/// Sum of squares at the first `euclidean_norm` (`0x2860260c8`): `(b² + g²) + r²`, then `sqrtss`.
#[inline]
fn sumsq_bgr(v: &[f32; 4]) -> f32 {
    let r2 = v[0] * v[0];
    let g2 = v[1] * v[1];
    let b2 = v[2] * v[2];
    (b2 + g2) + r2
}

/// Sum of squares at the v3 compensation norm (`0x286026ae2`): `b² + (g² + r²)`.
#[inline]
fn sumsq_comp(v: &[f32; 4]) -> f32 {
    let r2 = v[0] * v[0];
    let g2 = v[1] * v[1];
    let b2 = v[2] * v[2];
    b2 + (g2 + r2)
}

/// `euclidean_norm` (common/math.h:336-339) in the order `_luma_chroma`'s first call uses.
#[inline]
fn euclidean_norm(v: &[f32; 4]) -> f32 {
    crt::max(crt::sqrt(sumsq_bgr(v)), NORM_MIN)
}

/// `dt_vector_max_nan` (common/math.h:506-512): a NaN operand yields the other value, so a
/// NaN pixel becomes the floor.
#[inline]
fn max_nan(v: &mut [f32; 4], floor: f32) {
    for c in 0..4 {
        v[c] = crt::max(v[c], floor);
    }
}

/// `dt_xyY_to_uvY` (colorspaces_inline_conversions.h:283-295).
#[inline]
fn xyy_to_uvy(xyy: [f32; 3]) -> [f32; 3] {
    let den = -2.0 * xyy[0] + 12.0 * xyy[1] + 3.0;
    [4.0 * xyy[0] / den, 9.0 * xyy[1] / den, xyy[2]]
}

/// `dt_uvY_to_xyY` (colorspaces_inline_conversions.h:346-358).
#[inline]
fn uvy_to_xyy(uvy: [f32; 3]) -> [f32; 3] {
    // `0x286026486`: `(6·u + 12) − 16·v`, then `(9·u) / den` and `(4·v) / den`.
    let den = (6.0 * uvy[0] + 12.0) - 16.0 * uvy[1];
    [(9.0 * uvy[0]) / den, (4.0 * uvy[1]) / den, uvy[2]]
}

/// `_gamut_mapping` (channelmixerrgb.c:648-702).
///
/// Compresses the chromaticity toward D50 in CIE L\*u\*v\* u'v', never letting the correction
/// cross D50, then floors `y` at [`NORM_MIN`] and renormalises `x + y` before returning to XYZ.
/// With `compression == 0` the power is skipped but the chromaticity round trip, the D50
/// fallback, the floor and the renormalisation all still run.
#[inline]
fn gamut_mapping(input: &[f32; 4], compression: f32, clip: bool) -> [f32; 4] {
    let sum = input[0] + input[1] + input[2];
    let y = input[1];
    let xyy = [
        if sum > 0.0 { input[0] / sum } else { D50_XY[0] },
        if sum > 0.0 { input[1] / sum } else { D50_XY[1] },
        y,
    ];
    let uvy = xyy_to_uvy(xyy);
    let delta = [D50_UV[0] - uvy[0], D50_UV[1] - uvy[1]];
    // `0x286026420`: `(du² + dv²) · Y`, then `powf(Delta, compression)`.
    let big_delta = (delta[0] * delta[0] + delta[1] * delta[1]) * y;
    let correction = if compression == 0.0 {
        0.0
    } else if compression == 1.0 && big_delta.is_finite() {
        big_delta
    } else {
        crt::pow(big_delta, compression)
    };
    let mut uv = [uvy[0], uvy[1]];
    for c in 0..2 {
        // DT_FMA is `((x) * (y) + (z))` because x86-64 does not define FP_FAST_FMAF
        // (common/darktable.h:297-301), and the source keeps the product and the add apart.
        let tmp = correction * delta[c] + uv[c];
        uv[c] = if uv[c] > D50_UV[c] { crt::max(tmp, D50_UV[c]) } else { crt::min(tmp, D50_UV[c]) };
    }
    let mut out_xyy = uvy_to_xyy([uv[0], uv[1], uvy[2]]);
    if clip {
        for c in 0..2 {
            out_xyy[c] = crt::max(out_xyy[c], 0.0);
        }
    }
    // y is a divisor later, so it cannot be zero.
    out_xyy[1] = crt::max(out_xyy[1], NORM_MIN);
    // Z = Y (1 - x - y) / y goes negative when x + y >= 1.
    let scale = out_xyy[0] + out_xyy[1];
    if scale >= 1.0 {
        out_xyy[0] /= scale;
        out_xyy[1] /= scale;
    }
    // dt_xyY_to_XYZ, including its `bad` guard.
    if out_xyy[1] == 0.0 {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        [
            // `0x286026040`: X = (x·Y) / y, Z = ((1 − (x+y)) · Y) / y.
            // `-ffast-math` folds `1 - x - y` into `1 - (x+y)` before the multiply.
            (out_xyy[0] * out_xyy[2]) / out_xyy[1],
            out_xyy[2],
            ((1.0 - (out_xyy[0] + out_xyy[1])) * out_xyy[2]) / out_xyy[1],
            0.0,
        ]
    }
}

/// `_luma_chroma` (channelmixerrgb.c:705-768).
///
/// The v3 algorithm, which every current history entry carries, rescales the norm by `1/√3`
/// before taking the ratios and again after the saturation adjustment, so a neutral pixel
/// keeps its ratios at `(1, 1, 1)`. The `avg` and `norm` floors at [`NORM_MIN`] are what make
/// a near-black pixel take the pass-through branch.
///
/// The channel sum at `0x2860260d9` is `(g + b) + r`, then a multiply by `1/3`
/// (`0x3eaaaaab`), and the v3 ratios are `in · (√3 / norm)` rather than `in / (norm · 1/√3)`.
/// The compensation divides by the second euclidean norm after multiplying `√3` back
/// (`0x286026ad2`). v1/v2 share one reciprocal of the unscaled norm (`0x28602615d`).
#[inline]
fn luma_chroma(
    input: &[f32; 4],
    saturation: &[f32; 4],
    lightness: &[f32; 4],
    version: Version,
) -> [f32; 4] {
    let mut norm = euclidean_norm(input);
    let avg = crt::max(((input[1] + input[2]) + input[0]) * ONE_THIRD, NORM_MIN);
    let mut out = [0.0f32; 4];
    if norm > 0.0 && avg > 0.0 {
        let mix = scalar_product(input, lightness);
        if version == Version::V3 {
            // `divss sqrt3, norm` then `mulps` the pixel. `norm * 1/√3` is kept beside it.
            let scale = SQRT3 / norm;
            for c in 0..3 {
                out[c] = input[c] * scale;
            }
            norm *= INVERSE_SQRT_3;
        } else {
            let inv = 1.0 / norm;
            for c in 0..3 {
                out[c] = input[c] * inv;
            }
        }
        let coeff_ratio = if version == Version::V1 {
            let mut acc = 0.0f32;
            for c in 0..3 {
                let d = 1.0 - out[c];
                acc += d * d * saturation[c];
            }
            acc
        } else {
            scalar_product(&out, saturation) * ONE_THIRD
        };
        for c in 0..3 {
            // An already invalid (negative) ratio may stay invalid: bright saturated blues
            // would otherwise go solid black.
            let min_ratio = if out[c] < 0.0 { out[c] } else { 0.0 };
            let output_inverse = 1.0 - out[c];
            out[c] = crt::max(output_inverse * coeff_ratio + out[c], min_ratio);
        }
        if version == Version::V3 {
            // `((norm · 1/√3) · √3) / euc`, with euc's squares summed `b² + (g² + r²)`.
            let euc = crt::max(crt::sqrt(sumsq_comp(&out)), NORM_MIN);
            norm = (norm * SQRT3) / euc;
        }
        norm *= crt::max(1.0 + mix / avg, 0.0);
        for c in 0..3 {
            out[c] *= norm;
        }
        out[3] = input[3];
    } else {
        // Black: 0 stays 0, no luminance means no colour.
        out.copy_from_slice(input);
    }
    out
}

/// The two derived matrices and the four transposes `_loop_switch` precomputes
/// (channelmixerrgb.c:790-827).
struct LoopMatrices {
    rgb_to_xyz_t: Matrix,
    rgb_to_lms_t: Matrix,
    mix_to_xyz_t: Matrix,
    xyz_to_rgb_t: Matrix,
    kind: Adaptation,
}

fn loop_matrices(
    rgb_to_xyz: &Matrix,
    xyz_to_rgb: &Matrix,
    mix: &Matrix,
    kind: Adaptation,
) -> LoopMatrices {
    let (rgb_to_lms, mix_to_xyz) = match kind {
        Adaptation::FullBradford | Adaptation::LinearBradford => (
            colormatrix_mul(&XYZ_TO_BRADFORD_LMS, rgb_to_xyz),
            colormatrix_mul(&BRADFORD_LMS_TO_XYZ, mix),
        ),
        Adaptation::Cat16 => (
            colormatrix_mul(&XYZ_TO_CAT16_LMS, rgb_to_xyz),
            colormatrix_mul(&CAT16_LMS_TO_XYZ, mix),
        ),
        Adaptation::Xyz => (*rgb_to_xyz, *mix),
        _ => {
            // "RGB_to_LMS not applied, since we are not adapting WB".
            ([[0.0f32; 4]; 4], colormatrix_mul(rgb_to_xyz, mix))
        }
    };
    LoopMatrices {
        rgb_to_xyz_t: colormatrix_transpose(rgb_to_xyz),
        rgb_to_lms_t: colormatrix_transpose(&rgb_to_lms),
        mix_to_xyz_t: colormatrix_transpose(&mix_to_xyz),
        xyz_to_rgb_t: colormatrix_transpose(xyz_to_rgb),
        kind,
    }
}

/// The white-balance step for each non-bypass adaptation, as `_loop_switch` writes it.
#[inline]
fn adapt(t2: [f32; 4], m: &LoopMatrices, piece: &Piece) -> [f32; 4] {
    match m.kind {
        Adaptation::FullBradford => {
            // Kept for completeness; `process` refuses this arm before reaching here.
            let xyz = apply_transposed(&m.rgb_to_xyz_t, &t2);
            let y = xyz[1];
            let mut lms4 = [0.0f32; 4];
            let lms = xyz_to_bradford_lms([xyz[0], xyz[1], xyz[2]]);
            lms4[..3].copy_from_slice(&lms);
            downscale(&mut lms4, y);
            // bradford_adapt_D50(..., full = TRUE): the blue exponent only applies here.
            const D50_LMS: [f32; 3] = [0.996078, 1.020646, 0.818155];
            let mut temp = [0.0f32; 3];
            for c in 0..3 {
                temp[c] = lms4[c] / piece.illuminant[c];
            }
            if temp[2] > 0.0 {
                temp[2] = crt::pow(temp[2], piece.p);
            }
            let mut adapted = [0.0f32; 4];
            for c in 0..3 {
                adapted[c] = D50_LMS[c] * temp[c];
            }
            upscale(&mut adapted, y);
            adapted[3] = lms4[3];
            adapted
        }
        Adaptation::LinearBradford => {
            let lms = apply_transposed(&m.rgb_to_lms_t, &t2);
            const D50_LMS: [f32; 3] = [0.996078, 1.020646, 0.818155];
            let mut out = [0.0f32; 4];
            for c in 0..3 {
                out[c] = D50_LMS[c] * (lms[c] / piece.illuminant[c]);
            }
            out[3] = lms[3];
            out
        }
        Adaptation::Cat16 => {
            // CAT16_adapt_D50 with D = 1, full = TRUE: the multiplication by the D50
            // component happens before the division by the source white.
            let lms = apply_transposed(&m.rgb_to_lms_t, &t2);
            const D50_LMS: [f32; 3] = [0.994535, 1.000997, 0.833036];
            let mut out = [0.0f32; 4];
            for c in 0..3 {
                out[c] = lms[c] * D50_LMS[c] / piece.illuminant[c];
            }
            out[3] = lms[3];
            out
        }
        Adaptation::Xyz => {
            let xyz = apply_transposed(&m.rgb_to_xyz_t, &t2);
            const D50_XYZ_ADAPT: [f32; 3] = [0.9642119944211994, 1.0, 0.8251882845188288];
            let mut out = [0.0f32; 4];
            for c in 0..3 {
                out[c] = xyz[c] * D50_XYZ_ADAPT[c] / piece.illuminant[c];
            }
            out[3] = xyz[3];
            out
        }
        _ => [0.0f32; 4],
    }
}

/// The four buffers the capture contract asks for, one pixel each.
///
/// `adapted` is the white-balanced pixel (pipeline RGB when adaptation is bypassed).
/// `mixed` is XYZ after the 3×3 mix and the optional clip. `gamut` is XYZ after
/// `_gamut_mapping`. `luma` is the working-basis pixel after `_luma_chroma` and the
/// optional clip, before the grey replicate or the trip back to RGB.
#[derive(Clone, Copy, Debug)]
pub struct PixelTaps {
    pub adapted: [f32; 4],
    pub mixed: [f32; 4],
    pub gamut: [f32; 4],
    pub luma: [f32; 4],
}

/// One pixel through `_loop_switch` (channelmixerrgb.c:830-981).
#[inline]
fn pixel(piece: &Piece, m: &LoopMatrices, px: &[f32; 4]) -> [f32; 4] {
    pixel_tapped(piece, m, px, None)
}

#[inline]
fn pixel_tapped(piece: &Piece, m: &LoopMatrices, px: &[f32; 4], mut taps: Option<&mut PixelTaps>) -> [f32; 4] {
    let clip = piece.clip;
    let floor = if clip { 0.0 } else { -f32::MAX };
    let input = {
        let mut v = *px;
        max_nan(&mut v, floor);
        v
    };

    let kind = m.kind;
    // Start in pipeline RGB. The RGB bypass leaves the input untouched.
    let adapted = match kind {
        Adaptation::Rgb | Adaptation::Last => input,
        _ => adapt(input, m, piece),
    };
    if let Some(t) = taps.as_mut() {
        t.adapted = adapted;
    }

    // The 3D mix is always applied, in XYZ.
    let mixed = apply_transposed(&m.mix_to_xyz_t, &adapted);
    let mixed = if clip {
        let mut v = mixed;
        max_nan(&mut v, 0.0);
        v
    } else {
        mixed
    };
    if let Some(t) = taps.as_mut() {
        t.mixed = mixed;
    }
    let mapped = gamut_mapping(&mixed, piece.gamut, clip);
    if let Some(t) = taps.as_mut() {
        t.gamut = mapped;
    }

    // Back to the working basis: LMS or XYZ for an adapted path, pipeline RGB otherwise.
    let basis = match kind {
        Adaptation::FullBradford | Adaptation::LinearBradford | Adaptation::Cat16 | Adaptation::Xyz => {
            let lms = convert_any_xyz_to_lms([mapped[0], mapped[1], mapped[2]], kind);
            [lms[0], lms[1], lms[2], mapped[3]]
        }
        _ => apply_transposed(&m.xyz_to_rgb_t, &mapped),
    };
    let basis = if clip {
        let mut v = basis;
        max_nan(&mut v, 0.0);
        v
    } else {
        basis
    };

    let mixed_luma = luma_chroma(&basis, &piece.saturation, &piece.lightness, piece.version);
    let mixed_luma = if clip {
        let mut v = mixed_luma;
        max_nan(&mut v, 0.0);
        v
    } else {
        mixed_luma
    };
    if let Some(t) = taps.as_mut() {
        t.luma = mixed_luma;
    }

    let mut out;
    if piece.apply_grey {
        // Monochrome: the grey dot uses the current basis (including CAT16 LMS) and the
        // final colour transform is skipped.
        let grey_mix = crt::max(scalar_product(&mixed_luma, &piece.grey), 0.0);
        out = [grey_mix, grey_mix, grey_mix, mixed_luma[3]];
    } else {
        let xyz = match kind {
            Adaptation::FullBradford | Adaptation::LinearBradford | Adaptation::Cat16 | Adaptation::Xyz => {
                let xyz = convert_any_lms_to_xyz([mixed_luma[0], mixed_luma[1], mixed_luma[2]], kind);
                [xyz[0], xyz[1], xyz[2], mixed_luma[3]]
            }
            _ => apply_transposed(&m.rgb_to_xyz_t, &mixed_luma),
        };
        let xyz = if clip {
            let mut v = xyz;
            max_nan(&mut v, 0.0);
            v
        } else {
            xyz
        };
        out = apply_transposed_back(&m.xyz_to_rgb_t, &xyz);
        if clip {
            max_nan(&mut out, 0.0);
        }
    }
    // The alpha lane is a copy of the input's.
    out[3] = px[3];
    out
}

/// The transposed matrices `process` copies out of the work profile at run time, because the
/// work profile is not initialised at commit (channelmixerrgb.c:2139-2148).
#[derive(Clone, Copy, Debug)]
pub struct Profiles {
    /// The work profile's `matrix_in`, row-major RGB → XYZ D50.
    pub rgb_to_xyz: Matrix,
    /// The work profile's `matrix_out`, row-major XYZ D50 → RGB.
    pub xyz_to_rgb: Matrix,
}

/// `process` (channelmixerrgb.c:2114-2292), four-lane RGB only.
///
/// The module requires four channels (`dt_iop_have_required_input_format(4, …)`), so `input`
/// and `output` are expected to be RGBA and are truncated to a whole number of pixels.
///
/// When the piece's illuminant is `CAMERA` the white is re-derived here from the current raw
/// coefficients: a later edit to `temperature` cannot notify this module, so the committed
/// value may be stale (channelmixerrgb.c:2200-2228). Only the LMS white is replaced — the
/// committed adaptation and Bradford exponent stay, as they do in the source.
pub fn process(
    piece: &Piece,
    ctx: &CommitContext,
    profiles: &Profiles,
    input: &[f32],
    output: &mut [f32],
) -> Result<(), Error> {
    match piece.adaptation {
        Adaptation::LinearBradford | Adaptation::Cat16 | Adaptation::Xyz | Adaptation::Rgb => {}
        Adaptation::FullBradford => {
            return Err(Error::NotPorted(
                "non-linear (full) Bradford: the shipped plugin turns downscale_vector's \
                 divides into one rcpps reciprocal plus a Newton step on the packed divisor \
                 (libchannelmixerrgb.dll 0x2860269e8), which the source text does not express",
            ))
        }
        Adaptation::Last => {
            return Err(Error::NotPorted(
                "adaptation 5 (DT_ADAPTATION_LAST): process leaves the buffer untouched",
            ))
        }
    }

    let n = input.len().min(output.len());
    let n = n - n % 4;
    if n == 0 {
        return Ok(());
    }

    let eff = piece_at_process(piece, ctx);
    let m = loop_matrices(&profiles.rgb_to_xyz, &profiles.xyz_to_rgb, &piece.mix, piece.adaptation);
    let out = &mut output[..n];
    let src = &input[..n];
    par_bands_mut(out, 4, 1024, |i0, band| {
        render(&eff, &m, &src[i0 * 4..][..band.len()], band);
    });
    Ok(())
}

fn render(piece: &Piece, m: &LoopMatrices, src: &[f32], dst: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: `available` includes the check for AVX2 and FMA. `process` refuses full Bradford.
    let done = if lx_vmath::available() { unsafe { wide::render(piece, m, src, dst) } } else { 0 };
    #[cfg(not(target_arch = "x86_64"))]
    let done = 0;
    scalar(piece, m, &src[done..], &mut dst[done..]);
}

fn scalar(piece: &Piece, m: &LoopMatrices, src: &[f32], dst: &mut [f32]) {
    for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        dst.copy_from_slice(&pixel(piece, m, &[src[0], src[1], src[2], src[3]]));
    }
}

/// The piece `process` actually runs: CAMERA replaces only the LMS white
/// (channelmixerrgb.c:2200-2228).
pub fn piece_at_process(piece: &Piece, ctx: &CommitContext) -> Piece {
    let mut eff = *piece;
    if piece.illuminant_type == Illuminant::Camera {
        let matrix_ok = ctx.image.map_or(true, |i| i.matrix_correction_supported);
        let custom_wb = white_balance_coeff(&ctx.chroma, matrix_ok);
        if let Some(img) = ctx.image.as_ref() {
            if let Some((x, y)) = find_temperature_from_raw_coeffs(img, Some(custom_wb)) {
                let xyz = illuminant_xy_to_xyz(x, y);
                let lms = convert_any_xyz_to_lms(xyz, piece.adaptation);
                eff.illuminant = [lms[0], lms[1], lms[2], 0.0];
            }
            // Otherwise keep whatever commit_params resolved, "hoping the defaults work".
        }
    }
    eff
}

/// One plane per stage, same length as the input (a whole number of pixels).
#[derive(Clone, Debug)]
pub struct StagePlanes {
    pub adapted: Vec<f32>,
    pub mixed: Vec<f32>,
    pub gamut: Vec<f32>,
    pub luma: Vec<f32>,
}

/// `process`, also writing the four stage taps. The returned planes are what
/// `tools/module_oracle` `cmrgb_taps` records from the same loop.
pub fn process_taps(
    piece: &Piece,
    ctx: &CommitContext,
    profiles: &Profiles,
    input: &[f32],
) -> Result<(Vec<f32>, StagePlanes), Error> {
    match piece.adaptation {
        Adaptation::LinearBradford | Adaptation::Cat16 | Adaptation::Xyz | Adaptation::Rgb => {}
        Adaptation::FullBradford => {
            return Err(Error::NotPorted(
                "non-linear (full) Bradford: the shipped plugin turns downscale_vector's \
                 divides into one rcpps reciprocal plus a Newton step on the packed divisor \
                 (libchannelmixerrgb.dll 0x2860269e8), which the source text does not express",
            ))
        }
        Adaptation::Last => {
            return Err(Error::NotPorted(
                "adaptation 5 (DT_ADAPTATION_LAST): process leaves the buffer untouched",
            ))
        }
    }
    let n = input.len() - input.len() % 4;
    let eff = piece_at_process(piece, ctx);
    let m = loop_matrices(&profiles.rgb_to_xyz, &profiles.xyz_to_rgb, &piece.mix, eff.adaptation);
    let mut out = vec![0.0f32; n];
    let mut adapted = vec![0.0f32; n];
    let mut mixed = vec![0.0f32; n];
    let mut gamut = vec![0.0f32; n];
    let mut luma = vec![0.0f32; n];
    for (i, px) in input[..n].chunks_exact(4).enumerate() {
        let mut tap = PixelTaps {
            adapted: [0.0; 4],
            mixed: [0.0; 4],
            gamut: [0.0; 4],
            luma: [0.0; 4],
        };
        let px = [px[0], px[1], px[2], px[3]];
        out[i * 4..i * 4 + 4].copy_from_slice(&pixel_tapped(&eff, &m, &px, Some(&mut tap)));
        adapted[i * 4..i * 4 + 4].copy_from_slice(&tap.adapted);
        mixed[i * 4..i * 4 + 4].copy_from_slice(&tap.mixed);
        gamut[i * 4..i * 4 + 4].copy_from_slice(&tap.gamut);
        luma[i * 4..i * 4 + 4].copy_from_slice(&tap.luma);
    }
    Ok((
        out,
        StagePlanes { adapted, mixed, gamut, luma },
    ))
}





/// Every lane of the eight-pixel path must return the scalar path's bits.
#[test]
fn eight_pixels_match_one_by_one() {
    let mut random = lx_vmath::testing::Random::new(2);
    // Linear Rec.2020, as in the pipe's work profile.
    let rgb_to_xyz = [[0.6734741, 0.1656514, 0.1251, 0.0], [0.2790276, 0.6753471, 0.0456, 0.0],
        [-0.0019324, 0.0299817, 0.7968512, 0.0], [0.0; 4]];
    let xyz_to_rgb = [[1.6472, -0.39363, -0.23597, 0.0], [-0.68261, 1.64761, 0.01281, 0.0],
        [0.029679, -0.06291, 1.25388, 0.0], [0.0; 4]];
    for case in 0..160 {
        let mut piece = Piece {
            mix: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0; 4]],
            saturation: [0.0; 4], lightness: [0.0; 4], grey: [0.0; 4],
            illuminant: [0.95, 1.02, 0.85, 0.0], p: 1.0,
            gamut: [1.0, 0.0, 0.7, 2.5][case % 4],
            apply_grey: case % 7 == 6,
            clip: case % 3 != 0,
            adaptation: [Adaptation::Cat16, Adaptation::LinearBradford, Adaptation::Xyz, Adaptation::Rgb][case / 4 % 4],
            illuminant_type: Illuminant::Custom,
            version: [Version::V3, Version::V2, Version::V1][case / 16 % 3],
        };
        if case % 5 != 0 {
            for v in piece.mix[..3].iter_mut().flat_map(|r| &mut r[..3]).chain(&mut piece.saturation[..3])
                .chain(&mut piece.lightness[..3]).chain(&mut piece.grey[..3]) {
                *v += random.unit() - 0.5;
            }
        }
        let m = loop_matrices(&rgb_to_xyz, &xyz_to_rgb, &piece.mix, piece.adaptation);
        let input = random.pixels(1 << 14);
        let (mut fast, mut reference) = (vec![1.0; input.len()], vec![2.0; input.len()]);
        render(&piece, &m, &input, &mut fast);
        scalar(&piece, &m, &input, &mut reference);
        lx_vmath::testing::assert_same(&input, &fast, &reference, &format!("{piece:?}"));
    }
}
