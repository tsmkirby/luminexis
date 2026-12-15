//! `iop/demosaicing/rcd.c`: Ratio Corrected Demosaicing, CPU path.
//!
//! Line references are `rcd.c:N` relative to `spikes/s4_dt_build/src/src`. The port keeps
//! the tile geometry, the buffer aliasing and the operation order of the source, because
//! all three are visible in the output:
//!
//! - `DT_RCD_TILESIZE = 112`, `RCD_BORDER = 10`, `RCD_MARGIN = 9`, stride `RCD_TILEVALID
//!   = 92` (rcd.c:68-75);
//! - the full-tile scratch is `cfa`, `VH_Dir` and three `rgb` planes at `112 * 112`, and
//!   `PQ_Dir`, `P_CDiff_Hpf` and `Q_CDiff_Hpf` at half that (rcd.c:138-146);
//! - `lpf` aliases `PQ_Dir` (rcd.c:148), so step 4.1 overwrites the low pass that step 3
//!   read;
//! - the half-density buffers are addressed by the source's `indx / 2`, an integer
//!   division that truncates and so does not lay out as a half-stride plane.
//!
//! # Determinism
//!
//! A tile reads the global input and writes only its own interior. Two neighbouring tiles
//! meet exactly: tile `tv` stops at `row_end - BORDER` and tile `tv + 1` resumes at
//! `colStart + BORDER` of its own frame, which is the same two rows further on, so the
//! vertical bands write disjoint rows. `rowStart` and `colStart` are multiples of 92, an
//! even number, so the Bayer parity inside a tile agrees with the global coordinate and no
//! band boundary can re-phase the pattern. `LX_THREADS=1` and the default pool are bit
//! identical.
//!
//! # Reads the source leaves undefined
//!
//! `PQ_Dir`, `P_CDiff_Hpf` and `Q_CDiff_Hpf` are allocated with `dt_alloc_align_float`
//! (rcd.c:139-145) and never cleared, while step 4.1 reads one row above and below the rows
//! step 4.0 wrote. On a partial tile those values belong to the previous tile processed by
//! the same OpenMP thread, so the source's answer there is neither defined nor
//! reproducible. `VH_Dir` is explicitly `calloc`'d and re-cleared per partial tile
//! (rcd.c:137, 167), which is the source acknowledging the same shape of problem for that
//! buffer.
//!
//! The port clears all three half-density buffers for a partial tile, so its answer is a
//! function of the input alone. `docs/tasks/P4-30-result.md` §4 records the measurement that
//! this costs nothing on the captures: a build of the same source *without* the clears agrees
//! with the port bit for bit on all 35 fixtures.

use crate::fc;
use crate::ppg::demosaic_ppg;

/// `DT_RCD_TILESIZE` (common/darktable.h:265).
pub const TILESIZE: usize = 112;
/// `RCD_BORDER` (rcd.c:68): the tile overlap RCD's estimates need.
pub const BORDER: usize = 10;
/// `RCD_MARGIN` (rcd.c:69): the smaller outer border the outermost tiles may write.
pub const MARGIN: usize = 9;
/// `RCD_TILEVALID` (rcd.c:70).
pub const TILEVALID: usize = TILESIZE - 2 * BORDER;

const W1: usize = TILESIZE;
const W2: usize = 2 * TILESIZE;
const W3: usize = 3 * TILESIZE;
const W4: usize = 4 * TILESIZE;
/// `eps` (rcd.c:77).
const EPS: f32 = 1e-5;
/// `epssq` (rcd.c:78).
const EPSSQ: f32 = 1e-10;
/// `DT_RCD_TILESIZE - 8`: the `bufferV` row length (rcd.c:183).
const VBUF: usize = TILESIZE - 8;

/// `_safe_in` (rcd.c:81): `fmaxf(0.0f, a) * scale`, clamp before multiply.
#[inline]
fn safe_in(a: f32, scale: f32) -> f32 {
    a.max(0.0) * scale
}

/// `sqrf` (common/math.h:135): one rounding.
#[inline]
fn sqrf(a: f32) -> f32 {
    a * a
}

/// `CLIP` (common/math.h:73): `x >= 0 ? (x <= 1 ? x : 1) : 0`.
#[inline]
fn clip01(x: f32) -> f32 {
    if x >= 0.0 {
        if x <= 1.0 {
            x
        } else {
            1.0
        }
    } else {
        0.0
    }
}

