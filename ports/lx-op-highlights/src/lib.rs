//! CPU port of darktable 5.6.2 `iop/highlights.c` and `iop/hlreconstruct/opposed.c`.
//!
//! Source references are `HL:N` for `iop/highlights.c` and `opposed.c:N` for
//! `iop/hlreconstruct/opposed.c`, both relative to `spikes/s4_dt_build/src/src`.
//!
//! # Scope
//!
//! Ported faithfully and covered by the fixture oracle:
//!
//! - `_process_opposed` (opposed.c:217-410), the default mode, including the coarse
//!   per-colour clipped mask, its dilation, the global chrominance reduction with its
//!   strict `> 100` count gate, the `max(sample, ref + chroma)` reconstruction and the
//!   `keep` buffer;
//! - `_process_linear_opposed` (opposed.c:83-215) for filterless linear RAW;
//! - `process_clip` (HL:707-757) for both the four-lane and the mosaic branch;
//! - the `process` dispatcher's ordering (HL:814-1009), the processed-maximum side
//!   effects (HL:889-896, HL:1002-1008) and the pass-through mask path (HL:827-833);
//! - `commit_params` (HL:1011-1048) and `legacy_params` (HL:201-313) as pure data;
//! - `modify_roi_in` / `modify_roi_out` / `tiling_callback` (HL:342-461).
//!
//! LCh, inpaint colour, segmentation recovery and guided Laplacian are covered by
//! active probes from the shipped highlights TU as well as the original captures.
//! Raster-mask production remains outside these reconstruction-mode gates.
//!
//! # Determinism
//!
//! Every CFA decision uses the *ROI-relative* row and column the source would use, and
//! every output lane is a pure function of the input window and the cached chrominance,
//! so `lx-par`'s banding cannot change a pixel. The chrominance reduction is the one
//! place where the source's own order depends on the thread count: the CPU accumulates
//! a `DT_OMP_FOR(reduction(+ : sums, cnts))` tree (opposed.c:318) whose shape follows the
//! OpenMP thread count. The port partitions the rows into
//! [`opposed::REDUCTION_BANDS`] bands by geometry alone, accumulates each band in
//! row-major order and folds the bands in ascending order, so the `f32` summation order -
//! and therefore the chrominance - does not depend on the pool width. That is the
//! OpenCL path's structure (opposed.c:500-537), which folds per-row accumulators on the
//! host.
//!
//! # What the capture can prove
//!
//! Opposed reduces one chrominance per colour over the *whole image* before it
//! reconstructs anything, and the fixtures store a window. `highlights` fixtures also do
//! not record `dev->chroma`, which supplies the `D65/as_shot` ratios the reference
//! multiplies each colour sum by. Gate 2 therefore asserts copied lanes and the dispatch
//! class at tolerance 0, and measures the reconstruction law rather than scoring it,
//! except for the one image whose chroma state the fixture set records. The reasoning
//! and the measurements are in `docs/tasks/P4-25-result.md`.

#![forbid(unsafe_code)]

use lx_par::par_bands_mut;

pub mod clip;
mod lch;
mod inpaint;
mod morphology;
mod segmentation;
mod segments;
mod distance;
mod fast_gaussian;
mod boxfilter;
#[path = "../../lx-op-toneequal/src/boxfilter.rs"]
mod boxfilter_multi;
mod laplacian;
pub mod opposed;

/// `highlights_clip_magics` (HL:56), indexed by mode.
pub const CLIP_MAGICS: [f32; 6] = [1.0, 1.0, 0.987, 0.995, 0.987, 0.987];

/// `dt_iop_highlights_mode_t` (HL:57-68).
pub mod mode {
    pub const CLIP: i32 = 0;
    pub const LCH: i32 = 1;
    pub const INPAINT: i32 = 2;
    pub const LAPLACIAN: i32 = 3;
    pub const SEGMENTS: i32 = 4;
    pub const OPPOSED: i32 = 5;
}

/// `dt_iop_highlights_params_t` (HL:106-122): twelve consecutive 4-byte fields, 48 bytes
/// on x64. `Data` is the same layout (`typedef ... dt_iop_highlights_data_t`, HL:139),
/// so `commit_params` is a copy plus the two forced fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub mode: i32,
    pub blend_l: f32,
    pub blend_c: f32,
    pub strength: f32,
    pub clip: f32,
    pub noise_level: f32,
    pub iterations: i32,
    pub scales: i32,
    pub candidating: f32,
    pub combine: f32,
    pub recovery: i32,
    pub solid_color: f32,
}

impl Default for Params {
    /// The introspection defaults (HL:104-122).
    fn default() -> Self {
        Self {
            mode: mode::OPPOSED,
            blend_l: 1.0,
            blend_c: 0.0,
            strength: 0.0,
            clip: 1.0,
            noise_level: 0.0,
            iterations: 30,
            scales: 6,
            candidating: 0.4,
            combine: 2.0,
            recovery: 0,
            solid_color: 0.0,
        }
    }
}

impl Params {
    pub const BYTES: usize = 48;

    fn words(&self) -> [u32; 12] {
        [
            self.mode as u32,
            self.blend_l.to_bits(),
            self.blend_c.to_bits(),
            self.strength.to_bits(),
            self.clip.to_bits(),
            self.noise_level.to_bits(),
            self.iterations as u32,
            self.scales as u32,
            self.candidating.to_bits(),
            self.combine.to_bits(),
            self.recovery as u32,
            self.solid_color.to_bits(),
        ]
    }

    /// The 48-byte history blob `commit_params` copies (`memcpy(d, p, sizeof(*p))`,
    /// HL:1019).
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
            mode: w(0) as i32,
            blend_l: f(1),
            blend_c: f(2),
            strength: f(3),
            clip: f(4),
            noise_level: f(5),
            iterations: w(6) as i32,
            scales: w(7) as i32,
            candidating: f(8),
            combine: f(9),
            recovery: w(10) as i32,
            solid_color: f(11),
        })
    }

    /// `highlights_clip_magics[mode]`; an unknown id indexes out of range in the source,
    /// so the port clamps instead of reading past the table.
    pub fn clip_magic(&self) -> f32 {
        let i = self.mode.clamp(0, 5) as usize;
        CLIP_MAGICS[i]
    }
}

