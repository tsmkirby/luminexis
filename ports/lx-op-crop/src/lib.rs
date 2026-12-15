//! CPU port of darktable 5.6.2 `iop/crop.c`.
//!
//! Source references are `CROP:N` for `iop/crop.c` and `IMG`/`IBUF` for `common/image.c` and
//! `common/imagebuf.c`, relative to `spikes/s4_dt_build/src/src`. The dossier is `docs/ports/crop.md`
//! and the oracle fixtures are `ports/fixtures/crop`.
//!
//! # Scope
//!
//! - the v3 params and the piece data (`CROP:43-69,112-118`), plus `reload_defaults`' usercrop map
//!   (`CROP:882-893`, `IMG:2243-2244`);
//! - `legacy_params` v1 -> v2 (`CROP:207-222`) and v2 -> v3 with the aspect repair (`CROP:221-301`);
//! - `commit_params` (`CROP:617-656`) including the focused-BASIC override, the independent edge clamps
//!   and the sensor-aspect rule;
//! - `_reduce_aligners` (`CROP:305-322`) and `modify_roi_out` (`CROP:513-574`) with the export/thumbnail
//!   alignment branch;
//! - `modify_roi_in` (`CROP:576-592`);
//! - `distort_transform` / `distort_backtransform` (`CROP:463-505`) and the offset they read
//!   (`CROP:445-461`);
//! - `process` / `distort_mask` as `dt_iop_copy_image_roi` (`CROP:594-615`, `IBUF:186-238`).
//!
//! The OpenCL path (`CROP:602-613`) is a local origin-to-origin image copy with no padding kernel, so
//! it cannot serve the zero-fill branch; it is not ported and the CPU copy is the specification for
//! both. The GUI - dragging, guides, `_commit_box`, `_set_max_clip` - writes params rather than pixels
//! and is not ported.
//!
//! # Numerics
//!
//! Every boundary is f32 and every truncation is C's toward zero. `CLAMPF` (`COMMON/math.h:80`) is
//! spelled as the source's two comparisons, which also gives its unordered-value behaviour: a NaN maps
//! to the lower bound, because `(a >= mn)` is false. `feqf` is `fabsf(a - b) < eps` with the subtraction
//! in f32, so a NaN comparison is false and an infinite difference is not "close".
//!
//! # Tolerance
//!
//! Zero. The geometry is integer after the two truncations and the copy is a byte move.

#![forbid(unsafe_code)]
// The point maps' pair loops are transcribed from the source's `for(i = 0; i < points_count * 2; i += 2)`
// and `chunks_exact_mut(2)` states that stride the way the C does; `as_chunks_mut` is newer than the
// toolchain this port targets.
#![allow(clippy::chunks_exact_to_as_chunks)]

use lx_par::par_bands_mut;

pub use lx_par::threads as kernel_threads;

/// `MIN_CROP_SIZE` (`CROP:47`).
pub const MIN_CROP_SIZE: f32 = 0.01;

/// The smallest output extent `modify_roi_out` will produce on either axis (`CROP:533-534`).
pub const MIN_OUTPUT: i32 = 4;

/// `dt_iop_crop_params_t` (`CROP:61-69`): four normalized edges, then the ratio as a fraction, 24 bytes.
///
/// The introspection declares `$MIN: 0.0 $MAX: 1.0` on the edges and `$DEFAULT: -1` on both ratio
/// fields; the edges' *stored* defaults come from `reload_defaults`, which maps the image's usercrop
/// (0,0,1,1 when the image has none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// `cx`, the left edge.
    pub cx: f32,
    /// `cy`, the top edge.
    pub cy: f32,
    /// `cw`, the right edge.
    pub cw: f32,
    /// `ch`, the bottom edge.
    pub ch: f32,
    pub ratio_n: i32,
    pub ratio_d: i32,
}

impl Default for Params {
    /// A fresh history row: the full frame with the `-1/-1` ratio sentinel, which `commit_params`
    /// reads as the *defined* ratio `-1/-1 = +1` (unit aligners), not as the sensor aspect.
    fn default() -> Self {
        Self { cx: 0.0, cy: 0.0, cw: 1.0, ch: 1.0, ratio_n: -1, ratio_d: -1 }
    }
}

impl Params {
    pub const BYTES: usize = 24;

    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut b = [0u8; Self::BYTES];
        b[0..4].copy_from_slice(&self.cx.to_le_bytes());
        b[4..8].copy_from_slice(&self.cy.to_le_bytes());
        b[8..12].copy_from_slice(&self.cw.to_le_bytes());
        b[12..16].copy_from_slice(&self.ch.to_le_bytes());
        b[16..20].copy_from_slice(&self.ratio_n.to_le_bytes());
        b[20..24].copy_from_slice(&self.ratio_d.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let i = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some(Self { cx: f(0), cy: f(4), cw: f(8), ch: f(12), ratio_n: i(16), ratio_d: i(20) })
    }
}

/// `CLAMPF` (`common/math.h:80`): `(a >= mn) ? ((a <= mx) ? a : mx) : mn`.
///
/// A NaN takes the lower bound, because both comparisons are false. The port states that explicitly
/// rather than relying on `f32::clamp`, which panics on a NaN bound and treats a NaN value differently.
#[inline]
pub fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if a >= mn {
        if a <= mx {
            a
        } else {
            mx
        }
    } else {
        mn
    }
}

