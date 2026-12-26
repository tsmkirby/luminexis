//! CPU port of `_process_opposed` and `_process_linear_opposed`
//! (`iop/hlreconstruct/opposed.c`).
//!
//! Source references are `opposed.c:N` for `iop/hlreconstruct/opposed.c` and `HL:N` for
//! `iop/highlights.c`, both relative to `spikes/s4_dt_build/src/src`.

use crate::{cbrtf, fcol, fcube, round_size, Ctx, Error, Roi};
use lx_par::par_bands_mut;

/// `_raw_to_cmap` (opposed.c:59).
#[inline]
pub fn raw_to_cmap(mwidth: usize, row: usize, col: usize) -> usize {
    (row / 3) * mwidth + col / 3
}

/// `_mask_dilated` (opposed.c:63): the cell itself, the 3x3 ring, then the ring at
/// Chebyshev distance 2 and 3 with the cells nearest to the centre omitted. `w1` is the
/// plane stride.
///
/// The source reads `in[-w3-2] .. in[w3+2]` unconditionally; every caller keeps those
/// offsets inside the plane (mosaic uses a `safe` rectangle, the linear path starts at
/// row/column 3). The port keeps the same offsets and the same `|` chain, with an
/// accessor instead of pointer arithmetic.
#[inline]
fn mask_dilated(plane: &[u8], w1: usize, row: usize, col: usize) -> u8 {
    let at = |dr: isize, dc: isize| -> u8 {
        let r = (row as isize + dr) as usize;
        let c = (col as isize + dc) as usize;
        plane[r * w1 + c]
    };
    if at(0, 0) != 0 {
        return 1;
    }
    if (at(-1, -1) | at(-1, 0) | at(-1, 1) | at(0, -1) | at(0, 1) | at(1, -1) | at(1, 0) | at(1, 1))
        != 0
    {
        return 1;
    }
    let outer = at(-3, -2)
        | at(-3, -1)
        | at(-3, 0)
        | at(-3, 1)
        | at(-3, 2)
        | at(-2, -3)
        | at(-2, -2)
        | at(-2, -1)
        | at(-2, 0)
        | at(-2, 1)
        | at(-2, 2)
        | at(-2, 3)
        | at(-1, -3)
        | at(-1, -2)
        | at(-1, 2)
        | at(-1, 3)
        | at(0, -3)
        | at(0, -2)
        | at(0, 2)
        | at(0, 3)
        | at(1, -3)
        | at(1, -2)
        | at(1, 2)
        | at(1, 3)
        | at(2, -3)
        | at(2, -2)
        | at(2, -1)
        | at(2, 0)
        | at(2, 1)
        | at(2, 2)
        | at(2, 3)
        | at(3, -2)
        | at(3, -1)
        | at(3, 0)
        | at(3, 1)
        | at(3, 2);
    if outer != 0 {
        1
    } else {
        0
    }
}

/// `_calc_refavg` (segbased.c:186-222) with `linear = TRUE`: the CFA-aware 3x3 mean per
/// colour, each corrected and cube-rooted, the two *other* colours averaged and cubed.
///
/// The exclusive upper bounds are `min(size-1, position+2)`, so the last row and column of
/// the ROI are never sampled as neighbours. That asymmetry is preserved.
pub fn calc_refavg(
    input: &[f32],
    roi: &Roi,
    filters: u32,
    xtrans: &[[u8; 6]; 6],
    row: usize,
    col: usize,
    correction: &[f32; 4],
) -> f32 {
    refavg(input, roi, filters, xtrans, row, col, correction, cbrtf)
}

#[allow(clippy::too_many_arguments)]
fn refavg(
    input: &[f32],
    roi: &Roi,
    filters: u32,
    xtrans: &[[u8; 6]; 6],
    row: usize,
    col: usize,
    correction: &[f32; 4],
    cube_root: impl Fn(f32) -> f32,
) -> f32 {
    let w = roi.width.max(0) as usize;
    let h = roi.height.max(0) as usize;
    let color = fcol(filters, xtrans, row as i64, col as i64);
    // Four lanes, because `clips` and the cube-root vector are four wide and a four-colour
    // CFA word makes `fcol` return 3. `_calc_refavg` would index `mean[3]` and then read
    // `croot_refavg[3]`, which is the struct initialiser's 0.0; the port keeps the lane so the
    // arithmetic matches instead of trapping.
    let mut mean = [0.0f32; 4];
    let mut cnt = [0.0f32; 4];
    let dymin = row.saturating_sub(1);
    let dxmin = col.saturating_sub(1);
    let dymax = h.saturating_sub(1).min(row + 2);
    let dxmax = w.saturating_sub(1).min(col + 2);
    for dy in dymin..dymax {
        for dx in dxmin..dxmax {
            let val = input[dy * w + dx].max(0.0);
            let c = fcol(filters, xtrans, dy as i64, dx as i64);
            mean[c] += val;
            cnt[c] += 1.0;
        }
    }
    for c in 0..4 {
        mean[c] = if cnt[c] > 0.0 { cube_root(correction[c] * mean[c] / cnt[c]) } else { 0.0 };
    }
    let croot = [
        0.5 * (mean[1] + mean[2]),
        0.5 * (mean[0] + mean[2]),
        0.5 * (mean[0] + mean[1]),
        0.0,
    ];
    fcube(croot[color])
}

/// `_calc_linear_refavg` (opposed.c:49): a four-lane sample, so all three cube roots come
/// from the same photosite.
pub fn calc_linear_refavg(inp: &[f32], color: usize) -> f32 {
    linear_refavg(inp, color, &cbrtf)
}

fn linear_refavg(inp: &[f32], color: usize, cube_root: &impl Fn(f32) -> f32) -> f32 {
    let ins: [f32; 3] = std::array::from_fn(|i| cube_root(inp[i].max(0.0)));
    let opp = [0.5 * (ins[1] + ins[2]), 0.5 * (ins[0] + ins[2]), 0.5 * (ins[0] + ins[1])];
    fcube(opp[color])
}

/// `dt_hash` (common/darktable.h:813): Dan Bernstein v2 over the raw bytes.
pub fn dt_hash(mut hash: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        hash = hash.wrapping_mul(33) ^ (*b as u64);
    }
    hash
}