/// `legacy_params` (HL:201-313), byte-exact.
///
/// The declared old layouts are packed structs of 4-byte fields, so the port reads them
/// by offset. v1 and v2 put the old `blendh` where v4 has `clip`, which is why
/// `memcpy(n, o, sizeof(old))` lands the old `strength` in the new `clip` slot for v1
/// and v2 - and for v3, whose prefix (`mode, blendL, blendC, blendh, strength,
/// noise_level, ...`) likewise places the old `strength` one slot early. Every migrated
/// version then overwrites `strength`, `clip` (v1 only), noise, candidating, combine,
/// recovery, iterations and scales, so the raw prefix's misplacement of `clip` survives
/// only for v1's explicit `n->clip = 1.0f`. The port reproduces the observed result of
/// each branch, not the intent.
pub fn legacy_params(old: &[u8], version: i32) -> Option<Params> {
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
        1 => {
            // v1: mode, blendL, blendC, blendh, strength (5 fields, 20 bytes).
            let p = Params {
                mode: i(0)?,
                blend_l: f(4)?,
                blend_c: f(8)?,
                strength: 0.0,
                clip: 1.0,
                noise_level: 0.0,
                iterations: 1,
                scales: 5,
                candidating: 0.4,
                combine: 2.0,
                recovery: 0,
                solid_color: 0.0,
            };
            Some(p)
        }
        2 => {
            // v2 is mode, blendL, blendC, blendh, strength, clip: 24 bytes with `strength` at
            // offset 16 and its own `clip` at offset 20. The 24-byte prefix copy lands the old
            // strength in the v4 `clip` slot and the branch never resets it, so v2's own
            // trailing clip value is discarded and the old strength becomes the threshold.
            Some(Params {
                mode: i(0)?,
                blend_l: f(4)?,
                blend_c: f(8)?,
                clip: f(16)?,
                strength: 0.0,
                noise_level: 0.0,
                iterations: 1,
                scales: 5,
                candidating: 0.4,
                combine: 2.0,
                recovery: 0,
                solid_color: 0.0,
            })
        }
        3 => {
            // v3 is mode, blendL, blendC, blendh, strength, noise_level, iterations, scales,
            // candidating, combine, recovery: 44 bytes with `strength` at offset 16 and
            // `noise_level` at 20. A 44-byte prefix copy therefore lands v3 `strength` in the
            // v4 `clip` slot and every later field in the slot before it, so v4 `clip` is the
            // old strength; the branch then clears `strength` and `solid_color` only, leaving
            // that shift in place.
            Some(Params {
                mode: i(0)?,
                blend_l: f(4)?,
                blend_c: f(8)?,
                strength: 0.0,
                clip: f(16)?,
                noise_level: f(20)?,
                iterations: i(24)?,
                scales: i(28)?,
                candidating: f(32)?,
                combine: f(36)?,
                recovery: i(40)?,
                solid_color: 0.0,
            })
        }
        _ => None,
    }
}

/// `dt_iop_highlights_data_t` committed fields (HL:1011-1048). Same layout as [`Params`];
/// `commit_params` only forces `mode`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub params: Params,
}

impl Data {
    pub fn mode(&self) -> i32 {
        self.params.mode
    }
    pub fn clip(&self) -> f32 {
        self.params.clip
    }
    /// `clipper = d->clip * highlights_clip_magics[dmode]` (HL:887).
    pub fn clipper(&self) -> f32 {
        self.params.clip * self.params.clip_magic()
    }
    pub fn to_bytes(&self) -> [u8; Params::BYTES] {
        self.params.to_bytes()
    }
}

/// `commit_params` inputs beyond the params (HL:1011-1048).
#[derive(Clone, Copy, Debug)]
pub struct CommitCtx {
    /// `dt_image_is_rawprepare_supported(img)`.
    pub rawprepare_supported: bool,
    /// `img->flags & DT_IMAGE_4BAYER`.
    pub is_4bayer: bool,
    /// `img->buf_dsc.filters == 0`, i.e. linear RAW.
    pub linear: bool,
    /// `dt_pipe_is_full(piece->pipe)`.
    pub full_pipe: bool,
    /// The GUI's clipped-mask display mode, only consulted with `linear && full_pipe`.
    pub clipped_mask_display: bool,
}

/// Commit-side flags the pipe reads back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CommitFlags {
    pub process_cl_ready: bool,
    pub process_tiling_ready: bool,
}

