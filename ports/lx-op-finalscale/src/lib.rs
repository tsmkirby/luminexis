//! CPU port of darktable 5.6.2 `iop/finalscale.c` — the final scale into the output size.
//!
//! Source references are `FIN:N` for `iop/finalscale.c`, `INTERP:N` for `common/interpolation.c`,
//! `MATH:N` for `common/math.h`, `PIPE:N` for `develop/pixelpipe.h`, `PIPEH:N` for
//! `develop/pixelpipe_hb.h` and `IMGOPM:N` for `develop/imageop_math.c`, all relative to
//! `spikes/s4_dt_build/src/src`. The dossier is `docs/ports/finalscale.md` and the oracle
//! fixtures are `ports/fixtures/finalscale`.
//!
//! # What this module is
//!
//! It is the last thing in the pipe before the display stage: it resamples the working RGB buffer
//! from the pipe's resolution to the requested output resolution with the user's export
//! interpolator. It has one `int dummy` parameter with no processing effect, no migration, no
//! point map and no output-ROI override.
//!
//! # Enablement is a bit predicate, not a pipe kind
//!
//! `commit_params` sets `piece->enabled` for three independent reasons (`FIN:190-198`):
//! an EXPORT pipe, an IMAGE pipe that also carries IMAGE_FINAL, or a CANVAS-or-IMAGE pipe whose
//! `late_scaling` flag is up. Nothing else enables it — a thumbnail or a preview never does.
//!
//! # The ROI callback has an override that is not part of the geometry
//!
//! `modify_roi_in` truncates the origin toward zero, clamps each extent to
//! `max(16, min(ceil(out/s), buf_in))`, clears CL readiness for `s > 1`, and sets the input scale
//! to 1 — and then, *if* the late-scaling predicate holds, throws all of that away and asks for
//! the whole source buffer (`FIN:64-111`). The clamp can also request more than the source holds
//! when the source is smaller than 16, which is why the caller has to record what it actually
//! supplied.
//!
//! # Sampling
//!
//! Export goes through `dt_iop_clip_and_zoom_roi`, which zeroes both origins before the plain
//! resampler, so an export has no phase shift; the non-export path goes through
//! `dt_iop_clip_and_zoom(..., FALSE)`, whose gamma argument is inactive, and keeps the output
//! origin as the phase (`FIN:172-188`, `IMGOPM:153-197`). `distort_mask` always uses the plain
//! one-channel resampler, export or not (`FIN:134-143`).

#![deny(unsafe_code)]

pub mod interp;

pub use interp::{clip01, prepare_plan, resample_mask, resample_rgba, AxisPlan, Branch, Interpolator, Outcome, Roi};
pub use lx_par::threads as kernel_threads;

/// `DT_MODULE_INTROSPECTION(1, …)` (`FIN:27`).
pub const MODULE_VERSION: i32 = 1;

/// `dt_iop_finalscale_params_t` (`FIN:28-31`): one `int` with no processing effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Params {
    pub dummy: i32,
}

impl Params {
    pub const BYTES: usize = 4;

    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        self.dummy.to_le_bytes()
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        Some(Self { dummy: i32::from_le_bytes([b[0], b[1], b[2], b[3]]) })
    }
}

/// What the framework's history reader decides about one row.
///
/// Finalscale has **no** `legacy_params` function at all (`FIN:136-227` has no such symbol), so
/// every row whose version differs from the current one is decided by
/// `develop/develop.c:2628-2670` alone: an older row is dropped (there is nothing to migrate it
/// with), a newer row installs the module defaults. A current row is copied through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryDecision {
    Keep(Params),
    Defaults,
    Drop,
}

/// `develop/develop.c:2628-2670` for a finalscale row, plus the always-on rule.
///
/// `NO_HISTORY_STACK` (`FIN:45-46`) does not make the module always-on by itself; the module is
/// default-enabled and hidden (`FIN:218-221`), which is what forces the row on.
pub fn history_row(version: i32, enabled: bool, blob: &[u8]) -> (HistoryDecision, bool) {
    if version < MODULE_VERSION {
        return (HistoryDecision::Drop, false);
    }
    if version > MODULE_VERSION {
        return (HistoryDecision::Defaults, true);
    }
    let _ = enabled;
    (HistoryDecision::Keep(Params::from_bytes(blob).unwrap_or_default()), true)
}