/// `CLAMP` on integers (`common/math.h:79`), used by `modify_roi_in`'s `roi_in->x` clamp.
#[inline]
fn clampi(a: i32, mn: i32, mx: i32) -> i32 {
    if a >= mn {
        if a <= mx {
            a
        } else {
            mx
        }
    } else {
        mn
    }
}

/// `feqf` (`common/math.h:127-132`): `fabsf(v1 - v2) < eps`.
///
/// The subtraction is f32, so the difference of two nearby large values can round to zero and compare
/// equal. A NaN difference is not less than `eps`, which is the comparison the source's `fabsf` gets
/// under IEEE.
#[inline]
pub fn feqf(v1: f32, v2: f32, eps: f32) -> bool {
    (v1 - v2).abs() < eps
}

/// `dt_image_get_sensor_ratio` (`common/image.c:1125-1130`): the longer side over the shorter, each
/// floored at one, computed in f32.
pub fn sensor_ratio(p_width: i32, p_height: i32) -> f32 {
    let sw = p_width.max(1) as f32;
    let sh = p_height.max(1) as f32;
    if sw > sh {
        sw / sh
    } else {
        sh / sw
    }
}

/// `reload_defaults` (`CROP:882-893`): `dt_image_t.usercrop` is `[top, left, bottom, right]` and the
/// params hold `cx, cy, cw, ch`, so the map is `cx = usercrop[1]`, `cy = usercrop[0]`,
/// `cw = usercrop[3]`, `ch = usercrop[2]`. The ratio fields take their own `-1/-1` default.
pub fn reload_defaults(usercrop_tlbr: [f32; 4]) -> Params {
    Params {
        cx: usercrop_tlbr[1],
        cy: usercrop_tlbr[0],
        cw: usercrop_tlbr[3],
        ch: usercrop_tlbr[2],
        ratio_n: -1,
        ratio_d: -1,
    }
}

/// What `legacy_params` returns for one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Migration {
    /// The module produced a new params blob at this version.
    Done { params: Params, new_version: i32 },
    /// The module rejected the request (`return 1`); the framework decides what to do.
    Rejected,
}

/// `legacy_params` (`CROP:170-303`), one step only - the framework loops until it reaches the current
/// version, so a v1 blob passes through both branches in real use (`develop/imageop.c:1364-1414`).
///
/// * v1 (24 bytes) -> v2 (28 bytes): the six fields copied and a 32-bit `aligned` flag appended as
///   `FALSE`. The flag survives into a v3 diagnostic but the v3 layout has no room for it, so the
///   v2 -> v3 step drops it.
/// * v2 -> v3: the four-field repair at `CROP:222-299`. It runs only with `self` and `dev` present, so
///   the port takes the processed dimensions and the stored orientation explicitly; `None` for either
///   means the caller has no image and the box is copied through.
/// * anything else is rejected.
pub fn legacy_params(
    old: &[u8],
    old_version: i32,
    image: Option<&RepairImage>,
) -> Migration {
    match old_version {
        1 => {
            if old.len() < 24 {
                return Migration::Rejected;
            }
            // v2 is the same 24 bytes with a trailing gboolean.
            let mut p = match Params::from_bytes(old) {
                Some(p) => p,
                None => return Migration::Rejected,
            };
            // `n->aligned = FALSE` at offset 24; the port keeps the value out of `Params` because the
            // v3 layout has no field for it, and states that in `v2_aligned` below.
            let _ = &mut p;
            Migration::Done { params: p, new_version: 2 }
        }
        2 => {
            let Some(mut p) = Params::from_bytes(old) else { return Migration::Rejected };
            // `CROP:229`: the repair needs self and dev, and it only fires for the original-image ratio.
            if let Some(img) = image {
                if p.ratio_n == 0 && p.ratio_d.abs() == 1 {
                    repair_v2_box(&mut p, img);
                }
            }
            Migration::Done { params: p, new_version: 3 }
        }
        _ => Migration::Rejected,
    }
}

/// The flag a v2 blob carries at offset 24. The repair only logs it (`o->aligned` in the warning), so
/// the port exposes it for the diagnostic and nothing else.
pub fn v2_aligned(old: &[u8]) -> Option<bool> {
    if old.len() < 28 {
        return None;
    }
    Some(i32::from_le_bytes([old[24], old[25], old[26], old[27]]) != 0)
}

/// The image state the v2 -> v3 repair reads (`CROP:230-231`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepairImage {
    /// `image_storage.p_width`.
    pub p_width: i32,
    /// `image_storage.p_height`.
    pub p_height: i32,
    /// `image_storage.orientation`, used *literally* - a stored -1 keeps its swap bit clear and so
    /// reads as landscape, unlike `flip`'s getter which maps -1 to `ORIENTATION_NONE` first.
    pub orientation: i32,
}