/// `interpolatef` (common/math.h:141): `a * (b - c) + c`.
#[inline]
fn interpolatef(a: f32, b: f32, c: f32) -> f32 {
    a * (b - c) + c
}

/// A division as the shipped build computes it.
///
/// `rcd.c` is compiled with `-O3 -ffast-math` plus a local `#pragma GCC optimize
/// ("fp-contract=fast", "finite-math-only", "no-math-errno")` (rcd.c:63-66), and
/// `-ffast-math` implies `-freciprocal-math`. GCC is then free to compute `a / b` as
/// `a * (1 / b)`. The shipped `libdemosaic.dll` does exactly that in places:
/// `rcd_demosaic._omp_fn.0` contains four `rcpps` (packed reciprocal approximations)
/// alongside scalar `divss`, which is the split between the vectorised interior and its
/// scalar tail.
///
/// The `recip` feature selects the reciprocal form, so the two can be measured instead of
/// guessed; `docs/tasks/P4-30-result.md` records what each one scores against the captures.
#[inline]
pub(crate) fn div(a: f32, b: f32) -> f32 {
    #[cfg(feature = "recip")]
    {
        a * (1.0f32 / b)
    }
    #[cfg(not(feature = "recip"))]
    {
        a / b
    }
}

/// The per-tile working set: 6.5 tile planes (rcd.c:138-146), 326,144 bytes.
#[derive(Clone)]
struct Scratch {
    vh: Vec<f32>,
    /// `PQ_Dir`, which the source also aliases as `lpf` (rcd.c:148).
    pq: Vec<f32>,
    p_cd: Vec<f32>,
    q_cd: Vec<f32>,
    cfa: Vec<f32>,
    r0: Vec<f32>,
    r1: Vec<f32>,
    r2: Vec<f32>,
}

impl Scratch {
    fn new() -> Self {
        Self {
            vh: vec![0.0; TILESIZE * TILESIZE],
            pq: vec![0.0; TILESIZE * TILESIZE / 2],
            p_cd: vec![0.0; TILESIZE * TILESIZE / 2],
            q_cd: vec![0.0; TILESIZE * TILESIZE / 2],
            cfa: vec![0.0; TILESIZE * TILESIZE],
            r0: vec![0.0; TILESIZE * TILESIZE],
            r1: vec![0.0; TILESIZE * TILESIZE],
            r2: vec![0.0; TILESIZE * TILESIZE],
        }
    }

    /// `rgb[c]`, as the source's `float (*rgb)[...]` indexes it.
    #[inline]
    fn plane(&self, c: usize) -> &[f32] {
        match c {
            0 => &self.r0,
            1 => &self.r1,
            _ => &self.r2,
        }
    }

    #[inline]
    fn plane_mut(&mut self, c: usize) -> &mut [f32] {
        match c {
            0 => &mut self.r0,
            1 => &mut self.r1,
            _ => &mut self.r2,
        }
    }
}

/// `demosaic_box3` (rcd.c:86-117): the 3x3 per-colour average shown as the detail mask.
///
/// Not on RCD's processing path: it replaces the module output only while the pipe displays
/// the mask (`DM:839-840`), which no captured fixture does.
pub fn demosaic_box3(out: &mut [f32], input: &[f32], width: usize, height: usize, filters: u32) {
    for row in 0..height {
        for col in 0..width {
            let mut sum = [0.0f32; 4];
            let mut cnt = [0.0f32; 4];
            for y in row as i64 - 1..=row as i64 + 1 {
                if y < 0 || y as usize >= height {
                    continue;
                }
                for x in col as i64 - 1..=col as i64 + 1 {
                    if x < 0 || x as usize >= width {
                        continue;
                    }
                    let color = fc(filters, y, x);
                    sum[color] += input[y as usize * width + x as usize].max(0.0);
                    cnt[color] += 1.0;
                }
            }
            for c in 0..4 {
                out[(row * width + col) * 4 + c] = sum[c] / cnt[c].max(1.0);
            }
        }
    }
}

/// The tile grid `rcd_demosaic` uses (rcd.c:132-133).
pub fn tile_grid(width: usize, height: usize) -> (usize, usize) {
    let nv = 1 + (height - 2 * BORDER - 1) / TILEVALID;
    let nh = 1 + (width - 2 * BORDER - 1) / TILEVALID;
    (nv, nh)
}

