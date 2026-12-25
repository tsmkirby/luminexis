//! CPU port of darktable 5.6.2 `iop/demosaic.c` for the RCD Bayer path.
//!
//! Source references are `DM:N` for `iop/demosaic.c`, `rcd.c:N` and `ppg.c:N` for
//! `iop/demosaicing/{rcd,ppg}.c`, `basics.c:N` for `iop/demosaicing/basics.c`, all
//! relative to `spikes/s4_dt_build/src/src`.
//!
//! # Scope
//!
//! Ported and covered by the fixture oracle at tolerance 0:
//!
//! - the parameter block (v6), `legacy_params` v2-v5 (DM:340-465) and `commit_params`
//!   (DM:1357-1458) as pure data, including the sensor/method reconciliation, the
//!   `cs_iter` transform and the option clearing;
//! - the `process` dispatcher (DM:641-903): the `< 16` VNG fallback decision, the
//!   full-scale decision, the passthrough/direct/dual/capture gates, and the ordering of
//!   the primary algorithm, capture, dual, mask and colour smoothing;
//! - `rcd_demosaic` (rcd.c:119-392) with its 112x112 tiling, and `demosaic_ppg`
//!   (ppg.c:19-222) which supplies the border ring and is the whole algorithm when the
//!   history asks for PPG;
//! - `passthrough_monochrome` and `passthrough_color` (passthrough.c:20-59);
//! - `color_smoothing` (basics.c:92-147);
//! - `green_equilibration_lavg` (basics.c:148-197);
//! - `demosaic_box3` (rcd.c:86-117) for the detail-mask display.
//!
//! Regular Bayer VNG4, RCD dual and AMaZE dual use the shared VNG and dual-blend implementations
//! in lx-op-demosaic-xtrans.
//! LMMSE and AMaZE match darktable 5.6.2 at 32 OpenMP threads with a static schedule.
//!
//! Still outside this CPU dispatcher: X-Trans VNG,
//! Markesteijn and FDC (xtrans.c), capture sharpening (capture.c), `green_equilibration_favg`
//! (basics.c:199-234, whose `f64` sums are reduced in OpenMP thread order), the
//! X-Trans approximate-zoom kernel, `clip_and_zoom_roi` following full demosaic, the
//! Scharr detail mask, four-colour Bayer and true-monochrome sensor plumbing.
//!
//! # Environment
//!
//! In: one `f32` per CFA site (RAW). Out: four `f32` lanes per site (camera RGB, `.w` = 0).
//! Nothing here consults the working profile. `roi_in` must be at the input origin and at
//! the same scale as `roi_out`, which is what the captured fixtures present.

#![deny(unsafe_code)]

mod amaze;
pub mod basics;
mod lmmse;
mod omp32;
pub use lmmse::lmmse_gamma_tables;
pub mod ppg;
pub mod preview;
pub mod rcd;
#[allow(unsafe_code)]
mod simd;
mod rcp_table;

/// Intel SSE reciprocal estimate followed by the Newton step GCC emits for
/// packed division in the pinned darktable build.
pub fn intel_sse_reciprocal_refined(value: f32) -> f32 {
    rcp_table::newton(value, rcp_table::rcpss(value))
}

/// `DT_DEMOSAIC_XTRANS` (DM:52).
pub const XTRANS_BIT: i32 = 1024;
/// `DT_DEMOSAIC_DUAL` (DM:53).
pub const DUAL_BIT: i32 = 2048;

/// `dt_iop_demosaic_method_t` (DM:55-76).
pub mod method {
    pub const PPG: i32 = 0;
    pub const AMAZE: i32 = 1;
    pub const VNG4: i32 = 2;
    pub const PASSTHROUGH_MONOCHROME: i32 = 3;
    pub const PASSTHROUGH_COLOR: i32 = 4;
    pub const RCD: i32 = 5;
    pub const LMMSE: i32 = 6;
    pub const MONO: i32 = 7;
    pub const VNG: i32 = 1024;
    pub const MARKESTEIJN: i32 = 1025;
    pub const MARKESTEIJN_3: i32 = 1026;
    pub const PASSTHR_MONOX: i32 = 1027;
    pub const FDC: i32 = 1028;
    pub const PASSTHR_COLORX: i32 = 1029;
    pub const RCD_DUAL: i32 = 2048 | 5;
    pub const AMAZE_DUAL: i32 = 2048 | 1;
    pub const MARKEST3_DUAL: i32 = 2048 | 1026;
}

/// `dt_iop_demosaic_greeneq_t` (DM:116-121).
pub mod greeneq {
    pub const NO: i32 = 0;
    pub const LOCAL: i32 = 1;
    pub const FULL: i32 = 2;
    pub const BOTH: i32 = 3;
}