/// `commit_params` (HL:1011-1048).
pub fn commit_params(p: &Params, ctx: &CommitCtx) -> (Data, CommitFlags) {
    let mut q = *p;
    // "for non-raws always use clip" (HL:1027-1029).
    if !ctx.rawprepare_supported || ctx.is_4bayer {
        q.mode = mode::CLIP;
    }
    let opplinear = q.mode == mode::OPPOSED && ctx.linear;
    let mut cl_ready = !(q.mode == mode::INPAINT || q.mode == mode::SEGMENTS || opplinear);
    if ctx.clipped_mask_display && ctx.linear && ctx.full_pipe {
        cl_ready = false;
    }
    let tiling_ready = !(q.mode == mode::SEGMENTS || q.mode == mode::OPPOSED);
    (Data { params: q }, CommitFlags { process_cl_ready: cl_ready, process_tiling_ready: tiling_ready })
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

/// `distort_mask`'s and `process`'s pass-through copy: `dt_iop_copy_image_roi(out, in, 1,
/// roi_in, roi_out)`.
///
/// The source's `roi_out->scale != roi_in->scale` resample (`dt_interpolation_resample_roi_mask`,
/// HL:332-336) is not ported; at matched scale it is this copy.
pub fn copy_image_roi(input: &[f32], roi_in: &Roi, output: &mut [f32], roi_out: &Roi) -> Result<(), Error> {
    if roi_in.scale != roi_out.scale {
        return Err(Error::NotPorted("distort_mask resample"));
    }
    let (w_in, h_in) = (roi_in.width.max(0) as usize, roi_in.height.max(0) as usize);
    let (w_out, h_out) = (roi_out.width.max(0) as usize, roi_out.height.max(0) as usize);
    if w_in > 0 {
        par_bands_mut(&mut output[..w_out * h_out], w_out.max(1), 4, |j0, band| {
            for (r, row) in band.chunks_mut(w_out).enumerate() {
                let irow = j0 + r + roi_out.y as usize;
                for (i, o) in row.iter_mut().enumerate() {
                    let icol = i + roi_out.x as usize;
                    *o = if irow < h_in && icol < w_in { input[irow * w_in + icol] } else { 0.0 };
                }
            }
        });
    }
    Ok(())
}

/// `modify_roi_out` (HL:342-353).
pub fn modify_roi_out(roi_in: &Roi) -> Roi {
    Roi { x: roi_in.x.max(0), y: roi_in.y.max(0), ..*roi_in }
}

/// `modify_roi_in` (HL:355-388): opposed and segments want the whole scale-1 mosaic.
///
/// `buf_in` is `piece->buf_in` width/height.
pub fn modify_roi_in(mode: i32, buf_in: [i64; 2], filters: u32, roi_out: &Roi) -> Roi {
    let mut r = *roi_out;
    let use_opposing = mode == mode::OPPOSED || mode == mode::SEGMENTS;
    if !use_opposing {
        return r;
    }
    r.scale = 1.0;
    if filters == 0 {
        // "For linear raws we will use an internal downscaler" (HL:371-378): integer division.
        let s = roi_out.scale;
        r.x = ((roi_out.x as f32) / s) as i64;
        r.y = ((roi_out.y as f32) / s) as i64;
        r.width = ((roi_out.width as f32) / s) as i64;
        r.height = ((roi_out.height as f32) / s) as i64;
    } else {
        r.x = 0;
        r.y = 0;
        r.width = buf_in[0];
        r.height = buf_in[1];
    }
    r
}

/// `dt_develop_tiling_t`, reduced to the fields the ports consume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiling {
    pub align: i32,
    pub overlap: i32,
    pub factor: f32,
    pub factor_cl: f32,
    pub maxbuf: f32,
    pub maxbuf_cl: f32,
    pub overhead: usize,
}

/// `tiling_callback` (HL:390-461).
///
/// `raster_used` is `dt_iop_piece_is_raster_mask_used(piece, BLEND_RASTER_ID)`;
/// `iscale` is `piece->iscale`; `threads` is `dt_get_num_threads()`.
pub fn tiling_callback(
    d: &Data,
    filters: u32,
    raster_used: bool,
    roi_in: &Roi,
    roi_out: &Roi,
    iscale: f32,
    threads: usize,
) -> Tiling {
    let is_bayer = filters != 0 && filters != 9;
    let is_xtrans = filters == 9;
    let mut t = Tiling {
        align: 1,
        overlap: 0,
        factor: 2.0,
        factor_cl: 2.0,
        maxbuf: 1.0,
        maxbuf_cl: 1.0,
        overhead: 0,
    };
    if raster_used {
        t.factor += 0.5;
        t.factor_cl += 0.5;
    }
    const DS_FACTOR: f32 = 4.0;
    const MAX_NUM_SCALES: i32 = 12;
    if d.mode() == mode::LAPLACIAN && is_bayer {
        let scale = (DS_FACTOR * iscale / roi_in.scale).max(1.0);
        let final_radius = ((1i64 << d.params.scales.clamp(0, 11)) as f32) / scale;
        let scales = (final_radius.log2().ceil() as i32).clamp(1, MAX_NUM_SCALES);
        let max_filter_radius = 1i64 << scales;
        t.factor += 2.0 * 4.0 + 6.0 * 4.0 / (DS_FACTOR * DS_FACTOR);
        t.factor_cl += 3.0 * 4.0 + 7.0 * 4.0 / (DS_FACTOR * DS_FACTOR);
        t.maxbuf = 1.0 / roi_in.height.max(1) as f32 * threads as f32 * 4.0 / DS_FACTOR;
        t.overlap = (max_filter_radius as f32 * 1.5 / DS_FACTOR) as i32;
        return t;
    }
    if d.mode() == mode::SEGMENTS {
        let segments = roi_out.width * roi_out.height / 4000;
        t.overhead = segments.max(0) as usize * 5 * 5 * core::mem::size_of::<i32>();
        t.factor += 1.0;
        return t;
    }
    if d.mode() == mode::OPPOSED {
        t.factor += 0.5;
        t.factor_cl += 0.5;
        return t;
    }
    if d.mode() == mode::LCH {
        t.overlap = if is_xtrans { 2 } else { 1 };
    }
    t
}