/// `rcd_demosaic` (rcd.c:119-392), tiled from the origin of the buffer it is handed.
///
/// This is the module's own behaviour for a render whose input *is* the frame, which is what
/// every full-resolution export is. `out` is four lanes per sample; `demosaic_ppg` writes all
/// of it first (rcd.c:126), so the caller need not clear it. `scaler` is
/// `dt_iop_get_processed_maximum(piece)`, at least 1.
pub fn rcd_demosaic(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    scaler: f32,
) {
    rcd_demosaic_at(out, input, width, height, filters, scaler, 0, 0);
}

/// `rcd_demosaic` as if this buffer began at `(origin_x, origin_y)` in a larger image.
///
/// `rcd_demosaic` tiles from the origin of the buffer it is handed (rcd.c:154):
///
/// ```text
/// rowStart = tile_vertical * RCD_TILEVALID          RCD_TILEVALID = 92
/// ```
///
/// so a run over a *window* of a larger image places the grid - both outer edges, where tile 0
/// takes `RCD_MARGIN = 9` instead of `RCD_BORDER = 10`, and every interior seam - at the window's
/// corner rather than where the full-image run put them. This function asks the opposite
/// question: where would the run have put them if the buffer had started at `(origin_x,
/// origin_y)`? It answers by running over the input extended up to the next grid origin, which
/// is exactly the phase the full-image run had.
///
/// That is what replaying a captured window needs. A capture is a 640x480 window cut from a
/// render of the whole frame, and the harness that drives the extracted buffer has only the
/// window - so without this its grid is out of phase by `origin % 92` on each axis. The effect
/// is large and is not arithmetic: on the nine windowed captures the unmodified sources built
/// with `build.ninja`'s flags leave 51,039 reconstructed lanes differing from the capture at the
/// window's phase and **0** at the frame's (`cref/phaseshift_all.py`), while the sampled lanes
/// are exact either way. `docs/tasks/P4-30-result.md` §3's 19.96 % residual is that number,
/// misattributed to compiler lowering.
///
/// The extension repeats the outermost row and column. No compared pixel depends on it: a tile
/// writes from `RCD_MARGIN` (or `RCD_BORDER` inside) and its estimates reach four rows and
/// columns further, and every capture keeps at least `RCD_BORDER` pixels of real neighbourhood
/// around its window. When both origins are already multiples of 92 this is exactly
/// `rcd_demosaic` at no extra cost; `examples/phase.rs` runs one window of one capture.
pub fn rcd_demosaic_at(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    scaler: f32,
    origin_x: i64,
    origin_y: i64,
) {
    let pad_y = origin_y.rem_euclid(TILEVALID as i64) as usize;
    let pad_x = origin_x.rem_euclid(TILEVALID as i64) as usize;
    if pad_y == 0 && pad_x == 0 || width < 2 * BORDER || height < 2 * BORDER {
        rcd_demosaic_tiled(out, input, width, height, filters, scaler);
        return;
    }
    let (pw, ph) = (width + pad_x, height + pad_y);
    let mut padded = vec![0.0f32; pw * ph];
    for r in 0..ph {
        let sr = (r as i64 - pad_y as i64).clamp(0, height as i64 - 1) as usize;
        for c in 0..pw {
            let sc = (c as i64 - pad_x as i64).clamp(0, width as i64 - 1) as usize;
            padded[r * pw + c] = input[sr * width + sc];
        }
    }
    let mut padded_out = vec![0.0f32; pw * ph * 4];
    rcd_demosaic_tiled(&mut padded_out, &padded, pw, ph, filters, scaler);
    for r in 0..height {
        let dst = &mut out[r * width * 4..(r + 1) * width * 4];
        let base = ((r + pad_y) * pw + pad_x) * 4;
        dst.copy_from_slice(&padded_out[base..base + width * 4]);
    }
}