/// `dt_iop_demosaic_smooth_t` (DM:123-132).
pub mod smooth {
    pub const OFF: i32 = 0;
}

/// `dt_iop_demosaic_params_t` (DM:144-157): twelve consecutive 4-byte fields, 48 bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub green_eq: i32,
    pub median_thrs: f32,
    pub color_smoothing: i32,
    pub demosaicing_method: i32,
    pub lmmse_refine: i32,
    pub dual_thrs: f32,
    pub cs_radius: f32,
    pub cs_thrs: f32,
    pub cs_boost: f32,
    pub cs_iter: i32,
    pub cs_center: f32,
    pub cs_enabled: bool,
}

impl Default for Params {
    /// The introspection defaults (DM:144-157). `cs_thrs` ships as 0.40; the GUI replaces
    /// it per image with `_get_variance_threshold`, which is image analysis and not part of
    /// `commit_params`.
    fn default() -> Self {
        Self {
            green_eq: greeneq::NO,
            median_thrs: 0.0,
            color_smoothing: smooth::OFF,
            demosaicing_method: method::RCD,
            lmmse_refine: 1,
            dual_thrs: 0.2,
            cs_radius: 0.0,
            cs_thrs: 0.40,
            cs_boost: 0.0,
            cs_iter: 8,
            cs_center: 0.0,
            cs_enabled: false,
        }
    }
}

impl Params {
    pub const BYTES: usize = 48;

    fn words(&self) -> [u32; 12] {
        [
            self.green_eq as u32,
            self.median_thrs.to_bits(),
            self.color_smoothing as u32,
            self.demosaicing_method as u32,
            self.lmmse_refine as u32,
            self.dual_thrs.to_bits(),
            self.cs_radius.to_bits(),
            self.cs_thrs.to_bits(),
            self.cs_boost.to_bits(),
            self.cs_iter as u32,
            self.cs_center.to_bits(),
            u32::from(self.cs_enabled),
        ]
    }

    /// The 48-byte history blob `commit_params` is handed.
    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut out = [0u8; Self::BYTES];
        for (i, w) in self.words().iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// Inverse of [`Params::to_bytes`]; `None` on a short slice.
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let w = |i: usize| u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
        let f = |i: usize| f32::from_bits(w(i));
        Some(Self {
            green_eq: w(0) as i32,
            median_thrs: f(1),
            color_smoothing: w(2) as i32,
            demosaicing_method: w(3) as i32,
            lmmse_refine: w(4) as i32,
            dual_thrs: f(5),
            cs_radius: f(6),
            cs_thrs: f(7),
            cs_boost: f(8),
            cs_iter: w(9) as i32,
            cs_center: f(10),
            cs_enabled: w(11) != 0,
        })
    }
}

/// `dt_iop_demosaic_data_t` (DM:245-260): 152 bytes on x64.
///
/// The field order is the committed one, not the parameter one: `color_smoothing` follows
/// `green_eq`, `median_thrs` comes after `lmmse_refine`, and `CAM_to_RGB` sits between them
/// and the capture-sharpening block. The committed struct is what the fixture captures
/// store, so the port keeps both layouts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub green_eq: i32,
    pub color_smoothing: i32,
    pub demosaicing_method: i32,
    pub lmmse_refine: i32,
    pub median_thrs: f32,
    /// `dt_colorspaces_conversion_matrices_rgb(...)` for a four-colour Bayer sensor
    /// (DM:1447-1458). Supplied from the camera calibration on four-colour sensors.
    pub cam_to_rgb: [[f64; 4]; 3],
    pub dual_thrs: f32,
    pub cs_radius: f32,
    pub cs_thrs: f32,
    pub cs_boost: f32,
    pub cs_iter: i32,
    pub cs_center: f32,
    pub cs_enabled: bool,
    /// `piece->process_cl_ready` as `commit_params` leaves it.
    pub process_cl_ready: bool,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            green_eq: greeneq::NO,
            color_smoothing: smooth::OFF,
            demosaicing_method: method::RCD,
            lmmse_refine: 1,
            median_thrs: 0.0,
            cam_to_rgb: [[0.0; 4]; 3],
            dual_thrs: 0.2,
            cs_radius: 0.0,
            cs_thrs: 0.4,
            cs_boost: 0.0,
            cs_iter: 8,
            cs_center: 0.0,
            cs_enabled: false,
            process_cl_ready: true,
        }
    }
}

impl Data {
    pub const BYTES: usize = 152;