/// `DT_DEV_PIXELPIPE_*` (`PIPE:41-57`). The `_IS_*` companions are the `dt_pipe_is_*` helpers
/// (`PIPEH:270-313`), which are plain bit tests.
pub mod pipe {
    pub const NONE: i32 = 0;
    pub const EXPORT: i32 = 1 << 0;
    pub const FULL: i32 = 1 << 1;
    pub const PREVIEW: i32 = 1 << 2;
    pub const THUMBNAIL: i32 = 1 << 3;
    pub const PREVIEW2: i32 = 1 << 4;
    pub const SCREEN: i32 = PREVIEW | FULL | PREVIEW2;
    pub const CANVAS: i32 = FULL | PREVIEW2;
    pub const ANY: i32 = EXPORT | FULL | PREVIEW | THUMBNAIL | PREVIEW2;
    pub const FAST: i32 = 1 << 8;
    /// `DT_DEV_PIXELPIPE_IMAGE`, the extra `dt_dev_image()` flag.
    pub const IMAGE: i32 = 1 << 9;
    /// `DT_DEV_PIXELPIPE_IMAGE_FINAL`, the extra `dt_dev_image()` flag that marks "use finalscale".
    pub const IMAGE_FINAL: i32 = 1 << 10;
    pub const BASIC: i32 = FULL | PREVIEW;

    pub fn is_export(t: i32) -> bool {
        t & EXPORT != 0
    }
    pub fn is_image(t: i32) -> bool {
        t & IMAGE != 0
    }
    pub fn is_image_final(t: i32) -> bool {
        t & IMAGE_FINAL != 0
    }
    pub fn is_canvas(t: i32) -> bool {
        t & CANVAS != 0
    }
    pub fn is_thumb(t: i32) -> bool {
        t & THUMBNAIL != 0
    }
    pub fn is_full(t: i32) -> bool {
        t & FULL != 0
    }
}

/// `_gui_fullpipe` (`FIN:59-63`): a CANVAS or IMAGE pipe with late scaling enabled.
///
/// The name is a misnomer in the source: it is not about the GUI. It reads the develop's
/// `late_scaling.enabled`, which the capture sets directly.
pub fn gui_fullpipe(pipe_type: i32, late_scaling: bool) -> bool {
    (pipe::is_canvas(pipe_type) || pipe::is_image(pipe_type)) && late_scaling
}

/// `commit_params` (`FIN:190-198`): the only thing it does is decide enablement.
pub fn commit_enabled(pipe_type: i32, late_scaling: bool) -> bool {
    pipe::is_export(pipe_type)
        || (pipe::is_image(pipe_type) && pipe::is_image_final(pipe_type))
        || gui_fullpipe(pipe_type, late_scaling)
}

/// What `modify_roi_in` needs to know about the piece and the develop.
#[derive(Clone, Copy, Debug)]
pub struct RoiContext {
    /// `piece->buf_in` — the source buffer the module may ask for.
    pub buf_in_w: i32,
    pub buf_in_h: i32,
    /// `piece->process_cl_ready` on entry.
    pub process_cl_ready: bool,
}

/// The outcome of `modify_roi_in`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoiIn {
    pub roi: Roi,
    /// `piece->process_cl_ready` after the call. Cleared for `scale > 1`.
    pub process_cl_ready: bool,
}

/// `modify_roi_in` (`FIN:64-111`).
///
/// The origin is a truncation toward zero of `out.origin / s` — an `int` division of a float
/// target, so `-1.0f` becomes `-1`, not `-2`. Each extent is
/// `max(16, min(ceil(out.extent / s), buf_in.extent))`: the inner `min` protects the source, the
/// outer `max` can still exceed it when the source is below 16.
///
/// This is the geometry before the late-scaling override, which needs the pipe type; see
/// [`modify_roi_in_for_pipe`].
pub fn modify_roi_in(roi_out: &Roi, ctx: &RoiContext) -> RoiIn {
    let s = roi_out.scale;
    let x = (roi_out.x as f32 / s) as i32;
    let y = (roi_out.y as f32 / s) as i32;
    let width = ceil_min(roi_out.width, s, ctx.buf_in_w);
    let height = ceil_min(roi_out.height, s, ctx.buf_in_h);

    let mut process_cl_ready = ctx.process_cl_ready;
    // "As long as we don't support upscaling via OpenCL we can & should disable OpenCL here to
    // avoid the costly later fallback to CPU upscaling" (`FIN:98-101`).
    if s > 1.0 {
        process_cl_ready = false;
    }
    let scale = 1.0f32;
    RoiIn { roi: Roi::new(x, y, width, height, scale), process_cl_ready }
}