/// The tile loop itself (rcd.c:126-392), for a buffer whose origin is a grid origin.
fn rcd_demosaic_tiled(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    scaler: f32,
) {
    demosaic_ppg(out, input, width, height, filters, 0.0, BORDER as i32);
    // rcd.c:127-128: below two borders the PPG result is the whole answer.
    if width < 2 * BORDER || height < 2 * BORDER {
        return;
    }
    let revscaler = 1.0f32 / scaler;
    let (num_vertical, num_horizontal) = tile_grid(width, height);

    // The row range each vertical band writes, from the same expressions the write loop uses
    // (rcd.c:369-372). They are contiguous and ascending - band `tv` ends exactly where band
    // `tv + 1` starts - so they partition the rows RCD writes, and a band only touches its
    // own. Rows before the first band and after the last keep the PPG result (rcd.c:126).
    let bands: Vec<(usize, usize)> = (0..num_vertical)
        .map(|tv| {
            let first = tv * TILEVALID + if tv == 0 { MARGIN } else { BORDER };
            let last =
                (tv * TILEVALID + TILESIZE).min(height) - if tv + 1 == num_vertical { MARGIN } else { BORDER };
            (first, last)
        })
        .collect();
    debug_assert!(bands.windows(2).all(|w| w[0].1 == w[1].0));

    // One contiguous slice per band, taken from the written row range.
    let lo = bands[0].0;
    let hi = bands[num_vertical - 1].1;
    let mut rest = &mut out[lo * width * 4..hi * width * 4];
    let mut slices: Vec<&mut [f32]> = Vec::with_capacity(num_vertical);
    for (first, last) in &bands {
        let (piece, tail) = rest.split_at_mut((last - first) * width * 4);
        slices.push(piece);
        rest = tail;
    }

    let workers = lx_par::threads().min(num_vertical).max(1);
    if workers == 1 {
        for (tv, band) in slices.iter_mut().enumerate() {
            run_band(band, bands[tv].0, tv, num_vertical, num_horizontal, input, width, height, filters, scaler, revscaler);
        }
        return;
    }
    let per = num_vertical.div_ceil(workers);
    let bands = &bands;
    std::thread::scope(|scope| {
        for (chunk_index, chunk) in slices.chunks_mut(per).enumerate() {
            let chunk_start = chunk_index * per;
            scope.spawn(move || {
                for (k, band) in chunk.iter_mut().enumerate() {
                    let tv = chunk_start + k;
                    run_band(
                        band,
                        bands[tv].0,
                        tv,
                        num_vertical,
                        num_horizontal,
                        input,
                        width,
                        height,
                        filters,
                        scaler,
                        revscaler,
                    );
                }
            });
        }
    });
}

/// One vertical band: every tile with `tile_vertical == tv`. `band` starts at global row
/// `band_first`.
#[allow(clippy::too_many_arguments)]
fn run_band(
    band: &mut [f32],
    band_first: usize,
    tv: usize,
    num_vertical: usize,
    num_horizontal: usize,
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    scaler: f32,
    revscaler: f32,
) {
    let mut s = Scratch::new();
    for th in 0..num_horizontal {
        run_tile(
            &mut s, band, band_first, input, width, height, filters, scaler, revscaler, tv, th, num_vertical,
            num_horizontal,
        );
    }
}