    /// The 152-byte committed blob, laid out field by field as the C struct is.
    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut out = [0u8; Self::BYTES];
        let put = |out: &mut [u8; Self::BYTES], off: usize, w: u32| {
            out[off..off + 4].copy_from_slice(&w.to_le_bytes());
        };
        put(&mut out, 0, self.green_eq as u32);
        put(&mut out, 4, self.color_smoothing as u32);
        put(&mut out, 8, self.demosaicing_method as u32);
        put(&mut out, 12, self.lmmse_refine as u32);
        put(&mut out, 16, self.median_thrs.to_bits());
        for (r, row) in self.cam_to_rgb.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                let off = 24 + (r * 4 + c) * 8;
                out[off..off + 8].copy_from_slice(&v.to_le_bytes());
            }
        }
        put(&mut out, 120, self.dual_thrs.to_bits());
        put(&mut out, 124, self.cs_radius.to_bits());
        put(&mut out, 128, self.cs_thrs.to_bits());
        put(&mut out, 132, self.cs_boost.to_bits());
        put(&mut out, 136, self.cs_iter as u32);
        put(&mut out, 140, self.cs_center.to_bits());
        put(&mut out, 144, u32::from(self.cs_enabled));
        out
    }

    /// The method the pipe dispatches on (`demosaicing_method & ~DT_DEMOSAIC_DUAL`).
    pub fn method(&self) -> i32 {
        self.demosaicing_method & !DUAL_BIT
    }

    /// Decode a captured 152-byte blob with the C struct's layout.
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let w = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let f = |o: usize| f32::from_bits(w(o));
        let d = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        Some(Self {
            green_eq: w(0) as i32,
            color_smoothing: w(4) as i32,
            demosaicing_method: w(8) as i32,
            lmmse_refine: w(12) as i32,
            median_thrs: f(16),
            cam_to_rgb: core::array::from_fn(|r| core::array::from_fn(|c| d(24 + (r * 4 + c) * 8))),
            dual_thrs: f(120),
            cs_radius: f(124),
            cs_thrs: f(128),
            cs_boost: f(132),
            cs_iter: w(136) as i32,
            cs_center: f(140),
            cs_enabled: w(144) != 0,
            process_cl_ready: true,
        })
    }
}

/// `legacy_params` (DM:340-465) for versions 2-5, byte-exact.
///
/// The old structs are plain 4-byte fields, so each branch is `memcpy` of a prefix followed
/// by the field assignments the source makes. v3's `color_smoothing` is a `uint32_t` in the
/// source's own typedef and lands in the same slot.
pub fn legacy_params(old: &[u8], version: i32) -> Option<(Params, i32)> {
    let f = |o: usize| -> Option<f32> {
        if old.len() < o + 4 {
            return None;
        }
        Some(f32::from_le_bytes([old[o], old[o + 1], old[o + 2], old[o + 3]]))
    };
    let i = |o: usize| -> Option<i32> {
        if old.len() < o + 4 {
            return None;
        }
        Some(i32::from_le_bytes([old[o], old[o + 1], old[o + 2], old[o + 3]]))
    };
    match version {
        // v2: green_eq, median_thrs. The branch assigns every v4 field explicitly.
        2 => Some((
            Params {
                green_eq: i(0)?,
                median_thrs: f(4)?,
                color_smoothing: smooth::OFF,
                demosaicing_method: method::PPG,
                lmmse_refine: 1,
                dual_thrs: 0.20,
                ..Params::default()
            },
            4,
        )),
        // v3: green_eq, median_thrs, color_smoothing, demosaicing_method, lmmse_refine.
        // `memcpy(n, o, sizeof *o)` then `dual_thrs = 0.20f`, so v4's v5-only fields do not
        // exist yet.
        3 => Some((
            Params {
                green_eq: i(0)?,
                median_thrs: f(4)?,
                color_smoothing: i(8)?,
                demosaicing_method: i(12)?,
                lmmse_refine: i(16)?,
                dual_thrs: 0.20,
                cs_radius: 0.0,
                cs_thrs: 0.4,
                cs_boost: 0.0,
                cs_iter: 0,
                cs_center: 0.0,
                cs_enabled: false,
            },
            4,
        )),
        // v4 -> v5: the capture block appears with `cs_iter = 0`.
        4 => Some((
            Params {
                green_eq: i(0)?,
                median_thrs: f(4)?,
                color_smoothing: i(8)?,
                demosaicing_method: i(12)?,
                lmmse_refine: i(16)?,
                dual_thrs: f(20)?,
                cs_radius: 0.0,
                cs_thrs: 0.4,
                cs_boost: 0.0,
                cs_iter: 0,
                cs_center: 0.0,
                cs_enabled: false,
            },
            5,
        )),
        // v5 -> v6: `cs_iter = o->cs_iter > 0 ? o->cs_iter : 8`, `cs_enabled = o->cs_iter > 0`.
        5 => {
            let iter = i(36)?;
            let it = if iter > 0 { iter } else { 8 };
            Some((
                Params {
                    green_eq: i(0)?,
                    median_thrs: f(4)?,
                    color_smoothing: i(8)?,
                    demosaicing_method: i(12)?,
                    lmmse_refine: i(16)?,
                    dual_thrs: f(20)?,
                    cs_radius: f(24)?,
                    cs_thrs: f(28)?,
                    cs_boost: f(32)?,
                    cs_iter: it,
                    cs_center: f(40)?,
                    cs_enabled: iter > 0,
                },
                6,
            ))
        }
        _ => None,
    }
}

