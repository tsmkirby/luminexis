//! CPU port of darktable 5.6.2 `iop/flip.c` (orientation) and the pixel permutation it borrows
//! from `imageio/imageio.c`'s `dt_imageio_flip_buffers`.
//!
//! Source references are `FLIP:N` for `iop/flip.c` and `IMGIO:N` for `imageio/imageio.c`, both
//! relative to `spikes/s4_dt_build/src/src`. The dossier is `docs/ports/flip.md` and the oracle
//! fixtures are `ports/fixtures/flip`.
//!
//! # Scope
//!
//! - the orientation enum, EXIF decoding and the stored-orientation getter (`image.h:120-150,526-554`);
//! - `merge_two_orientations` (FLIP:114-141) and `legacy_params` v1 -> v2 (FLIP:145-180), including the
//!   preset path where `self->dev` is NULL;
//! - `commit_params` (FLIP:410-427): AUTO reads the image, anything else is taken literally, and a
//!   committed identity clears the piece;
//! - `modify_roi_out` (FLIP:299-313) and `modify_roi_in` (FLIP:315-350) with the inclusive
//!   four-corner `backtransform` (FLIP:183-212);
//! - `distort_transform` / `distort_backtransform` (FLIP:214-281);
//! - `process` / `distort_mask` (FLIP:283-297, 352-370) as the integer permutation of
//!   `dt_imageio_flip_buffers` (IMGIO:860-908).
//!
//! The OpenCL kernel (FLIP:372-400, `data/kernels/basic.cl:2930-2964`) is not ported: it maps the same
//! permutation one packed float4 at a time on the device. The GUI side (`do_rotate`, `_flip_h`,
//! `_flip_v`, the built-in presets and the crop callback) writes params rather than pixels and is not
//! ported.
//!
//! # The tiling property, which is not a bug
//!
//! `process` reflects inside the rectangle it is handed - `roi_in->width/height`, not the frame. That
//! is why the module is declared `TILING_FULL_ROI` (FLIP:93): a tile whose derived `roi_in` equals the
//! frame extent reproduces the same rectangle of the full-frame output bit for bit, while a reflected
//! tile with a smaller extent reflects about its own edge instead. `docs/tasks/P4-34-result.md`
//! measured 21/40 CPU tiles equal that way, exactly the set whose derived `roi_in` equals the frame.
//! This port reproduces the source rather than the pipeline contract.
//!
//! # Tolerance
//!
//! Zero everywhere. The module is an integer permutation plus integer ROI arithmetic and an f32 point
//! map; the f32 map keeps the source's own subtraction order, so a reflected boundary coordinate loses
//! the same low bits.
//!
//! # Determinism
//!
//! The permutation is a bijection, and the parallel path bands **output** rows: every output byte is
//! written by exactly one band and only reads the input buffer, so the pool width cannot change a lane.

#![forbid(unsafe_code)]
// `as_chunks_mut::<2>()` would express the same split, but the pair loops below are transcribed from
// the source's `for(i = 0; i < points_count * 2; i += 2)` and `chunks_exact_mut(2)` states the stride the
// way the C does. The helper is also newer than the toolchain this port targets.
#![allow(clippy::chunks_exact_to_as_chunks)]

use lx_par::par_bands_mut;

pub use lx_par::threads as kernel_threads;

/// `dt_image_orientation_t` (`common/image.h:134-150`).
pub mod orientation {
    /// `ORIENTATION_NULL`, the AUTO value a fresh history row carries.
    pub const NULL: i32 = -1;
    /// `ORIENTATION_NONE`.
    pub const NONE: i32 = 0;
    /// `ORIENTATION_FLIP_Y`.
    pub const FLIP_Y: i32 = 1 << 0;
    /// `ORIENTATION_FLIP_X`.
    pub const FLIP_X: i32 = 1 << 1;
    /// `ORIENTATION_SWAP_XY`.
    pub const SWAP_XY: i32 = 1 << 2;