/// One tile of `rcd_demosaic`.
///
/// `band` starts at global row `band_start`, and its first element is that row's column 0.
#[allow(clippy::too_many_arguments)]
fn run_tile(
    s: &mut Scratch,
    band: &mut [f32],
    band_start: usize,
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    scaler: f32,
    revscaler: f32,
    tv: usize,
    th: usize,
    num_vertical: usize,
    num_horizontal: usize,
) {
    let row_start = tv * TILEVALID;
    let row_end = (row_start + TILESIZE).min(height);
    let col_start = th * TILEVALID;
    let col_end = (col_start + TILESIZE).min(width);
    let tile_rows = (row_end - row_start).min(TILESIZE);
    let tile_cols = (col_end - col_start).min(TILESIZE);

    if row_start + TILESIZE > height || col_start + TILESIZE > width {
        // rcd.c:164-171: a partial tile reads `VH_Dir` and `rgb` where the loops below would
        // not have written them, so the source clears both here, per tile.
        s.vh.fill(0.0);
        s.r0.fill(0.0);
        s.r1.fill(0.0);
        s.r2.fill(0.0);
        // `PQ_Dir`, `P_CDiff_Hpf` and `Q_CDiff_Hpf` are allocated with
        // `dt_alloc_align_float` and never cleared (rcd.c:139-145), while step 4.1 reads one
        // row above and below what step 4.0 wrote. On a partial tile those lanes hold the
        // previous tile's values, and which tile that was depends on the OpenMP scheduler -
        // so the source's own answer there is neither defined nor reproducible. The port
        // clears them, which keeps the result a function of the input and therefore
        // independent of the pool width. `docs/tasks/P4-30-result.md` measures what that
        // costs against the captures, and shows a rebuild of the C source with zeroed
        // scratch agreeing with this port.
        s.pq.fill(0.0);
        s.p_cd.fill(0.0);
        s.q_cd.fill(0.0);
    }

    // ---- Step 0: populate, normalised and floored at zero (rcd.c:172-180).
    for row in row_start..row_end {
        let c0 = fc(filters, row as i64, col_start as i64);
        let c1 = fc(filters, row as i64, col_start as i64 + 1);
        let mut indx = (row - row_start) * TILESIZE;
        let mut in_indx = row * width + col_start;
        for _col in col_start..col_end {
            let v = safe_in(input[in_indx], revscaler);
            s.cfa[indx] = v;
            // `cfa[indx] = rgb[c0][indx] = rgb[c1][indx] = _safe_in(in[in_indx], revscaler)`
            // (rcd.c:178): the two CFA colours of this row are seeded with the site's own
            // value, and the third plane keeps what the buffer held - which the source also
            // relies on. Every later read of a pixel the seeding does not cover is a lane
            // step 3 or step 4.2 wrote first, in that order.
            match c0 {
                0 => s.r0[indx] = v,
                1 => s.r1[indx] = v,
                _ => s.r2[indx] = v,
            }
            match c1 {
                0 => s.r0[indx] = v,
                1 => s.r1[indx] = v,
                _ => s.r2[indx] = v,
            }
            indx += 1;
            in_indx += 1;
        }
    }

    // ---- STEP 1: vertical and horizontal interpolation directions (rcd.c:182-219).
    let mut buffer_v = [[0.0f32; VBUF]; 3];

    // Step 1.1 (rcd.c:184-191): rows 3 and 4, `row < MIN(tileRows - 3, 5)`.
    let step11_end = tile_rows.saturating_sub(3).min(5);
    for row in 3..step11_end {
        let base = row * TILESIZE;
        for col in 4..tile_cols.saturating_sub(4) {
            let indx = base + col;
            buffer_v[row - 3][col - 4] = sqrf(
                (s.cfa[indx - W3] - s.cfa[indx - W1] - s.cfa[indx + W1] + s.cfa[indx + W3])
                    - 3.0 * (s.cfa[indx - W2] + s.cfa[indx + W2])
                    + 6.0 * s.cfa[indx],
            );
        }
    }

    // Step 1.2 (rcd.c:194-219): three rolling vertical rows, `V0`/`V1`/`V2`.
    let mut buffer_h = [0.0f32; TILESIZE];
    let (mut v0, mut v1, mut v2) = (0usize, 1usize, 2usize);
    for row in 4..tile_rows.saturating_sub(4) {
        for col in 3..tile_cols.saturating_sub(3) {
            let indx = row * TILESIZE + col;
            buffer_h[col - 3] = sqrf(
                (s.cfa[indx - 3] - s.cfa[indx - 1] - s.cfa[indx + 1] + s.cfa[indx + 3])
                    - 3.0 * (s.cfa[indx - 2] + s.cfa[indx + 2])
                    + 6.0 * s.cfa[indx],
            );
        }
        for col in 4..tile_cols.saturating_sub(4) {
            let indx = (row + 1) * TILESIZE + col;
            buffer_v[v2][col - 4] = sqrf(
                (s.cfa[indx - W3] - s.cfa[indx - W1] - s.cfa[indx + W1] + s.cfa[indx + W3])
                    - 3.0 * (s.cfa[indx - W2] + s.cfa[indx + W2])
                    + 6.0 * s.cfa[indx],
            );
        }
        for col in 4..tile_cols.saturating_sub(4) {
            let indx = row * TILESIZE + col;
            let v_stat = EPSSQ.max(buffer_v[v0][col - 4] + buffer_v[v1][col - 4] + buffer_v[v2][col - 4]);
            let h_stat = EPSSQ.max(buffer_h[col - 4] + buffer_h[col - 3] + buffer_h[col - 2]);
            s.vh[indx] = div(v_stat, v_stat + h_stat);
        }
        // `tmp = V0; V0 = V1; V1 = V2; V2 = tmp`.
        core::mem::swap(&mut v0, &mut v1);
        core::mem::swap(&mut v1, &mut v2);
    }

    // ---- STEP 2: the low pass on the colour-difference plane (rcd.c:221-231).
    for row in 2..tile_rows.saturating_sub(2) {
        let start = 2 + (fc(filters, row as i64, 0) & 1);
        let mut indx = row * TILESIZE + start;
        let mut lp = indx / 2;
        for _ in (start..tile_cols.saturating_sub(2)).step_by(2) {
            s.pq[lp] = s.cfa[indx]
                + 0.5 * (s.cfa[indx - W1] + s.cfa[indx + W1] + s.cfa[indx - 1] + s.cfa[indx + 1])
                + 0.25
                    * (s.cfa[indx - W1 - 1] + s.cfa[indx - W1 + 1] + s.cfa[indx + W1 - 1] + s.cfa[indx + W1 + 1]);
            indx += 2;
            lp += 1;
        }
    }

    // ---- STEP 3: green at red and blue sites (rcd.c:233-265).
    for row in 4..tile_rows.saturating_sub(4) {
        let start = 4 + (fc(filters, row as i64, 0) & 1);
        let mut indx = row * TILESIZE + start;
        let mut lpindx = indx / 2;
        for _ in (start..tile_cols.saturating_sub(4)).step_by(2) {
            let cfai = s.cfa[indx];
            let n_grad = EPS
                + (s.cfa[indx - W1] - s.cfa[indx + W1]).abs()
                + (cfai - s.cfa[indx - W2]).abs()
                + (s.cfa[indx - W1] - s.cfa[indx - W3]).abs()
                + (s.cfa[indx - W2] - s.cfa[indx - W4]).abs();
            let s_grad = EPS
                + (s.cfa[indx + W1] - s.cfa[indx - W1]).abs()
                + (cfai - s.cfa[indx + W2]).abs()
                + (s.cfa[indx + W1] - s.cfa[indx + W3]).abs()
                + (s.cfa[indx + W2] - s.cfa[indx + W4]).abs();
            let w_grad = EPS
                + (s.cfa[indx - 1] - s.cfa[indx + 1]).abs()
                + (cfai - s.cfa[indx - 2]).abs()
                + (s.cfa[indx - 1] - s.cfa[indx - 3]).abs()
                + (s.cfa[indx - 2] - s.cfa[indx - 4]).abs();
            let e_grad = EPS
                + (s.cfa[indx + 1] - s.cfa[indx - 1]).abs()
                + (cfai - s.cfa[indx + 2]).abs()
                + (s.cfa[indx + 1] - s.cfa[indx + 3]).abs()
                + (s.cfa[indx + 2] - s.cfa[indx + 4]).abs();

            let lpfi = s.pq[lpindx];
            let n_est = div(s.cfa[indx - W1] * (lpfi + lpfi), EPS + lpfi + s.pq[lpindx - W1]);
            let s_est = div(s.cfa[indx + W1] * (lpfi + lpfi), EPS + lpfi + s.pq[lpindx + W1]);
            let w_est = div(s.cfa[indx - 1] * (lpfi + lpfi), EPS + lpfi + s.pq[lpindx - 1]);
            let e_est = div(s.cfa[indx + 1] * (lpfi + lpfi), EPS + lpfi + s.pq[lpindx + 1]);

            let v_est = div(s_grad * n_est + n_grad * s_est, n_grad + s_grad);
            let h_est = div(w_grad * e_est + e_grad * w_est, e_grad + w_grad);

            let vh_central = s.vh[indx];
            let vh_nb = 0.25
                * (s.vh[indx - W1 - 1] + s.vh[indx - W1 + 1] + s.vh[indx + W1 - 1] + s.vh[indx + W1 + 1]);
            let vh_disc = if (0.5 - vh_central).abs() < (0.5 - vh_nb).abs() { vh_nb } else { vh_central };
            s.r1[indx] = interpolatef(clip01(vh_disc), h_est, v_est);
            indx += 2;
            lpindx += 1;
        }
    }

    // ---- Step 4.0: the squared P/Q diagonal high-pass (rcd.c:269-277).
    for row in 3..tile_rows.saturating_sub(3) {
        let base = row * TILESIZE;
        let mut indx = base + 3;
        let mut indx2 = indx / 2;
        for _ in (3..tile_cols.saturating_sub(3)).step_by(2) {
            s.p_cd[indx2] = sqrf(
                (s.cfa[indx - W3 - 3] - s.cfa[indx - W1 - 1] - s.cfa[indx + W1 + 1] + s.cfa[indx + W3 + 3])
                    - 3.0 * (s.cfa[indx - W2 - 2] + s.cfa[indx + W2 + 2])
                    + 6.0 * s.cfa[indx],
            );
            s.q_cd[indx2] = sqrf(
                (s.cfa[indx - W3 + 3] - s.cfa[indx - W1 + 1] - s.cfa[indx + W1 - 1] + s.cfa[indx + W3 - 3])
                    - 3.0 * (s.cfa[indx - W2 + 2] + s.cfa[indx + W2 - 2])
                    + 6.0 * s.cfa[indx],
            );
            indx += 2;
            indx2 += 1;
        }
    }

    // ---- Step 4.1: P/Q directional discrimination (rcd.c:279-287), written over `PQ_Dir`
    // and therefore over the low pass.
    for row in 4..tile_rows.saturating_sub(4) {
        let start = 4 + (fc(filters, row as i64, 0) & 1);
        // `indx` only seeds the three half-density cursors here; the body addresses the
        // buffers through those cursors, exactly as rcd.c:281 does.
        let indx = row * TILESIZE + start;
        let mut indx2 = indx / 2;
        let mut indx3 = (indx - W1 - 1) / 2;
        let mut indx4 = (indx + W1 - 1) / 2;
        for _ in (start..tile_cols.saturating_sub(4)).step_by(2) {
            let p_stat = EPSSQ.max(s.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]);
            let q_stat = EPSSQ.max(s.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]);
            s.pq[indx2] = div(p_stat, p_stat + q_stat);
            indx2 += 1;
            indx3 += 1;
            indx4 += 1;
        }
    }

    // ---- Step 4.2: red at blue sites and blue at red sites (rcd.c:289-319).
    for row in 4..tile_rows.saturating_sub(4) {
        let start = 4 + (fc(filters, row as i64, 0) & 1);
        // `c = 2 - FC(row, col, filters)`: the opposite colour of this site. The step only
        // visits red (0) and blue (2) sites, and every site in the row shares one colour, so
        // one read serves the whole row.
        let c = 2 - fc(filters, row as i64, start as i64);
        let mut indx = row * TILESIZE + start;
        let mut pqindx = indx / 2;
        let mut pqindx2 = (indx - W1 - 1) / 2;
        let mut pqindx3 = (indx + W1 - 1) / 2;
        for _ in (start..tile_cols.saturating_sub(4)).step_by(2) {
            let pq_central = s.pq[pqindx];
            let pq_nb = 0.25 * (s.pq[pqindx2] + s.pq[pqindx2 + 1] + s.pq[pqindx3] + s.pq[pqindx3 + 1]);
            let pq_disc = if (0.5 - pq_central).abs() < (0.5 - pq_nb).abs() { pq_nb } else { pq_central };

            // The eight diagonal neighbours of the opposite colour, plus their colour
            // differences to green, read before this site is written.
            let (d_nw, d_ne, d_sw, d_se) = (indx - W1 - 1, indx - W1 + 1, indx + W1 - 1, indx + W1 + 1);
            let (nw_c, ne_c, sw_c, se_c) = (
                s.plane(c)[d_nw],
                s.plane(c)[d_ne],
                s.plane(c)[d_sw],
                s.plane(c)[d_se],
            );
            let (far_nw, far_ne, far_sw, far_se) = (
                s.plane(c)[indx - W3 - 3],
                s.plane(c)[indx - W3 + 3],
                s.plane(c)[indx + W3 - 3],
                s.plane(c)[indx + W3 + 3],
            );
            let g = s.r1[indx];
            let (g_n2, g_n2e, g_s2, g_s2e) = (
                s.r1[indx - W2 - 2],
                s.r1[indx - W2 + 2],
                s.r1[indx + W2 - 2],
                s.r1[indx + W2 + 2],
            );
            let (g_nw, g_ne, g_sw, g_se) = (s.r1[d_nw], s.r1[d_ne], s.r1[d_sw], s.r1[d_se]);

            let nw_grad = EPS + (nw_c - se_c).abs() + (nw_c - far_nw).abs() + (g - g_n2).abs();
            let ne_grad = EPS + (ne_c - sw_c).abs() + (ne_c - far_ne).abs() + (g - g_n2e).abs();
            let sw_grad = EPS + (ne_c - sw_c).abs() + (sw_c - far_sw).abs() + (g - g_s2).abs();
            let se_grad = EPS + (nw_c - se_c).abs() + (se_c - far_se).abs() + (g - g_s2e).abs();

            let nw_est = nw_c - g_nw;
            let ne_est = ne_c - g_ne;
            let sw_est = sw_c - g_sw;
            let se_est = se_c - g_se;

            let p_est = div(nw_grad * se_est + se_grad * nw_est, nw_grad + se_grad);
            let q_est = div(ne_grad * sw_est + sw_grad * ne_est, ne_grad + sw_grad);

            let v = g + interpolatef(clip01(pq_disc), q_est, p_est);
            s.plane_mut(c)[indx] = v;
            indx += 2;
            pqindx += 1;
            pqindx2 += 1;
            pqindx3 += 1;
        }
    }

    // ---- Step 4.3: red and blue at green sites (rcd.c:321-365).
    for row in 4..tile_rows.saturating_sub(4) {
        let start = 4 + (fc(filters, row as i64, 1) & 1);
        let mut indx = row * TILESIZE + start;
        for _ in (start..tile_cols.saturating_sub(4)).step_by(2) {
            let vh_central = s.vh[indx];
            let vh_nb =
                0.25 * (s.vh[indx - W1 - 1] + s.vh[indx - W1 + 1] + s.vh[indx + W1 - 1] + s.vh[indx + W1 + 1]);
            let vh_disc = if (0.5 - vh_central).abs() < (0.5 - vh_nb).abs() { vh_nb } else { vh_central };
            let g = s.r1[indx];
            let n1 = EPS + (g - s.r1[indx - W2]).abs();
            let s1 = EPS + (g - s.r1[indx + W2]).abs();
            let w1 = EPS + (g - s.r1[indx - 2]).abs();
            let e1 = EPS + (g - s.r1[indx + 2]).abs();
            let (g_mw1, g_pw1, g_m1, g_p1) =
                (s.r1[indx - W1], s.r1[indx + W1], s.r1[indx - 1], s.r1[indx + 1]);

            for ch in [0usize, 2] {
                let (dn, ds, dw, de) = (indx - W1, indx + W1, indx - 1, indx + 1);
                let (n_c, s_c, w_c, e_c) =
                    (s.plane(ch)[dn], s.plane(ch)[ds], s.plane(ch)[dw], s.plane(ch)[de]);
                let (far_n, far_s, far_w, far_e) = (
                    s.plane(ch)[indx - W3],
                    s.plane(ch)[indx + W3],
                    s.plane(ch)[indx - 3],
                    s.plane(ch)[indx + 3],
                );

                let snabs = (n_c - s_c).abs();
                let ewabs = (w_c - e_c).abs();
                let n_grad = n1 + snabs + (n_c - far_n).abs();
                let s_grad = s1 + snabs + (s_c - far_s).abs();
                let w_grad = w1 + ewabs + (w_c - far_w).abs();
                let e_grad = e1 + ewabs + (e_c - far_e).abs();

                let n_est = n_c - g_mw1;
                let s_est = s_c - g_pw1;
                let w_est = w_c - g_m1;
                let e_est = e_c - g_p1;

                let v_est = div(n_grad * s_est + s_grad * n_est, n_grad + s_grad);
                let h_est = div(e_grad * w_est + w_grad * e_est, e_grad + w_grad);

                s.plane_mut(ch)[indx] = g + interpolatef(clip01(vh_disc), h_est, v_est);
            }
            indx += 2;
        }
    }

    // ---- write the interior back (rcd.c:368-381). The outermost tiles keep a smaller outer
    // margin than the internal ones.
    let first_vertical = row_start + if tv == 0 { MARGIN } else { BORDER };
    let last_vertical = row_end - if tv + 1 == num_vertical { MARGIN } else { BORDER };
    let first_horizontal = col_start + if th == 0 { MARGIN } else { BORDER };
    let last_horizontal = col_end - if th + 1 == num_horizontal { MARGIN } else { BORDER };
    for row in first_vertical..last_vertical {
        let o_base = (row - band_start) * width * 4;
        let t_base = (row - row_start) * TILESIZE;
        for col in first_horizontal..last_horizontal {
            let idx = t_base + col - col_start;
            let o_idx = o_base + col * 4;
            band[o_idx] = scaler * s.r0[idx].max(0.0);
            band[o_idx + 1] = scaler * s.r1[idx].max(0.0);
            band[o_idx + 2] = scaler * s.r2[idx].max(0.0);
            band[o_idx + 3] = 0.0;
        }
    }
}