/// Pipe state `process` reads (HL:814-1009).
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    /// `piece->filters`: the CFA word already shifted to the `roi_in` origin by
    /// `dt_dev_prepare_piece_cfa`.
    pub filters: u32,
    /// `piece->xtrans`, likewise shifted.
    pub xtrans: [[u8; 6]; 6],
    pub temperature_enabled: bool,
    /// `pipe->dsc.temperature.coeffs`.
    pub temperature_coeffs: [f32; 4],
    /// `dev->chroma.late_correction`. One flag with two consumers: opposed multiplies the
    /// per-colour neighbour means by `D65/as_shot` (opposed.c:239-243) while CLIP divides
    /// the threshold by that same ratio (HL:733-738), so the two corrections point opposite
    /// ways. Read `correction()` for opposed and `clip_thresholds()` for CLIP.
    pub late_correction: bool,
    pub d65: [f64; 4],
    pub as_shot: [f64; 4],
    /// `pipe->dsc.processed_maximum`.
    pub processed_maximum: [f32; 4],
    /// `dt_pipe_is_full(pipe)`.
    pub full_pipe: bool,
    /// `dt_pipe_is_fast(pipe)`; only SEGMENTS reacts (HL:836-839).
    pub fast_pipe: bool,
    /// `pipe->mask_display == DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU`.
    pub mask_passthru: bool,
    /// The thumbnail quality gate `high_quality` (HL:877-885).
    pub high_quality: bool,
    /// `dt_dev_pixelpipe_piece_hash(piece, NULL, FALSE)`; the opposed cache key is this
    /// plus `clip` and `late_correction` (opposed.c:41-46).
    pub piece_hash: u64,
}

impl Ctx {
    /// A mosaic CPU pipe at unit scale with white balance on and late correction off.
    pub fn mosaic(filters: u32) -> Self {
        Self {
            filters,
            xtrans: [[0; 6]; 6],
            temperature_enabled: true,
            temperature_coeffs: [1.0; 4],
            late_correction: false,
            d65: [1.0; 4],
            as_shot: [1.0; 4],
            processed_maximum: [1.0; 4],
            full_pipe: true,
            fast_pipe: false,
            mask_passthru: false,
            high_quality: true,
            piece_hash: 0,
        }
    }

    /// `icoeffs` at opposed.c:225-228: unit gains when white balance is off.
    pub fn icoeffs(&self) -> [f32; 4] {
        if self.temperature_enabled {
            self.temperature_coeffs
        } else {
            [1.0; 4]
        }
    }

    /// `correction` at opposed.c:239-243: the D65/as-shot ratio when late correction is
    /// on, unit gains otherwise.
    pub fn correction(&self) -> [f32; 4] {
        let mut c = [1.0f32; 4];
        if self.late_correction {
            for k in 0..3 {
                c[k] = (self.d65[k] / self.as_shot[k]) as f32;
            }
        }
        c
    }
}

/// `dt_rawspeed_crop_dcraw_filters` (imageio_rawspeed.cc:119) via rawspeed
/// `ColorFilterArray::shiftDcrawFilter` (ColorFilterArray.cpp:143): the CFA word as seen
/// from a ROI whose origin is `(crop_x, crop_y)`.
///
/// This is half of `dt_dev_prepare_piece_cfa` (develop/pixelpipe_hb.c:1318-1333), which the
/// pipe runs before every RAW module so `piece->filters` is already aligned with
/// `roi_in`. `filters == 0` and X-Trans (`9`) pass through.
pub fn shift_dcraw_filters(filters: u32, crop_x: usize, crop_y: usize) -> u32 {
    if filters == 0 || filters == 9 {
        return filters;
    }
    let mut f = filters;
    if crop_x & 1 != 0 {
        for n in 0..8 {
            let i = n * 4;
            let j = i + 2;
            let t = ((f >> i) ^ (f >> j)) & 3;
            f ^= (t << i) | (t << j);
        }
    }
    if crop_y == 0 {
        return f;
    }
    let s = ((crop_y as u32).wrapping_mul(4)) % 32;
    if s != 0 {
        // The source spells this as `(f >> s) | (f << (32 - s))` on a `uint32_t`, which is a
        // rotate; `rotate_right` states that without depending on the shift being in range.
        f = f.rotate_right(s);
    }
    f
}

/// The X-Trans half of `dt_dev_prepare_piece_cfa` (develop/pixelpipe_hb.c:1325-1331): the
/// 6x6 table shifted by the crop origin modulo six.
pub fn shift_xtrans(original: &[[u8; 6]; 6], crop_x: usize, crop_y: usize) -> [[u8; 6]; 6] {
    core::array::from_fn(|r| core::array::from_fn(|c| original[(r + crop_y) % 6][(c + crop_x) % 6]))
}

/// dcraw `FC` (develop/imageop_math.h:153): the packed word is a 2x8 matrix, so the row
/// term is `(row << 1) & 14`.
#[inline]
pub fn fc(filters: u32, row: i64, col: i64) -> usize {
    let r = ((row as u64) << 1 & 14) as u32;
    let c = (col as u64 & 1) as u32;
    ((filters >> ((r + c) << 1)) & 3) as usize
}

/// `FCNxtrans` (develop/imageop_math.h:196): the +600 offset keeps a negative row/column
/// non-negative before the modulo.
#[inline]
pub fn fc_xtrans(xtrans: &[[u8; 6]; 6], row: i64, col: i64) -> usize {
    let irow = (row + 600).rem_euclid(6) as usize;
    let icol = (col + 600).rem_euclid(6) as usize;
    xtrans[irow][icol] as usize
}

/// `fcol` (develop/imageop_math.h:211).
#[inline]
pub fn fcol(filters: u32, xtrans: &[[u8; 6]; 6], row: i64, col: i64) -> usize {
    if filters == 9 {
        fc_xtrans(xtrans, row, col)
    } else {
        fc(filters, row, col)
    }
}

/// `dt_round_size` (common/darktable.c:2441): the ceiling multiple of `alignment`.
///
/// `alignment == 0` is a no-op so the helper stays total; every call site passes a power of two.
#[inline]
pub fn round_size(size: usize, alignment: usize) -> usize {
    if alignment == 0 || size.is_multiple_of(alignment) {
        size
    } else {
        size.div_ceil(alignment) * alignment
    }
}

/// `fcube` (common/math.h:295): `a * a * a`, one rounding per multiply.
#[inline]
pub fn fcube(a: f32) -> f32 {
    a * a * a
}

/// `cbrtf` with the rounding pinned: the cube root is taken in `f64` and rounded once to
/// `f32`, which is the correctly rounded `f32` cube root. The captured build linked the
/// MSYS2 UCRT `cbrtf`; using the exact value removes a one-ULP dependence on the C library.
#[inline]
pub fn cbrtf(x: f32) -> f32 {
    (x as f64).cbrt() as f32
}