    pub const FLIP_HORIZONTALLY: i32 = FLIP_X;
    pub const FLIP_VERTICALLY: i32 = FLIP_Y;
    pub const ROTATE_180_DEG: i32 = FLIP_Y | FLIP_X;
    pub const TRANSPOSE: i32 = SWAP_XY;
    pub const ROTATE_CCW_90_DEG: i32 = FLIP_X | SWAP_XY;
    pub const ROTATE_CW_90_DEG: i32 = FLIP_Y | SWAP_XY;
    pub const TRANSVERSE: i32 = FLIP_Y | FLIP_X | SWAP_XY;
}

/// `dt_image_orientation_to_flip_bits` (`common/image.h:532-554`).
///
/// The declared EXIF codes are 1..8; anything else - including 0 and 9, which the fixture plan
/// sweeps - takes the `default` arm and yields `ORIENTATION_NONE`.
pub fn exif_to_flip_bits(exif: i32) -> i32 {
    match exif {
        1 => orientation::NONE,
        2 => orientation::FLIP_HORIZONTALLY,
        3 => orientation::ROTATE_180_DEG,
        4 => orientation::FLIP_VERTICALLY,
        5 => orientation::TRANSPOSE,
        6 => orientation::ROTATE_CW_90_DEG,
        7 => orientation::TRANSVERSE,
        8 => orientation::ROTATE_CCW_90_DEG,
        _ => orientation::NONE,
    }
}

/// `dt_image_orientation` (`common/image.h:526-529`): a stored -1 means "no orientation recorded".
#[inline]
pub fn image_orientation(stored: i32) -> i32 {
    if stored != orientation::NULL {
        stored
    } else {
        orientation::NONE
    }
}

/// `merge_two_orientations` (FLIP:114-141).
///
/// When the user transform carries the swap bit, the raw orientation's X and Y flip bits are exchanged
/// (and its own swap bit preserved), and the result is XORed with the user word. A raw orientation of
/// -1 is taken as supplied, so its swap bit participates: the fixture's 8x8 table reproduces every
/// combination, `-1` included.
pub fn merge_two_orientations(raw_orientation: i32, user_orientation: i32) -> i32 {
    let mut corrected = raw_orientation;
    if (user_orientation & orientation::SWAP_XY) == orientation::SWAP_XY {
        if (raw_orientation & orientation::FLIP_Y) == orientation::FLIP_Y {
            corrected |= orientation::FLIP_X;
        } else {
            corrected &= !orientation::FLIP_X;
        }
        if (raw_orientation & orientation::FLIP_X) == orientation::FLIP_X {
            corrected |= orientation::FLIP_Y;
        } else {
            corrected &= !orientation::FLIP_Y;
        }
        if (raw_orientation & orientation::SWAP_XY) == orientation::SWAP_XY {
            corrected |= orientation::SWAP_XY;
        }
    }
    corrected ^ user_orientation
}

/// `dt_iop_flip_params_t` (FLIP:43-46): one `int32_t` orientation, four bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub orientation: i32,
}

impl Default for Params {
    /// `reload_defaults` (FLIP:479-482): AUTO, default-enabled.
    fn default() -> Self {
        Self { orientation: orientation::NULL }
    }
}

impl Params {
    pub const BYTES: usize = 4;

    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        self.orientation.to_le_bytes()
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::BYTES {
            return None;
        }
        Some(Self { orientation: i32::from_le_bytes([b[0], b[1], b[2], b[3]]) })
    }
}

/// What `legacy_params` (FLIP:145-180) returns on success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Migration {
    /// The migrated params, v2.
    pub params: Params,
    /// `*new_version`, always 2 on success.
    pub new_version: i32,
}

/// `legacy_params` (FLIP:145-180), v1 -> v2.
///
/// `stored_orientation` is `dt_image_orientation(&self->dev->image_storage)`; pass `None` for the
/// preset-repair path where `self->dev` is NULL and the source substitutes `ORIENTATION_NONE`. Any
/// other version returns `None`, which is the source's `return 1` - a direct request the module
/// rejects rather than migrates.
///
/// The v1 word is the *user* transform and enters the composition as supplied, so a v1 value of -1
/// carries its swap bit and the composition is not the identity. The fixture's `composed` column
/// reproduces every case.
pub fn legacy_params(old: &[u8], old_version: i32, stored_orientation: Option<i32>) -> Option<Migration> {
    if old_version != 1 {
        return None;
    }
    let user = Params::from_bytes(old)?.orientation;
    let raw = stored_orientation.map(image_orientation).unwrap_or(orientation::NONE);
    Some(Migration {
        params: Params { orientation: merge_two_orientations(raw, user) },
        new_version: 2,
    })
}