/// `_opposed_hash` (opposed.c:41): the piece hash, then `d->clip`, then the
/// late-correction flag.
pub fn opposed_hash(piece_hash: u64, clip: f32, late_correction: bool) -> u64 {
    let h = dt_hash(piece_hash, &clip.to_le_bytes());
    dt_hash(h, &(late_correction as i32).to_le_bytes())
}

/// `img_oppchroma`, `img_oppclipped` and `img_opphash` (HL:315-317), which the source
/// keeps as file statics shared by both backends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpposedCache {
    pub chroma: [f32; 4],
    pub clipped: bool,
    pub hash: u64,
}

impl Default for OpposedCache {
    fn default() -> Self {
        // `img_oppclipped = TRUE`, `img_opphash = ULLONG_MAX` (HL:316-317).
        Self { chroma: [0.0; 4], clipped: true, hash: u64::MAX }
    }
}

impl OpposedCache {
    /// A cold cache for a given piece: the hash the source starts from is unreachable, so
    /// the first call always recomputes.
    pub fn cold() -> Self {
        Self::default()
    }
}

/// The number of row bands the reduction is split into.
///
/// # Reduction order
///
/// The source reduces with `DT_OMP_FOR(reduction(+ : sums, cnts))` (opposed.c:318), whose
/// summation order depends on the OpenMP thread count, while the OpenCL path accumulates
/// one `(sum, count)` pair per row on the device and folds the rows on the host in row
/// order (opposed.c:500-537). Neither order is the port's business: this port partitions
/// the rows into a fixed number of bands derived from the geometry alone, accumulates
/// each band in row-major order, and folds the bands in ascending order. The result is
/// therefore identical for `LX_THREADS=1` and for the default pool, and it does not
/// change when the machine's CPU count changes.
pub const REDUCTION_BANDS: usize = 32;

/// One band's partial sums, accumulated in the source's `f32` order.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Acc {
    sums: [f32; 4],
    cnts: [f32; 4],
}

impl Acc {
    fn add(&mut self, other: &Acc) {
        for c in 0..4 {
            self.sums[c] += other.sums[c];
            self.cnts[c] += other.cnts[c];
        }
    }
}

/// Samples, or mask cells, that are tested together before each is looked at.
const BLOCK: usize = 16;

/// Whether any value is at or above `limit`. The whole slice is read, so that it vectorises.
#[inline]
fn reaches(values: &[f32], limit: f32) -> bool {
    values.iter().fold(false, |any, &v| any | (v >= limit))
}

/// Geometry and thresholds shared by the opposed kernels.
struct Plan<'a> {
    ctx: &'a Ctx,
    w: usize,
    h: usize,
    mwidth: usize,
    mheight: usize,
    msize: usize,
    clips: [f32; 4],
    correction: [f32; 4],
    hash: u64,
}

impl<'a> Plan<'a> {
    fn new(ctx: &'a Ctx, roi_in: &Roi, clipval: f32) -> Result<Self, Error> {
        if roi_in.x != 0 || roi_in.y != 0 {
            // `modify_roi_in` puts the opposed input ROI at the origin, and the source then
            // indexes `input` with ROI-local coordinates *and* feeds those same numbers to
            // `fcol`, which only agrees with the pipeline when the origin is zero.
            return Err(Error::RoiOriginNotZero);
        }
        let w = roi_in.width.max(0) as usize;
        let h = roi_in.height.max(0) as usize;
        let icoeffs = ctx.icoeffs();
        let mut clips = [0.0f32; 4];
        for c in 0..3 {
            clips[c] = clipval * icoeffs[c];
        }
        Ok(Self {
            ctx,
            w,
            h,
            mwidth: w / 3,
            mheight: h / 3,
            msize: round_size(w / 3, 8) * round_size(h / 3, 8),
            clips,
            correction: ctx.correction(),
            hash: opposed_hash(ctx.piece_hash, clipval, ctx.late_correction),
        })
    }

    fn roi(&self) -> Roi {
        Roi { x: 0, y: 0, width: self.w as i64, height: self.h as i64, scale: 1.0 }
    }

    /// No sample below this is clipped in any colour of the mosaic.
    fn min_clip(&self) -> f32 {
        let four = self.ctx.filters != 9 && (0..8).any(|r| (0..2).any(|c| fcol(self.ctx.filters, &self.ctx.xtrans, r, c) == 3));
        let min = self.clips[0].min(self.clips[1]).min(self.clips[2]);
        if four { min.min(self.clips[3]) } else { min }
    }

    fn refavg(
        &self,
        input: &[f32],
        roi: &Roi,
        row: usize,
        col: usize,
        cube_root: impl Fn(f32) -> f32,
    ) -> f32 {
        refavg(
            input, roi, self.ctx.filters, &self.ctx.xtrans, row, col, &self.correction, cube_root,
        )
    }
}

/// `_process_opposed` (opposed.c:217-410) for the CPU, mosaic input.
///
/// `output` is the `roi_out` window. `keep` materialises the whole `roi_in` result - the
/// buffer segmentation starts from - and returns it.
#[allow(clippy::too_many_arguments)]
pub fn process_opposed(
    ctx: &Ctx,
    cache: &mut OpposedCache,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    keep: bool,
    quality: bool,
    clipval: f32,
) -> Result<Option<Vec<f32>>, Error> {
    process_mosaic::<false>(
        ctx, cache, roi_in, input, roi_out, output, keep, quality, clipval, 1, cbrtf,
    )
}