/// The v2 -> v3 box repair (`CROP:230-290`), byte-exact.
///
/// The reference ratio is `pw/ph` without sorting the sensor aspect (`CROP:234`), while the "landscape"
/// flag is the stored orientation's swap bit. A box whose `dx/dy` or `dy/dx` is already within 0.01 of
/// that ratio is kept; otherwise one edge is recomputed so the extent matches the ratio. The
/// `safe` guard (both processed dimensions above four) gates the whole correction, and when it fails
/// the box is kept untouched even though `ratio` then falls back to 1.0.
fn repair_v2_box(p: &mut Params, img: &RepairImage) {
    let pwd = img.p_width.max(1) as f32;
    let pht = img.p_height.max(1) as f32;
    let safe = pwd > 4.0 && pht > 4.0;
    let ratio = if safe { pwd / pht } else { 1.0 };
    // `(orientation & ORIENTATION_SWAP_XY) == 0`
    let landscape = (img.orientation & 4) == 0;
    let wd = if landscape { pwd } else { pht };
    let ht = if landscape { pht } else { pwd };

    let px = p.cx * wd;
    let py = p.cy * ht;
    let dx = (p.cw - p.cx) * wd;
    let dy = (p.ch - p.cy) * ht;

    // `feqf(ratio, dx / dy, 0.01f) || feqf(ratio, dy / dx, 0.01f)`. A zero divisor produces an
    // infinity, and `feqf` is then false.
    let correct = feqf(ratio, dx / dy, 0.01) || feqf(ratio, dy / dx, 0.01);
    if correct || !safe {
        return;
    }
    let flipped = p.ratio_d < 0;
    if landscape {
        if flipped {
            // new_dx = dy / ratio; cw = (new_dx + px) / wd
            p.cw = (dy / ratio + px) / wd;
        } else {
            // new_dy = dx / ratio; ch = (new_dy + py) / ht
            p.ch = (dx / ratio + py) / ht;
        }
    } else if flipped {
        // new_dx = dy * ratio; cw = (new_dx + px) / wd
        p.cw = (dy * ratio + px) / wd;
    } else {
        // The portrait arm recomputes cw from dy / ratio, not ch.
        p.cw = (dy / ratio + px) / wd;
    }
}

/// Which pipe a piece belongs to, reduced to the predicates the module reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pipe {
    /// `DT_DEV_PIXELPIPE_EXPORT` (`1 << 0`).
    pub export: bool,
    /// `DT_DEV_PIXELPIPE_FULL` (`1 << 1`); `BASIC` is `FULL | PREVIEW` (`develop/pixelpipe.h:56`).
    pub full: bool,
    /// `DT_DEV_PIXELPIPE_PREVIEW` (`1 << 2`).
    pub preview: bool,
    /// `DT_DEV_PIXELPIPE_THUMBNAIL` (`1 << 3`).
    pub thumbnail: bool,
}

impl Pipe {
    /// `dt_pipe_is_basic` (`develop/pixelpipe_hb.h:286-289`): `type & BASIC`.
    pub fn is_basic(&self) -> bool {
        self.full || self.preview
    }
    /// `dt_pipe_is_export(piece->pipe) || dt_pipe_is_thumb(piece->pipe)` (`CROP:536`).
    pub fn aligns(&self) -> bool {
        self.export || self.thumbnail
    }
    /// The bit word the captures record, so a fixture's `pipe_type` can be read back.
    pub fn from_bits(bits: i32) -> Self {
        Self {
            export: bits & 1 != 0,
            full: bits & 2 != 0,
            preview: bits & 4 != 0,
            thumbnail: bits & 8 != 0,
        }
    }
}

/// `dt_iop_crop_data_t` (`CROP:112-118`): the committed box, the forced aspect and the raw ratio words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    /// `aspect`: `0` freehand, `+pratio`/`-pratio` for the original image, else `rd/rn`.
    pub aspect: f32,
    pub cx: f32,
    pub cy: f32,
    pub cw: f32,
    pub ch: f32,
    pub ratio_n: i32,
    pub ratio_d: i32,
}

impl Data {
    /// The piece data layout the captures record: `aspect` first, then the box, then the two words,
    /// 28 bytes.
    pub const BYTES: usize = 28;

    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut b = [0u8; Self::BYTES];
        b[0..4].copy_from_slice(&self.aspect.to_le_bytes());
        b[4..8].copy_from_slice(&self.cx.to_le_bytes());
        b[8..12].copy_from_slice(&self.cy.to_le_bytes());
        b[12..16].copy_from_slice(&self.cw.to_le_bytes());
        b[16..20].copy_from_slice(&self.ch.to_le_bytes());
        b[20..24].copy_from_slice(&self.ratio_n.to_le_bytes());
        b[24..28].copy_from_slice(&self.ratio_d.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let i = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some(Self {
            aspect: f(0),
            cx: f(4),
            cy: f(8),
            cw: f(12),
            ch: f(16),
            ratio_n: i(20),
            ratio_d: i(24),
        })
    }
}

/// What `commit_params` needs beyond the params (`CROP:619-621`).
#[derive(Clone, Copy, Debug)]
pub struct CommitCtx {
    /// `dt_iop_has_focus(self)`: the develop is GUI-attached and this module has it.
    pub has_focus: bool,
    pub pipe: Pipe,
    /// `dt_image_get_sensor_ratio(&self->dev->image_storage)`.
    pub sensor_ratio: f32,
}