/// `dt_iop_get_processed_maximum` (develop/imageop_math.h:166): `max(1, max3f(pm))`.
pub fn processed_maximum(pm: &[f32; 4]) -> f32 {
    pm[0].max(pm[1]).max(pm[2]).max(1.0)
}

/// `dt_iop_get_processed_minimum` (develop/imageop_math.h:169): `max(1, min3f(pm))`.
pub fn processed_minimum(pm: &[f32; 4]) -> f32 {
    pm[0].min(pm[1]).min(pm[2]).max(1.0)
}

/// Why a call could not be served faithfully.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A mode whose reconstruction algorithm is not ported. Nothing is approximated.
    NotPorted(&'static str),
    /// The opposed reconstruction requires `roi_in` at the origin (see [`modify_roi_in`]).
    RoiOriginNotZero,
    /// `roi_in`/`roi_out` too small for the buffers supplied.
    BufferTooSmall,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotPorted(what) => write!(f, "not ported: {what}"),
            Error::RoiOriginNotZero => write!(f, "opposed needs roi_in at the origin"),
            Error::BufferTooSmall => write!(f, "buffer too small for the ROI"),
        }
    }
}

impl std::error::Error for Error {}

/// Which processed-maximum rule `process` applied, so a caller can carry the side effect
/// (HL:889-896 and HL:1002-1008).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProcessedMaximum {
    /// The pipeline's value is unchanged.
    Unchanged,
    /// `filters == 0` plus CLIP broadcasts the processed **minimum** to all three lanes.
    BroadcastMinimum(f32),
    /// CLIP, INPAINT and LCH broadcast the processed **maximum**; OPPOSED, SEGMENTS and
    /// LAPLACIAN keep the scene-referred channel maxima.
    BroadcastMaximum(f32),
}

/// The result of one `process` call.
#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub processed_maximum: ProcessedMaximum,
    /// `true` when the mode's reconstruction left the buffer scene-referred.
    pub keeps_processed_maximum: bool,
}

/// `process` (HL:814-1009) for the CPU.
///
/// `input` is one `f32` per `roi_in` sample for a mosaic, four per sample when
/// `filters == 0`. `output` is one `f32` per `roi_out` sample for a mosaic and four per
/// sample when `filters == 0`, exactly as the source branches on `filters`, not on the
/// descriptor's channel count.
///
/// The mask-visualisation entry (`process_visualize`, HL:759-813) is a GUI diagnostic and
/// is not ported; `mask_passthru` covers the pass-through branch it installs.
pub fn process(
    d: &Data,
    ctx: &Ctx,
    cache: &mut opposed::OpposedCache,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
) -> Result<Outcome, Error> {
    let mosaic = ctx.filters != 0;
    let per_in = if mosaic { 1 } else { 4 };
    let per_out = if mosaic { 1 } else { 4 };
    if input.len() < roi_in.samples() * per_in || output.len() < roi_out.samples() * per_out {
        return Err(Error::BufferTooSmall);
    }

    // (HL:827-833) the pass-through display copies the ROI unchanged.
    if ctx.mask_passthru {
        if mosaic {
            copy_image_roi(input, roi_in, output, roi_out)?;
        } else {
            return Err(Error::NotPorted("masks passthru clip-and-zoom for linear RAW"));
        }
        return Ok(Outcome { processed_maximum: ProcessedMaximum::Unchanged, keeps_processed_maximum: true });
    }

    // (HL:836-839) a fast (thumbnail) pipe substitutes opposed for segments.
    let dmode = if ctx.fast_pipe && d.mode() == mode::SEGMENTS { mode::OPPOSED } else { d.mode() };
    let clipper = d.clip() * ClipMagic::of(dmode);

    if !mosaic {
        // (HL:889-908) linear RAW.
        if dmode == mode::CLIP {
            clip::process_clip(d, ctx, roi_in, input, roi_out, output, clipper)?;
            let m = processed_minimum(&ctx.processed_maximum);
            return Ok(Outcome {
                processed_maximum: ProcessedMaximum::BroadcastMinimum(m),
                keeps_processed_maximum: false,
            });
        }
        // Everything else on a filterless descriptor is opposed; `commit_params` forces CLIP
        // on an unsupported RAW and `modify_roi_in` downscales the rectangle, so a mode that
        // survives to here is opposed and nothing else.
        opposed::process_linear_opposed(ctx, cache, roi_in, input, roi_out, output, ctx.high_quality, clipper)?;
        return Ok(Outcome { processed_maximum: ProcessedMaximum::Unchanged, keeps_processed_maximum: true });
    }

    match dmode {
        mode::INPAINT => inpaint::process(ctx, roi_in, input, roi_out, output, clipper),
        mode::LCH => lch::process(ctx, roi_in, input, roi_out, output, clipper),
        mode::SEGMENTS => segments::process(d, ctx, cache, roi_in, input, roi_out, output, clipper)?,
        mode::LAPLACIAN => laplacian::process(d, ctx, roi_in, input, roi_out, output, clipper)?,
        mode::CLIP => {
            clip::process_clip(d, ctx, roi_in, input, roi_out, output, clipper)?;
        }
        _ => {
            opposed::process_opposed(ctx, cache, roi_in, input, roi_out, output, false, ctx.high_quality, clipper)?;
        }
    }

    // (HL:1002-1008) opposed, segments and laplacian leave the white point alone.
    let keeps = matches!(dmode, mode::OPPOSED | mode::SEGMENTS | mode::LAPLACIAN);
    let pm = if keeps {
        ProcessedMaximum::Unchanged
    } else {
        ProcessedMaximum::BroadcastMaximum(processed_maximum(&ctx.processed_maximum))
    };
    Ok(Outcome { processed_maximum: pm, keeps_processed_maximum: keeps })
}