/// `MAX(16, MIN(ceilf(extent / scale), source))` from `FIN:92-95`.
#[inline]
fn ceil_min(extent: i32, scale: f32, source: i32) -> i32 {
    // The shipped module multiplies by one rounded f32 reciprocal; only the origin is divided.
    let requested = (extent as f32 * (1.0 / scale)).ceil() as i32;
    requested.min(source).max(16)
}

/// `modify_roi_in` with the pipe type, so the late-scaling override can fire.
pub fn modify_roi_in_for_pipe(roi_out: &Roi, ctx: &RoiContext, pipe_type: i32, late_scaling: bool) -> RoiIn {
    let mut r = modify_roi_in(roi_out, ctx);
    if gui_fullpipe(pipe_type, late_scaling) {
        r.roi.x = 0;
        r.roi.y = 0;
        r.roi.width = ctx.buf_in_w;
        r.roi.height = ctx.buf_in_h;
    }
    r
}

/// `tiling_callback` (`FIN:113-132`), in the source's own order.
///
/// The area products are `int` multiplications cast to `float`, and the factor is
/// `1 + r` plus a further `0.5` iff `r != 1`. The four-pixel overlap is reported, not proven.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiling {
    pub factor: f32,
    pub factor_cl: f32,
    pub maxbuf: f32,
    pub maxbuf_cl: f32,
    pub overhead: f32,
    pub overlap: f32,
    pub align: f32,
}

/// The area ratio as the source computes it: `(float)(out.w*out.h) / (float)(in.w*in.h)`.
pub fn area_ratio(roi_in: &Roi, roi_out: &Roi) -> f32 {
    (roi_out.width * roi_out.height) as f32 / (roi_in.width * roi_in.height) as f32
}

pub fn tiling_callback(roi_in: &Roi, roi_out: &Roi) -> Tiling {
    let ioratio = area_ratio(roi_in, roi_out);
    let mut factor = 1.0f32 + ioratio;
    factor += if ioratio != 1.0 { 0.5 } else { 0.0 };
    Tiling {
        factor,
        factor_cl: factor,
        maxbuf: 1.0,
        maxbuf_cl: 1.0,
        overhead: 0.0,
        overlap: 4.0,
        align: 1.0,
    }
}

/// How `process` samples: the export wrapper (both origins zeroed) or the plain path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampling {
    /// `dt_iop_clip_and_zoom_roi` (`IMGOPM:186-192`): `dt_interpolation_resample_roi`.
    Export,
    /// `dt_iop_clip_and_zoom(..., FALSE)` (`IMGOPM:153-184`): the plain resampler, since the
    /// gamma argument is FALSE and no `linear` buffer is allocated.
    Plain,
}

impl Sampling {
    /// `process`'s choice (`FIN:172-188`).
    pub fn for_pipe(pipe_type: i32) -> Sampling {
        if pipe::is_export(pipe_type) {
            Sampling::Export
        } else {
            Sampling::Plain
        }
    }
}

/// `process` (`FIN:172-188`) on RGBA.
///
/// `out` is `roi_out.width * roi_out.height * 4` floats and `input` is
/// `roi_in.width * roi_in.height * 4`. The export wrapper zeroes both origins before resampling;
/// the plain path keeps them, so the output origin becomes the phase shift.
pub fn process(
    itor: Interpolator,
    sampling: Sampling,
    out: &mut [f32],
    roi_out: &Roi,
    input: &[f32],
    roi_in: &Roi,
) -> Result<Outcome, interp::Error> {
    match sampling {
        Sampling::Export => resample_rgba(itor, out, &roi_out.without_origin(), input, &roi_in.without_origin()),
        Sampling::Plain => resample_rgba(itor, out, roi_out, input, roi_in),
    }
}

/// `distort_mask` (`FIN:134-143`): always the **plain** one-channel resampler, on export too.
///
/// `out` is `roi_out.width * roi_out.height` floats and `input` is
/// `roi_in.width * roi_in.height`.
pub fn distort_mask(
    itor: Interpolator,
    out: &mut [f32],
    roi_out: &Roi,
    input: &[f32],
    roi_in: &Roi,
) -> Result<Outcome, interp::Error> {
    resample_mask(itor, out, roi_out, input, roi_in)
}

/// `dt_pipe_is_export`-independent facts a caller needs to reproduce a run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunPlan {
    pub enabled: bool,
    pub sampling: Sampling,
    pub interpolator: Interpolator,
    pub cl_ready: bool,
    pub requested: Roi,
}