/// `commit_params` (`CROP:617-656`).
///
/// A focused BASIC pipe forces the full frame and aspect zero, and still copies both ratio words -
/// which is why the capture's 25 focus rows show a zero aspect beside `-1/-1`. Otherwise the four edges
/// are clamped **independently**, so an inverted box (`cw < cx`) survives, and the aspect comes from the
/// ratio pair: `0` freehand, the signed sensor ratio for `rn == 0 && |rd| == 1`, else `rd / rn` as an
/// f32 divide. A zero `rd` therefore yields a zero aspect even with a nonzero `rn`.
pub fn commit_params(p: &Params, ctx: &CommitCtx) -> (Data, bool) {
    if ctx.has_focus && ctx.pipe.is_basic() {
        return (
            Data {
                aspect: 0.0,
                cx: 0.0,
                cy: 0.0,
                cw: 1.0,
                ch: 1.0,
                ratio_n: p.ratio_n,
                ratio_d: p.ratio_d,
            },
            true,
        );
    }
    let cx = clampf(p.cx, 0.0, 1.0 - MIN_CROP_SIZE);
    let cy = clampf(p.cy, 0.0, 1.0 - MIN_CROP_SIZE);
    let cw = clampf(p.cw, MIN_CROP_SIZE, 1.0);
    let ch = clampf(p.ch, MIN_CROP_SIZE, 1.0);

    let rd = p.ratio_d;
    let rn = p.ratio_n;
    let aspect = if rn == 0 && rd.abs() == 1 {
        // The signed sensor ratio: the sign records the toggle.
        if rd > 0 {
            ctx.sensor_ratio
        } else {
            -ctx.sensor_ratio
        }
    } else if rn == 0 {
        0.0
    } else {
        // `(float)rd / (float)rn`, so a zero `rn` is impossible here and a zero `rd` gives zero.
        rd as f32 / rn as f32
    };
    (
        Data { aspect, cx, cy, cw, ch, ratio_n: p.ratio_n, ratio_d: p.ratio_d },
        true,
    )
}

/// `_reduce_aligners` (`CROP:305-322`).
///
/// Divides out common factors from 7 down to 2, **repeatedly** - which is not a GCD, so a common prime
/// above 7 (11, say) survives. The reduced pair is "exact" when both values are at most 16 and at least
/// one exceeds 1. The inputs are taken as magnitudes with a floor of one, so a negative ratio field is
/// usable and `abs(INT_MIN)` - which has no portable result in C - is defined here as its magnitude.
pub fn reduce_aligners(align_w: i32, align_h: i32) -> (i32, i32, bool) {
    let mut aw = align_w.unsigned_abs().max(1) as i64;
    let mut ah = align_h.unsigned_abs().max(1) as i64;
    for i in (2..=7i64).rev() {
        while aw % i == 0 && ah % i == 0 {
            aw /= i;
            ah /= i;
        }
    }
    let exact = aw <= 16 && ah <= 16 && (aw > 1 || ah > 1);
    (aw as i32, ah as i32, exact)
}

/// `dt_iop_roi_t`, the fields the module touches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

impl Roi {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height, scale: 1.0 }
    }
    pub fn with_scale(x: i32, y: i32, width: i32, height: i32, scale: f32) -> Self {
        Self { x, y, width, height, scale }
    }
}

/// `modify_roi_out` (`CROP:513-574`).
///
/// The origins are `max(0, trunc(w*cx))` **relative to the supplied extent** - the input ROI's own
/// origin is not added - and the extents are `max(4, trunc(w*(cw-cx)))`. Scale is copied unchanged.
///
/// For an export or thumbnail pipe with both ratio fields nonzero, the output is then reduced to a
/// multiple of the reduced aligner pair: the remainder is taken on each axis and half of it (integer
/// division, so an odd remainder rounds the centre shift down) moves the origin inwards. The
/// ratio-preserving widths and heights that branch computes feed the log only and never replace the
/// modulus-aligned rectangle.
pub fn modify_roi_out(d: &Data, roi_in: &Roi, pipe: Pipe) -> Roi {
    let mut out = *roi_in;

    let px = roi_in.width as f32 * d.cx;
    let py = roi_in.height as f32 * d.cy;
    let odx = roi_in.width as f32 * (d.cw - d.cx);
    let ody = roi_in.height as f32 * (d.ch - d.cy);

    out.x = (px as i32).max(0);
    out.y = (py as i32).max(0);
    out.width = (odx as i32).max(MIN_OUTPUT);
    out.height = (ody as i32).max(MIN_OUTPUT);

    let aligned = d.ratio_d != 0 && d.ratio_n != 0;
    if !pipe.aligns() || !aligned {
        return out;
    }

    // `CROP:541-559`: the ratio-preserving sizes are computed here and used only in the log line.
    let odx_floor = odx.floor();
    let ody_floor = ody.floor();
    let aspect = if d.aspect < 0.0 { (1.0f32 / d.aspect).abs() } else { d.aspect };
    let keep_aspect = aspect > 1e-5;
    let landscape = roi_in.width >= roi_in.height;
    if keep_aspect {
        if odx_floor > ody_floor {
            let _height = if landscape { odx_floor / aspect } else { odx_floor * aspect }.floor();
        } else {
            let _width = if landscape { ody_floor * aspect } else { ody_floor / aspect }.floor();
        }
    }

    let (aw_raw, ah_raw) = if out.width >= out.height {
        (d.ratio_d, d.ratio_n)
    } else {
        (d.ratio_n, d.ratio_d)
    };
    let (aw, ah, exact) = reduce_aligners(aw_raw, ah_raw);
    let dw = if exact { out.width % aw } else { 0 };
    let dh = if exact { out.height % ah } else { 0 };
    out.x += dw / 2;
    out.y += dh / 2;
    out.width = (out.width - dw).max(MIN_OUTPUT);
    out.height = (out.height - dh).max(MIN_OUTPUT);
    out
}