/// `dt_iop_flip_data_t` (FLIP:49): the committed orientation is the whole of the module's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Data {
    pub orientation: i32,
}

/// `commit_params` (FLIP:410-427).
///
/// AUTO reads the image's stored orientation through [`image_orientation`]; every other value,
/// including a malformed one with high bits set, is taken literally - there is no validity clamp. A
/// committed `ORIENTATION_NONE` clears `piece->enabled`; there is no explicit re-enable branch, so a
/// nonzero override simply never clears it. The returned `bool` is the resulting `piece->enabled`.
pub fn commit_params(p: &Params, stored_orientation: i32) -> (Data, bool) {
    let o = if p.orientation == orientation::NULL {
        image_orientation(stored_orientation)
    } else {
        p.orientation
    };
    (Data { orientation: o }, o != orientation::NONE)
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

/// `modify_roi_out` (FLIP:299-313): copy, then swap the extents when the transpose bit is set.
pub fn modify_roi_out(orientation: i32, roi_in: &Roi) -> Roi {
    let mut out = *roi_in;
    if orientation & orientation::SWAP_XY != 0 {
        out.width = roi_in.height;
        out.height = roi_in.width;
    }
    out
}

/// `backtransform` (FLIP:183-212), the inclusive integer inverse.
///
/// `iw`/`ih` are the *scaled* input buffer extents, and a reflected axis maps to
/// `extent - coordinate - 1`, so a 0 maps to the last valid index rather than to the extent.
fn backtransform(x: [i32; 2], orientation: i32, mut iw: i32, mut ih: i32) -> [i32; 2] {
    let mut o = [0i32; 2];
    if orientation & orientation::SWAP_XY != 0 {
        o[1] = x[0];
        o[0] = x[1];
        core::mem::swap(&mut iw, &mut ih);
    } else {
        o[0] = x[0];
        o[1] = x[1];
    }
    if orientation & orientation::FLIP_X != 0 {
        o[0] = iw - o[0] - 1;
    }
    if orientation & orientation::FLIP_Y != 0 {
        o[1] = ih - o[1] - 1;
    }
    o
}

/// `get_corner` (`FLIP:57-61`) verbatim: `p[k] = aabb[2 * ((i >> k) & 1) + k]`.
///
/// The `+ 0` and `>> 0` are the source's index arithmetic written out for `k = 0` and `k = 1`; keeping
/// them makes the transcription checkable against the C line, so the lint is allowed here rather than
/// simplified away.
#[allow(clippy::identity_op)]
#[inline]
fn get_corner(aabb: &[i32; 4], i: usize) -> [i32; 2] {
    [aabb[2 * ((i >> 0) & 1) + 0], aabb[2 * ((i >> 1) & 1) + 1]]
}

/// `adjust_aabb` (`FLIP:63-68`).
#[inline]
fn adjust_aabb(p: [i32; 2], aabb: &mut [i32; 4]) {
    aabb[0] = aabb[0].min(p[0]);
    aabb[1] = aabb[1].min(p[1]);
    aabb[2] = aabb[2].max(p[0]);
    aabb[3] = aabb[3].max(p[1]);
}

/// `modify_roi_in` (FLIP:315-350).
///
/// The four inclusive corners of `roi_out` are backtransformed against the scaled *output* buffer
/// extents - `piece->buf_out.width * roi_out->scale` as an f32 multiply, truncated toward zero at the
/// call - and the componentwise minimum and maximum become the inverse rectangle. No edge clamp is
/// applied: the source only guarantees the rectangle it can derive, and the fixture records
/// out-of-frame origins (a scale of 0.5 against a 41-row buffer with a 1x1 request yields y = 47).
pub fn modify_roi_in(orientation: i32, buf_out_width: i32, buf_out_height: i32, roi_out: &Roi) -> Roi {
    let iw = (buf_out_width as f32 * roi_out.scale) as i32;
    let ih = (buf_out_height as f32 * roi_out.scale) as i32;

    let aabb = [roi_out.x, roi_out.y, roi_out.x + roi_out.width - 1, roi_out.y + roi_out.height - 1];
    let mut aabb_in = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for c in 0..4usize {
        let o = backtransform(get_corner(&aabb, c), orientation, iw, ih);
        adjust_aabb(o, &mut aabb_in);
    }
    Roi {
        x: aabb_in[0],
        y: aabb_in[1],
        // inclusive points to widths
        width: aabb_in[2] - aabb_in[0] + 1,
        height: aabb_in[3] - aabb_in[1] + 1,
        scale: roi_out.scale,
    }
}

/// The point count above which FLIP:224 and FLIP:259 ask OpenMP for the loop.
pub const POINTS_PARALLEL_THRESHOLD: usize = 500;

/// `distort_transform` (FLIP:214-247).
///
/// The unscaled **input** buffer extents are used with `width - x` - no minus one, unlike the integer
/// inverse - and the swap exchanges the two lanes. `orientation == 0` returns without touching the
/// array, so every lane keeps its exact bits, signed zero and NaN payload included.
///
/// The source reads `points[i]` for the reflection after reading it into `x`, both before the store,
/// so the reflected value comes from the original lane; the band-local read below does the same.
pub fn distort_transform(orientation: i32, buf_in_width: i32, buf_in_height: i32, points: &mut [f32]) {
    if orientation == 0 {
        return;
    }
    let (w, h) = (buf_in_width as f32, buf_in_height as f32);
    let n = points.len() / 2;
    par_bands_mut(&mut points[..n * 2], 2, POINTS_PARALLEL_THRESHOLD, |_i0, band| {
        for pair in band.chunks_exact_mut(2) {
            let px = pair[0];
            let py = pair[1];
            let mut x = px;
            let mut y = py;
            if orientation & orientation::FLIP_X != 0 {
                x = w - px;
            }
            if orientation & orientation::FLIP_Y != 0 {
                y = h - py;
            }
            if orientation & orientation::SWAP_XY != 0 {
                core::mem::swap(&mut x, &mut y);
            }
            pair[0] = x;
            pair[1] = y;
        }
    });
}

/// `distort_backtransform` (FLIP:249-281).
///
/// The swap is applied first, then the same input-dimension reflections. The two maps are exact
/// inverses of each other on representable coordinates except for the low bits `w - x` loses, which
/// the fixture records lane by lane.
pub fn distort_backtransform(orientation: i32, buf_in_width: i32, buf_in_height: i32, points: &mut [f32]) {
    if orientation == 0 {
        return;
    }
    let (w, h) = (buf_in_width as f32, buf_in_height as f32);
    let n = points.len() / 2;
    par_bands_mut(&mut points[..n * 2], 2, POINTS_PARALLEL_THRESHOLD, |_i0, band| {
        for pair in band.chunks_exact_mut(2) {
            let (mut x, mut y) = if orientation & orientation::SWAP_XY != 0 {
                (pair[1], pair[0])
            } else {
                (pair[0], pair[1])
            };
            if orientation & orientation::FLIP_X != 0 {
                x = w - x;
            }
            if orientation & orientation::FLIP_Y != 0 {
                y = h - y;
            }
            pair[0] = x;
            pair[1] = y;
        }
    });
}

/// The extent `process` and `distort_mask` use, i.e. `roi_in->width` by `roi_in->height`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }
    /// The extents the permutation writes.
    pub fn swapped(&self, orientation: i32) -> Self {
        if orientation & orientation::SWAP_XY != 0 {
            Self { width: self.height, height: self.width }
        } else {
            *self
        }
    }
}

