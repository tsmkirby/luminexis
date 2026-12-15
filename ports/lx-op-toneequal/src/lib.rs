//! CPU port of darktable 5.6.2 `iop/toneequal.c` — the tone equalizer.
//!
//! Source references are `TE:N` for `iop/toneequal.c`, `LUM:N` for `common/luminance_mask.h`,
//! `FGF:N` for `common/fast_guided_filter.h`, `EIGF:N` for `common/eigf.h`, `BOX:N` for
//! `common/box_filters.cc`, `GAUSS:N` for `common/gaussian.c` and `CHOL:N` for `iop/choleski.h`,
//! all relative to `spikes/s4_dt_build/src/src`.
//!
//! # The oracle
//!
//! `ports/fixtures/toneequal/` holds 22 captures of the installed `libtoneequal.dll`
//! (GCC 16.2.0, MSYS2 UCRT64; `-O3 -fopenmp -mtune=generic -ffast-math -fno-finite-math-only
//! -fexpensive-optimizations -std=c99`, baseline SSE2, no FMA — `build/build.ninja`). Each
//! capture stores the 320,128-byte committed piece, its 80,001-entry LUT, the RGBA input and the
//! RGBA output.
//!
//! Before any Rust was written, every kernel on the path was read back from that DLL's
//! disassembly and the constants were taken from its `.rdata`. The findings that changed the
//! design are recorded at each module, and the two that decided the architecture are:
//!
//! 1. **The filter kernels divide through SSE approximations.** `rcpps` and `rsqrtps` appear at
//!    `variance_analyse._omp_fn.0` `0x1f0ff3dac`, `eigf_blending._omp_fn.0` `0x1f0ff14f0` and
//!    `:152d`, and `apply_linear_blending_w_geomean` `0x1f0ff46c9`. Those instructions are
//!    12-bit approximations with no IEEE-defined result, so no Rust expression denotes what they
//!    compute. `common/box_filters.cc`, `common/gaussian.c`, `common/fast_guided_filter.h` and
//!    `common/eigf.h` are therefore compiled from the darktable source in one translation unit
//!    with the same flags (`src/gcc/`), and called from Rust. This is the second use of that
//!    pattern in the repo; `docs/tasks/P4-11-result.md` records the first and the measurement
//!    that forced it.
//! 2. **Everything whose arithmetic *is* exact is Rust.** The parameter block and its
//!    introspection defaults, `legacy_params`, `commit_params`'s scalar assignments, the band
//!    gains, `modify_roi_in`, the seven luminance estimators, the LUT lookup with its inlined
//!    `roundf`, the mask-display path and the whole dispatch are Rust, so the module's logic is
//!    readable and unit-testable independent of the compiler.
//!
//! # Thread invariance
//!
//! The compiled kernels keep darktable's own OpenMP structure, so their reduction order follows
//! the OpenMP team width — darktable's own behaviour. The Rust kernels partition by geometry
//! (`lx-par` bands), and no Rust kernel's arithmetic depends on which band a row lands in. The
//! `thread_invariance` test pins the Rust half; the compiled half is compared against the same
//! fixtures in both modes, which is the invariant that matters for parity.

// `unsafe` is confined to `native.rs` (the C-ABI declarations for the compiled source) and to the
// handful of call sites in `guided.rs`/`lut.rs`. Every other module is safe Rust.
#![deny(unsafe_op_in_unsafe_fn)]

pub mod apply;
mod boxfilter;
mod crt;
pub mod guided;
pub mod lut;
pub mod mask;
pub mod native;

pub use apply::{apply_toneequalizer, display_luminance_mask, round_half_away};
pub use boxfilter::box_mean;
pub use crt::{cbrt, exp, exp2, log2, pow};
pub use lut::{correction_lut, interpolation_matrix, solve_factors};