/// Guided Laplacian with alternate wavelet convolution, guide/diffusion and
/// accumulation. The callback returns the pre-normalization four-lane buffer.
pub fn laplacian_with_wavelet<E: From<Error>>(
    d: &Data, ctx: &Ctx, roi: &Roi, input: &[f32], out_roi: &Roi,
    output: &mut [f32],
    wavelet: impl FnMut(&[[f32; 4]], &[[f32; 4]], usize, usize, &[f32], bool, f32) -> Result<Option<Vec<[f32; 4]>>, E>,
) -> Result<(), E> {
    if input.len() < roi.samples() || output.len() < out_roi.samples() {
        return Err(Error::BufferTooSmall.into());
    }
    laplacian::process_with_wavelet(d, ctx, roi, input, out_roi, output,
        d.clip() * ClipMagic::of(mode::LAPLACIAN), wavelet, |_, _, _, _, _, _, _, _| Ok(None))
}

/// Accelerate the complete sequence of downsampled guided Laplacian wavelets.
pub fn laplacian_with_iterations<E: From<Error>>(
    d: &Data, ctx: &Ctx, roi: &Roi, input: &[f32], out_roi: &Roi,
    output: &mut [f32],
    iterations: impl FnMut(&[[f32;4]], &[[f32;4]], usize, usize, &[f32], i32, f32, f32) -> Result<Option<Vec<[f32;4]>>, E>,
) -> Result<(), E> {
    if input.len() < roi.samples() || output.len() < out_roi.samples() {
        return Err(Error::BufferTooSmall.into());
    }
    laplacian::process_with_wavelet(d, ctx, roi, input, out_roi, output,
        d.clip() * ClipMagic::of(mode::LAPLACIAN), |_, _, _, _, _, _, _| Ok(None), iterations)
}

/// Scale radii for the device-resident Laplacian path.
pub fn laplacian_radii(data: &Data, roi: &Roi) -> Vec<f32> {
    let scale = (4.0 / roi.scale).max(1.0);
    let scales = (((1u32 << data.params.scales.clamp(0, 30)) as f32 / scale)
        .log2().ceil() as usize).clamp(1, 12);
    (0..scales).map(laplacian::radius_square).collect()
}

/// Apply the reference final RGB normalization and deterministic noise.
pub fn laplacian_finish_rgb(pixels: &mut [[f32;4]], mask: &[[f32;4]], width: usize, noise: f32) {
    laplacian::finish_wavelet_rgb(pixels, mask, width, noise);
}

/// Segmentation with accelerated morphology, candidate weight evaluation and
/// recovery Gaussian convolution. Ordered candidate selection, plane writes,
/// flood fill, segment numbering, ring accumulation and noise remain on the CPU.
pub fn segmentation_with_kernels<E: From<Error>>(
    d: &Data, ctx: &Ctx, cache: &mut opposed::OpposedCache, roi: &Roi, input: &[f32],
    out_roi: &Roi, output: &mut [f32],
    morph: impl FnMut(&[u32], usize, usize, &[(isize, isize)], bool) -> Result<Vec<u32>, E>,
    weights: impl FnMut(&[f32], &[u32], usize, usize, f32) -> Result<Option<Vec<f32>>, E>,
    gaussian: impl FnMut(&[f32], usize, usize, &[f32;25]) -> Result<Vec<f32>, E>,
) -> Result<(), E> {
    segmentation_with_keep(d, ctx, cache, roi, input, out_roi, output, None, morph, weights, gaussian)
}

/// Segmentation using a device-computed full-input opposed keep plane.
pub fn segmentation_with_keep<E: From<Error>>(
    d: &Data, ctx: &Ctx, cache: &mut opposed::OpposedCache, roi: &Roi, input: &[f32],
    out_roi: &Roi, output: &mut [f32], keep: Option<Vec<f32>>,
    mut morph: impl FnMut(&[u32], usize, usize, &[(isize, isize)], bool) -> Result<Vec<u32>, E>,
    weights: impl FnMut(&[f32], &[u32], usize, usize, f32) -> Result<Option<Vec<f32>>, E>,
    mut gaussian: impl FnMut(&[f32], usize, usize, &[f32;25]) -> Result<Vec<f32>, E>,
) -> Result<(), E> {
    if input.len() < roi.samples() || output.len() < out_roi.samples()
        || keep.as_ref().is_some_and(|p| p.len() != roi.samples()) {
        return Err(Error::BufferTooSmall.into());
    }
    let coefficients = fast_gaussian::coefficients(1.2);
    segments::process_with_combine(d, ctx, cache, roi, input, out_roi, output,
        d.clip() * ClipMagic::of(mode::SEGMENTS), keep, |seg, radius| seg.combine_with(radius, &mut morph),
        weights, |input,w,h| gaussian(input,w,h,&coefficients))
}