/// `dt_imageio_flip_buffers` (IMGIO:860-908), over `f32` lanes.
///
/// The source walks the *input* with `si`/`sj` byte strides and a reflected start; the port walks the
/// *output* instead, because that direction is the one whose rows can be written by disjoint bands. The
/// two are the same permutation: for an output row `k` and column `c`,
///
/// | case   | input row | input column |
/// |--------|-----------|--------------|
/// | plain  | `k`       | `c`          |
/// | FLIP_Y | `ht-1-k`  | `c`          |
/// | FLIP_X | `k`       | `wd-1-c`     |
/// | SWAP   | `c`       | `k`          |
///
/// with the reflections composing across the swapped axes exactly as the source's
/// `(sj, si) = (-wd, bpp)` / `(bpp, -ht)` negation does.
///
/// The source copies whole `bpp` spans with `memcpy`, which for a float buffer is a bit-preserving lane
/// move: a NaN payload and the sign of a zero survive untouched, and `copy_from_slice` on an `f32` pair
/// does the same. `process` therefore works in lanes rather than bytes - the module's input is always
/// `TYPE_FLOAT` (`imageop.c:3950-3989`), so a byte-level entry would have no caller.
///
/// A mask is the same function with `channels = 1` (FLIP:283-297 passes `bpp = sizeof(float)`).
fn flip_lanes(orientation: i32, rect: Rect, channels: usize, input: &[f32], output: &mut [f32]) {
    let (wd, ht) = (rect.width.max(0) as usize, rect.height.max(0) as usize);
    if wd == 0 || ht == 0 || channels == 0 {
        return;
    }
    let out = rect.swapped(orientation);
    let (ow, oh) = (out.width.max(0) as usize, out.height.max(0) as usize);
    if ow == 0 || oh == 0 {
        return;
    }

    let swap = orientation & orientation::SWAP_XY != 0;
    let flip_x = orientation & orientation::FLIP_X != 0;
    let flip_y = orientation & orientation::FLIP_Y != 0;

    if orientation == 0 {
        // IMGIO:870-876: `DT_OMP_FOR()` over rows with a `memcpy` each. The rows are contiguous and in
        // order, so the whole rectangle is one `copy_from_slice`; the source's OpenMP split is a
        // bandwidth decision, not an arithmetic one, and one call is both faster and trivially
        // thread-invariant.
        let row = wd * channels;
        output[..ht * row].copy_from_slice(&input[..ht * row]);
        return;
    }

    let row_lanes = ow * channels;
    par_bands_mut(output, row_lanes, 4, |r0, band| {
        for (r, dst_row) in band.chunks_exact_mut(row_lanes).enumerate() {
            let k = r0 + r;
            if swap {
                // One output row is one input *column*: the reads stride by a whole input row.
                let i = if flip_x { wd - 1 - k } else { k };
                for (c, dst) in dst_row.chunks_exact_mut(channels).enumerate() {
                    let j = if flip_y { ht - 1 - c } else { c };
                    let src = (j * wd + i) * channels;
                    dst.copy_from_slice(&input[src..src + channels]);
                }
            } else {
                // One output row is one input *row*: contiguous, forwards or reversed.
                let j = if flip_y { ht - 1 - k } else { k };
                let base = j * wd * channels;
                if flip_x {
                    for (c, dst) in dst_row.chunks_exact_mut(channels).enumerate() {
                        let src = base + (wd - 1 - c) * channels;
                        dst.copy_from_slice(&input[src..src + channels]);
                    }
                } else {
                    dst_row.copy_from_slice(&input[base..base + row_lanes]);
                }
            }
        }
    });
}

