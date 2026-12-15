//! CPU port of darktable 5.6.2 `iop/rawprepare.c`.
//!
//! Arithmetic stays scalar `f32` and in source order: `(sample - sub[id]) / div[id]`
//! with no divisor guard and no output clamp, exactly as `process` (rawprepare.c:335).
//!
//! Every loop indexes the *global* row and column of the output ROI, so the result
//! cannot depend on how `lx-par` bands the work; `LX_THREADS=1` and the default pool
//! are bit identical.

use lx_par::par_bands_mut;

pub const FLAT_FIELD_OFF: i32 = 0;
pub const FLAT_FIELD_EMBEDDED: i32 = 1;

/// `dt_iop_rawprepare_params_t` (rawprepare.c:46).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub crop: [u32; 4],
    pub black: [u16; 4],
    pub white: u16,
    pub flat_field: i32,
}
impl Default for Params {
    fn default() -> Self {
        Self { crop: [0; 4], black: [0; 4], white: u16::MAX, flat_field: FLAT_FIELD_OFF }
    }
}

/// `dt_iop_rawprepare_data_t` committed fields (rawprepare.c:65). `apply_gainmaps` is
/// the accepted-and-applicable selector, not the raw `flat_field` parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub crop: [u32; 4],
    pub sub: [f32; 4],
    pub div: [f32; 4],
    pub black: u16,
    pub white: u16,
    pub apply_gainmaps: bool,
}

/// `dt_dng_gain_map_t` descriptor half (common/dng_opcode.h:26). Spacing and origin are
/// `f64` because `_check_gain_maps` compares them exactly and `process` narrows them to
/// `f32` locals on use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainMapMeta {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
    pub plane: u32,
    pub planes: u32,
    pub row_pitch: u32,
    pub col_pitch: u32,
    pub map_points_v: u32,
    pub map_points_h: u32,
    pub map_spacing_v: f64,
    pub map_spacing_h: f64,
    pub map_origin_v: f64,
    pub map_origin_h: f64,
    pub map_planes: u32,
}

impl GainMapMeta {
    /// The descriptor `dtb_set_gainmaps` (tools/module_oracle/c/dtbridge.c:1217) builds
    /// for one sensor phase of a `sensor`-sized image.
    pub fn for_phase(
        sensor: [u32; 2],
        phase: [u32; 2],
        points: [u32; 2],
        spacing: [f64; 2],
        origin: [f64; 2],
    ) -> Self {
        Self {
            top: phase[0],
            left: phase[1],
            bottom: sensor[1],
            right: sensor[0],
            plane: 0,
            planes: 1,
            row_pitch: 2,
            col_pitch: 2,
            map_points_v: points[1],
            map_points_h: points[0],
            map_spacing_v: spacing[1],
            map_spacing_h: spacing[0],
            map_origin_v: origin[1],
            map_origin_h: origin[0],
            map_planes: 1,
        }
    }
}

/// One embedded gain map: `map_points_h * map_points_v` row-major floats.
#[derive(Clone, Copy, Debug)]
pub struct GainMap<'a> {
    pub width: usize,
    pub height: usize,
    pub values: &'a [f32],
    pub meta: GainMapMeta,
}

/// Four maps ordered by Bayer filter id, as `commit_params` caches them.
pub type GainMaps<'a> = [GainMap<'a>; 4];

/// `_compute_proper_crop` (rawprepare.c:195): `(int)roundf(value * roi_in.scale / iscale)`.
pub fn proper_crop(value: u32, scale: f32) -> usize {
    (value as f32 * scale).round() as usize
}