/// The image facts `commit_params` branches on (DM:1357-1458).
#[derive(Clone, Copy, Debug)]
pub struct CommitCtx {
    /// `pipe->image.buf_dsc.filters`: `9` marks X-Trans, `0` a filterless RAW.
    pub image_filters: u32,
    /// `img->flags & DT_IMAGE_4BAYER`.
    pub is_4bayer: bool,
    /// `dt_image_is_mono_sraw(img)`.
    pub true_monochrome: bool,
    /// `dt_image_is_raw(img)`; a non-RAW disables the piece.
    pub is_raw: bool,
}

impl CommitCtx {
    /// A Bayer sensor, which is all the captured fixtures use.
    pub fn bayer(image_filters: u32) -> Self {
        Self { image_filters, is_4bayer: false, true_monochrome: false, is_raw: true }
    }
}

/// `commit_params` (DM:1357-1458).
///
/// Returns the committed data and the two pipe flags the source sets as side effects
/// (`piece->enabled`, `piece->process_cl_ready`).
pub fn commit_params(p: &Params, ctx: &CommitCtx) -> (Data, bool) {
    let mut d = Data {
        green_eq: p.green_eq,
        color_smoothing: p.color_smoothing,
        demosaicing_method: p.demosaicing_method,
        lmmse_refine: p.lmmse_refine,
        median_thrs: p.median_thrs,
        cam_to_rgb: [[0.0; 4]; 3],
        dual_thrs: p.dual_thrs,
        cs_radius: p.cs_radius,
        cs_thrs: p.cs_thrs,
        cs_boost: p.cs_boost,
        cs_iter: 0,
        cs_center: p.cs_center,
        cs_enabled: p.cs_enabled,
        process_cl_ready: true,
    };
    let enabled = ctx.is_raw || ctx.true_monochrome;
    // "magic function to have CS iterations with fine granularity for values <= 11 and then
    // rising up to 50" (DM:1380): `f32` `powf`, then a truncating cast.
    d.cs_iter = p.cs_iter + (0.000065f32 * (p.cs_iter as f32).powf(4.0)) as i32;

    let mut use_method = p.demosaicing_method;
    let xmethod = use_method & XTRANS_BIT != 0;
    let is_dual = use_method & DUAL_BIT != 0;
    let bayer4 = ctx.is_4bayer;
    let bayer = ctx.image_filters != 9 && !bayer4 && !ctx.true_monochrome;
    let xtrans = ctx.image_filters == 9;
    // Computed on the *requested* method, before the reconciliation below (DM:1387-1388).
    let passing =
        use_method == method::PASSTHROUGH_MONOCHROME || use_method == method::PASSTHROUGH_COLOR;

    if bayer && xmethod {
        use_method = if is_dual { method::RCD_DUAL } else { method::RCD };
    }
    if xtrans && !xmethod {
        use_method = if is_dual { method::MARKEST3_DUAL } else { method::MARKESTEIJN };
    }
    if bayer4 && !passing {
        use_method = method::VNG4;
    }
    if ctx.true_monochrome {
        use_method = method::MONO;
    }

    if use_method == method::PASSTHR_MONOX {
        use_method = method::PASSTHROUGH_MONOCHROME;
    }
    if use_method == method::PASSTHR_COLORX {
        use_method = method::PASSTHROUGH_COLOR;
    }

    if use_method != method::PPG {
        d.median_thrs = 0.0;
    }
    if d.green_eq < greeneq::NO || d.green_eq > greeneq::BOTH {
        d.green_eq = greeneq::NO;
    }
    if passing || !bayer {
        d.green_eq = greeneq::NO;
    }
    if passing || bayer4 || ctx.true_monochrome {
        d.color_smoothing = smooth::OFF;
    }
    if use_method & DUAL_BIT != 0 {
        d.color_smoothing = smooth::OFF;
    }
    d.demosaicing_method = use_method;

    // "as some demosaicers don't have OpenCL implementations" (DM:1424-1441).
    d.process_cl_ready = !matches!(
        d.demosaicing_method,
        method::AMAZE | method::LMMSE | method::AMAZE_DUAL | method::FDC
    );
    if bayer4 {
        // "4Bayer images not implemented in OpenCL yet" (DM:1443-1458). The camera matrix
        // needs the LCMS profile path; the port leaves it zero and reports the gap.
        d.process_cl_ready = false;
    }
    (d, enabled)
}