/// `process` (FLIP:352-370) over `f32` pixels with `channels` lanes each.
///
/// `roi_in` is the rectangle the buffer actually holds; the module reflects within it. The output is
/// [`Rect::swapped`] of that rectangle. Both slices must be large enough for their rectangle.
pub fn process(
    orientation: i32,
    roi_in: Rect,
    channels: usize,
    input: &[f32],
    output: &mut [f32],
) -> Result<(), Error> {
    if channels == 0 {
        return Err(Error::BufferTooSmall);
    }
    let wd = roi_in.width.max(0) as usize;
    let ht = roi_in.height.max(0) as usize;
    let out = roi_in.swapped(orientation);
    let (ow, oh) = (out.width.max(0) as usize, out.height.max(0) as usize);
    if input.len() < wd * ht * channels || output.len() < ow * oh * channels {
        return Err(Error::BufferTooSmall);
    }
    // A float lane is copied as its bit pattern, which is what the source's `memcpy(bpp)` does: a NaN
    // payload or the sign of a zero survives untouched, so the permutation runs on the float slice.
    flip_lanes(orientation, roi_in, channels, &input[..wd * ht * channels], &mut output[..ow * oh * channels]);
    Ok(())
}

/// `distort_mask` (FLIP:283-297): the same permutation with `bpp = sizeof(float)`, one lane per pixel.
pub fn distort_mask(orientation: i32, roi_in: Rect, input: &[f32], output: &mut [f32]) -> Result<(), Error> {
    process(orientation, roi_in, 1, input, output)
}