/// `modify_roi_in` (`CROP:576-592`).
///
/// The output rectangle's *extents* and scale carry over, and the origin is shifted by the crop's own
/// fraction of the scaled input buffer, then clamped to `[0, floor(scaled extent)]`. The crop's extent
/// is not subtracted and the export remainder is not added explicitly; the clamp is what keeps the
/// origin inside the buffer.
pub fn modify_roi_in(d: &Data, buf_in_width: i32, buf_in_height: i32, roi_out: &Roi) -> Roi {
    let mut r = *roi_out;
    let iw = buf_in_width as f32 * roi_out.scale;
    let ih = buf_in_height as f32 * roi_out.scale;

    // `roi_in->x += iw * d->cx` is an int += a float: the sum is promoted to float and truncated on
    // store, which is the same as truncating the float sum here.
    let x = roi_out.x as f32 + iw * d.cx;
    let y = roi_out.y as f32 + ih * d.cy;
    r.x = clampi(x as i32, 0, iw.floor() as i32);
    r.y = clampi(y as i32, 0, ih.floor() as i32);
    r
}

/// `_get_crop_offset` (`CROP:445-461`): the point maps' offset is the integer origin
/// `modify_roi_out` produces from the **piece's own input ROI** - which the pipe has already scaled -
/// not `modify_roi_in`'s origin. Both quantities are different: the first is `roi_out.x` of the full
/// frame, the second is `modify_roi_in`'s clamp onto the scaled buffer.
pub fn crop_offset(d: &Data, buf_in: &Roi, pipe: Pipe) -> (f32, f32) {
    let out = modify_roi_out(d, buf_in, pipe);
    // `*crop_left = roi_out.x` widens the int to float, exactly.
    (out.x as f32, out.y as f32)
}

/// The point count above which `CROP:476/497` asks OpenMP for the loop.
pub const POINTS_PARALLEL_THRESHOLD: usize = 100;

/// `distort_transform` (`CROP:463-483`): subtract the crop offset, when either component is positive.
///
/// The skip test is `crop_top <= 0 && crop_left <= 0`, i.e. it bypasses whenever **both** are
/// nonpositive - so a single positive component still subtracts both, as the source does. `buf_in` is
/// `piece->buf_in`, the scaled rectangle the piece was handed.
pub fn distort_transform(d: &Data, buf_in: &Roi, pipe: Pipe, points: &mut [f32]) {
    let (crop_left, crop_top) = crop_offset(d, buf_in, pipe);
    if crop_top <= 0.0 && crop_left <= 0.0 {
        return;
    }
    let n = points.len() / 2;
    par_bands_mut(&mut points[..n * 2], 2, POINTS_PARALLEL_THRESHOLD, |_i0, band| {
        for pair in band.chunks_exact_mut(2) {
            pair[0] -= crop_left;
            pair[1] -= crop_top;
        }
    });
}

/// `distort_backtransform` (`CROP:485-505`): add the crop offset back, with the same bypass.
pub fn distort_backtransform(d: &Data, buf_in: &Roi, pipe: Pipe, points: &mut [f32]) {
    let (crop_left, crop_top) = crop_offset(d, buf_in, pipe);
    if crop_top <= 0.0 && crop_left <= 0.0 {
        return;
    }
    let n = points.len() / 2;
    par_bands_mut(&mut points[..n * 2], 2, POINTS_PARALLEL_THRESHOLD, |_i0, band| {
        for pair in band.chunks_exact_mut(2) {
            pair[0] += crop_left;
            pair[1] += crop_top;
        }
    });
}

/// Which branch `dt_iop_copy_image_roi` (`IBUF:186-238`) took, so a caller can state it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyBranch {
    /// Equal extents: a contiguous copy of the whole local buffer, origins ignored.
    Contiguous,
    /// Unequal extents but the input covers the output at the offset: row memcpys.
    Rows,
    /// The input does not cover the output: a per-pixel copy that zero-fills what is unavailable.
    PerPixel,
}