/// `#define CHANNELS 9` (`TE:139`): nine bands, -8..0 EV.
pub const CHANNELS: usize = 9;
/// `#define PIXEL_CHAN 8` (`TE:140`): the radial-basis size.
pub const PIXEL_CHAN: usize = 8;
/// `#define LUT_RESOLUTION 10000` (`TE:141`).
pub const LUT_RESOLUTION: usize = 10000;
/// The LUT holds `PIXEL_CHAN * LUT_RESOLUTION + 1` entries (`TE:1232`), inclusive so that the
/// largest index (80000) is addressable.
pub const LUT_LEN: usize = PIXEL_CHAN * LUT_RESOLUTION + 1;

/// `DT_TONEEQ_MIN_EV` (`TE:770`).
pub const MIN_EV: f32 = -8.0;
/// `DT_TONEEQ_MAX_EV` (`TE:771`).
pub const MAX_EV: f32 = 0.0;
/// `MIN_FLOAT` (`TE:131`, `LUM:38`, `FGF:39`) = `exp2f(-16.0f)`; the DLL holds `0x37800000`.
pub const MIN_FLOAT: f32 = 1.525_878_9e-5;
/// `CONTRAST_FULCRUM` (`TE:130`) = `exp2f(-4.0f)`; the DLL holds `0x3d800000`.
pub const CONTRAST_FULCRUM: f32 = 0.0625;

/// `centers_ops` (`TE:143-156`), as the DLL's `.rdata` holds them (`0x1f100d840`): the eight
/// radial-basis centres, 8/7 EV apart.
pub const CENTERS_OPS: [f32; PIXEL_CHAN] = [
    f32::from_bits(0xc100_0000), // -8.0
    f32::from_bits(0xc0db_6db7), // -6.857142925262451
    f32::from_bits(0xc0b6_db6e), // -5.714285850524902
    f32::from_bits(0xc092_4925), // -4.5714287757873535
    f32::from_bits(0xc05b_6db7), // -3.4285714626312256
    f32::from_bits(0xc012_4925), // -2.2857143878936768
    f32::from_bits(0xbf92_4925), // -1.1428571939468384
    f32::from_bits(0x0000_0000), // 0.0
];

/// `centers_params` (`TE:154-157`): one centre per band, -8..0 EV.
pub const CENTERS_PARAMS: [f32; CHANNELS] = [-8.0, -7.0, -6.0, -5.0, -4.0, -3.0, -2.0, -1.0, 0.0];

/// `dt_iop_toneequalizer_filter_t` (`TE:159-167`).
pub mod details {
    pub const NONE: i32 = 0;
    pub const AVG_GUIDED: i32 = 1;
    pub const GUIDED: i32 = 2;
    pub const AVG_EIGF: i32 = 3;
    pub const EIGF: i32 = 4;
}

/// `dt_iop_luminance_mask_method_t` (`LUM:40-50`).
pub mod method {
    pub const MEAN: i32 = 0;
    pub const LIGHTNESS: i32 = 1;
    pub const VALUE: i32 = 2;
    pub const NORM_1: i32 = 3;
    pub const NORM_2: i32 = 4;
    pub const NORM_POWER: i32 = 5;
    pub const GEOMEAN: i32 = 6;
}

/// `dt_iop_toneequalizer_params_t` (`TE:169-189`): eighteen 4-byte fields in declaration order,
/// 72 bytes, alignment 4.
///
/// The nine band sliders run -8 EV to 0 EV in this order. The GUI descriptions attached to them
/// are *shifted* one band down in the source (`noise` is labelled "blacks", `shadows` is labelled
/// "mid-tones"), so the struct member names are authoritative — the dossier and
/// `docs/ui/CONTROLS.md` both record that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub noise: f32,
    pub ultra_deep_blacks: f32,
    pub deep_blacks: f32,
    pub blacks: f32,
    pub shadows: f32,
    pub midtones: f32,
    pub highlights: f32,
    pub whites: f32,
    pub speculars: f32,
    pub blending: f32,
    pub smoothing: f32,
    pub feathering: f32,
    pub quantization: f32,
    pub contrast_boost: f32,
    pub exposure_boost: f32,
    pub details: i32,
    pub method: i32,
    pub iterations: i32,
}