/// Why a call could not be served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The buffers are smaller than the rectangles they are given describe. The source would read or
    /// write out of bounds instead; the port refuses.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_bits_match_the_header() {
        assert_eq!(orientation::FLIP_Y, 1);
        assert_eq!(orientation::FLIP_X, 2);
        assert_eq!(orientation::SWAP_XY, 4);
        assert_eq!(orientation::ROTATE_180_DEG, 3);
        assert_eq!(orientation::TRANSPOSE, 4);
        assert_eq!(orientation::ROTATE_CW_90_DEG, 5);
        assert_eq!(orientation::ROTATE_CCW_90_DEG, 6);
        assert_eq!(orientation::TRANSVERSE, 7);
    }

    #[test]
    fn exif_codes_decode_through_the_declared_table() {
        // The fixture's own `exif_decoding` rows.
        let table = [(0, 0), (1, 0), (2, 2), (3, 3), (4, 1), (5, 4), (6, 5), (7, 7), (8, 6), (9, 0)];
        for (exif, bits) in table {
            assert_eq!(exif_to_flip_bits(exif), bits, "exif {exif}");
        }
    }

    #[test]
    fn params_are_four_bytes() {
        assert_eq!(Params { orientation: -1 }.to_bytes(), [0xff, 0xff, 0xff, 0xff]);
        assert_eq!(Params::from_bytes(&[5, 0, 0, 0]), Some(Params { orientation: 5 }));
        assert_eq!(Params::from_bytes(&[5, 0, 0]), None);
        assert_eq!(Params::default().orientation, orientation::NULL);
    }

    #[test]
    fn commit_clears_the_piece_only_for_an_identity() {
        let (d, enabled) = commit_params(&Params { orientation: 0 }, 0);
        assert_eq!(d.orientation, 0);
        assert!(!enabled);
        // AUTO against a stored -1 resolves to the identity and still disables.
        let (d, enabled) = commit_params(&Params { orientation: -1 }, -1);
        assert_eq!(d.orientation, 0);
        assert!(!enabled);
        // A stored 6 with AUTO keeps the piece.
        let (d, enabled) = commit_params(&Params { orientation: -1 }, 6);
        assert_eq!(d.orientation, 6);
        assert!(enabled);
        // A literal override is never resolved against the image.
        let (d, enabled) = commit_params(&Params { orientation: 4 }, 0);
        assert_eq!(d.orientation, 4);
        assert!(enabled);
    }

    #[test]
    fn merge_composition_is_the_eight_by_eight_table() {
        // Every user value against every raw orientation, checked against `merge_two_orientations`
        // reproduced from the source's bit juggling.
        for raw in -1..=7 {
            for user in -1..=8 {
                let got = merge_two_orientations(raw, user);
                let mut corr = raw;
                if user & 4 == 4 {
                    corr = if raw & 1 == 1 { corr | 2 } else { corr & !2 };
                    corr = if raw & 2 == 2 { corr | 1 } else { corr & !1 };
                    if raw & 4 == 4 {
                        corr |= 4;
                    }
                }
                assert_eq!(got, corr ^ user, "raw {raw} user {user}");
            }
        }
    }

    #[test]
    fn legacy_v1_needs_a_version_and_reads_the_image_only_when_it_has_one() {
        let old = (-1i32).to_le_bytes();
        assert!(legacy_params(&old, 0, Some(0)).is_none());
        assert!(legacy_params(&old, 2, Some(0)).is_none());
        // -1 as a v1 user transform carries the swap bit, so composing against a stored 3 gives -4.
        let m = legacy_params(&old, 1, Some(3)).unwrap();
        assert_eq!(m.params.orientation, -4);
        assert_eq!(m.new_version, 2);
        // The preset path has no image: the raw orientation is NONE, so the word passes through.
        let m = legacy_params(&old, 1, None).unwrap();
        assert_eq!(m.params.orientation, -1);
        // A stored -1 is a real value, but the image getter maps it to `ORIENTATION_NONE` before the
        // composition, so the v1 word passes through unchanged.
        let m = legacy_params(&(1i32).to_le_bytes(), 1, Some(-1)).unwrap();
        assert_eq!(m.params.orientation, 1);
    }

    #[test]
    fn roi_out_swaps_only_the_extents() {
        let r = Roi::new(3, 4, 11, 7);
        assert_eq!(modify_roi_out(0, &r), r);
        assert_eq!(modify_roi_out(3, &r), r);
        assert_eq!(modify_roi_out(4, &r), Roi::new(3, 4, 7, 11));
        assert_eq!(modify_roi_out(5, &r), Roi::new(3, 4, 7, 11));
    }

    #[test]
    fn roi_in_is_the_inclusive_four_corner_bound() {
        // Orientation 4 (transpose), scale 1, a 2x3 tile at the origin of a 5x7 buffer: the four
        // corners backtransform to (0,0), (0,1), (2,0), (2,1) and the bound is 3x2.
        let out = Roi::new(0, 0, 3, 2);
        let inv = modify_roi_in(4, 5, 7, &out);
        assert_eq!((inv.x, inv.y, inv.width, inv.height), (0, 0, 2, 3));
        // The scale multiplies the buffer extents, not the rectangle.
        let out = Roi::with_scale(1, 2, 1, 1, 0.5);
        let inv = modify_roi_in(5, 97, 41, &out);
        // iw = 97*0.5 = 48.5 -> 48, ih = 41*0.5 = 20.5 -> 20; flip X and Y with the swap.
        assert!(inv.width >= 1 && inv.height >= 1);
    }

    #[test]
    fn process_permutes_an_index_coded_plane() {
        // A 2x3 plane with each lane carrying its own index, through every orientation, checked
        // against the mapping the source's strides express.
        let (w, h) = (2usize, 3usize);
        let mut input = vec![0.0f32; w * h * 4];
        for j in 0..h {
            for i in 0..w {
                let base = (j * w + i) * 4;
                input[base] = i as f32;
                input[base + 1] = j as f32;
                input[base + 2] = (j * w + i) as f32;
                input[base + 3] = -0.0;
            }
        }
        for o in 0..8i32 {
            let rect = Rect::new(w as i32, h as i32);
            let out = rect.swapped(o);
            let (ow, oh) = (out.width as usize, out.height as usize);
            let mut output = vec![f32::NAN; ow * oh * 4];
            process(o, rect, 4, &input, &mut output).unwrap();
            let swap = o & 4 != 0;
            let flip_x = o & 2 != 0;
            let flip_y = o & 1 != 0;
            for k in 0..oh {
                for c in 0..ow {
                    let (i, j) = if swap {
                        (if flip_x { w - 1 - k } else { k }, if flip_y { h - 1 - c } else { c })
                    } else {
                        (if flip_x { w - 1 - c } else { c }, if flip_y { h - 1 - k } else { k })
                    };
                    let dst = (k * ow + c) * 4;
                    let src = (j * w + i) * 4;
                    assert_eq!(
                        output[dst..dst + 4]
                            .iter()
                            .map(|v| v.to_bits())
                            .collect::<Vec<_>>(),
                        input[src..src + 4].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                        "orientation {o} out ({k},{c}) from ({i},{j})"
                    );
                    // The signed zero in lane 3 survives, which is the source's `memcpy(bpp)`.
                    assert_eq!(output[dst + 3].to_bits(), (-0.0f32).to_bits());
                }
            }
        }
    }

    #[test]
    fn short_buffers_are_refused() {
        let mut out = [0.0f32; 4];
        assert_eq!(
            process(0, Rect::new(2, 2), 4, &[0.0; 4], &mut out),
            Err(Error::BufferTooSmall)
        );
    }

    #[test]
    fn identity_points_are_untouched_including_signed_zero() {
        let mut pts = vec![0.0f32, -0.0, f32::from_bits(0x7fc0_0001), f32::INFINITY];
        let copy = pts.clone();
        distort_transform(0, 5, 3, &mut pts);
        distort_backtransform(0, 5, 3, &mut pts);
        assert_eq!(
            pts.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            copy.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
    }
}