/// `dt_iop_copy_image_roi` (`IBUF:186-238`) for `channels` lanes per pixel.
///
/// `process` passes four channels and `distort_mask` one, which is the only difference between them.
/// The three branches are the source's:
///
/// 1. equal extents copy the local buffer contiguously, whatever the global origins are;
/// 2. unequal extents with `roi_in->width - dx >= roi_out->width` and the same for height copy whole
///    rows at `dx`/`dy` - a test that deliberately does **not** also require `dx, dy >= 0`, so the
///    fixture exercises only valid starting offsets on that branch;
/// 3. anything else copies per pixel and zero-fills a sample the input rectangle does not have.
pub fn copy_image_roi(
    channels: usize,
    input: &[f32],
    roi_in: &Roi,
    output: &mut [f32],
    roi_out: &Roi,
) -> Result<CopyBranch, Error> {
    if channels == 0 {
        return Err(Error::BufferTooSmall);
    }
    let (w_in, h_in) = (roi_in.width.max(0) as usize, roi_in.height.max(0) as usize);
    let (w_out, h_out) = (roi_out.width.max(0) as usize, roi_out.height.max(0) as usize);
    if input.len() < w_in * h_in * channels || output.len() < w_out * h_out * channels {
        return Err(Error::BufferTooSmall);
    }
    let input = &input[..w_in * h_in * channels];
    let output = &mut output[..w_out * h_out * channels];

    if roi_in.width == roi_out.width && roi_in.height == roi_out.height {
        // `IBUF:186-201` calls `dt_iop_image_copy_by_size`, which bands the copy over rows in its own
        // OpenMP region (`IBUF:150-181`) rather than issuing one memcpy. Banding here keeps that shape and
        // keeps the copy thread-invariant by construction: a row is a function of its own source row.
        let row_lanes = w_out * channels;
        par_bands_mut(output, row_lanes, 4, |r0, band| {
            for (r, out_row) in band.chunks_exact_mut(row_lanes).enumerate() {
                let base = (r0 + r) * row_lanes;
                out_row.copy_from_slice(&input[base..base + row_lanes]);
            }
        });
        return Ok(CopyBranch::Contiguous);
    }

    let dy = roi_out.y as i64 - roi_in.y as i64;
    let dx = roi_out.x as i64 - roi_in.x as i64;

    // `roi_in->width - dx >= roi_out->width`, in the source's integer arithmetic.
    let rows_fit = (roi_in.width as i64 - dx) >= roi_out.width as i64
        && (roi_in.height as i64 - dy) >= roi_out.height as i64;
    if rows_fit {
        let row_lanes = w_out * channels;
        par_bands_mut(output, row_lanes, 4, |r0, band| {
            for (r, out_row) in band.chunks_exact_mut(row_lanes).enumerate() {
                let row = r0 + r + dy as usize;
                let col = dx as usize;
                let base = (row * w_in + col) * channels;
                out_row.copy_from_slice(&input[base..base + row_lanes]);
            }
        });
        return Ok(CopyBranch::Rows);
    }

    let row_lanes = w_out * channels;
    par_bands_mut(output, row_lanes, 4, |r0, band| {
        for (r, out_row) in band.chunks_exact_mut(row_lanes).enumerate() {
            let irow = r0 as i64 + r as i64 + dy;
            for (col, dst) in out_row.chunks_exact_mut(channels).enumerate() {
                let icol = col as i64 + dx;
                let avail = irow >= 0 && irow < h_in as i64 && icol >= 0 && icol < w_in as i64;
                if avail {
                    let base = (irow as usize * w_in + icol as usize) * channels;
                    dst.copy_from_slice(&input[base..base + channels]);
                } else {
                    for v in dst.iter_mut() {
                        *v = 0.0;
                    }
                }
            }
        }
    });
    Ok(CopyBranch::PerPixel)
}

/// `process` (`CROP:594-600`): the four-channel copy.
pub fn process(input: &[f32], roi_in: &Roi, output: &mut [f32], roi_out: &Roi) -> Result<CopyBranch, Error> {
    copy_image_roi(4, input, roi_in, output, roi_out)
}

/// `distort_mask` (`CROP:507-515`): the same copy with one lane.
pub fn distort_mask(input: &[f32], roi_in: &Roi, output: &mut [f32], roi_out: &Roi) -> Result<CopyBranch, Error> {
    copy_image_roi(1, input, roi_in, output, roi_out)
}