impl Default for Params {
    /// The introspection defaults, as the DLL's `introspection_linear` records them
    /// (`0x1f100b260` per Sol's review): nine zero gains, then `5`, `0x3fb504f3` (`M_SQRT2_F`),
    /// `1`, `0`, `0`, `0`, EIGF (4), NORM_2 (4), `1`.
    fn default() -> Self {
        Self {
            noise: 0.0,
            ultra_deep_blacks: 0.0,
            deep_blacks: 0.0,
            blacks: 0.0,
            shadows: 0.0,
            midtones: 0.0,
            highlights: 0.0,
            whites: 0.0,
            speculars: 0.0,
            blending: 5.0,
            smoothing: f32::from_bits(0x3fb5_04f3),
            feathering: 1.0,
            quantization: 0.0,
            contrast_boost: 0.0,
            exposure_boost: 0.0,
            details: details::EIGF,
            method: method::NORM_2,
            iterations: 1,
        }
    }
}

impl Params {
    pub const BYTES: usize = 72;
    /// `DT_MODULE_INTROSPECTION(2, ...)` (`TE:127`): the current history version.
    pub const VERSION: i32 = 2;

    fn words(&self) -> [u32; 18] {
        [
            self.noise.to_bits(),
            self.ultra_deep_blacks.to_bits(),
            self.deep_blacks.to_bits(),
            self.blacks.to_bits(),
            self.shadows.to_bits(),
            self.midtones.to_bits(),
            self.highlights.to_bits(),
            self.whites.to_bits(),
            self.speculars.to_bits(),
            self.blending.to_bits(),
            self.smoothing.to_bits(),
            self.feathering.to_bits(),
            self.quantization.to_bits(),
            self.contrast_boost.to_bits(),
            self.exposure_boost.to_bits(),
            self.details as u32,
            self.method as u32,
            self.iterations as u32,
        ]
    }

    /// The 72-byte history blob, in declaration order.
    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut out = [0u8; Self::BYTES];
        for (i, w) in self.words().iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let w = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let f = |i: usize| f32::from_bits(w(i));
        Some(Self {
            noise: f(0),
            ultra_deep_blacks: f(4),
            deep_blacks: f(8),
            blacks: f(12),
            shadows: f(16),
            midtones: f(20),
            highlights: f(24),
            whites: f(28),
            speculars: f(32),
            blending: f(36),
            smoothing: f(40),
            feathering: f(44),
            quantization: f(48),
            contrast_boost: f(52),
            exposure_boost: f(56),
            details: w(60) as i32,
            method: w(64) as i32,
            iterations: w(68) as i32,
        })
    }

    /// `get_channels_gains` (`TE:1247-1260`): the nine band offsets in EV, -8..0 order.
    pub fn band_gains(&self) -> [f32; CHANNELS] {
        [
            self.noise,
            self.ultra_deep_blacks,
            self.deep_blacks,
            self.blacks,
            self.shadows,
            self.midtones,
            self.highlights,
            self.whites,
            self.speculars,
        ]
    }
}

/// `legacy_params` (`TE:352-426`). Only v1 exists.
///
/// v1 declares `iterations` before `method`; v2 swapped them and inserted `smoothing` and
/// `quantization`. The migration copies the shared fields, sets `quantization = 0.0f` and
/// `smoothing = M_SQRT2_F`, and reports version 2 with a 72-byte blob. Any other version is the
/// source's `return 1`, i.e. unhandled.
pub fn legacy_params(old: &[u8], version: i32) -> Option<Params> {
    if version != 1 || old.len() < 64 {
        return None;
    }
    let f = |o: usize| f32::from_le_bytes([old[o], old[o + 1], old[o + 2], old[o + 3]]);
    let i = |o: usize| i32::from_le_bytes([old[o], old[o + 1], old[o + 2], old[o + 3]]);
    Some(Params {
        noise: f(0),
        ultra_deep_blacks: f(4),
        deep_blacks: f(8),
        blacks: f(12),
        shadows: f(16),
        midtones: f(20),
        highlights: f(24),
        whites: f(28),
        speculars: f(32),
        blending: f(36),
        feathering: f(40),
        contrast_boost: f(44),
        exposure_boost: f(48),
        details: i(52),
        iterations: i(56),
        method: i(60),
        smoothing: f32::from_bits(0x3fb5_04f3),
        quantization: 0.0,
    })
}