/// `dt_iop_roi_t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    pub scale: f32,
}

impl Roi {
    pub fn new(x: i64, y: i64, width: i64, height: i64) -> Self {
        Self { x, y, width, height, scale: 1.0 }
    }
    pub fn samples(&self) -> usize {
        (self.width.max(0) * self.height.max(0)) as usize
    }
}

/// `modify_roi_out` (DM:496-505): the output origin is reset, everything else is copied.
pub fn modify_roi_out(roi_in: &Roi) -> Roi {
    Roi { x: 0, y: 0, ..*roi_in }
}

/// `modify_roi_in` (DM:507-521).
///
/// The shipped demosaic module computes one f32 reciprocal and multiplies
/// each coordinate and extent before truncating. Rounding the reciprocal can
/// change the sensor extent by a pixel at some Fit scales.
pub fn modify_roi_in(roi_out: &Roi) -> Roi {
    let inv_scale = 1.0 / roi_out.scale;
    let unscale = |v: i64| (v as f32 * inv_scale) as i64;
    Roi {
        x: unscale(roi_out.x).max(0),
        y: unscale(roi_out.y).max(0),
        width: unscale(roi_out.width).max(8),
        height: unscale(roi_out.height).max(8),
        scale: 1.0,
    }
}

/// `dt_dev_tiling_t` for demosaic's `_tiling_requirements` (DM:522-639).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiling {
    pub overlap: i32,
    pub valid_rows: i32,
    pub tile_height: i32,
    pub num_tiles: i32,
    pub perpix: i32,
    pub border: i32,
}

/// `_tiling_requirements` (DM:522-639) with the byte counts the source computes.
///
/// `avail` is `dt_get_available_mem()` (or the device size) minus the in/out buffers, the
/// temporary output, the green buffer and the dual planes; `height` is `roi_in->height`.
pub fn tiling_requirements(
    method: i32,
    gpu: bool,
    dual: bool,
    greens: bool,
    direct: bool,
    capture: bool,
    width: i64,
    height: i64,
    avail: i64,
    filters: u32,
) -> Option<Tiling> {
    let psize = 4 * width * height;
    let mut avail = avail;
    if !direct {
        avail -= psize * 4;
    }
    if greens {
        avail -= psize;
    }
    let untiled_avail = if dual { avail - psize * 5 } else { avail };

    let (mut perpix, mut border) = (4i32, 8i32);
    match method {
        method::MARKESTEIJN_3 => {
            perpix = 48;
            border = 18;
        }
        method::MARKESTEIJN | method::FDC => {
            perpix = 25;
            border = 12;
        }
        method::RCD => {
            perpix = if gpu { 10 } else { 2 };
            border = 10;
        }
        method::LMMSE => {
            perpix = 2;
            border = 10;
        }
        method::PPG => {
            perpix = 4;
            border = 8;
        }
        method::AMAZE => {
            perpix = 2;
            border = 6;
        }
        method::VNG4 | method::VNG => {
            perpix = 4;
            border = 6;
        }
        method::MONO => {
            perpix = 1;
            border = 0;
        }
        method::PASSTHROUGH_MONOCHROME
        | method::PASSTHROUGH_COLOR
        | method::PASSTHR_MONOX
        | method::PASSTHR_COLORX => {
            perpix = 1;
            border = 0;
        }
        _ => {}
    }
    if capture {
        perpix = perpix.max(6);
        border = border.max(18);
    }
    let per_row = perpix as i64 * 4 * width;
    if per_row <= 0 || height <= 0 {
        return None;
    }
    let max_rows = avail / per_row / if gpu { 5 } else { 4 };
    let untiled_max_rows = untiled_avail / per_row;
    if untiled_max_rows >= height {
        return None;
    }
    let vsnapper = if filters == 9 { 6 } else { 2 };
    let t_height = (vsnapper * (max_rows / vsnapper)) as i32;
    let v_height = t_height - 2 * border;
    if v_height <= 0 {
        return Some(Tiling { overlap: border, valid_rows: v_height, tile_height: t_height, num_tiles: 0, perpix, border });
    }
    let n_tiles = ((height as i32 + v_height - 1) / v_height) as i32;
    Some(Tiling { overlap: border, valid_rows: v_height, tile_height: t_height, num_tiles: n_tiles, perpix, border })
}

/// `fc` (develop/imageop_math.h:153): the dcraw CFA id of a global pixel, `0..3`.
///
/// The packed word is a 2x8 matrix, so the row term is `(row << 1) & 14`: a four-row cycle.
#[inline]
pub fn fc(filters: u32, row: i64, col: i64) -> usize {
    let r = ((row as u64) << 1 & 14) as u32;
    let c = (col as u64 & 1) as u32;
    ((filters >> ((r + c) << 1)) & 3) as usize
}