/// Mosaic inpaint-opposed with the shipped one-worker reduction order.
/// Supply the cube-root implementation used by the target C runtime. The
/// mask and reconstruction still parallelize over independent rows.
pub fn process_opposed_single_thread_reference(
    ctx: &Ctx,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    clipval: f32,
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Result<(), Error> {
    process_opposed_reference(ctx, roi_in, input, roi_out, output, clipval, 1, cube_root)
}

/// Match the shipped static OpenMP partition for a virtual worker team.
/// Worker sums fold in ascending worker order to give export a stable result.
pub fn process_opposed_reference(
    ctx: &Ctx,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    clipval: f32,
    workers: usize,
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Result<(), Error> {
    process_opposed_reference_cached(
        ctx, &mut OpposedCache::cold(), roi_in, input, roi_out, output, clipval, workers, cube_root,
    )
}

/// As [`process_opposed_reference`], keeping the whole-sensor estimate in
/// `cache` as opposed.c keeps `img_oppchroma`. The caller must pass a cold
/// cache whenever the input samples, the context or `workers` differ.
#[allow(clippy::too_many_arguments)]
pub fn process_opposed_reference_cached(
    ctx: &Ctx,
    cache: &mut OpposedCache,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    clipval: f32,
    workers: usize,
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Result<(), Error> {
    process_mosaic::<true>(
        ctx, cache, roi_in, input, roi_out, output, false, true, clipval,
        workers.max(1), cube_root,
    ).map(|_| ())
}

#[allow(clippy::too_many_arguments)]
fn process_mosaic<const STRICT: bool>(
    ctx: &Ctx,
    cache: &mut OpposedCache,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    keep: bool,
    quality: bool,
    clipval: f32,
    reference_workers: usize,
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Result<Option<Vec<f32>>, Error> {
    let plan = Plan::new(ctx, roi_in, clipval)?;
    if input.len() < plan.w * plan.h {
        return Err(Error::BufferTooSmall);
    }
    let wo = roi_out.width.max(0) as usize;
    let ho = roi_out.height.max(0) as usize;
    if output.len() < wo * ho {
        return Err(Error::BufferTooSmall);
    }

    let mut chrominance = [0.0f32; 4];
    if cache.hash == plan.hash {
        // (opposed.c:251-261) the estimates are valid: reuse them, and if nothing anywhere
        // is clipped the whole call is a copy unless the caller wants the full buffer.
        chrominance = cache.chroma;
        if !cache.clipped && !keep {
            copy_roi(input, roi_in, output, roi_out);
            return Ok(None);
        }
    } else if quality {
        // (opposed.c:263-357) the estimates are only computed with a mask, and a non-quality
        // caller keeps the identity chrominance instead of a stale one.
        let mut mask = vec![0u8; 6 * plan.msize];
        let anyclipped = build_clipped_mask::<STRICT>(&plan, input, &mut mask);
        if anyclipped {
            dilate_mask(&plan, &mut mask);
            let acc = reduce_chrominance::<STRICT>(&plan, input, &mask, reference_workers, &cube_root);
            for c in 0..3 {
                chrominance[c] = if acc.cnts[c] > 100.0 { acc.sums[c] / acc.cnts[c] } else { 0.0 };
            }
        }
        if ctx.full_pipe || STRICT {
            cache.chroma = chrominance;
            cache.hash = plan.hash;
            cache.clipped = anyclipped;
        }
    }

    let tmpout = keep.then(|| reconstruct(&plan, &chrominance, input, &cube_root));

    let min_clip = plan.min_clip();
    // (opposed.c:381-408) one lane per `roi_out` sample, zero outside `roi_in`.
    par_bands_mut(output, wo.max(1), 4, |j0, band| {
        for (r, row) in band.chunks_mut(wo).enumerate() {
            let irow = j0 + r + roi_out.y as usize;
            // Copy the row, then look at the blocks that can hold a clipped sample.
            if tmpout.is_none() && roi_out.x == 0 && irow < plan.h && wo <= plan.w {
                let source = &input[irow * plan.w..][..wo];
                row.copy_from_slice(source);
                for (b, values) in source.chunks(BLOCK).enumerate() {
                    if !reaches(values, min_clip) {
                        continue;
                    }
                    for (x, &v) in values.iter().enumerate() {
                        let icol = b * BLOCK + x;
                        let color = fcol(ctx.filters, &ctx.xtrans, irow as i64, icol as i64);
                        if v >= plan.clips[color] {
                            let r = plan.refavg(input, roi_in, irow, icol, &cube_root);
                            row[icol] = v.max(r + chrominance[color]);
                        }
                    }
                }
                continue;
            }
            for (col, o) in row.iter_mut().enumerate() {
                let icol = col + roi_out.x as usize;
                *o = if irow < plan.h && icol < plan.w {
                    let ix = irow * plan.w + icol;
                    match &tmpout {
                        Some(t) => t[ix],
                        None => {
                            let color = fcol(ctx.filters, &ctx.xtrans, irow as i64, icol as i64);
                            let mut v = input[ix];
                            if v >= plan.clips[color] {
                                let r = plan.refavg(input, roi_in, irow, icol, &cube_root);
                                v = v.max(r + chrominance[color]);
                            }
                            v
                        }
                    }
                } else {
                    0.0
                };
            }
        }
    });
    Ok(tmpout)
}

/// The `keep` buffer (opposed.c:358-379): a clipped sample becomes
/// `max(sample, reference + chrominance)`, every other sample is copied.
fn reconstruct(
    plan: &Plan<'_>,
    chrominance: &[f32; 4],
    input: &[f32],
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Vec<f32> {
    let roi = plan.roi();
    let mut out = vec![0.0f32; plan.w * plan.h];
    par_bands_mut(&mut out, plan.w.max(1), 4, |j0, band| {
        for (r, row) in band.chunks_mut(plan.w).enumerate() {
            let j = j0 + r;
            for (col, o) in row.iter_mut().enumerate() {
                let idx = j * plan.w + col;
                let color = fcol(plan.ctx.filters, &plan.ctx.xtrans, j as i64, col as i64);
                let inval = input[idx];
                *o = if inval >= plan.clips[color] {
                    let r = plan.refavg(input, &roi, j, col, &cube_root);
                    inval.max(r + chrominance[color])
                } else {
                    inval
                };
            }
        }
    });
    out
}

/// (opposed.c:265-291) the coarse 3x3-cell clipped mask, one plane per colour.
///
/// Coarse rows are independent (the source's `collapse(2)` writes disjoint cells), so each
/// band returns its own `anyclipped` flag and the flags are disjoined in band order.
fn build_clipped_mask<const STRICT: bool>(plan: &Plan<'_>, input: &[f32], mask: &mut [u8]) -> bool {
    let mw = plan.mwidth;
    // The shipped loop stops one cell short on each axis (opposed.c:266-269).
    let active_cols = mw.saturating_sub(usize::from(STRICT));
    let active_rows = plan.mheight.saturating_sub(usize::from(STRICT));
    if active_cols == 0 || active_rows == 0 {
        return false;
    }
    // One entry per coarse row: that row of every plane, and whether it has a hit.
    let min_clip = plan.min_clip();
    let (first, rest) = mask.split_at_mut(plan.msize);
    let (second, third) = rest.split_at_mut(plan.msize);
    let mut rows: Vec<_> = first.chunks_mut(mw).zip(second.chunks_mut(mw)).zip(third.chunks_mut(mw))
        .take(active_rows).map(|((a, b), c)| ([a, b, c], false)).collect();
    par_bands_mut(&mut rows, 1, 4, |m0, band| {
        for (r, (planes, hit)) in band.iter_mut().enumerate() {
            let mrow = m0 + r;
            let lines: [&[f32]; 3] = std::array::from_fn(|y| &input[(3 * mrow + y) * plan.w..][..3 * active_cols]);
            for start in (0..active_cols).step_by(BLOCK) {
                let end = (start + BLOCK).min(active_cols);
                if !lines.iter().any(|line| reaches(&line[3 * start..3 * end], min_clip)) {
                    continue;
                }
                for mcol in start..end {
                    for (y, line) in lines.iter().enumerate() {
                        for x in 3 * mcol..3 * mcol + 3 {
                            let color = fcol(plan.ctx.filters, &plan.ctx.xtrans, (3 * mrow + y) as i64, x as i64);
                            // `clips` is a four-lane vector whose lane 3 is 0.0, so a fourth-colour
                            // site always compares as clipped; the source then writes `mbuff[3]`
                            // into a three-element array. `commit_params` forces CLIP on a
                            // four-Bayer image (HL:1027-1029), so such a word never reaches
                            // opposed in the pipeline; the port drops the fourth plane.
                            if line[x] >= plan.clips[color] && color < 3 {
                                planes[color][mcol] = 1;
                                *hit = true;
                            }
                        }
                    }
                }
            }
        }
    });
    rows.iter().any(|(_, hit)| *hit)
}

/// (opposed.c:302-313) dilate planes 0..3 into planes 3..6, with `safe` cells outside the
/// three-cell border keeping their own value.
fn dilate_mask(plan: &Plan<'_>, mask: &mut [u8]) {
    let mw = plan.mwidth;
    let mh = plan.mheight;
    let msize = plan.msize;
    if mw == 0 || mh == 0 {
        return;
    }
    for c in 0..3 {
        let (src, dst) = mask.split_at_mut((c + 3) * msize);
        let src = &src[c * msize..];
        let dst = &mut dst[..msize];
        let mut set = vec![false; mh];
        par_bands_mut(&mut set, 1, 64, |r0, band| {
            for (r, any) in band.iter_mut().enumerate() {
                *any = src[(r0 + r) * mw..][..mw].iter().fold(0, |a, &v| a | v) != 0;
            }
        });
        par_bands_mut(&mut dst[..mw * mh], mw, 4, |r0, band| {
            for (r, row) in band.chunks_mut(mw).enumerate() {
                let row_i = r0 + r;
                // The planes start as zeros and the dilation reaches three rows.
                if !set[row_i.saturating_sub(3)..(row_i + 4).min(mh)].contains(&true) {
                    continue;
                }
                for (col, o) in row.iter_mut().enumerate() {
                    let safe =
                        col >= 3 && row_i >= 3 && col + 4 < mw && row_i + 4 < mh;
                    let mx = row_i * mw + col;
                    *o = if safe { mask_dilated(src, mw, row_i, col) } else { src[mx] };
                }
            }
        });
    }
}

/// (opposed.c:315-336) the chrominance reduction over unclipped samples that sit on a
/// dilated clipped cell.
fn reduce_chrominance<const STRICT: bool>(
    plan: &Plan<'_>,
    input: &[f32],
    mask: &[u8],
    reference_workers: usize,
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Acc {
    let roi = plan.roi();
    let mut lo_clips = [0.0f32; 4];
    for c in 0..3 {
        lo_clips[c] = 0.2 * plan.clips[c];
    }
    let rows = plan.h;
    if rows == 0 || plan.w == 0 {
        return Acc::default();
    }
    let samples = rows * plan.w;
    // Coarse rows without a dilated cell in any plane add nothing to the sums.
    let mut near = vec![false; rows.div_ceil(3)];
    par_bands_mut(&mut near, 1, 64, |first, band| {
        for (r, any) in band.iter_mut().enumerate() {
            let start = raw_to_cmap(plan.mwidth, 3 * (first + r), 0);
            *any = (3..6).any(|c| {
                let cells = &mask[c * plan.msize + start..];
                cells[..cells.len().min(plan.w.div_ceil(3))].iter().fold(0, |a, &v| a | v) != 0
            });
        }
    });
    let bands = if STRICT { reference_workers.min(samples) } else { REDUCTION_BANDS.min(rows) };
    // The one-reference-worker Fit sum has to stay in raster order,
    // but candidate selection and opposing means are independent. Bound
    // storage even for an image covered in clipped neighbourhoods.
    if STRICT && bands == 1 && lx_par::threads() > 1 && samples >= 262_144 {
        let mut total = Acc::default();
        let block = (1_048_576 / plan.w).max(1);
        for y0 in (0..rows).step_by(block) {
            let mut terms = vec![Vec::new(); (rows - y0).min(block)];
            par_bands_mut(&mut terms, 1, 1, |first, chunk| {
                for (dy, row_terms) in chunk.iter_mut().enumerate() {
                    let row = y0 + first + dy;
                    if !near[row / 3] {
                        continue;
                    }
                    for (col, &value) in input[row * plan.w..][..plan.w].iter().enumerate() {
                        let c = fcol(plan.ctx.filters, &plan.ctx.xtrans, row as i64, col as i64);
                        if value < plan.clips[c] && value > lo_clips[c]
                            && mask[(c + 3) * plan.msize + raw_to_cmap(plan.mwidth, row, col)] != 0
                        {
                            row_terms.push((c as u8, value, plan.refavg(input, &roi, row, col, &cube_root)));
                        }
                    }
                }
            });
            for (c, value, reference) in terms.into_iter().flatten() {
                let c = c as usize;
                total.sums[c] = (value + total.sums[c]) - reference;
                total.cnts[c] += 1.0;
            }
        }
        return total;
    }
    let per = rows.div_ceil(bands);
    let mut parts = vec![Acc::default(); bands];
    par_bands_mut(&mut parts, 1, 1, |b0, band| {
        for (b, acc) in band.iter_mut().enumerate() {
            let worker = b0 + b;
            let (first, end) = if STRICT {
                // opposed.c:318 collapses the row and column loops before
                // static scheduling, so a worker can start within a row.
                let chunk = samples / bands;
                let spill = samples % bands;
                let first = worker * chunk + worker.min(spill);
                (first, first + chunk + usize::from(worker < spill))
            } else {
                let first = worker * per;
                (first * plan.w, (first + per).min(rows) * plan.w)
            };
            let mut local = Acc::default();
            for row in first / plan.w..end.div_ceil(plan.w) {
                if !near[row / 3] {
                    continue;
                }
                let base = row * plan.w;
                for idx in first.max(base)..end.min(base + plan.w) {
                    let col = idx - base;
                    let color = fcol(plan.ctx.filters, &plan.ctx.xtrans, row as i64, col as i64);
                    let inval = input[idx];
                    let cmap = raw_to_cmap(plan.mwidth, row, col);
                    if inval < plan.clips[color]
                        && inval > lo_clips[color]
                        && mask[(color + 3) * plan.msize + cmap] != 0
                    {
                        let r = plan.refavg(input, &roi, row, col, &cube_root);
                        let sum = &mut local.sums[color];
                        *sum = if STRICT {
                            // Shipped libhighlights.dll 0x34266f8df and 0x34266f93b.
                            (inval + *sum) - r
                        } else {
                            *sum + (inval - r)
                        };
                        local.cnts[color] += 1.0;
                    }
                }
            }
            *acc = local;
        }
    });
    let mut total = Acc::default();
    for p in &parts {
        total.add(p);
    }
    total
}

/// `dt_iop_copy_image_roi` at matched scale.
fn copy_roi(input: &[f32], roi_in: &Roi, output: &mut [f32], roi_out: &Roi) {
    let wi = roi_in.width.max(0) as usize;
    let hi = roi_in.height.max(0) as usize;
    let wo = roi_out.width.max(0) as usize;
    let ho = roi_out.height.max(0) as usize;
    if wo == 0 || ho == 0 || output.len() < wo * ho {
        return;
    }
    par_bands_mut(output, wo, 4, |j0, band| {
        for (r, row) in band.chunks_mut(wo).enumerate() {
            let irow = j0 + r + roi_out.y as usize;
            for (col, o) in row.iter_mut().enumerate() {
                let icol = col + roi_out.x as usize;
                *o = if irow < hi && icol < wi { input[irow * wi + icol] } else { 0.0 };
            }
        }
    });
}

/// `_process_linear_opposed` (opposed.c:83-215) for a filterless linear RAW buffer, four
/// lanes per sample.
///
/// The source fills its own `roi_in` buffer and the dispatcher then resamples it to the
/// output ROI with `dt_iop_clip_and_zoom_roi`; at matching scale that resample is a copy,
/// which is the only case served here. A differing scale is a capture gap, not a port:
/// [`Error::NotPorted`].
///
/// The parameter list mirrors the C function's one for one, so the source correspondence stays
/// legible at the call site.
#[allow(clippy::too_many_arguments)]
pub fn process_linear_opposed(
    ctx: &Ctx,
    cache: &mut OpposedCache,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    quality: bool,
    clipval: f32,
) -> Result<(), Error> {
    linear_opposed::<false>(ctx, cache, roi_in, input, roi_out, output, quality, clipval, 1, cbrtf)
}

/// Reproduce the shipped linear RAW reduction with a fixed reference team.
#[allow(clippy::too_many_arguments)]
pub fn process_linear_opposed_reference(
    ctx: &Ctx,
    roi: &Roi,
    input: &[f32],
    output: &mut [f32],
    clipval: f32,
    reference_workers: usize,
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Result<(), Error> {
    linear_opposed::<true>(
        ctx, &mut OpposedCache::cold(), roi, input, roi, output, ctx.high_quality,
        clipval, reference_workers, cube_root,
    )
}

#[allow(clippy::too_many_arguments)]
fn linear_opposed<const SHIPPED: bool>(
    ctx: &Ctx,
    cache: &mut OpposedCache,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    quality: bool,
    clipval: f32,
    reference_workers: usize,
    cube_root: impl Fn(f32) -> f32 + Sync,
) -> Result<(), Error> {
    if roi_in.scale != roi_out.scale {
        return Err(Error::NotPorted("linear opposed internal downscaler"));
    }
    if roi_in.x != 0 || roi_in.y != 0 {
        return Err(Error::RoiOriginNotZero);
    }
    let w = roi_in.width.max(0) as usize;
    let h = roi_in.height.max(0) as usize;
    if input.len() < w * h * 4 {
        return Err(Error::BufferTooSmall);
    }
    let icoeffs = ctx.icoeffs();
    let mut clips = [0.0f32; 4];
    for c in 0..3 {
        clips[c] = clipval * icoeffs[c];
    }
    let mwidth = w / 3;
    let mheight = h / 3;
    let msize = round_size(mwidth, 8) * round_size(mheight, 8);
    let hash = opposed_hash(ctx.piece_hash, clipval, ctx.late_correction);

    let wo = roi_out.width.max(0) as usize;
    let ho = roi_out.height.max(0) as usize;
    if output.len() < wo * ho * 4 {
        return Err(Error::BufferTooSmall);
    }

    let mut chrominance = [0.0f32; 4];
    if cache.hash == hash {
        chrominance = cache.chroma;
        if !cache.clipped {
            par_bands_mut(output, wo * 4, 4, |g0, band| {
                for (r, row) in band.chunks_mut(wo * 4).enumerate() {
                    let irow = g0 + r + roi_out.y as usize;
                    for col in 0..wo {
                        let icol = col + roi_out.x as usize;
                        for c in 0..4 {
                            row[col * 4 + c] = if irow < h && icol < w {
                                input[(irow * w + icol) * 4 + c]
                            } else {
                                0.0
                            };
                        }
                    }
                }
            });
            return Ok(());
        }
    } else if quality {
        let mut mask = vec![0u8; 6 * msize];
        // (opposed.c:126-141) the source tests `input[idx]` - lane 0 - for all three
        // channels and compares it against each channel's threshold. That is reproduced
        // verbatim rather than corrected.
        let mut anyclipped = false;
        for row in 0..h.saturating_sub(1) {
            for col in 0..w.saturating_sub(1) {
                let idx = (row * w + col) * 4;
                let mdx = raw_to_cmap(mwidth, row, col);
                for c in 0..3 {
                    if input[idx] >= clips[c] && mask[c * msize + mdx] == 0 {
                        mask[c * msize + mdx] |= 1;
                        anyclipped = true;
                    }
                }
            }
        }
        if anyclipped {
            // (opposed.c:151-162) rows and columns 3 .. size-3, with no `safe` fallback.
            for row in 3..mheight.saturating_sub(3) {
                for col in 3..mwidth.saturating_sub(3) {
                    for c in 0..3 {
                        let mx = row * mwidth + col;
                        mask[(c + 3) * msize + mx] = mask_dilated(&mask[c * msize..], mwidth, row, col);
                    }
                }
            }
            // opposed.c:165-179 applies static scheduling to rows.
            let rows = h.saturating_sub(6);
            let workers = reference_workers.clamp(1, rows.max(1));
            let mut partials = vec![Acc::default(); workers];
            par_bands_mut(&mut partials, 1, 1, |first, band| {
                for (worker, acc) in (first..).zip(band) {
                    let extra = rows % workers;
                    let start = 3 + worker * (rows / workers) + worker.min(extra);
                    let end = start + rows / workers + usize::from(worker < extra);
                    for row in start..end {
                        for col in 3..w.saturating_sub(3) {
                            let idx = (row * w + col) * 4;
                            let cmap = raw_to_cmap(mwidth, row, col);
                            for c in 0..3 {
                                let inval = input[idx + c];
                                if inval > 0.2 * clips[c] && inval < clips[c] && mask[(c + 3) * msize + cmap] != 0 {
                                    let reference = linear_refavg(&input[idx..], c, &cube_root);
                                    let sum = &mut acc.sums[c];
                                    *sum = if SHIPPED {
                                        // libhighlights.dll 0x342662e80 and 0x342662ec5.
                                        (inval + *sum) - reference
                                    } else {
                                        *sum + (inval - reference)
                                    };
                                    acc.cnts[c] += 1.0;
                                }
                            }
                        }
                    }
                }
            });
            let mut total = Acc::default();
            for part in &partials {
                total.add(part);
            }
            for c in 0..3 {
                chrominance[c] = if total.cnts[c] > 30.0 { total.sums[c] / total.cnts[c] } else { 0.0 };
            }
        }
        if ctx.full_pipe {
            cache.chroma = chrominance;
            cache.hash = hash;
            cache.clipped = anyclipped;
        }
    }

    // (opposed.c:201-214) the final pass writes the whole `roi_in`; the caller resamples,
    // which at matched scale is the same rectangle.
    par_bands_mut(output, wo * 4, 4, |g0, band| {
        for (r, row) in band.chunks_mut(wo * 4).enumerate() {
            let irow = g0 + r + roi_out.y as usize;
            for col in 0..wo {
                let icol = col + roi_out.x as usize;
                let odx = col * 4;
                if irow >= h || icol >= w {
                    for c in 0..4 {
                        row[odx + c] = 0.0;
                    }
                    continue;
                }
                let idx = (irow * w + icol) * 4;
                for c in 0..3 {
                    let inval = input[idx + c].max(0.0);
                    row[odx + c] = if inval >= clips[c] {
                        inval.max(linear_refavg(&input[idx..], c, &cube_root) + chrominance[c])
                    } else {
                        inval
                    };
                }
                // `for_three_channels` leaves lane 3 untouched in the source, and the buffer
                // it writes is fresh `dt_alloc_align_float` memory. The port copies the input
                // lane so the result is defined; no fixture observes lane 3 of this path.
                row[odx + 3] = input[idx + 3];
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ctx;

    const RGGB: u32 = 0x94949494;

    fn roi(w: i64, h: i64) -> Roi {
        Roi { x: 0, y: 0, width: w, height: h, scale: 1.0 }
    }

    fn flat(w: usize, h: usize, v: f32) -> Vec<f32> {
        vec![v; w * h]
    }

    fn colour(j: usize, i: usize) -> usize {
        crate::fcol(RGGB, &[[0u8; 6]; 6], j as i64, i as i64)
    }

    #[test]
    fn refavg_is_the_opposing_mean_of_cube_roots() {
        // A 3x3 ROI around (1,1). `0x94949494` puts R at (0,0), G at (0,1), G at (1,0) and B
        // at (1,1). The exclusive upper bounds are min(h-1, row+2) = 2 and
        // min(w-1, col+2) = 2, so only those four sites contribute.
        let mut px = flat(3, 3, 0.0);
        px[0] = 0.125; // R
        px[1] = 0.5; // G
        px[3] = 0.5; // G
        px[4] = 1.0; // B
        let ctx = Ctx::mosaic(RGGB);
        let corr = [1.0f32; 4];
        assert_eq!(colour(1, 1), 2, "the centre of this window is blue");
        // mean[R] = 0.125, mean[G] = 0.5, mean[B] = 1.0; refavg[B] averages the other two.
        let want = fcube(0.5 * (cbrtf(0.125) + cbrtf(0.5)));
        assert_eq!(
            calc_refavg(&px, &roi(3, 3), RGGB, &ctx.xtrans, 1, 1, &corr).to_bits(),
            want.to_bits()
        );
    }

    #[test]
    fn refavg_never_samples_the_last_row_or_column_as_a_neighbour() {
        // (2,2) of a 3x3: dymax = min(2, 4) = 2 and dxmax = min(2, 4) = 2, so the window is
        // rows 1..2 and columns 1..2 - only (1,1), a B site. The bright sample at (2,2) is
        // the centre itself and must not feed its own reference.
        let mut px = flat(3, 3, 0.25);
        px[8] = 100.0;
        let ctx = Ctx::mosaic(RGGB);
        let corr = [1.0f32; 4];
        assert_eq!(colour(2, 2), 0, "(2,2) is a red site on this word");
        // mean[R] = mean[G] = 0 and mean[B] = 0.25, so the red reference averages an empty
        // green mean with cbrt(0.25). If (2,2) leaked into its own window the value would be
        // three orders of magnitude larger.
        let want = fcube(0.5 * (0.0 + cbrtf(0.25)));
        assert_eq!(
            calc_refavg(&px, &roi(3, 3), RGGB, &ctx.xtrans, 2, 2, &corr).to_bits(),
            want.to_bits()
        );
        // A 3x3 window at (1,1) sees only rows 0..1 and columns 0..1 - four sites, not nine.
        let mut px2 = flat(3, 3, 0.0);
        for k in [0usize, 1, 3, 4] {
            px2[k] = 1.0;
        }
        // (0,0)=R, (0,1)=G, (1,0)=G, (1,1)=B, each mean 1.0 -> refavg for any colour is 1.
        assert_eq!(calc_refavg(&px2, &roi(3, 3), RGGB, &ctx.xtrans, 1, 1, &corr), 1.0);
        // Row 2 and column 2 would raise the green mean to 2/5 if they were included.
        let mut px3 = flat(3, 3, 0.0);
        for k in [0usize, 1, 3, 4] {
            px3[k] = 1.0;
        }
        px3[5] = 1.0; // (1,2), excluded
        px3[7] = 1.0; // (2,1), excluded
        assert_eq!(calc_refavg(&px3, &roi(3, 3), RGGB, &ctx.xtrans, 1, 1, &corr), 1.0);
    }

    #[test]
    fn no_clipped_site_copies_the_input_and_caches_an_unclipped_hit() {
        let ctx = Ctx { piece_hash: 7, ..Ctx::mosaic(RGGB) };
        let mut cache = OpposedCache::cold();
        let px = flat(30, 24, 0.1);
        let mut out = vec![99.0f32; 30 * 24];
        let extra =
            process_opposed(&ctx, &mut cache, &roi(30, 24), &px, &roi(30, 24), &mut out, false, true, 0.987)
                .unwrap();
        assert!(extra.is_none());
        assert_eq!(out, px);
        assert_eq!(cache.hash, opposed_hash(7, 0.987, false));
        assert!(!cache.clipped);
        assert_eq!(cache.chroma, [0.0; 4]);

        // The second call takes the early-copy path and still agrees.
        let mut out2 = vec![0.0f32; 30 * 24];
        process_opposed(&ctx, &mut cache, &roi(30, 24), &px, &roi(30, 24), &mut out2, false, true, 0.987)
            .unwrap();
        assert_eq!(out2, px);
    }

    #[test]
    fn a_clipped_site_is_lifted_to_the_reference_plus_chrominance() {
        // 6x6 gives fewer than 100 qualifying neighbours, so the chrominance stays zero and
        // the result is max(sample, reference).
        let (w, h) = (6usize, 6usize);
        let mut px = flat(w, h, 0.25);
        for j in 0..h {
            for i in 0..w {
                if colour(j, i) == 1 {
                    px[j * w + i] = 1.5;
                }
            }
        }
        let ctx = Ctx { piece_hash: 3, ..Ctx::mosaic(RGGB) };
        let mut cache = OpposedCache::cold();
        let mut out = vec![0.0f32; w * h];
        process_opposed(&ctx, &mut cache, &roi(6, 6), &px, &roi(6, 6), &mut out, false, true, 0.987).unwrap();
        assert!(cache.clipped, "the greens are above the threshold");
        for j in 0..h {
            for i in 0..w {
                let k = j * w + i;
                if colour(j, i) == 1 {
                    let want = px[k].max(calc_refavg(&px, &roi(6, 6), RGGB, &ctx.xtrans, j, i, &[1.0; 4]));
                    assert_eq!(out[k].to_bits(), want.to_bits(), "lane {j},{i}");
                } else {
                    assert_eq!(out[k], px[k]);
                }
            }
        }
    }

    #[test]
    fn chrominance_gate_is_strictly_greater_than_a_hundred() {
        // Clip a centred square of every colour and leave the rest at 0.5, so the
        // qualifying samples are the unclipped neighbours of the clipped cells. The count
        // grows with the area, which lets the gate be crossed by size alone: a 24x24 and a
        // 36x36 both stay under 100, and 48x48 crosses it.
        fn run(w: usize, h: usize, half: usize) -> (usize, [f32; 4]) {
            let mut px = vec![0.5f32; w * h];
            let (cy, cx) = (h / 2, w / 2);
            for j in cy - half..cy + half {
                for i in cx - half..cx + half {
                    px[j * w + i] = 2.0;
                }
            }
            let ctx = Ctx::mosaic(RGGB);
            let r = Roi { x: 0, y: 0, width: w as i64, height: h as i64, scale: 1.0 };
            let plan = Plan::new(&ctx, &r, 0.987).unwrap();
            let mut m = vec![0u8; 6 * plan.msize];
            assert!(build_clipped_mask::<false>(&plan, &px, &mut m));
            dilate_mask(&plan, &mut m);
            let acc = reduce_chrominance::<false>(&plan, &px, &m, 1, cbrtf);
            let mut cache = OpposedCache::cold();
            let mut out = vec![0.0f32; w * h];
            process_opposed(&ctx, &mut cache, &r, &px, &r, &mut out, false, true, 0.987).unwrap();
            (acc.cnts[0] as usize, cache.chroma)
        }

        let (small, chroma_small) = run(24, 24, 3);
        assert!(small <= 100, "24x24 gives {small} qualifying lanes");
        assert_eq!(chroma_small, [0.0; 4], "a count of {small} leaves the chrominance at 0");
        let (mid, chroma_mid) = run(36, 36, 3);
        assert!(mid <= 100, "36x36 gives {mid} qualifying lanes");
        assert_eq!(chroma_mid, [0.0; 4]);
        let (big, chroma_big) = run(48, 48, 3);
        assert!(big > 100, "48x48 gives {big} qualifying lanes");
        assert!(chroma_big.iter().any(|v| *v != 0.0), "a count of {big} must produce a chrominance");
        // The gate is `> 100.0`, so a count of exactly 100 is the last one that yields zero.
        assert!(big > small);
    }

    #[test]
    fn the_reduction_is_one_fixed_partition_and_repeats_exactly() {
        // The chrominance must come from one geometry-derived partition, not from the
        // thread count. `REDUCTION_BANDS` bands of `per` rows, folded in ascending order,
        // is reproducible to the bit for any thread count.
        let (w, h) = (60usize, 60usize);
        let mut px = vec![0.5f32; w * h];
        for j in 27..33 {
            for i in 27..33 {
                px[j * w + i] = 2.0;
            }
        }
        let ctx = Ctx::mosaic(RGGB);
        let r = roi(60, 60);
        let plan = Plan::new(&ctx, &r, 0.987).unwrap();
        let mut m = vec![0u8; 6 * plan.msize];
        build_clipped_mask::<false>(&plan, &px, &mut m);
        dilate_mask(&plan, &mut m);
        let a = reduce_chrominance::<false>(&plan, &px, &m, 1, cbrtf);
        let b = reduce_chrominance::<false>(&plan, &px, &m, 1, cbrtf);
        assert_eq!(a.sums, b.sums);
        assert_eq!(a.cnts, b.cnts);
        assert!(a.cnts[0] > 100.0, "60x60 with a clipped square qualifies");
        let rows = 60usize;
        let per = 60usize.div_ceil(REDUCTION_BANDS);
        assert_eq!(per, 2, "60 rows in 32 bands is 2 rows per band");
        assert!(per * REDUCTION_BANDS >= rows);
    }

    #[test]
    fn linear_refavg_uses_the_one_pixel_opposing_channels() {
        let inp = [0.125f32, 0.5, 1.0, 0.0];
        let want_g = fcube(0.5 * (cbrtf(0.125) + cbrtf(1.0)));
        assert_eq!(calc_linear_refavg(&inp, 1).to_bits(), want_g.to_bits());
        let want_r = fcube(0.5 * (cbrtf(0.5) + cbrtf(1.0)));
        assert_eq!(calc_linear_refavg(&inp, 0).to_bits(), want_r.to_bits());
    }

    #[test]
    fn opposed_hash_folds_clip_and_the_late_flag() {
        assert_ne!(opposed_hash(0, 1.0, false), opposed_hash(0, 1.0, true));
        assert_ne!(opposed_hash(0, 1.0, false), opposed_hash(0, 0.5, false));
        assert_eq!(dt_hash(0, &[]), 0);
        assert_eq!(dt_hash(1, &[0]), 33);
        // Bernstein v2 is `hash = hash * 33 ^ byte`, so a two-byte fold is not the
        // three-term expansion the naive reading suggests.
        assert_eq!(dt_hash(0, &[1, 2]), 35);
        assert_eq!(dt_hash(0, &[1, 2]), (1u64.wrapping_mul(33)) ^ 2);
    }

    #[test]
    fn dilated_mask_reaches_three_cells_and_no_further() {
        // The source's explicit offset list. Writing `d = (r0 - r, c0 - c)` for a single
        // set cell at (r0, c0), a query returns 1 exactly when `d` is one of: the origin,
        // the 3x3 ring, `|dr| = 3` with `|dc| <= 2`, `|dr| = 2` with `|dc| <= 3`, or
        // `|dr| <= 1` with `|dc|` in {2, 3}. Only cells whose three-cell window stays inside
        // the plane are queried, which is the `safe` rectangle `dilate_mask` restricts to.
        let mw = 20usize;
        let (r0, c0) = (10usize, 10usize);
        let mut plane = vec![0u8; mw * mw];
        plane[r0 * mw + c0] = 1;
        let hit = |dr: isize, dc: isize| -> u8 {
            mask_dilated(&plane, mw, (r0 as isize - dr) as usize, (c0 as isize - dc) as usize)
        };
        assert_eq!(hit(0, 0), 1, "the cell itself");
        assert_eq!(hit(1, 1), 1, "the 3x3 ring");
        assert_eq!(hit(-1, 1), 1);
        assert_eq!(hit(3, 2), 1, "|dr| = 3 with |dc| = 2");
        assert_eq!(hit(-3, -2), 1);
        assert_eq!(hit(3, 3), 0, "|dr| = 3 does not reach |dc| = 3");
        assert_eq!(hit(2, 3), 1, "|dr| = 2 reaches |dc| = 3");
        assert_eq!(hit(2, 4), 0, "|dr| = 2 does not reach |dc| = 4");
        assert_eq!(hit(0, 3), 1, "|dr| = 0 reaches |dc| = 3");
        assert_eq!(hit(0, 2), 1);
        assert_eq!(hit(1, 3), 1);
        assert_eq!(hit(4, 0), 0, "four cells is out of reach");
        assert_eq!(hit(-4, 0), 0);
        assert_eq!(hit(5, 5), 0);
    }

    #[test]
    fn a_shifted_input_origin_is_refused_rather_than_misindexed() {
        let ctx = Ctx::mosaic(RGGB);
        let mut cache = OpposedCache::cold();
        let px = flat(30, 24, 0.1);
        let mut out = vec![0.0f32; 30 * 24];
        let r = Roi { x: 3, y: 0, width: 30, height: 24, scale: 1.0 };
        let e = process_opposed(&ctx, &mut cache, &r, &px, &r, &mut out, false, true, 0.987).unwrap_err();
        assert_eq!(e, Error::RoiOriginNotZero);
    }

    #[test]
    fn keep_materialises_the_whole_input_window() {
        let (w, h) = (24usize, 24usize);
        let mut px = flat(w, h, 0.3);
        for j in 0..h {
            for i in 0..w {
                if colour(j, i) == 1 {
                    px[j * w + i] = 1.4;
                }
            }
        }
        let ctx = Ctx { piece_hash: 5, ..Ctx::mosaic(RGGB) };
        let mut cache = OpposedCache::cold();
        let mut out = vec![0.0f32; w * h];
        let kept = process_opposed(&ctx, &mut cache, &roi(24, 24), &px, &roi(24, 24), &mut out, true, true, 0.987)
            .unwrap()
            .expect("keep returns the buffer");
        assert_eq!(kept.len(), w * h);
        assert_eq!(kept, out, "the output ROI is the same rectangle here");
    }
}