/// `dt_iop_toneequalizer_data_t` (`TE:192-203`), the committed piece.
///
/// Sol's review measured this at 320,128 bytes (`0x4e280`), aligned 64: `factors[8]` at 0, the
/// 80,001-float `correction_lut` at 64, then eleven 4-byte slots at `0x4e244` —
/// `blending, feathering, contrast_boost, exposure_boost, quantization, smoothing, scale` as
/// floats, then `radius, iterations, method, details` as ints. `init_pipe` zero-allocates it
/// (`TE:1645-1658`), so `scale` stays 0: nothing on the CPU path writes it.
#[derive(Clone, Debug)]
pub struct Data {
    pub factors: [f32; PIXEL_CHAN],
    pub correction_lut: Vec<f32>,
    pub blending: f32,
    pub feathering: f32,
    pub contrast_boost: f32,
    pub exposure_boost: f32,
    pub quantization: f32,
    pub smoothing: f32,
    pub scale: f32,
    pub radius: i32,
    pub iterations: i32,
    pub method: i32,
    pub details: i32,
}

impl Data {
    /// The state of a freshly `init_pipe`d piece: all zero (`dt_calloc1_align_type`, `TE:1649`).
    pub fn zeroed() -> Self {
        Self {
            factors: [0.0; PIXEL_CHAN],
            correction_lut: vec![0.0; LUT_LEN],
            blending: 0.0,
            feathering: 0.0,
            contrast_boost: 0.0,
            exposure_boost: 0.0,
            quantization: 0.0,
            smoothing: 0.0,
            scale: 0.0,
            radius: 0,
            iterations: 0,
            method: 0,
            details: 0,
        }
    }

    /// The piece image in the layout Sol's review measured, so a test can compare it against a
    /// capture byte for byte (the LUT comes from the separate `<case>.lut.f32` file).
    pub fn to_piece_bytes(&self) -> Vec<u8> {
        let mut out = vec![0u8; 320_128];
        for (i, f) in self.factors.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&f.to_bits().to_le_bytes());
        }
        for (i, f) in self.correction_lut.iter().enumerate() {
            let o = 64 + i * 4;
            out[o..o + 4].copy_from_slice(&f.to_bits().to_le_bytes());
        }
        let slots: [(usize, u32); 11] = [
            (0x4e244, self.blending.to_bits()),
            (0x4e248, self.feathering.to_bits()),
            (0x4e24c, self.contrast_boost.to_bits()),
            (0x4e250, self.exposure_boost.to_bits()),
            (0x4e254, self.quantization.to_bits()),
            (0x4e258, self.smoothing.to_bits()),
            (0x4e25c, self.scale.to_bits()),
            (0x4e260, self.radius as u32),
            (0x4e264, self.iterations as u32),
            (0x4e268, self.method as u32),
            (0x4e26c, self.details as u32),
        ];
        for (o, w) in slots {
            out[o..o + 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }
}

/// `commit_params` (`TE:1581-1642`) on the headless path.
///
/// The scalar assignments are the DLL's own arithmetic: `blending / 100.0f` becomes a multiply by
/// `0.01f` (`0x1f100dbd0`), `1.f / feathering` stays a `divss`, and both boosts are UCRT
/// `exp2f` calls (`0x1f1005850-0x1f1005920`). The solve and the LUT are the compiled source, see
/// `src/gcc/solve_like.c`.
pub fn commit_params(p: &Params) -> Data {
    let mut d = Data::zeroed();
    d.method = p.method;
    d.details = p.details;
    d.iterations = p.iterations;
    d.smoothing = p.smoothing;
    d.quantization = p.quantization;
    d.blending = p.blending * 0.01;
    d.feathering = 1.0 / p.feathering;
    d.contrast_boost = exp2(p.contrast_boost);
    d.exposure_boost = exp2(p.exposure_boost);
    d.factors = solve_factors(&channels_factors(p), p.smoothing);
    d.correction_lut = correction_lut(d.smoothing, &d.factors);
    d
}