/// Everything the three callbacks derive from one `(pipe, params, develop)` triple, in the
/// source's order: commit, then ROI negotiation, then sampling.
pub fn plan_run(
    pipe_type: i32,
    late_scaling: bool,
    roi_out: &Roi,
    ctx: &RoiContext,
    pref: Option<&str>,
) -> RunPlan {
    let enabled = commit_enabled(pipe_type, late_scaling);
    let roi = modify_roi_in_for_pipe(roi_out, ctx, pipe_type, late_scaling);
    RunPlan {
        enabled,
        sampling: Sampling::for_pipe(pipe_type),
        interpolator: Interpolator::from_preference(pref),
        cl_ready: roi.process_cl_ready,
        requested: roi.roi,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_requested_extent_uses_the_shipped_reciprocal() {
        let ctx = RoiContext { buf_in_w: 6000, buf_in_h: 6000, process_cl_ready: true };
        let out = Roi::new(0, 0, 1920, 1920, f32::from_bits(0x3ef5_c28f));
        let got = modify_roi_in(&out, &ctx).roi;
        assert_eq!((got.width, got.height), (4001, 4001));
    }

    #[test]
    fn the_dummy_parameter_is_four_bytes() {
        let p = Params { dummy: -1 };
        let b = p.to_bytes();
        assert_eq!(b.len(), 4);
        assert_eq!(Params::from_bytes(&b), Some(p));
        assert_eq!(Params::from_bytes(&b[..3]), None);
    }

    #[test]
    fn there_is_no_migration_so_every_older_row_is_dropped() {
        let blob = Params { dummy: 37 }.to_bytes();
        assert_eq!(history_row(0, true, &blob).0, HistoryDecision::Drop);
        assert!(!history_row(0, true, &blob).1);
        assert_eq!(history_row(2, false, &blob).0, HistoryDecision::Defaults);
        assert!(history_row(2, false, &blob).1);
        assert_eq!(history_row(1, false, &blob), (HistoryDecision::Keep(Params { dummy: 37 }), true));
    }

    #[test]
    fn enablement_is_three_independent_predicates() {
        // An export pipe is always enabled.
        assert!(commit_enabled(pipe::EXPORT, false));
        // IMAGE needs IMAGE_FINAL as well.
        assert!(commit_enabled(pipe::FULL | pipe::PREVIEW | pipe::IMAGE | pipe::IMAGE_FINAL, false));
        assert!(!commit_enabled(pipe::FULL | pipe::PREVIEW | pipe::IMAGE, false));
        assert!(!commit_enabled(pipe::FULL | pipe::IMAGE_FINAL, false));
        // A CANVAS or IMAGE pipe whose late scaling is up.
        assert!(commit_enabled(pipe::CANVAS, true));
        assert!(commit_enabled(pipe::IMAGE, true));
        assert!(!commit_enabled(pipe::CANVAS, false));
        // `CANVAS` is itself `FULL | PREVIEW2`, so either bit alone satisfies the test: a
        // PREVIEW2-only pipe *is* a canvas pipe by the source's own definition, and the capture
        // records it enabled with late scaling (the same fact `pipe-enable-policy` shows).
        assert_eq!(pipe::PREVIEW2 & pipe::CANVAS, pipe::PREVIEW2);
        assert!(commit_enabled(pipe::PREVIEW2, true));
        assert!(commit_enabled(pipe::FULL, true));
        assert!(!commit_enabled(pipe::PREVIEW2, false));
        // A plain PREVIEW carries neither bit, and a thumbnail is never enabled.
        assert!(!commit_enabled(pipe::PREVIEW, true));
        assert!(!commit_enabled(pipe::THUMBNAIL, true));
        assert!(!commit_enabled(pipe::NONE, true));
    }

    #[test]
    fn the_requested_extent_clamps_to_sixteen_after_the_source() {
        let ctx = RoiContext { buf_in_w: 1, buf_in_h: 1, process_cl_ready: true };
        let out = Roi::new(0, 0, 1, 1, 0.5);
        let r = modify_roi_in(&out, &ctx);
        // ceil(1/0.5) = 2, min(2, 1) = 1, max(16, 1) = 16: the outer max exceeds the source.
        assert_eq!(r.roi, Roi::new(0, 0, 16, 16, 1.0));
    }

    #[test]
    fn the_origin_truncates_toward_zero() {
        let ctx = RoiContext { buf_in_w: 257, buf_in_h: 193, process_cl_ready: true };
        let out = Roi::new(-1, -3, 257, 193, 0.5);
        let r = modify_roi_in(&out, &ctx);
        assert_eq!((r.roi.x, r.roi.y), (-2, -6), "truncation of -2.0 and -6.0 exactly");
        let out = Roi::new(-1, -3, 257, 193, 3.0);
        let r = modify_roi_in(&out, &ctx);
        assert_eq!((r.roi.x, r.roi.y), (0, -1), "-0.333.. truncates to 0, -1.0 to -1");
    }

    #[test]
    fn upscaling_clears_cl_readiness_after_the_extents_are_derived() {
        let ctx = RoiContext { buf_in_w: 100, buf_in_h: 100, process_cl_ready: true };
        assert!(!modify_roi_in(&Roi::new(0, 0, 40, 40, 1.5), &ctx).process_cl_ready);
        assert!(modify_roi_in(&Roi::new(0, 0, 40, 40, 1.0), &ctx).process_cl_ready);
        assert!(modify_roi_in(&Roi::new(0, 0, 40, 40, 0.5), &ctx).process_cl_ready);
    }

    #[test]
    fn late_scaling_overrides_the_whole_rectangle() {
        let ctx = RoiContext { buf_in_w: 100, buf_in_h: 60, process_cl_ready: true };
        let out = Roi::new(7, 9, 40, 30, 0.5);
        let plain = modify_roi_in_for_pipe(&out, &ctx, pipe::CANVAS, false);
        assert_eq!(plain.roi, Roi::new(14, 18, 80, 60, 1.0));
        let late = modify_roi_in_for_pipe(&out, &ctx, pipe::CANVAS, true);
        assert_eq!(late.roi, Roi::new(0, 0, 100, 60, 1.0));
        // An export pipe is not a CANVAS pipe, so late scaling does nothing to it.
        let export = modify_roi_in_for_pipe(&out, &ctx, pipe::EXPORT, true);
        assert_eq!(export.roi, Roi::new(14, 18, 80, 60, 1.0));
    }

    #[test]
    fn the_tiling_factor_adds_a_half_only_when_the_areas_differ() {
        let a = Roi::new(0, 0, 128, 96, 0.5);
        assert_eq!(tiling_callback(&a, &a).factor, 2.0);
        let out = Roi::new(0, 0, 385, 289, 1.5);
        let inp = Roi::new(0, 0, 257, 193, 1.0);
        let t = tiling_callback(&inp, &out);
        assert_eq!(t.factor, 1.0 + (385 * 289) as f32 / (257 * 193) as f32 + 0.5);
        assert_eq!(t.factor_cl, t.factor);
        assert_eq!((t.maxbuf, t.maxbuf_cl, t.overhead, t.overlap, t.align), (1.0, 1.0, 0.0, 4.0, 1.0));
    }

    #[test]
    fn the_area_ratio_is_computed_from_integer_products() {
        // Equal areas with unequal sides: the ratio is exactly 1, so no extra half.
        let inp = Roi::new(0, 0, 100, 50, 1.0);
        let out = Roi::new(0, 0, 50, 100, 1.0);
        assert_eq!(area_ratio(&inp, &out), 1.0);
        assert_eq!(tiling_callback(&inp, &out).factor, 2.0);
    }

    #[test]
    fn the_preference_falls_back_to_bilinear_and_a_fresh_config_is_lanczos3() {
        assert_eq!(Interpolator::from_preference(Some("bilinear")), Interpolator::Bilinear);
        assert_eq!(Interpolator::from_preference(Some("bicubic")), Interpolator::Bicubic);
        assert_eq!(Interpolator::from_preference(Some("lanczos2")), Interpolator::Lanczos2);
        assert_eq!(Interpolator::from_preference(Some("lanczos3")), Interpolator::Lanczos3);
        // The factory falls back to bilinear for null and for an unrecognised name.
        assert_eq!(Interpolator::from_preference(None), Interpolator::Bilinear);
        assert_eq!(Interpolator::from_preference(Some("")), Interpolator::Bilinear);
        assert_eq!(Interpolator::from_preference(Some("lanczos4")), Interpolator::Bilinear);
        // The two defaults are different values, which is the whole point of the note.
        assert_eq!(Interpolator::FRESH_CONFIG, Interpolator::Lanczos3);
        assert_eq!(Interpolator::FACTORY_FALLBACK, Interpolator::Bilinear);
        // The warp key and its bicubic default never reach here.
        assert_ne!(Interpolator::FRESH_CONFIG, Interpolator::Bicubic);
    }
}