/// `fcol` (develop/imageop_math.h:211) for a Bayer word.
#[inline]
pub fn fcol_bayer(filters: u32, row: i64, col: i64) -> usize {
    fc(filters, row, col)
}

/// `FCNxtrans` (develop/imageop_math.h:196).
#[inline]
pub fn fc_xtrans(xtrans: &[[u8; 6]; 6], row: i64, col: i64) -> usize {
    xtrans[(row + 600).rem_euclid(6) as usize][(col + 600).rem_euclid(6) as usize] as usize
}

/// `dt_iop_get_processed_maximum` (develop/imageop_math.h:164): `fmaxf(1.0f, max3f(pm))`.
///
/// `max3f` takes the three *colour* lanes, as the C helper does, so lane 3 never enters.
pub fn processed_maximum(pm: &[f32; 4]) -> f32 {
    pm[0].max(pm[1]).max(pm[2]).max(1.0)
}

/// `dt_iop_get_processed_minimum` (develop/imageop_math.h:169).
pub fn processed_minimum(pm: &[f32; 4]) -> f32 {
    pm[0].min(pm[1]).min(pm[2]).max(1.0)
}

/// Why a call could not be served faithfully.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A method, mode or geometry whose implementation is not ported. Nothing is
    /// approximated.
    NotPorted(&'static str),
    /// The buffers are smaller than the ROIs claim.
    BufferTooSmall,
    /// `roi_in`/`roi_out` are not at the same scale, or the output needs resampling.
    Scaled,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotPorted(what) => write!(f, "not ported: {what}"),
            Error::BufferTooSmall => write!(f, "buffer too small for the ROI"),
            Error::Scaled => write!(f, "output needs resampling"),
        }
    }
}

impl std::error::Error for Error {}

/// Pipe state `process` reads (DM:641-903).
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    /// `piece->filters`: the CFA word aligned to `roi_in` by `dt_dev_prepare_piece_cfa`.
    pub filters: u32,
    /// `piece->xtrans`, likewise aligned. Only `passthrough_color` and X-Trans read it.
    pub xtrans: [[u8; 6]; 6],
    /// `pipe->dsc.processed_maximum`.
    pub processed_maximum: [f32; 4],
    /// `img->exif_iso`, for the local green-equilibration threshold (DM:776).
    pub exif_iso: i32,
    /// `dt_pipe_is_fast(pipe)`.
    pub fast_pipe: bool,
    /// `dt_pipe_is_preview(pipe)`.
    pub preview_pipe: bool,
    /// `dt_pipe_is_full(pipe)`.
    pub full_pipe: bool,
    /// `dt_pipe_is_thumb(pipe)`, with `_get_thumb_quality(roi_out->width, roi_out->height)`
    /// (DM:263-270) as its answer. Separate from `fast_pipe`, because `_demosaic_full` asks the
    /// two different questions (DM:281-287).
    pub thumb_pipe: bool,
    pub thumb_high_quality: bool,
    /// `pipe->want_detail_mask`.
    pub want_detail_mask: bool,
    /// White balance already applied to the mosaic, when enabled upstream.
    pub white_balance: Option<[f32; 3]>,
    /// Display the dual threshold mask in the fourth lane.
    pub show_dual_mask: bool,
    /// `pipe->mask_display == DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU`.
    pub mask_passthru: bool,
}

impl Ctx {
    /// A full-pipe render at unit scale with the mask displays off.
    pub fn full(filters: u32) -> Self {
        Self {
            filters,
            xtrans: [[0; 6]; 6],
            processed_maximum: [1.0; 4],
            exif_iso: 100,
            fast_pipe: false,
            preview_pipe: false,
            full_pipe: true,
            thumb_pipe: false,
            thumb_high_quality: true,
            want_detail_mask: false,
            white_balance: None,
            show_dual_mask: false,
            mask_passthru: false,
        }
    }

    /// `dt_pipe_no_mask_display(pipe)`: true unless a mask is being displayed. The port has
    /// no mask display state beyond `mask_passthru`, and the GUI mask toggles are off.
    pub fn no_masking(&self) -> bool {
        !self.mask_passthru
    }
}

/// `_demosaic_full` (DM:273-289).
///
/// `thumb_high_quality` is `_get_thumb_quality(roi_out->width, roi_out->height)` (DM:263-270),
/// which the pipe asks only when the pipe is a thumbnail.
pub fn demosaic_full(ctx: &Ctx, is_4bayer: bool, true_monochrome: bool, roi_out: &Roi) -> bool {
    if is_4bayer || true_monochrome || ctx.want_detail_mask {
        return true;
    }
    if ctx.thumb_pipe {
        return ctx.thumb_high_quality;
    }
    if ctx.preview_pipe {
        return roi_out.scale > if ctx.filters == 9 { 0.667 } else { 0.5 };
    }
    true
}