/// `_check_gain_maps` (rawprepare.c:626): returns the filter-indexed selection, or `None`
/// when the set is unusable. `sensor` is `image->width/height`.
pub fn check_gain_maps(maps: &[GainMap<'_>], sensor: [u32; 2]) -> Option<[usize; 4]> {
    if maps.len() != 4 {
        return None;
    }
    let mut by_filter: [Option<usize>; 4] = [None; 4];
    for (i, g) in maps.iter().enumerate() {
        let m = &g.meta;
        if m.plane != 0
            || m.planes != 1
            || m.map_planes != 1
            || m.row_pitch != 2
            || m.col_pitch != 2
            || m.map_points_v < 2
            || m.map_points_h < 2
            || m.top > 1
            || m.left > 1
            || m.bottom != sensor[1]
            || m.right != sensor[0]
        {
            return None;
        }
        let filter = ((m.top & 1) << 1) + (m.left & 1);
        by_filter[filter as usize] = Some(i);
    }
    let mut sel = [0usize; 4];
    for (f, slot) in sel.iter_mut().enumerate() {
        *slot = by_filter[f]?;
    }
    let first = &maps[sel[0]].meta;
    for f in 1..4 {
        let m = &maps[sel[f]].meta;
        if m.map_points_h != first.map_points_h
            || m.map_points_v != first.map_points_v
            || m.map_spacing_h != first.map_spacing_h
            || m.map_spacing_v != first.map_spacing_v
            || m.map_origin_h != first.map_origin_h
            || m.map_origin_v != first.map_origin_v
        {
            return None;
        }
    }
    Some(sel)
}

/// `commit_params` (rawprepare.c:680).
///
/// `pipe_filters` is `piece->pipe->dsc.filters` — the mosaic flag the source branches on,
/// not the input channel count. `sensor` is `pipe->image` width/height, which
/// `_check_gain_maps` needs. `image_hdr` selects the float normalizer (`1.0` for
/// `DT_IMAGE_HDR`, otherwise `UINT16_MAX`).
pub fn commit_params(
    p: &Params,
    pipe_filters: u32,
    image_hdr: bool,
    sensor: [u32; 2],
    maps: &[GainMap<'_>],
) -> Data {
    let mut sub = [0.0f32; 4];
    let mut div = [0.0f32; 4];
    if pipe_filters != 0 {
        let white = p.white as f32;
        for i in 0..4 {
            sub[i] = p.black[i] as f32;
            div[i] = white - sub[i];
        }
    } else {
        let normalizer = if image_hdr { 1.0f32 } else { u16::MAX as f32 };
        let white = p.white as f32 / normalizer;
        for i in 0..4 {
            sub[i] = p.black[i] as f32 / normalizer;
            div[i] = white - sub[i];
        }
    }
    // `roundf(Σblack / 4)`: the arithmetic mean, not `black[0]` (rawprepare.c:717-722).
    let mut black = 0.0f32;
    for i in 0..4 {
        black += p.black[i] as f32;
    }
    let apply_gainmaps =
        p.flat_field == FLAT_FIELD_EMBEDDED && check_gain_maps(maps, sensor).is_some();
    Data {
        crop: p.crop,
        sub,
        div,
        black: (black / 4.0f32).round() as u16,
        white: p.white,
        apply_gainmaps,
    }
}

/// One `process` call's geometry (rawprepare.c:311-330).
///
/// Three distinct source quantities, kept distinct because they only coincide at unit
/// scale in an unpadded pipeline:
///
/// - `read_origin` is where `pin` starts inside the buffer handed to this call:
///   `pin = in_stride * (j + csy) + csx + i`.
/// - `crop_origin` is `csx/csy` itself — the rounded crop in the *sensor* frame. The
///   gain-map coordinate is normalized by the sensor dimensions, so it must use this,
///   not `read_origin`, whenever a caller replays a capture whose stored buffer carries
///   an extra margin.
/// - `site_crop` is the *unrounded* `d->left/top` that `_BL` adds, and `out_origin` is
///   `roi_out->x/y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Call {
    pub width: usize,
    pub height: usize,
    pub in_stride: usize,
    pub out_origin: [usize; 2],
    pub read_origin: [usize; 2],
    pub crop_origin: [usize; 2],
    pub site_crop: [usize; 2],
}

impl Call {
    /// A unit-scale call where the three origins coincide, as they do in a real pipeline.
    pub fn new(width: usize, height: usize, in_stride: usize, origin: [usize; 2]) -> Self {
        Self {
            width,
            height,
            in_stride,
            out_origin: [0, 0],
            read_origin: origin,
            crop_origin: origin,
            site_crop: origin,
        }
    }
}

/// `_BL` (rawprepare.c:313): site id from the output position plus the unrounded crop.
/// This is a two-row parity, independent of the packed filter word.
#[inline]
pub fn site(call: &Call, row: usize, col: usize) -> usize {
    ((((row + call.out_origin[1] + call.site_crop[1]) & 1) << 1)
        + ((col + call.out_origin[0] + call.site_crop[0]) & 1))
        .min(3)
}

/// dcraw `FC` (develop/imageop_math.h:154). The packed word is a 2x8 matrix, so the row
/// term is `(row << 1) & 14`: a four-row cycle, not `row & 1`.
#[inline]
pub fn fc(filters: u32, row: usize, col: usize) -> usize {
    ((filters >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3) as usize
}

/// `ColorFilterArray::shiftDcrawFilter` (rawspeed ColorFilterArray.cpp:143) via
/// `dt_rawspeed_crop_dcraw_filters` (imageio_rawspeed.cc:119): the published output CFA.
/// `filters == 0` and X-Trans (`9`) pass through unchanged.
pub fn shift_dcraw_filters(filters: u32, crop_x: usize, crop_y: usize) -> u32 {
    if filters == 0 || filters == 9 {
        return filters;
    }
    let mut f = filters;
    if crop_x & 1 != 0 {
        for n in 0..8 {
            let i = n * 4;
            let j = i + 2;
            let t = ((f >> i) ^ (f >> j)) & ((1u32 << 2) - 1);
            f ^= (t << i) | (t << j);
        }
    }
    if crop_y == 0 {
        return f;
    }
    let s = ((crop_y as u32 * 4) % 32) as u32;
    if s != 0 {
        f = (f >> s) | (f << (32 - s));
    }
    f
}

/// Previous name for [`shift_dcraw_filters`].
pub fn shifted_filters(filters: u32, left: usize, top: usize) -> u32 {
    shift_dcraw_filters(filters, left, top)
}

/// `_adjust_xtrans_filters` (rawprepare.c:301): rebuild the 6x6 table from the original
/// image table, shifted by the rounded crop modulo six.
pub fn shifted_xtrans(original: &[u8; 36], left: usize, top: usize) -> [u8; 36] {
    let mut out = [0u8; 36];
    for j in 0..6 {
        for i in 0..6 {
            out[j * 6 + i] = original[((j + top) % 6) * 6 + (i + left) % 6];
        }
    }
    out
}

/// Everything `process` needs beyond the pixel buffers.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub sensor: [f32; 2],
    pub maps: Option<&'a GainMaps<'a>>,
}

impl<'a> Ctx<'a> {
    pub fn plain() -> Self {
        Self { sensor: [0.0; 2], maps: None }
    }
    pub fn with_maps(sensor: [f32; 2], maps: &'a GainMaps<'a>) -> Self {
        Self { sensor, maps: Some(maps) }
    }
}

/// Gain-map pass of `process` (rawprepare.c:404-440).
///
/// The scaled-crop sensor coordinate is normalized by the full input dimensions, the
/// continuous grid coordinate clamped to `[0, points]`, the base index truncated and
/// capped, and the rows combined in x then y before multiplying the normalized mosaic.
fn apply_gainmaps(maps: &GainMaps<'_>, call: &Call, sensor: [f32; 2], dst: &mut [f32]) {
    if call.width == 0 {
        return;
    }
    // A zero sensor dimension makes `im_to_rel_*` infinite, and the `CLAMP` then pins the
    // grid coordinate to its upper node — the source's own behaviour, not a guard.
    let first = &maps[0].meta;
    let map_w = first.map_points_h as usize;
    let map_h = first.map_points_v as usize;
    if map_w == 0 || map_h == 0 {
        // `_check_gain_maps` rejects fewer than two points on either axis, so an accepted
        // set can never land here; this only keeps the index arithmetic well defined if a
        // caller hands `process` an unvalidated set.
        return;
    }
    let im_to_rel_x = 1.0f32 / sensor[0];
    let im_to_rel_y = 1.0f32 / sensor[1];
    let rel_to_map_x = (1.0f64 / first.map_spacing_h) as f32;
    let rel_to_map_y = (1.0f64 / first.map_spacing_v) as f32;
    let map_origin_h = first.map_origin_h as f32;
    let map_origin_v = first.map_origin_v as f32;
    let w = call.width;
    let rows = dst.len() / w;
    par_bands_mut(&mut dst[..rows * w], w, 4, |j0, band| {
        for (r, row) in band.chunks_mut(w).enumerate() {
            let j = j0 + r;
            // `(roi_out->y + csy + j)` — the rounded crop in the sensor frame.
            let y_map = (((call.out_origin[1] + call.crop_origin[1] + j) as f32 * im_to_rel_y
                - map_origin_v)
                * rel_to_map_y)
                .clamp(0.0, map_h as f32);
            let y_i0 = (y_map as u32).min(map_h as u32 - 1) as usize;
            let y_i1 = (y_i0 as u32 + 1).min(map_h as u32 - 1) as usize;
            let y_frac = y_map - y_i0 as f32;
            for i in 0..w {
                let id = site(call, j, i);
                let x_map = (((call.out_origin[0] + call.crop_origin[0] + i) as f32 * im_to_rel_x
                    - map_origin_h)
                    * rel_to_map_x)
                    .clamp(0.0, map_w as f32);
                let x_i0 = (x_map as u32).min(map_w as u32 - 1) as usize;
                let x_i1 = (x_i0 as u32 + 1).min(map_w as u32 - 1) as usize;
                let x_frac = x_map - x_i0 as f32;
                let m = &maps[id];
                let mw = m.width;
                if mw == 0 || y_i1 * mw + x_i1 >= m.values.len() {
                    continue;
                }
                let gain_top = (1.0f32 - x_frac) * m.values[y_i0 * mw + x_i0]
                    + x_frac * m.values[y_i0 * mw + x_i1];
                let gain_bottom = (1.0f32 - x_frac) * m.values[y_i1 * mw + x_i0]
                    + x_frac * m.values[y_i1 * mw + x_i1];
                row[i] *= (1.0f32 - y_frac) * gain_top + y_frac * gain_bottom;
            }
        }
    });
}

/// Leading rows whose whole width is present in `src`.
pub fn readable_rows(call: &Call, src_len: usize, per_sample: usize) -> usize {
    if call.width == 0 {
        return 0;
    }
    let mut rows = 0usize;
    while rows < call.height {
        let start = (call.in_stride * (rows + call.read_origin[1]) + call.read_origin[0])
            .saturating_mul(per_sample);
        if start + call.width * per_sample > src_len {
            break;
        }
        rows += 1;
    }
    rows
}

/// Mosaic uint16 branch (rawprepare.c:339).
pub fn process_u16(
    d: &Data,
    call: &Call,
    src: &[u16],
    ctx: &Ctx<'_>,
    dst: &mut [f32],
) -> usize {
    let w = call.width;
    if w == 0 {
        return 0;
    }
    let rows = readable_rows(call, src.len(), 1).min(dst.len() / w).min(call.height);
    if rows == 0 {
        return 0;
    }
    let out = &mut dst[..rows * w];
    par_bands_mut(out, w, 4, |j0, band| {
        for (r, row) in band.chunks_mut(w).enumerate() {
            let j = j0 + r;
            let pin = call.in_stride * (j + call.read_origin[1]) + call.read_origin[0];
            for i in 0..w {
                let id = site(call, j, i);
                row[i] = (src[pin + i] as f32 - d.sub[id]) / d.div[id];
            }
        }
    });
    if d.apply_gainmaps {
        if let Some(maps) = ctx.maps {
            let sub = Call { height: rows, ..*call };
            apply_gainmaps(maps, &sub, ctx.sensor, out);
        }
    }
    rows
}

/// Mosaic unnormalized float branch (rawprepare.c:359).
pub fn process_f32_mosaic(
    d: &Data,
    call: &Call,
    src: &[f32],
    ctx: &Ctx<'_>,
    dst: &mut [f32],
) -> usize {
    let w = call.width;
    if w == 0 {
        return 0;
    }
    let rows = readable_rows(call, src.len(), 1).min(dst.len() / w).min(call.height);
    if rows == 0 {
        return 0;
    }
    let out = &mut dst[..rows * w];
    par_bands_mut(out, w, 4, |j0, band| {
        for (r, row) in band.chunks_mut(w).enumerate() {
            let j = j0 + r;
            let pin = call.in_stride * (j + call.read_origin[1]) + call.read_origin[0];
            for i in 0..w {
                let id = site(call, j, i);
                row[i] = (src[pin + i] - d.sub[id]) / d.div[id];
            }
        }
    });
    if d.apply_gainmaps {
        if let Some(maps) = ctx.maps {
            let sub = Call { height: rows, ..*call };
            apply_gainmaps(maps, &sub, ctx.sensor, out);
        }
    }
    rows
}

/// Pre-downsampled interleaved branch (rawprepare.c:382): per-channel normalization with
/// `ch = piece->colors`. No CFA site, no gain map.
pub fn process_f32_interleaved(
    d: &Data,
    ch: usize,
    call: &Call,
    src: &[f32],
    dst: &mut [f32],
) -> usize {
    let w = call.width;
    if ch == 0 || w == 0 || ch > 4 {
        return 0;
    }
    let rows = readable_rows(call, src.len(), ch).min(dst.len() / (w * ch)).min(call.height);
    if rows == 0 {
        return 0;
    }
    let out = &mut dst[..rows * w * ch];
    par_bands_mut(out, w * ch, 4, |g0, band| {
        for (r, row) in band.chunks_mut(w * ch).enumerate() {
            let j = g0 + r;
            let pin = (call.in_stride * (j + call.read_origin[1]) + call.read_origin[0]) * ch;
            for i in 0..w {
                for c in 0..ch {
                    row[i * ch + c] = (src[pin + i * ch + c] - d.sub[c]) / d.div[c];
                }
            }
        }
    });
    rows
}

/// Module input plane.
#[derive(Clone, Copy)]
pub enum Src<'a> {
    U16(&'a [u16]),
    F32(&'a [f32]),
}

/// `process` (rawprepare.c:322) dispatch on the input descriptor's CFA word and channel
/// count, exactly as the source branches.
pub fn process(
    d: &Data,
    in_filters: u32,
    in_channels: usize,
    src: Src<'_>,
    call: &Call,
    ctx: &Ctx<'_>,
    dst: &mut [f32],
) -> usize {
    match (in_filters != 0, in_channels, src) {
        (true, 1, Src::U16(s)) => process_u16(d, call, s, ctx, dst),
        (true, 1, Src::F32(s)) => process_f32_mosaic(d, call, s, ctx, dst),
        (_, ch, Src::F32(s)) => process_f32_interleaved(d, ch, call, s, dst),
        (_, _, Src::U16(_)) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_phase_is_repeated_pattern() {
        let f = 0x94949494;
        assert_eq!(fc(shifted_filters(f, 1, 0), 0, 0), fc(f, 0, 1));
    }

    #[test]
    fn xtrans_crop_wraps_six() {
        let a = core::array::from_fn(|i| i as u8);
        assert_eq!(shifted_xtrans(&a, 1, 3)[0], 19);
    }

    #[test]
    fn packed_word_shift_matches_rawspeed() {
        assert_eq!(shift_dcraw_filters(0x94949494, 1, 1), 0x16161616);
        assert_eq!(shift_dcraw_filters(0x94949494, 1, 3), 0x16161616);
        assert_eq!(shift_dcraw_filters(0x94949494, 0, 0), 0x94949494);
        assert_eq!(shift_dcraw_filters(0, 3, 5), 0);
        assert_eq!(shift_dcraw_filters(9, 3, 5), 9);
    }

    #[test]
    fn raw_black_level_is_the_rounded_mean() {
        let p = Params { black: [0, 65535, 1, 65534], ..Default::default() };
        assert_eq!(commit_params(&p, 0x94949494, false, [301, 203], &[]).black, 32768);
        let p = Params { black: [161, 160, 159, 0], white: 160, ..Default::default() };
        assert_eq!(commit_params(&p, 0x94949494, false, [301, 203], &[]).black, 120);
        let p = Params { black: [10, 20, 30, 40], white: 4095, ..Default::default() };
        assert_eq!(commit_params(&p, 0x94949494, false, [301, 203], &[]).black, 25);
    }

    #[test]
    fn site_uses_crop_parity_not_the_packed_word() {
        // `_BL` = (((row + top) & 1) << 1) + ((col + left) & 1), with top = 3, left = 1.
        let call = Call::new(4, 4, 4, [1, 3]);
        assert_eq!(site(&call, 0, 0), 3);
        assert_eq!(site(&call, 0, 1), 2);
        assert_eq!(site(&call, 1, 0), 1);
        assert_eq!(site(&call, 1, 1), 0);
        // A shift of one row and one column swaps both parities back to the identity.
        let even = Call::new(4, 4, 4, [0, 0]);
        assert_eq!(site(&even, 0, 0), 0);
        assert_eq!(site(&even, 1, 1), 3);
    }

    #[test]
    fn four_row_fc_cycles_over_eight_bytes() {
        // 0xb4 is a single 2x2 block: rows 2 and 3 read the zero tail, so a `row & 1`
        // mask would wrongly reuse row 0/1.
        assert_eq!(fc(0x0000_00b4, 0, 0), 0);
        assert_eq!(fc(0x0000_00b4, 1, 0), 3);
        assert_eq!(fc(0x0000_00b4, 2, 0), 0);
        assert_eq!(fc(0x1616_1616, 3, 0), 1);
    }

    #[test]
    fn zero_divisor_follows_ieee() {
        // div == 0 is reachable from `w0` fixtures. The source has no guard, so the port
        // must produce IEEE infinities rather than panic.
        let d = Data {
            crop: [0; 4],
            sub: [65535.0; 4],
            div: [0.0; 4],
            black: 0,
            white: 0,
            apply_gainmaps: false,
        };
        let call = Call::new(1, 1, 1, [0, 0]);
        let mut out = [0.0f32; 1];
        assert_eq!(process_u16(&d, &call, &[0], &Ctx::plain(), &mut out), 1);
        assert!(out[0].is_infinite() && out[0] < 0.0);
        // Positive divisor, zero result: `(65535 - 65535) / 0` is NaN, not an error.
        let mut out = [0.0f32; 1];
        process_u16(&d, &call, &[u16::MAX], &Ctx::plain(), &mut out);
        assert!(out[0].is_nan());
    }

    fn maps_with(sensor: [u32; 2], f: impl Fn(usize, &mut GainMapMeta)) -> Vec<GainMap<'static>> {
        static BLOCKS: [[f32; 4]; 4] = [
            [1.0, 2.0, 3.0, 4.0],
            [2.0, 3.0, 4.0, 5.0],
            [3.0, 4.0, 5.0, 6.0],
            [4.0, 5.0, 6.0, 7.0],
        ];
        let phases = [[0u32, 0u32], [0, 1], [1, 0], [1, 1]];
        (0..4)
            .map(|i| {
                let mut meta =
                    GainMapMeta::for_phase(sensor, phases[i], [2, 2], [0.25, 0.25], [0.25, 0.25]);
                f(i, &mut meta);
                GainMap { width: 2, height: 2, values: &BLOCKS[i], meta }
            })
            .collect()
    }

    #[test]
    fn gain_map_acceptance_matches_check_gain_maps() {
        let sensor = [48u32, 36];
        // The positive set: four maps, one per phase, identical grids.
        assert!(check_gain_maps(&maps_with(sensor, |_, _| {}), sensor).is_some());

        // Each mutation `_check_gain_maps` rejects, one field at a time. These mirror
        // `dtb_set_gainmaps`' variant codes (tools/module_oracle/c/dtbridge.c:1255).
        // `None` index means "every map", which is how a single bad field rejects the set;
        // the cross-map checks need the mutation applied to one map only.
        let reject: [(&str, Option<usize>, fn(&mut GainMapMeta)); 8] = [
            ("row pitch", None, |m| m.row_pitch = 1),
            ("right edge", None, |m| m.right -= 1),
            ("different spacing", Some(2), |m| m.map_spacing_h *= 2.0),
            ("1x1 grid", None, |m| {
                m.map_points_h = 1;
                m.map_points_v = 1;
            }),
            ("plane", None, |m| m.plane = 1),
            ("column pitch", None, |m| m.col_pitch = 1),
            ("map planes", None, |m| m.map_planes = 2),
            ("different origin", Some(1), |m| m.map_origin_v += 0.5),
        ];
        for (label, only, mutate) in reject {
            let maps = maps_with(sensor, |i, m| {
                if only.is_none() || only == Some(i) {
                    mutate(m);
                }
            });
            assert!(check_gain_maps(&maps, sensor).is_none(), "{label} must be rejected");
        }

        // A duplicate phase leaves one filter uncovered.
        let dup = maps_with(sensor, |i, m| {
            if i == 3 {
                m.top = 0;
                m.left = 0;
            }
        });
        assert!(check_gain_maps(&dup, sensor).is_none(), "duplicate phase must be rejected");

        // Only three maps is not a set.
        let short = maps_with(sensor, |_, _| {});
        assert!(check_gain_maps(&short[..3], sensor).is_none(), "three maps must be rejected");

        // Grids that disagree are rejected even when each map is individually valid.
        let mixed = maps_with(sensor, |i, m| {
            if i == 2 {
                m.map_spacing_v *= 2.0;
            }
        });
        assert!(check_gain_maps(&mixed, sensor).is_none(), "mixed spacing must be rejected");

        // And the commit gate follows: only EMBEDDED with an accepted set applies maps.
        let p = Params { flat_field: FLAT_FIELD_EMBEDDED, ..Default::default() };
        let ok = maps_with(sensor, |_, _| {});
        assert!(commit_params(&p, 0x94949494, false, sensor, &ok).apply_gainmaps);
        assert!(!commit_params(&p, 0x94949494, false, sensor, &ok[..3]).apply_gainmaps);
        let p = Params { flat_field: FLAT_FIELD_OFF, ..Default::default() };
        assert!(!commit_params(&p, 0x94949494, false, sensor, &ok).apply_gainmaps);
    }
}