/// `highlights_clip_magics[mode]` for a runtime mode id.
struct ClipMagic;
impl ClipMagic {
    fn of(m: i32) -> f32 {
        CLIP_MAGICS[m.clamp(0, 5) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_round_trip_is_48_bytes_of_the_source_layout() {
        let p = Params::default();
        let b = p.to_bytes();
        assert_eq!(b.len(), 48);
        // The default history blob the captures record.
        let want = "050000000000803f00000000000000000000803f000000001e00000006000000cdcccc3e000000400000000000000000";
        assert_eq!(b.iter().map(|x| format!("{x:02x}")).collect::<String>(), want);
        assert_eq!(Params::from_bytes(&b), Some(p));
    }

    #[test]
    fn clip_magics_match_the_source_table() {
        assert_eq!(CLIP_MAGICS, [1.0, 1.0, 0.987, 0.995, 0.987, 0.987]);
        assert_eq!(Params { mode: mode::OPPOSED, ..Default::default() }.clip_magic(), 0.987);
        assert_eq!(Params { mode: mode::CLIP, ..Default::default() }.clip_magic(), 1.0);
        assert_eq!(Params { mode: mode::LAPLACIAN, ..Default::default() }.clip_magic(), 0.995);
    }

    #[test]
    fn legacy_v1_forces_clip_one_and_the_short_defaults() {
        let mut old = [0u8; 20];
        old[0..4].copy_from_slice(&4i32.to_le_bytes()); // old LCh
        old[4..8].copy_from_slice(&0.5f32.to_le_bytes());
        old[8..12].copy_from_slice(&0.25f32.to_le_bytes());
        old[12..16].copy_from_slice(&0.125f32.to_le_bytes()); // blendh
        old[16..20].copy_from_slice(&0.75f32.to_le_bytes()); // strength
        let p = legacy_params(&old, 1).unwrap();
        assert_eq!(p.mode, 4);
        assert_eq!(p.blend_l, 0.5);
        assert_eq!(p.blend_c, 0.25);
        assert_eq!(p.clip, 1.0, "v1 sets clip explicitly");
        assert_eq!(p.strength, 0.0, "v1 clears strength");
        assert_eq!(p.iterations, 1);
        assert_eq!(p.scales, 5);
        assert_eq!(p.candidating, 0.4);
        assert_eq!(p.combine, 2.0);
        assert_eq!(p.recovery, 0);
        assert_eq!(p.solid_color, 0.0);
    }

    #[test]
    fn legacy_v2_keeps_the_prefix_strength_in_the_clip_slot() {
        let mut old = [0u8; 24];
        old[0..4].copy_from_slice(&5i32.to_le_bytes());
        old[4..8].copy_from_slice(&1.0f32.to_le_bytes());
        old[8..12].copy_from_slice(&0.0f32.to_le_bytes());
        old[12..16].copy_from_slice(&0.9f32.to_le_bytes()); // blendh
        old[16..20].copy_from_slice(&0.6f32.to_le_bytes()); // strength -> v4 clip slot
        old[20..24].copy_from_slice(&1.5f32.to_le_bytes()); // v2's own clip
        let p = legacy_params(&old, 2).unwrap();
        assert_eq!(p.mode, 5);
        // The prefix copy lands the old strength in the v4 clip slot, and the v2 branch
        // never resets clip, so v2's trailing clip value is discarded.
        assert_eq!(p.clip, 0.6);
        assert_eq!(p.strength, 0.0);
        assert_eq!(p.iterations, 1);
        assert_eq!(p.scales, 5);
    }

    #[test]
    fn legacy_v3_takes_clip_from_the_old_strength_and_keeps_noise() {
        // v3 field order: mode, blendL, blendC, blendh, strength, noise_level, iterations,
        // scales, candidating, combine, recovery - 44 bytes.
        let mut old = [0u8; 44];
        old[0..4].copy_from_slice(&4i32.to_le_bytes());
        old[4..8].copy_from_slice(&1.0f32.to_le_bytes());
        old[8..12].copy_from_slice(&0.0f32.to_le_bytes());
        old[12..16].copy_from_slice(&0.8f32.to_le_bytes()); // blendh
        old[16..20].copy_from_slice(&0.7f32.to_le_bytes()); // strength
        old[20..24].copy_from_slice(&0.25f32.to_le_bytes()); // noise_level
        old[24..28].copy_from_slice(&7i32.to_le_bytes()); // iterations
        old[28..32].copy_from_slice(&8i32.to_le_bytes()); // scales
        old[32..36].copy_from_slice(&0.5f32.to_le_bytes()); // candidating
        old[36..40].copy_from_slice(&3.0f32.to_le_bytes()); // combine
        old[40..44].copy_from_slice(&2i32.to_le_bytes()); // recovery
        let p = legacy_params(&old, 3).unwrap();
        assert_eq!(p.mode, 4);
        // The 44-byte prefix copy puts the old strength in the v4 clip slot and shifts
        // nothing else, so noise/iterations/scales/candidating/combine/recovery all land in
        // the slot whose name they already share.
        assert_eq!(p.clip, 0.7, "v4 clip receives the old strength");
        assert_eq!(p.noise_level, 0.25);
        assert_eq!(p.iterations, 7);
        assert_eq!(p.scales, 8);
        assert_eq!(p.candidating, 0.5);
        assert_eq!(p.combine, 3.0);
        assert_eq!(p.recovery, 2);
        assert_eq!(p.strength, 0.0, "the branch clears strength");
        assert_eq!(p.solid_color, 0.0);
        assert_eq!(p.blend_l, 1.0);
        assert_eq!(p.blend_c, 0.0);
    }

    #[test]
    fn commit_forces_clip_for_unsupported_raw_and_four_bayer() {
        let p = Params::default();
        let ctx = CommitCtx {
            rawprepare_supported: true,
            is_4bayer: false,
            linear: false,
            full_pipe: true,
            clipped_mask_display: false,
        };
        let (d, f) = commit_params(&p, &ctx);
        assert_eq!(d.mode(), mode::OPPOSED);
        assert!(f.process_cl_ready);
        assert!(!f.process_tiling_ready, "opposed disables tiling");

        let (d, _) = commit_params(&p, &CommitCtx { rawprepare_supported: false, ..ctx });
        assert_eq!(d.mode(), mode::CLIP);
        let (d, _) = commit_params(&p, &CommitCtx { is_4bayer: true, ..ctx });
        assert_eq!(d.mode(), mode::CLIP);

        // Opposed on linear RAW is CPU only (HL:1031-1038).
        let (_, f) = commit_params(&p, &CommitCtx { linear: true, ..ctx });
        assert!(!f.process_cl_ready);
        // Segments and inpaint too.
        for m in [mode::SEGMENTS, mode::INPAINT] {
            let (_, f) = commit_params(&Params { mode: m, ..p }, &ctx);
            assert!(!f.process_cl_ready, "mode {m}");
        }
        // The clipped-mask display gate needs all three of mask, linear and full pipe.
        let (_, f) = commit_params(
            &Params { mode: mode::CLIP, ..p },
            &CommitCtx { clipped_mask_display: true, linear: true, ..ctx },
        );
        assert!(!f.process_cl_ready);
        let (_, f) = commit_params(
            &Params { mode: mode::CLIP, ..p },
            &CommitCtx { clipped_mask_display: true, linear: true, full_pipe: false, ..ctx },
        );
        assert!(f.process_cl_ready);
    }

    #[test]
    fn roi_in_for_opposed_is_the_whole_scale_one_mosaic() {
        let out = Roi { x: 100, y: 60, width: 640, height: 480, scale: 0.5 };
        let got = modify_roi_in(mode::OPPOSED, [6032, 4032], 0x94949494, &out);
        assert_eq!((got.x, got.y, got.width, got.height, got.scale), (0, 0, 6032, 4032, 1.0));
        // Filterless input inverse-scales the rectangle with integer conversion.
        let got = modify_roi_in(mode::OPPOSED, [6032, 4032], 0, &out);
        assert_eq!((got.x, got.y, got.width, got.height, got.scale), (200, 120, 1280, 960, 1.0));
        // Every other mode is unchanged.
        let got = modify_roi_in(mode::CLIP, [6032, 4032], 0x94949494, &out);
        assert_eq!(got, out);
        // modify_roi_out only clamps the origin.
        assert_eq!(modify_roi_out(&Roi { x: -5, y: -7, ..out }), Roi { x: 0, y: 0, ..out });
    }

    #[test]
    fn tiling_factors_follow_the_source_table() {
        let d = Data { params: Params::default() };
        let roi = Roi::new(0, 0, 640, 480);
        let t = tiling_callback(&d, 0x94949494, false, &roi, &roi, 1.0, 8);
        assert_eq!((t.align, t.overlap, t.factor, t.factor_cl, t.maxbuf), (1, 0, 2.5, 2.5, 1.0));
        let t = tiling_callback(&d, 0x94949494, true, &roi, &roi, 1.0, 8);
        assert_eq!((t.factor, t.factor_cl), (3.0, 3.0));
        let seg = Data { params: Params { mode: mode::SEGMENTS, ..Params::default() } };
        let t = tiling_callback(&seg, 0x94949494, false, &roi, &roi, 1.0, 8);
        assert_eq!(t.factor, 3.0);
        assert_eq!(t.overhead, (640 * 480 / 4000) as usize * 25 * 4);
        // LCh advertises overlap 1 for Bayer and 2 for X-Trans.
        let lch = Data { params: Params { mode: mode::LCH, ..Params::default() } };
        assert_eq!(tiling_callback(&lch, 0x94949494, false, &roi, &roi, 1.0, 8).overlap, 1);
        assert_eq!(tiling_callback(&lch, 9, false, &roi, &roi, 1.0, 8).overlap, 2);
        // Laplacian: scales is clamp(ceil(log2(final_radius)), 1, 12), overlap truncated.
        let lap = Data { params: Params { mode: mode::LAPLACIAN, scales: 6, ..Params::default() } };
        let t = tiling_callback(&lap, 0x94949494, false, &roi, &roi, 1.0, 8);
        // final_radius = 64/4 = 16, log2 = 4, max_filter_radius = 16, overlap = 16*1.5/4 = 6.
        assert_eq!(t.overlap, 6);
        assert!((t.factor - (2.0 + 8.0 + 6.0 * 4.0 / 16.0)).abs() < 1e-6);
        assert_eq!(t.maxbuf, 8.0 * 4.0 / 4.0 / 480.0);
        // X-Trans does not take the laplacian branch.
        assert_eq!(tiling_callback(&lap, 9, false, &roi, &roi, 1.0, 8).overlap, 0);
    }

    #[test]
    fn fcol_uses_the_four_row_bayer_cycle_and_the_six_by_six_table() {
        // A single 2x2 block in the packed word: rows 2 and 3 read the zero tail.
        assert_eq!(fc(0x0000_00b4, 0, 0), 0);
        assert_eq!(fc(0x0000_00b4, 1, 0), 3);
        assert_eq!(fc(0x0000_00b4, 2, 0), 0);
        assert_eq!(fc(0x9494_9494, 0, 0), 0);
        assert_eq!(fc(0x9494_9494, 0, 1), 1);
        assert_eq!(fc(0x9494_9494, 1, 0), 1);
        assert_eq!(fc(0x9494_9494, 1, 1), 2);
        // X-Trans rows from the plan.
        let rows: [[u8; 6]; 6] = [
            [1, 1, 0, 1, 1, 2],
            [1, 1, 2, 1, 1, 0],
            [2, 0, 1, 0, 2, 1],
            [1, 1, 2, 1, 1, 0],
            [1, 1, 0, 1, 1, 2],
            [0, 2, 1, 2, 0, 1],
        ];
        assert_eq!(fcol(9, &rows, 0, 0), 1);
        assert_eq!(fcol(9, &rows, 0, 2), 0);
        assert_eq!(fcol(9, &rows, 5, 5), 1);
        assert_eq!(fcol(9, &rows, -1, -1), rows[5][5] as usize);
    }

    #[test]
    fn round_size_and_processed_extremes_match_the_helpers() {
        assert_eq!(round_size(224, 8), 224);
        assert_eq!(round_size(223, 8), 224);
        assert_eq!(round_size(1, 8), 8);
        assert_eq!(processed_maximum(&[2.0, 1.0, 1.5, 1.0]), 2.0);
        assert_eq!(processed_maximum(&[0.5, 0.25, 0.75, 0.0]), 1.0);
        assert_eq!(processed_minimum(&[2.0, 1.0, 1.5, 1.0]), 1.0);
        assert_eq!(processed_minimum(&[2.0, 3.0, 1.5, 1.0]), 1.5);
    }
}