/// What `process` did, so a caller can carry the side effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The primary method selected after the `< 16` fallback.
    pub method: i32,
    /// `true` when the result is the approximate-zoom resample.
    pub approximate_zoom: bool,
    /// `true` when the output is in camera RGB (always, for the ported paths).
    pub camera_rgb: bool,
}

/// `process` (DM:641-903) for the CPU.
///
/// `input` is one `f32` per `roi_in` sample of a CFA mosaic. `output` is four lanes per
/// `roi_out` sample. Full demosaic currently requires identical input and output
/// sizes and scales. Reduced-resolution Bayer preview uses the output scale.
pub fn process(
    d: &Data,
    ctx: &Ctx,
    img: &ImgFacts,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
) -> Result<Outcome, Error> {
    let width = roi_in.width.max(0) as usize;
    let height = roi_in.height.max(0) as usize;
    let ow = roi_out.width.max(0) as usize;
    let oh = roi_out.height.max(0) as usize;
    if input.len() < width * height || output.len() < ow * oh * 4 {
        return Err(Error::BufferTooSmall);
    }
    let filters = ctx.filters;
    let is_xtrans = filters == 9;
    let is_4bayer = img.is_4bayer;
    let true_monochrome = img.true_monochrome;

    let demosaicing_method = d.demosaicing_method;
    let mut meth = demosaicing_method & !DUAL_BIT;

    // (DM:672-674) anything below 16 pixels falls back to VNG on both sensors.
    if (width < 16 || height < 16)
        && meth != method::PASSTHROUGH_MONOCHROME
        && meth != method::PASSTHROUGH_COLOR
    {
        meth = if is_xtrans { method::VNG } else { method::VNG4 };
    }

    // (DM:661) the approximate-zoom branch takes the clip-and-zoom kernels.
    if !demosaic_full(ctx, is_4bayer, true_monochrome, roi_out) {
        if is_xtrans {
            return Err(Error::NotPorted("X-Trans approximate-zoom clip and zoom"));
        }
        let monochrome = matches!(meth, method::PASSTHROUGH_MONOCHROME | method::PASSTHROUGH_COLOR);
        preview::clip_and_zoom(output, input, roi_in, roi_out, filters, monochrome)?;
        return Ok(Outcome { method: meth, approximate_zoom: true, camera_rgb: true });
    }

    let run_fast = ctx.fast_pipe || ctx.preview_pipe;
    let demosaic_mask = ctx.mask_passthru;
    let no_masking = ctx.no_masking();
    let dual = demosaicing_method & DUAL_BIT != 0 && !run_fast && !demosaic_mask;
    let direct = ow == width && oh == height && (roi_in.scale - roi_out.scale).abs() <= 1e-8;
    let passthru = meth == method::PASSTHROUGH_MONOCHROME || meth == method::PASSTHROUGH_COLOR;
    let do_capture = !passthru && !is_4bayer && !run_fast && d.cs_enabled;
    // `is_bayer` in the source excludes four-colour Bayer and true monochrome (DM:665).
    let is_bayer = !is_4bayer && !is_xtrans && filters != 0 && !true_monochrome;
    let greens = is_bayer && d.green_eq != greeneq::NO && no_masking && !run_fast && !true_monochrome;

    if !direct {
        return Err(Error::NotPorted("clip_and_zoom_roi for a scaled output"));
    }
    if do_capture {
        return Err(Error::NotPorted("capture sharpening (capture.c)"));
    }
    if ctx.want_detail_mask {
        return Err(Error::NotPorted("Scharr detail mask"));
    }

    let procmax = processed_maximum(&ctx.processed_maximum);
    let out = &mut output[..ow * oh * 4];

    // (DM:770-804) green equilibration replaces the algorithm's input.
    //
    // `green_equilibration_lavg` uses `DT_OMP_FOR` with no reduction and writes only the
    // pixel each iteration reads, so row-major order reproduces it exactly and it is ported.
    // `green_equilibration_favg` reduces two `double` sums inside
    // `DT_OMP_FOR(reduction(+ : sum1, sum2))` (basics.c:213-221), so the ratio it produces
    // depends on the capture's OpenMP thread order; the port refuses FULL and BOTH rather
    // than pick an order. No captured fixture asks for either.
    let mut green_buf: Vec<f32> = Vec::new();
    let src: &[f32] = if greens {
        match d.green_eq {
            greeneq::LOCAL => {
                let threshold = 0.0001f32 * ctx.exif_iso as f32;
                green_buf.resize(width * height, 0.0);
                basics::green_equilibration_lavg(&mut green_buf, input, width, height, filters, threshold);
                &green_buf
            }
            greeneq::FULL => return Err(Error::NotPorted("green_equilibration_favg (f64 OpenMP reduction)")),
            greeneq::BOTH => return Err(Error::NotPorted("green_equilibration_favg (f64 OpenMP reduction)")),
            _ => input,
        }
    } else {
        input
    };

    // (DM:839-846) the mask display, the mono copy and the two passthroughs come before the
    // sensor dispatch.
    if demosaic_mask {
        rcd::demosaic_box3(out, src, width, height, filters);
    } else if meth == method::MONO {
        // `dt_iop_image_copy_by_size(t_out, t_in, width, t_rows, 4)`: true monochrome input
        // is already four lanes.
        if src.len() < width * height * 4 {
            return Err(Error::BufferTooSmall);
        }
        out.copy_from_slice(&src[..width * height * 4]);
    } else if meth == method::PASSTHROUGH_MONOCHROME {
        basics::passthrough_monochrome(out, src, width, height);
    } else if meth == method::PASSTHROUGH_COLOR {
        basics::passthrough_color(out, src, width, height, filters, &ctx.xtrans);
    } else if is_xtrans {
        return Err(Error::NotPorted("X-Trans demosaicing (xtrans.c / vng.c)"));
    } else if meth == method::VNG4 || is_4bayer {
        if width < 5 || height < 5 {
            return Err(Error::NotPorted("VNG4 below 5 pixels"));
        }
        let mosaic = &src[..width * height];
        if is_4bayer {
            lx_op_demosaic_xtrans::vng_four_color_bayer(out, mosaic, width, height, filters);
            lx_par::par_bands_mut(out, width * 4, 8, |_, rows| {
                for pixel in rows.as_chunks_mut::<4>().0 {
                    cygm_to_rgb(pixel, &d.cam_to_rgb);
                }
            });
        } else {
            lx_op_demosaic_xtrans::vng_bayer(out, mosaic, width, height, filters, false);
        }
    } else if meth == method::RCD {
        // `rcd_demosaic` tiles from the origin of the buffer `process` hands it (rcd.c:154), and
        // darktable hands it the *input ROI*, so a windowed or strip render starts its grid at
        // that ROI's corner. Passing `roi_in`'s origin here would be the wrong direction:
        // `rcd::rcd_demosaic_at` exists to reconstruct a capture that was cut out of a
        // whole-frame render, which is a replay question, not this one. See its doc comment.
        rcd::rcd_demosaic(out, src, width, height, filters, procmax);
    } else if meth == method::LMMSE {
        if !(0..=4).contains(&d.lmmse_refine) {
            return Err(Error::NotPorted("LMMSE refinement outside 0 through 4"));
        }
        lmmse::demosaic(out, src, width, height, filters, d.lmmse_refine, procmax);
    } else if meth == method::AMAZE {
        amaze::demosaic(
            out, src, width, height, filters, processed_minimum(&ctx.processed_maximum),
        );
    } else if meth == method::PPG {
        // `demosaic_ppg(t_out, t_in, width, t_rows, filters, d->median_thrs, 100000)`: the
        // border shortcut never triggers, so only the 3-pixel ring is special.
        ppg::demosaic_ppg(out, src, width, height, filters, d.median_thrs, 100000);
    } else {
        return Err(Error::NotPorted("demosaic method"));
    }

    if dual {
        lx_op_demosaic_xtrans::blend_bayer_dual(
            out, &src[..width * height], width, height, filters,
            lx_op_demosaic_xtrans::DualOptions {
                threshold: d.dual_thrs,
                white_balance: ctx.white_balance,
                show_mask: ctx.show_dual_mask,
            },
        );
    }

    // (DM:894-895) colour smoothing, after the optional mask/detail work.
    if d.color_smoothing != smooth::OFF && no_masking && !run_fast {
        basics::color_smoothing(out, width, height, d.color_smoothing);
    }

    Ok(Outcome { method: meth, approximate_zoom: false, camera_rgb: true })
}

/// `dt_colorspaces_cygm_to_rgb` also applies to the pipeline's processed maxima.
pub fn cygm_to_rgb(pixel: &mut [f32; 4], matrix: &[[f64; 4]; 3]) {
    let input = *pixel;
    for (output, row) in pixel.iter_mut().zip(matrix) {
        *output = row.iter().zip(input).fold(0.0, |sum, (&coefficient, value)| {
            (f64::from(sum) + coefficient * f64::from(value)) as f32
        });
    }
}

/// The image-level facts `process` reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImgFacts {
    /// `img->flags & DT_IMAGE_4BAYER`.
    pub is_4bayer: bool,
    /// `dt_image_is_mono_sraw(img)`.
    pub true_monochrome: bool,
}