/// Why a call could not be served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A buffer is smaller than the rectangle it is given describes. The source would read or write out
    /// of bounds; the port refuses.
    BufferTooSmall,
    /// A callback the port has not transcribed. Nothing is approximated.
    NotPorted(&'static str),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::BufferTooSmall => write!(f, "buffer smaller than the ROI"),
            Error::NotPorted(what) => write!(f, "not ported: {what}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    fn basic() -> Pipe {
        Pipe { export: false, full: true, preview: false, thumbnail: false }
    }

    #[test]
    fn params_are_24_bytes_and_round_trip() {
        let p = Params { cx: 0.1, cy: 0.2, cw: 0.8, ch: 0.9, ratio_n: 3, ratio_d: -4 };
        let b = p.to_bytes();
        assert_eq!(b.len(), 24);
        assert_eq!(Params::from_bytes(&b), Some(p));
        assert_eq!(Params::from_bytes(&b[..23]), None);
        // The default is the full frame with the -1/-1 sentinel.
        assert_eq!(Params::default(), Params { cx: 0.0, cy: 0.0, cw: 1.0, ch: 1.0, ratio_n: -1, ratio_d: -1 });
    }

    #[test]
    fn clampf_takes_the_lower_bound_for_a_nan() {
        assert_eq!(clampf(0.5, 0.0, 1.0), 0.5);
        assert_eq!(clampf(-1.0, 0.0, 1.0), 0.0);
        assert_eq!(clampf(2.0, 0.0, 1.0), 1.0);
        assert_eq!(clampf(f32::NAN, 0.0, 1.0), 0.0);
    }

    #[test]
    fn aligner_reduction_is_not_a_gcd() {
        // The fixture's own table.
        let table = [
            ((0, 0), (1, 1), false),
            ((-1, -1), (1, 1), false),
            ((0, 1), (1, 1), false),
            ((0, -1), (1, 1), false),
            ((0, 2), (1, 2), true),
            ((1, 0), (1, 1), false),
            ((1, 1), (1, 1), false),
            ((2, 3), (2, 3), true),
            ((3, -4), (3, 4), true),
            ((9, 16), (9, 16), true),
            ((16, 9), (16, 9), true),
            ((6, 9), (2, 3), true),
            ((11, 22), (11, 22), false),
            ((7, 14), (1, 2), true),
            ((4, 16), (1, 4), true),
            ((1, 16), (1, 16), true),
            ((1, 17), (1, 17), false),
            ((5, 7), (5, 7), true),
        ];
        for ((a, b), (aw, ah), exact) in table {
            assert_eq!(reduce_aligners(a, b), (aw, ah, exact), "in ({a}, {b})");
        }
        // 11 survives the reduction because the loop only tries 7..2, but the pair is then outside the
        // <= 16 cutoff on the second axis, so it is not usable as an aligner.
        assert_eq!(reduce_aligners(11, 22), (11, 22, false));
        // 5 and 7 are inside the cutoff and prime, so they survive as an exact pair.
        assert_eq!(reduce_aligners(5, 7), (5, 7, true));
    }

    #[test]
    fn reload_defaults_maps_the_usercrop_order() {
        // [top, left, bottom, right] in, [cx, cy, cw, ch] out.
        let p = reload_defaults([0.1, 0.2, 0.8, 0.9]);
        assert_eq!((p.cx, p.cy, p.cw, p.ch), (0.2, 0.1, 0.9, 0.8));
        assert_eq!((p.ratio_n, p.ratio_d), (-1, -1));
    }

    #[test]
    fn commit_forces_the_full_frame_only_for_a_focused_basic_pipe() {
        let p = Params { cx: 0.3, cy: 0.4, cw: 0.6, ch: 0.7, ratio_n: 7, ratio_d: -3 };
        let ctx = CommitCtx { has_focus: true, pipe: basic(), sensor_ratio: 1.5 };
        let (d, enabled) = commit_params(&p, &ctx);
        assert!(enabled);
        assert_eq!((d.cx, d.cy, d.cw, d.ch), (0.0, 0.0, 1.0, 1.0));
        assert_eq!(d.aspect, 0.0);
        // Both ratio words are still copied.
        assert_eq!((d.ratio_n, d.ratio_d), (7, -3));

        // The same focus in an EXPORT pipe does not take the branch.
        let ctx = CommitCtx {
            has_focus: true,
            pipe: Pipe { export: true, full: false, preview: false, thumbnail: false },
            sensor_ratio: 1.5,
        };
        let (d, _) = commit_params(&p, &ctx);
        assert_eq!((d.cx, d.cy, d.cw, d.ch), (0.3, 0.4, 0.6, 0.7));
    }

    #[test]
    fn commit_clamps_the_edges_independently() {
        // An inverted box survives: cx=0.9 and cw=0.1 are clamped, not reordered.
        let p = Params { cx: 0.9, cy: -1.0, cw: 0.1, ch: 5.0, ratio_n: 0, ratio_d: 0 };
        let ctx = CommitCtx { has_focus: false, pipe: basic(), sensor_ratio: 1.5 };
        let (d, _) = commit_params(&p, &ctx);
        assert_eq!(d.cx, 0.9);
        assert_eq!(d.cy, 0.0);
        assert_eq!(d.cw, 0.1);
        assert_eq!(d.ch, 1.0);
        // `1 - MIN_CROP_SIZE` is not exactly 0.99 in f32.
        assert_eq!(clampf(2.0, 0.0, 1.0 - MIN_CROP_SIZE), 1.0 - MIN_CROP_SIZE);
    }

    #[test]
    fn commit_aspect_follows_the_ratio_pair() {
        let ctx = CommitCtx { has_focus: false, pipe: basic(), sensor_ratio: 1.498008 };
        let get = |rn: i32, rd: i32| commit_params(&Params { ratio_n: rn, ratio_d: rd, ..Default::default() }, &ctx).0.aspect;
        // The -1/-1 default is a *defined* ratio of -1/-1 = +1, not the sensor aspect; that is why the
        // capture shows aspect 1.0 beside unit aligners.
        assert_eq!(get(-1, -1), 1.0);
        assert_eq!(get(0, 2), 0.0, "rn == 0 with |rd| != 1 is freehand");
        assert_eq!(get(0, 0), 0.0);
        // The signed sensor ratio for rn == 0 and |rd| == 1.
        assert_eq!(get(0, 1), 1.498008);
        assert_eq!(get(0, -1), -1.498008);
        // A defined ratio is the f32 divide, a zero denominator field yielding zero.
        assert_eq!(get(4, 1), 0.25);
        assert_eq!(get(1, 0), 0.0);
        assert_eq!(get(3, -4), -4.0 / 3.0);
    }

    #[test]
    fn roi_out_uses_the_minimum_output_and_ignores_the_input_origin() {
        let d = Data {
            aspect: 0.0,
            cx: 0.0,
            cy: 0.0,
            cw: 0.01,
            ch: 0.01,
            ratio_n: -1,
            ratio_d: -1,
        };
        let out = modify_roi_out(&d, &Roi::with_scale(5, 7, 3, 5, 1.0), basic());
        // trunc(3*0.01) = 0 -> the 4-pixel floor on both axes, and the origin is not offset by (5,7).
        assert_eq!((out.x, out.y, out.width, out.height), (0, 0, 4, 4));
    }

    #[test]
    fn roi_out_alignment_only_runs_on_export_and_thumbnail() {
        let d = Data { aspect: 1.0, cx: 0.0, cy: 0.0, cw: 0.75, ch: 0.75, ratio_n: 9, ratio_d: 16 };
        let frame = Roi::with_scale(0, 0, 645, 479, 1.0);
        // A preview keeps the plain integers: trunc(645*0.75) = 483, trunc(479*0.75) = 359.
        let preview = modify_roi_out(&d, &frame, Pipe::from_bits(4));
        assert_eq!((preview.x, preview.y, preview.width, preview.height), (0, 0, 483, 359));
        // An export reduces each axis to a multiple of the reduced aligner pair.
        let export = modify_roi_out(&d, &frame, Pipe::from_bits(1));
        let (aw, ah, exact) = reduce_aligners(16, 9);
        assert!(exact);
        assert_eq!((aw, ah), (16, 9));
        // 483 % 16 = 3 and 359 % 9 = 8, so both axes really do move.
        let dw = preview.width % aw;
        let dh = preview.height % ah;
        assert_eq!((dw, dh), (3, 8));
        assert_eq!(export.width, preview.width - dw);
        assert_eq!(export.height, preview.height - dh);
        // The centre shift is the integer half of the remainder, so an odd one rounds down.
        assert_eq!(export.x, dw / 2);
        assert_eq!(export.y, dh / 2);
    }

    #[test]
    fn roi_in_clamps_the_origin_onto_the_scaled_buffer() {
        let d = Data { aspect: 0.0, cx: 0.13, cy: 0.27, cw: 0.81, ch: 0.92, ratio_n: 0, ratio_d: 0 };
        let out = Roi::with_scale(0, 0, 320, 239, 0.5);
        let inv = modify_roi_in(&d, 641, 479, &out);
        let iw = 641.0f32 * 0.5;
        let ih = 479.0f32 * 0.5;
        assert_eq!(inv.x, (0.0 + iw * 0.13) as i32);
        assert_eq!(inv.y, (0.0 + ih * 0.27) as i32);
        assert!(inv.x <= iw.floor() as i32);
        assert!(inv.y <= ih.floor() as i32);
        // The scale and extents are the output's.
        assert_eq!((inv.width, inv.height), (320, 239));
        assert_eq!(inv.scale, 0.5);
    }

    #[test]
    fn the_copy_has_three_branches() {
        // Equal extents, differing origins: a contiguous local copy.
        let mut out = vec![0.0f32; 6 * 4 * 4];
        let r = Roi::new(3, 2, 6, 4);
        let input = (0..6 * 4 * 4).map(|i| i as f32).collect::<Vec<_>>();
        assert_eq!(process(&input, &Roi::new(11, 7, 6, 4), &mut out, &r), Ok(CopyBranch::Contiguous));
        assert_eq!(out[..8], input[..8]);

        // A contained row crop.
        let input = (0..12 * 9 * 4).map(|i| i as f32).collect::<Vec<_>>();
        let ri = Roi::new(0, 0, 12, 9);
        let ro = Roi::new(2, 1, 7, 5);
        let mut out = vec![0.0f32; 7 * 5 * 4];
        assert_eq!(process(&input, &ri, &mut out, &ro), Ok(CopyBranch::Rows));
        let row = 1usize;
        let col = 2usize;
        assert_eq!(out[0], input[(row * 12 + col) * 4]);

        // A padded fallback: the input cannot cover the output, so the tail is zero.
        let ri = Roi::new(0, 0, 5, 4);
        let ro = Roi::new(2, 2, 8, 6);
        let input = (0..5 * 4 * 4).map(|i| i as f32 + 1.0).collect::<Vec<_>>();
        let mut out = vec![f32::NAN; 8 * 6 * 4];
        assert_eq!(process(&input, &ri, &mut out, &ro), Ok(CopyBranch::PerPixel));
        // (0,0) of the output maps to (2,2) of the input and is available.
        assert_eq!(out[0], input[(2 * 5 + 2) * 4]);
        // The last row is below the input, so it is zero-filled.
        let last = (5 * 8) * 4;
        assert_eq!(out[last..last + 4], [0.0; 4]);
    }

    #[test]
    fn the_mask_copy_is_the_same_function_with_one_lane() {
        let ri = Roi::new(0, 0, 4, 3);
        let ro = Roi::new(1, 1, 2, 2);
        let input = (0..4 * 3).map(|i| i as f32).collect::<Vec<_>>();
        let mut out = vec![0.0f32; 2 * 2];
        assert_eq!(distort_mask(&input, &ri, &mut out, &ro), Ok(CopyBranch::Rows));
        let (row, col) = (1usize, 1usize);
        assert_eq!(out[0], input[row * 4 + col]);
    }

    #[test]
    fn a_zero_sized_buffer_is_refused() {
        let mut out = [0.0f32; 4];
        assert_eq!(
            copy_image_roi(0, &[0.0; 4], &Roi::new(0, 0, 1, 1), &mut out, &Roi::new(0, 0, 1, 1)),
            Err(Error::BufferTooSmall)
        );
    }
}