/// `get_channels_factors` (`TE:1262-1276`): the nine EV offsets become linear gains.
pub fn channels_factors(p: &Params) -> [f32; CHANNELS] {
    let mut f = p.band_gains();
    for v in f.iter_mut() {
        *v = exp2(*v);
    }
    f
}

/// `dt_iop_roi_t` (`develop/imageop.h`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    pub scale: f32,
}

impl Roi {
    pub fn new(x: i64, y: i64, width: i64, height: i64, scale: f32) -> Self {
        Self { x, y, width, height, scale }
    }
    pub fn samples(&self) -> usize {
        (self.width.max(0) * self.height.max(0)) as usize
    }
}

/// `modify_roi_in` (`TE:1178-1193`).
///
/// The DLL multiplies `blending` by the ROI scale **before** the piece's largest dimension,
/// subtracts 1, halves and truncates toward zero (`modify_roi_in`, `0x1f10057b0`). It only
/// stores `radius`; `roi_in`'s own fields are left alone (Sol's review, correction 2).
///
/// `piece_dims` is `(piece->iwidth, piece->iheight)` — the buffer the piece was handed, not the
/// full frame. That is why a cropped or preview render filters at its own radius, which is the
/// measured seam behaviour P4-22 recorded and `docs/ports/toneequal.md` ranks as hazard 1.
pub fn modify_roi_in(d: &mut Data, piece_dims: (i64, i64), roi_in: &Roi) {
    let max_size = piece_dims.0.max(piece_dims.1);
    let diameter = d.blending * max_size as f32 * roi_in.scale;
    d.radius = ((diameter - 1.0) / 2.0) as i32;
}

/// Why a call could not be served faithfully.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A path the port does not serve. Nothing is approximated.
    NotPorted(&'static str),
    /// The buffers do not match the ROI, or the ROI says the input is smaller than the output.
    BufferTooSmall,
    /// `piece->colors != 4`: the source returns without writing (`TE:1018`).
    NeedsFourChannels,
    /// A dimension is below what a fixed downsample needs; the source reads through a
    /// zero-sized temporary there (`docs/ports/toneequal.md`, hazard 1).
    DegenerateGeometry,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotPorted(what) => write!(f, "not ported: {what}"),
            Error::BufferTooSmall => write!(f, "buffer too small for the ROI"),
            Error::NeedsFourChannels => write!(f, "toneequal needs four channels"),
            Error::DegenerateGeometry => write!(f, "image smaller than the filter downsample"),
        }
    }
}

impl std::error::Error for Error {}

/// `toneeq_process` (`TE:990-1175`), headless: no GUI caches, no mask display.
///
/// `input` and `output` are `roi`-sized RGBA buffers. `roi_in` must be at least as large as
/// `roi_out` (`TE:1014-1015`); the port reads the first `roi_out`-sized region of the input, which
/// is what the source's index arithmetic does when the two are equal and is the only case the
/// fixtures exercise. A larger `roi_in` needs an explicit crop, exactly as Sol's review says.
pub fn process(d: &Data, input: &[f32], output: &mut [f32], roi: &Roi) -> Result<(), Error> {
    let width = roi.width.max(0) as usize;
    let height = roi.height.max(0) as usize;
    if width == 0 || height == 0 {
        return Ok(());
    }
    let num_elem = width * height;
    if input.len() < num_elem * 4 || output.len() < num_elem * 4 {
        return Err(Error::BufferTooSmall);
    }

    let mut luminance = vec![0.0f32; num_elem];
    mask::compute_luminance_mask(input, width, height, d, &mut luminance)?;
    apply::apply_toneequalizer(input, &luminance, output, num_elem, &d.correction_lut);
    Ok(())
}
