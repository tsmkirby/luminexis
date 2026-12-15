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
use crate::simd::Kernel;

// Each packed row body returns its starting point for the shared scalar cleanup.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
macro_rules! packed {
    ($kernel:expr, $call:ident($($args:expr),*), $scalar:expr) => {
        if let Some(kernel) = $kernel {
            kernel.$call($($args),*)
        } else {
            $scalar
        }
    };
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
macro_rules! packed {
    ($kernel:expr, $call:ident($($args:expr),*), $scalar:expr) => {{
        let _ = $kernel;
        $scalar
    }};
}

/// `DT_RCD_TILESIZE` (common/darktable.h:265).
pub const TILESIZE: usize = 112;
/// `RCD_BORDER` (rcd.c:68): the tile overlap RCD's estimates need.
pub const BORDER: usize = 10;
/// `RCD_MARGIN` (rcd.c:69): the smaller outer border the outermost tiles may write.
pub const MARGIN: usize = 9;
/// `RCD_TILEVALID` (rcd.c:70).
pub const TILEVALID: usize = TILESIZE - 2 * BORDER;

pub(crate) const W1: usize = TILESIZE;
pub(crate) const W2: usize = 2 * TILESIZE;
pub(crate) const W3: usize = 3 * TILESIZE;
pub(crate) const W4: usize = 4 * TILESIZE;
/// `eps` (rcd.c:77).
pub(crate) const EPS: f32 = 1e-5;
/// `epssq` (rcd.c:78).
pub(crate) const EPSSQ: f32 = 1e-10;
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

/// The seven-tap colour-difference high pass, in the association gcc emits.
///
/// `rcd.c` writes it as
///
/// ```text
/// (a3 - a1 - b1 + b3) - 3*(a2 + b2) + 6*a0
/// ```
///
/// with `a_k` the taps towards `-w1` and `b_k` towards `+w1`, and `-O3 -ffast-math` turns that
/// into a different tree. `-fdump-tree-optimized` on the shipped translation unit prints, at
/// `rcd.c:189`, `:209`, `:274` and `:275`:
///
/// ```text
/// ((a3 + b3) - b1) + ((6*a0 - a1) - 3*(a2 + b2))
/// ```
///
/// `rcd.c:205`, the horizontal pass, does **not** get this tree - it is SLP-vectorised and each of
/// its lanes gets its own - so it uses `hp7_h` below instead. `cref/probe/trees.py --sqrf` prints
/// all twelve sites; `cref/probe/forest.py --raw --bb 96/136/159/141` resolves them to taps.
///
/// The grouping differs from the source's, so the result does: this is not a cosmetic rewrite. At
/// the four sites above the vector body and the scalar tail of each carry the same tree, which is
/// why one helper expresses them.
///
/// The operands are named to match the tree, and the intermediate `let`s are load-bearing: they
/// pin the order so the Rust compiler cannot reassociate them back.
#[inline]
fn hp7(a3: f32, a1: f32, b1: f32, b3: f32, a2: f32, b2: f32, a0: f32) -> f32 {
    let s_outer = a3 + b3;
    let s_inner = a2 + b2;
    let t_scale = s_inner * 3.0;
    let t_centre = a0 * 6.0;
    let u_centre = t_centre - a1;
    let u_outer = s_outer - b1;
    let v = u_centre - t_scale;
    u_outer + v
}

// ---------------------------------------------------------------------------------------------
// The horizontal high pass, lane-keyed.
//
// `hp7` above is one tree, and it is gcc's tree at every *vertical* and *diagonal* site
// (rcd.c:189, 209, 274, 275): those loops are not SLP-vectorised, so each of their iterations
// carries the same association.
//
// `rcd.c:205` is not like that. Its loop steps one column at a time, so gcc's SLP vectoriser
// batches four consecutive columns into one `vector(4) float`, and it does *not* give the four
// lanes the same tree: `-fdump-tree-optimized` on the shipped translation unit prints four
// distinct trees for the body (`_949`, `_2411`, `_2359`, `_1933` at `bb 141`) and four more for
// the peeled scalar tail (`_724`, `_769`, `_365`, `_805`). All eight are regroupings of the same
// seven taps, so they differ in the last bits and a column's high pass therefore depends on its
// position in the loop. No single expression reproduces the statement - `cref/hphab.py` measured
// that applying any one tree uniformly is 5.48 M lanes *worse* than this scheme.
//
// These are gcc 15/16's SLP decisions for the shipped build, not a choice the port makes:
//
// - the translation unit is the one `cref/build_real_tu_dump.cmd` compiles with `build.ninja`'s
//   own command, whose `.text` P4-37 §1 showed is byte identical to what ships, so the dump is
//   the shipped code's GIMPLE (`cref/probe/forest.py --raw --bb 141`, `--bb 144`..`:152`);
// - the lane assignment comes from the vector store: `{_949, _2411, _2359, _1933}` goes to
//   `&bufferH + -28B + ivtmp.5927 * 4` with `ivtmp.5927` entering at 7 and the statement's own
//   `bufferH[col - 3]`, so `_949` is the loop's first column and the other three follow it;
// - the body/tail split is the dump's own guard and trip count, `tileCols > 10` and
//   `_394 = 4*((tileCols - 11) >> 2) + 11` over `ivtmp.5927` from 7 in steps of 4.
//
// Both are functions of `tile_cols` alone, so the keying is a function of geometry: a given
// column of a given tile always gets the same tree, in either thread mode. The intermediates are
// load-bearing - they pin each tree so the Rust compiler cannot regroup it back.

/// `rcd.c:205`'s SLP body, one tree per lane `(col - 3) & 3`.
///
/// The taps are the statement's own window: `m_k` = `cfa[indx - k]`, `c0` = `cfa[indx]`,
/// `p_k` = `cfa[indx + k]`. Written as the dump prints them, with the taps' names substituted:
///
/// ```text
/// _949   ((p3 - p1) - (m1 + 3*(p2 + m2))) + (m3 + 6*c0)
/// _2411  ((6*c0 - p1) - m1) + ((m3 + p3) - 3*(m2 + p2))
/// _2359  (6*c0 + (m3 + p3)) - (3*(m2 + p2) + (p1 + m1))
/// _1933  ((m3 + p3) - p1) + ((6*c0 - m1) - 3*(p2 + m2))
/// ```
///
/// Only `_1933` is `hp7`'s tree; the other three group the same seven taps differently.
#[inline]
fn hp7_h_lane<const LANE: usize>(m3: f32, m2: f32, m1: f32, c0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    match LANE {
        0 => {
            let inner = m1 + (p2 + m2) * 3.0;
            let centre = m3 + c0 * 6.0;
            ((p3 - p1) - inner) + centre
        }
        1 => {
            let centre = (c0 * 6.0 - p1) - m1;
            let outer = (m3 + p3) - (m2 + p2) * 3.0;
            centre + outer
        }
        2 => {
            let outer = c0 * 6.0 + (m3 + p3);
            let inner = (p1 + m1) + (m2 + p2) * 3.0;
            outer - inner
        }
        _ => {
            let outer = (m3 + p3) - p1;
            let inner = (c0 * 6.0 - m1) - (p2 + m2) * 3.0;
            outer + inner
        }
    }
}

/// The peeled tail's trees, one per peeled copy, each evaluated in that column's own window.
///
/// The tail is **not** the body's lanes repeated, and the four copies are not each other either.
/// Each copy's loads are addressed from the *first* tail column's `indx`, so converting a copy to
/// its own `m3..p3` is a shift of one tap per copy; doing that for `bb 147`, `:151`, `:152`
/// reduces them to trees the body already uses:
///
/// ```text
/// _724  k=0  (6*c0 + (m3 + p3)) - (3*(m2 + p2) + (m1 + p1))   = _2359
/// _769  k=1  ((m3 + p3) - m1) + ((6*c0 - p1) - 3*(m2 + p2))   <- only here
/// _365  k=2  ((m3 + p3) - p1) + ((6*c0 - m1) - 3*(m2 + p2))   = _1933
/// _805  k=3  ((6*c0 - m1) - 3*(m2 + p2)) + ((m3 + p3) - p1)   = _1933, halves exchanged
/// ```
///
/// `k=2` and `k=3` differ only by an exchange of the two top-level addends, which IEEE addition
/// makes exact, so one arm serves both. `k=1` is the one tree that appears in no other place.
#[inline]
fn hp7_h_tail(k: usize, m3: f32, m2: f32, m1: f32, c0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    match k {
        0 => {
            let left = c0 * 6.0 + (m3 + p3);
            let right = (m1 + p1) + (m2 + p2) * 3.0;
            left - right
        }
        1 => {
            let outer = (m3 + p3) - m1;
            let inner = (c0 * 6.0 - p1) - (m2 + p2) * 3.0;
            outer + inner
        }
        _ => {
            let outer = (m3 + p3) - p1;
            let inner = (c0 * 6.0 - m1) - (p2 + m2) * 3.0;
            outer + inner
        }
    }
}

/// How many of `rcd.c:205`'s columns gcc's SLP body covers, for a tile `tile_cols` wide.
///
/// The dump's guard is `if (tileCols > 10)` and its trip count ends `ivtmp.5927` at
/// `4*((tileCols - 11) >> 2) + 11`, having entered at 7 in steps of 4: so
/// `(tileCols - 11) / 4 + 1` iterations of four columns. Everything past that is the peeled tail,
/// which is `(tileCols - 11) % 4 + 1` columns wide and never more than four - the dump peels it by
/// one column, not by four (`bb 144`, `:147`, `:151`, `:152`).
#[inline]
fn hp7_h_body_cols(tile_cols: usize) -> usize {
    if tile_cols > 10 {
        4 * ((tile_cols - 11) / 4 + 1)
    } else {
        0
    }
}

/// `rcd.c:205` at one column, then `sqrf`: the body's lane tree, or the peeled tail's own tree.
///
/// `off` is `col - 3`, the loop's own iteration index, because `bufferH` starts at `col = 3`.
#[inline]
fn hp7_h(c: &[f32], indx: usize, off: usize, body_cols: usize) -> f32 {
    let (m3, m2, m1, c0) = (c[indx - 3], c[indx - 2], c[indx - 1], c[indx]);
    let (p1, p2, p3) = (c[indx + 1], c[indx + 2], c[indx + 3]);
    let t = if off < body_cols {
        match off & 3 {
            0 => hp7_h_lane::<0>(m3, m2, m1, c0, p1, p2, p3),
            1 => hp7_h_lane::<1>(m3, m2, m1, c0, p1, p2, p3),
            2 => hp7_h_lane::<2>(m3, m2, m1, c0, p1, p2, p3),
            _ => hp7_h_lane::<3>(m3, m2, m1, c0, p1, p2, p3),
        }
    } else {
        hp7_h_tail(off - body_cols, m3, m2, m1, c0, p1, p2, p3)
    };
    sqrf(t)
}

/// Four consecutive columns of `rcd.c:205`'s SLP body, one lane class each.
///
/// The lane class is the loop's `off & 3` and `off` runs `0, 1, 2, …` from `col = 3`, so a group
/// of four columns starting at a multiple of four takes classes `0, 1, 2, 3` in that order every
/// time. Writing the four lanes out here makes the class a monomorphisation constant: each arm of
/// [`hp7_h_lane`] is compiled once, the group has no per-column select, and the compiler is free
/// to keep the four lanes in registers as one vector - which is the shape gcc emitted for the same
/// statement (`cref/probe/forest.py --raw --bb 141`).
///
/// `indx` is the group's first column. The group reads `indx - 3 ..= indx + 6`, and a body group
/// ends at most at `col = 3 + body_cols - 1 < tile_cols - 3`, so its last tap is at most
/// `col + 6 = tile_cols + 2`, inside the row: `tile_cols <= TILESIZE` bounds it by `TILESIZE`'s
/// stride.
#[inline]
fn hp7_h_group(c: &[f32], indx: usize) -> [f32; 4] {
    debug_assert!(indx >= 3 && indx + 6 < c.len());
    let t0 = hp7_h_lane::<0>(
        c[indx - 3], c[indx - 2], c[indx - 1], c[indx], c[indx + 1], c[indx + 2], c[indx + 3],
    );
    let t1 = hp7_h_lane::<1>(
        c[indx - 2], c[indx - 1], c[indx], c[indx + 1], c[indx + 2], c[indx + 3], c[indx + 4],
    );
    let t2 = hp7_h_lane::<2>(
        c[indx - 1], c[indx], c[indx + 1], c[indx + 2], c[indx + 3], c[indx + 4], c[indx + 5],
    );
    let t3 = hp7_h_lane::<3>(
        c[indx], c[indx + 1], c[indx + 2], c[indx + 3], c[indx + 4], c[indx + 5], c[indx + 6],
    );
    [sqrf(t0), sqrf(t1), sqrf(t2), sqrf(t3)]
}


/// The seven-tap high pass through `sqrf`, for a vertical window at `indx`.
#[inline]
fn hp7_v(c: &[f32], indx: usize) -> f32 {
    sqrf(hp7(
        c[indx - W3],
        c[indx - W1],
        c[indx + W1],
        c[indx + W3],
        c[indx - W2],
        c[indx + W2],
        c[indx],
    ))
}

// ---------------------------------------------------------------------------------------------
// Step 2's low pass, lane-keyed at the two-column vector epilogue.
//
// The source is `rcd.c:221-231`, one statement:
//
// ```text
// lpf[indx/2] = cfa[indx] + 0.5f*(near ring) + 0.25f*(far ring)
// ```
//
// `-O3 -ffast-math` vectorises it and gcc emits it in **four** code shapes
// (`cref/probe/forest.py --raw --bb 111..121`), of which one regroups the statement and three do
// not:
//
// ```text
// bb 112  4-lane SLP body, 4 columns per iteration
// bb 121  the scalar loop it falls back to (the tail, and bb 120's alias-failure path)
// bb 116  the epilogue's second pair of columns
//
//     near = (c[+w1]   + c[-w1]  ) + (c[+1]    + c[-1]  )
//     far  = (c[-w1+1] + c[-w1-1]) + (c[+w1+1] + c[+w1-1])
//     lpf  = ((far * 0.25) + (near * 0.5)) + c[0]              <- all three agree
//
// bb 115  the epilogue's FIRST pair of columns - the only shape that differs
//
//     near = (c[+w1] + c[-w1]) + (c[-1] + c[+1])
//     far  = (c[-w1-1] + c[+w1-1]) + (c[+w1+1] + c[-w1+1])     <- paired by column, not by row
//     lpf  = ((near * 0.5) + c[0]) + (far * 0.25)               <- the centre is folded in early
// ```
//
// So the answer for a column depends only on whether it is one of the first pair the epilogue took.
// `cref/probe/lpfshapes.py` measures exactly that over the shipped planes: iterations `k` 0..51
// (of 54, for a full tile) are reproduced by `body` or `epi_hi` interchangeably, and `k` 52..53
// by `epi_lo` alone.
//
// The cursor arithmetic is resolved, not guessed: `bb 111` hoists the body's five tap cursors to
// `_2507 + {1, -111, +1, -109, +115}` floats, where `_2507 = row*112 + (FC&1)` is two floats
// before the row's first column; `bb 115` hoists the epilogue's to `_2107 + {1, -111, +113, 1,
// -109, +115}` with `_2107 = (row*56 + body_lanes)*2 + (FC&1)`, i.e. two floats before the
// epilogue's first column. Each load is a `vector(2)` at a contiguous base, so the deinterleaving
// `VEC_PERM_EXPR <a, b, {0,2}>`/`{1,3}` selects the even or the odd float of each pair - which is
// what `cref/probe/epiaddr.py` prints, tap by tap.
//
// The split is a function of `tile_cols` and the row's CFA parity alone - both from the dump's own
// trip counts - so it is geometry, and identical in either thread mode.

/// `rcd.c:221-231` in `bb 112`/`bb 116`/`bb 121`'s tree: each ring paired along its own axis, both
/// scaled, summed, and the centre added last. This covers every column except the epilogue's first
/// pair.
#[inline]
fn lpf_body(c: &[f32], indx: usize) -> f32 {
    let far_lo = c[indx - W1 + 1] + c[indx - W1 - 1];
    let far_hi = c[indx + W1 + 1] + c[indx + W1 - 1];
    let far = (far_lo + far_hi) * 0.25;
    let near_lo = c[indx + W1] + c[indx - W1];
    let near_hi = c[indx + 1] + c[indx - 1];
    let near = (near_lo + near_hi) * 0.5;
    (far + near) + c[indx]
}

/// `rcd.c:221-231` in `bb 115`'s tree: the far ring paired across the ring, and the centre folded
/// into the near ring before the far one is added. Two columns per tile take this shape.
#[inline]
fn lpf_epilogue(c: &[f32], indx: usize) -> f32 {
    let near_lo = c[indx + W1] + c[indx - W1];
    let near_hi = c[indx - 1] + c[indx + 1];
    let near = (near_lo + near_hi) * 0.5;
    let near_c = near + c[indx];
    let far_lo = c[indx - W1 - 1] + c[indx + W1 - 1];
    let far_hi = c[indx + W1 + 1] + c[indx - W1 + 1];
    let far = (far_lo + far_hi) * 0.25;
    near_c + far
}

/// The two cells of step 2's loop that take `bb 115`'s tree, if the epilogue runs at all.
///
/// The dump's own bounds (`bb 106`, `bb 108`, `bb 110`, `bb 113`, `bb 117`), re-derived rather than
/// copied:
///
/// ```text
/// n           = tileCols - 5 - (FC&1)            _2519   (== tileCols - (start + 3))
/// cells       = (n >> 1) + 1                     _2513, one two-column cell each
/// body cells  = 4 * (n >> 3)                     bnd.5352 iterations x 4 columns
/// epi iters   = (cells - body) >> 1              bnd.5415
/// tail cells  = (cells - body) - 2 * epi         bb 119
/// ```
///
/// Each epilogue iteration loads two `vector(2)` chunks over **four** consecutive floats, which in a
/// plane stepped two columns at a time is two cells - `VEC_PERM_EXPR <a, b, {0,2}>` and `{1,3}`
/// select the even and the odd float of each pair. `bb 115` is the first iteration and `bb 116` the
/// second, and only `bb 115` regroups the statement, so exactly the two cells at `body` differ, and
/// only when the epilogue runs at all. `bb 119`'s scalar tail resolves to the body's own tree
/// (`cref/probe/forest.py --bb 119`: `far = (c[-w1-1] + c[-w1+1]) + (c[+w1+1] + c[+w1-1])`,
/// `near = (c[+w1] + c[-w1]) + (c[+1] + c[-1])`, `lpf = (far + near) + c[0]`), so it needs no arm.
///
/// `cref/probe/lpfshapes.py` confirms the boundary on the shipped planes: a full tile is 54 cells,
/// 0..51 reproduced by the body's tree and 52..53 by `bb 115`'s alone.
#[inline]
fn lpf_epilogue_cells(tile_cols: usize, start: usize) -> (usize, usize) {
    let n = tile_cols.saturating_sub(start + 3);
    let cells = (n >> 1) + 1;
    let body = 4 * (n >> 3);
    if cells.saturating_sub(body) >= 2 {
        (body, body + 2)
    } else {
        (body, body)
    }
}


/// Step 4.1's `Q_Stat` in `bb 82`'s tree: the two upper taps paired, the lower one added last.
///
/// `rcd.c:284` writes `q[indx3+1] + q[indx2] + q[indx4]` left-associatively; gcc's 4-lane SLP body
/// prints `_2230 = q[+1] + q[0]` then `_493 = _2230 + q[-1]`.
#[inline]
fn q_stat_body(q3: f32, q2: f32, q4: f32) -> f32 {
    let hi = q3 + q2;
    hi + q4
}

/// Step 4.1's `Q_Stat` in `bb 86`'s (2-lane epilogue) and `bb 88`'s (scalar tail) tree: the two
/// *lower* taps paired, the upper one added last.
///
/// The epilogue prints `_2770 = q[-1] + q[0]` then `_2769 = q[+1] + _2770`, and the tail
/// `_2642 = q[-1] + q[0]` then `_2641 = _2642 + q[+1]` - the same value, so one arm serves both.
/// `P_Stat` is the same in all three shapes (addition commutes exactly), so only `Q_Stat` is keyed.
#[inline]
fn q_stat_epilogue(q3: f32, q2: f32, q4: f32) -> f32 {
    let lo = q4 + q2;
    q3 + lo
}

/// How many of step 4.1's loop cells `bb 82`'s 4-lane body takes; every cell from there on is
/// `bb 86` (pairs of cells) or `bb 88` (at most one), and those two share a tree.
///
/// The dump's own bounds (`bb 78`, `bb 80`, `bb 81`), re-derived rather than copied:
///
/// ```text
/// n      = tileCols - 9 - (FC&1)          _2923   (== tileCols - (start + 5))
/// cells  = (n >> 1) + 1                   niters.5280_2805
/// body   = 4 * (cells >> 2)               bnd.5281_2746 iterations of four
/// epi    = 2 * ((cells - body) >> 1)      bnd.5316_2617 iterations of two
/// ```
///
/// A full 112-wide tile is 52 cells, all of them the body's; a 28-wide one (the right-edge tile of
/// a 672-wide capture) is 10 cells, of which the last two are the epilogue's.
#[inline]
fn q_stat_body_cells(tile_cols: usize, start: usize) -> usize {
    let n = tile_cols.saturating_sub(start + 5);
    let cells = (n >> 1) + 1;
    4 * (cells >> 2)
}

/// A three-term gradient sum in the shape `(|t3| + (|t1| + eps)) + |t2|`.
///
/// Steps 4.2 and 4.3 write `eps + |t1| + |t2| + |t3|`, and gcc keeps neither that grouping nor
/// one fixed alternative: each call site gets one of three shapes, all of which pair `eps` with
/// the source's first term and vary in what is left outside the inner sum
/// (`cref/probe/forest.py --bb 67`, `--bb 74`):
///
/// ```text
/// NW_Grad, SW_Grad   (|t3| + (|t1| + eps)) + |t2|      <- grad3_t2_out
/// NE_Grad, SE_Grad   (|t3| + |t2|)         + (|t1| + eps)
/// W_Grad (step 4.3)  (|t2| + (|t1| + eps)) + |t3|      <- grad3_t3_out
/// N_Grad, S_Grad, E_Grad (step 4.3)  (|t3| + |t2|) + (|t1| + eps)
/// ```
#[inline]
fn grad3_t2_out(t1: f32, t2: f32, t3: f32) -> f32 {
    let scaled = t1.abs() + EPS;
    (t3.abs() + scaled) + t2.abs()
}

/// A three-term gradient sum in the shape `(|t3| + |t2|) + (|t1| + eps)`.
// The outer parentheses are not redundant here: they state the tree, which is the whole point of
// the statement, so the lint is silenced rather than the grouping made implicit.
#[allow(unused_parens)]
#[inline]
fn grad3_pair(t1: f32, t2: f32, t3: f32) -> f32 {
    ((t3.abs() + t2.abs()) + (t1.abs() + EPS))
}

/// A three-term gradient sum in the shape `(|t2| + (|t1| + eps)) + |t3|`.
#[inline]
fn grad3_t3_out(t1: f32, t2: f32, t3: f32) -> f32 {
    let scaled = t1.abs() + EPS;
    (t2.abs() + scaled) + t3.abs()
}

/// A four-term cardinal gradient sum in gcc's grouping.
///
/// Every gradient statement in the function is `eps + |t1| + |t2| + |t3| + |t4|` over four
/// magnitudes, and gcc reduces the four into `(|t3| + |t2|) + (|t4| + |t1|)`, then adds `eps` -
/// not the source's left-associative `((|t1| + |t2|) + |t3|) + |t4|`. The arguments are named
/// `t1..t4` in the source's own order so the call sites read as the C does.
///
/// `cref/probe/forest.py --bb 101` and `--bb 67` print the four `.REDUC_PLUS` vectors; the lane
/// order is `{t3, t4, t2, t1}` in each, and `.REDUC_PLUS` folds a four-lane vector as
/// `(l0 + l2) + (l1 + l3)`.
#[inline]
fn grad4(t1: f32, t2: f32, t3: f32, t4: f32) -> f32 {
    let inner = t3.abs() + t2.abs();
    let outer = t4.abs() + t1.abs();
    inner + outer + EPS
}

/// `0.25 * (a + b + c + d)` in the association gcc emits.
///
/// The source writes `0.25f * (a + b + c + d)`; gcc computes `((a + b) + (d + c)) * 0.25f`,
/// with the scale moved to the end (which is exact: multiplication is commutative) but the sum
/// re-paired. `cref/probe/forest.py --bb 65` and `--bb 72` print it at both call sites.
#[inline]
fn quarter4(a: f32, b: f32, c: f32, d: f32) -> f32 {
    let lo = a + b;
    let hi = d + c;
    (lo + hi) * 0.25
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

/// A division as the shipped build computes it inside its SLP bodies.
///
/// `objdump` on the shipped translation unit shows the vectorised interiors dividing with `rcpps`
/// plus one Newton-Raphson refinement (`rcd_demosaic._omp_fn.0+0xce4`: `rcpps`, `mulps`, `addps`,
/// `mulps`, `subps`) and the scalar tails with `divss`. Those are the shipped lane values for the
/// two ratio statements, which is why they are the two call sites that use this.
///
/// `b` is always a sum of two `fmaxf(..., epssq)` results at both sites, so it is a positive
/// normal float and the branch-free [`crate::rcp_table::rcpss_pos`] covers every lane they visit.
/// See `docs/tasks/P4-30-result.md` P4-43 §4 for what this scores.
#[inline]
fn div_rcp(a: f32, b: f32) -> f32 {
    debug_assert!(b > 0.0 && b.is_finite());
    let r = crate::rcp_table::rcpss_pos(b);
    a * crate::rcp_table::newton(b, r)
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
    fn plane(&self, c: usize) -> &[f32] {        match c {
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

/// Receives the tile planes at their step boundaries. [`NoTrace`] does nothing, so the processing
/// path monomorphises the hooks away entirely; [`TraceDump`] keeps them.
trait Sink {
    fn cfa(&mut self, _plane: &[f32]) {}
    fn vh(&mut self, _plane: &[f32]) {}
    fn lpf(&mut self, _plane: &[f32]) {}
    fn g(&mut self, _plane: &[f32]) {}
    fn pq0(&mut self, _p: &[f32], _q: &[f32]) {}
    fn pq1(&mut self, _plane: &[f32]) {}
    fn rb(&mut self, _r0: &[f32], _r2: &[f32]) {}
    fn rgb(&mut self, _r0: &[f32], _r1: &[f32], _r2: &[f32]) {}
}

/// The processing path's sink: compiles to nothing.
struct NoTrace;

impl Sink for NoTrace {}

// So a `&mut TraceDump` can be handed to `run_tile` and still be readable afterwards.
impl<S: Sink> Sink for &mut S {
    fn cfa(&mut self, plane: &[f32]) {
        (**self).cfa(plane)
    }
    fn vh(&mut self, plane: &[f32]) {
        (**self).vh(plane)
    }
    fn lpf(&mut self, plane: &[f32]) {
        (**self).lpf(plane)
    }
    fn g(&mut self, plane: &[f32]) {
        (**self).g(plane)
    }
    fn pq0(&mut self, p: &[f32], q: &[f32]) {
        (**self).pq0(p, q)
    }
    fn pq1(&mut self, plane: &[f32]) {
        (**self).pq1(plane)
    }
    fn rb(&mut self, r0: &[f32], r2: &[f32]) {
        (**self).rb(r0, r2)
    }
    fn rgb(&mut self, r0: &[f32], r1: &[f32], r2: &[f32]) {
        (**self).rgb(r0, r1, r2)
    }
}

/// The six tile planes and their intermediate states, as `rcd_demosaic` has them at each step
/// boundary. Filled only by [`trace_one_tile`].
///
/// `cref/harness_trace.c` dumps the same names out of the shipped build (`cref/tracepatch.py`
/// instruments its `rcd.c`), so `cref/stages.py` can diff the two and name the first statement
/// that diverges. That is the measurement P4-43 needs: the residual is spread over every writer,
/// so the way to attribute it is per step, not per output lane.
#[doc(hidden)]
#[derive(Default)]
pub struct TraceDump {
    /// `cfa` after step 0 (rcd.c:172-180).
    pub cfa: Vec<f32>,
    /// `VH_Dir` after step 1.2 (rcd.c:194-219).
    pub vh: Vec<f32>,
    /// `lpf`, which is `PQ_Dir` after step 2 (rcd.c:221-231).
    pub lpf: Vec<f32>,
    /// `rgb[1]` after step 3 (rcd.c:233-265).
    pub g: Vec<f32>,
    /// `P_CDiff_Hpf` and `Q_CDiff_Hpf` after step 4.0 (rcd.c:269-277).
    pub pcd: Vec<f32>,
    pub qcd: Vec<f32>,
    /// `PQ_Dir` after step 4.1 (rcd.c:279-287).
    pub pq: Vec<f32>,
    /// `rgb[0]` and `rgb[2]` after step 4.2 (rcd.c:289-319).
    pub r0a: Vec<f32>,
    pub r2a: Vec<f32>,
    /// All three planes after step 4.3 (rcd.c:321-365).
    pub r0: Vec<f32>,
    pub r1: Vec<f32>,
    pub r2: Vec<f32>,
}

impl Sink for TraceDump {
    fn cfa(&mut self, plane: &[f32]) {
        self.cfa.copy_from_slice(plane);
    }
    fn vh(&mut self, plane: &[f32]) {
        self.vh.copy_from_slice(plane);
    }
    fn lpf(&mut self, plane: &[f32]) {
        self.lpf.copy_from_slice(plane);
    }
    fn g(&mut self, plane: &[f32]) {
        self.g.copy_from_slice(plane);
    }
    fn pq0(&mut self, p: &[f32], q: &[f32]) {
        self.pcd.copy_from_slice(p);
        self.qcd.copy_from_slice(q);
    }
    fn pq1(&mut self, plane: &[f32]) {
        self.pq.copy_from_slice(plane);
    }
    fn rb(&mut self, r0: &[f32], r2: &[f32]) {
        self.r0a.copy_from_slice(r0);
        self.r2a.copy_from_slice(r2);
    }
    fn rgb(&mut self, r0: &[f32], r1: &[f32], r2: &[f32]) {
        self.r0.copy_from_slice(r0);
        self.r1.copy_from_slice(r1);
        self.r2.copy_from_slice(r2);
    }
}

impl TraceDump {
    fn new() -> Self {
        const FULL: usize = TILESIZE * TILESIZE;
        Self {
            cfa: vec![0.0; FULL],
            vh: vec![0.0; FULL],
            lpf: vec![0.0; FULL / 2],
            g: vec![0.0; FULL],
            pcd: vec![0.0; FULL / 2],
            qcd: vec![0.0; FULL / 2],
            pq: vec![0.0; FULL / 2],
            r0a: vec![0.0; FULL],
            r2a: vec![0.0; FULL],
            r0: vec![0.0; FULL],
            r1: vec![0.0; FULL],
            r2: vec![0.0; FULL],
        }
    }
}

/// Run exactly one tile of `rcd_demosaic` and dump its intermediate planes.
///
/// The counterpart of `cref/trace_ship.exe`, which dumps the same names out of the shipped build
/// (`cref/tracepatch.py` instruments its `rcd.c`, and that build is the oracle). `cref/stages.py`
/// diffs the two plane by plane and names the first statement that diverges, which is how
/// `docs/tasks/P4-30-result.md` P4-43 attributes the residual instead of guessing at it.
///
/// `demosaic_ppg` is skipped: it writes only the output buffer, and no plane below reads it. The
/// tile must be one the port processes in full (`tv * 92 + 112 <= height` and the same on the
/// horizontal axis), so that neither build is reading scratch it did not write.
#[doc(hidden)]
pub fn trace_one_tile(
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    scaler: f32,
    tv: usize,
    th: usize,
) -> TraceDump {
    let (num_vertical, num_horizontal) = tile_grid(width, height);
    let mut s = Scratch::new();
    let band_first = tv * TILEVALID + if tv == 0 { MARGIN } else { BORDER };
    let row_end = (tv * TILEVALID + TILESIZE).min(height);
    let mut band = vec![0.0f32; (row_end - band_first) * width * 4];
    let mut dump = TraceDump::new();
    run_tile(
        &mut s,
        &mut band,
        band_first,
        input,
        width,
        height,
        filters,
        scaler,
        1.0 / scaler,
        tv,
        th,
        num_vertical,
        num_horizontal,
        &mut dump,
        Kernel::detect(),
    );
    dump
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

    let kernel = Kernel::detect();
    let workers = lx_par::threads().min(num_vertical).max(1);
    let bands = &bands;
    if workers == 1 {
        let mut s = Scratch::new();
        for (tv, band) in slices.iter_mut().enumerate() {
            run_band_with(
                &mut s, band, bands[tv].0, tv, num_vertical, num_horizontal, input, width, height, filters,
                scaler, revscaler, kernel,
            );
        }
        return;
    }
    // Bands are claimed from a shared queue, not handed out in fixed chunks.
    //
    // The work per band is uniform (one tile row of `num_horizontal` tiles), so a static split is
    // only balanced when the workers are equal - and on a hybrid CPU they are not. This machine
    // has 8 P-cores and 16 E-cores, and `cref/sweep51.py` measures one P thread at 602 ms against
    // one E thread at 1,232 ms for the same tiles: a chunked split puts an E-core worker on the
    // critical path with nothing left for the idle P-cores to take. Claiming makes each worker's
    // share follow its own speed. It also removes an arithmetic defect of the old split:
    // `num_vertical.div_ceil(workers)` is 2 for 44 bands over 24 workers, which makes 22 chunks,
    // so two of the 24 workers never started at all.
    //
    // The claim order does not change any value: a band writes only its own rows (see the module
    // comment on determinism), so which worker runs it is not observable and the order they
    // finish in is not either. `LX_THREADS=1` keeps the sequential path above, and
    // `tests/thread_invariance.rs` asserts the two agree bit for bit.
    let queue = std::sync::Mutex::new(slices.into_iter().enumerate().map(|(tv, b)| (tv, b)).collect::<Vec<_>>());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let queue = &queue;
            scope.spawn(move || {
                // One `Scratch` per worker, reused across every band it claims: that is how the
                // source allocates its planes (rcd.c:138-146, once per OpenMP thread) and it
                // avoids re-zeroing 326 KB for each of the 2,860 bands of a full frame.
                let mut s = Scratch::new();
                loop {
                    let Some((tv, band)) = ({
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                        q.pop()
                    }) else {
                        return;
                    };
                    run_band_with(
                        &mut s, band, bands[tv].0, tv, num_vertical, num_horizontal, input, width, height,
                        filters, scaler, revscaler, kernel,
                    );
                }
            });
        }
    });
}

/// One vertical band, on a caller-owned [`Scratch`].
///
/// The scratch is reused between bands, which is what the source does: darktable allocates its six
/// tile planes once per OpenMP thread (rcd.c:138-146), not once per tile or per band. The port
/// allocated a fresh 326 KB scratch per band until P4-51, and at 5976x3984 that is 2,860 bands and
/// ~933 MB of zeroing that the arithmetic never sees. Reuse is safe for the same reason the source
/// relies on it: every buffer a step reads before writing is one an earlier step of the *same*
/// tile wrote, or one the partial-tile branch cleared. See the module comment.
#[allow(clippy::too_many_arguments)]
fn run_band_with(
    s: &mut Scratch,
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
    kernel: Option<Kernel>,
) {
    for th in 0..num_horizontal {
        run_tile(
            s, band, band_first, input, width, height, filters, scaler, revscaler, tv, th, num_vertical,
            num_horizontal, NoTrace, kernel,
        );
    }
}

/// One tile of `rcd_demosaic`.
///
/// `band` starts at global row `band_start`, and its first element is that row's column 0.
/// `trace` receives the six tile planes at their step boundaries. The processing path passes
/// [`NoTrace`], whose impls are empty, so every hook below is monomorphised away and the
/// benchmarked path carries no cost at all; [`trace_one_tile`] passes a [`TraceDump`].
#[allow(clippy::too_many_arguments)]
fn run_tile<T: Sink>(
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
    mut trace: T,
    kernel: Option<Kernel>,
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
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let written = if let Some(kernel) = kernel {
            let planes = match (c0.min(2), c1.min(2)) {
                (0, 1) | (1, 0) => Some((&mut s.r0, &mut s.r1)),
                (0, 2) | (2, 0) => Some((&mut s.r0, &mut s.r2)),
                (1, 2) | (2, 1) => Some((&mut s.r1, &mut s.r2)),
                _ => None,
            };
            planes.map_or(0, |(a, b)| kernel.populate(
                &input[in_indx..in_indx + tile_cols],
                [&mut s.cfa[indx..], &mut a[indx..], &mut b[indx..]],
                revscaler,
            ))
        } else {
            0
        };
        #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
        let written = 0;
        indx += written;
        in_indx += written;
        for _col in col_start + written..col_end {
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
    trace.cfa(&s.cfa);

    // ---- STEP 1: vertical and horizontal interpolation directions (rcd.c:182-219).
    let mut buffer_v = [[0.0f32; VBUF]; 3];

    // Step 1.1 (rcd.c:184-191): rows 3 and 4, `row < MIN(tileRows - 3, 5)`.
    let vh_cols = tile_cols.saturating_sub(8);
    let step11_end = tile_rows.saturating_sub(3).min(5);
    for row in 3..step11_end {
        let base = row * TILESIZE;
        let written = packed!(kernel, vertical(&s.cfa, base, vh_cols, &mut buffer_v[row - 3]), 0);
        for col in 4 + written..4 + vh_cols {
            let indx = base + col;
            buffer_v[row - 3][col - 4] = hp7_v(&s.cfa, indx);
        }
    }

    // Step 1.2 (rcd.c:194-219): three rolling vertical rows, `V0`/`V1`/`V2`.
    let mut buffer_h = [0.0f32; TILESIZE];
    // `hp7_h`'s lane class is the column's position in the loop, so gcc gives each of the four
    // SLP lanes a different tree (see `hp7_h_lane`). The body is a whole number of four-column
    // groups starting at `off = 0`, so a group always takes classes 0-3 in order and
    // `hp7_h_group` writes them with the class as a constant. Only the peeled tail, at most four
    // columns, still selects per column.
    let body_cols = hp7_h_body_cols(tile_cols);
    let body_end = 3 + body_cols;
    let col_stop = tile_cols.saturating_sub(3);
    let (mut v0, mut v1, mut v2) = (0usize, 1usize, 2usize);
    for row in 4..tile_rows.saturating_sub(4) {
        let base = row * TILESIZE;
        let mut col = packed!(kernel, horizontal(&s.cfa, base, body_cols, &mut buffer_h), 0) + 3;
        while col < body_end {
            buffer_h[col - 3..col + 1].copy_from_slice(&hp7_h_group(&s.cfa, base + col));
            col += 4;
        }
        while col < col_stop {
            buffer_h[col - 3] = hp7_h(&s.cfa, base + col, col - 3, body_cols);
            col += 1;
        }
        let next = (row + 1) * TILESIZE;
        let written = packed!(kernel, vertical(&s.cfa, next, vh_cols, &mut buffer_v[v2]), 0);
        for col in 4 + written..4 + vh_cols {
            buffer_v[v2][col - 4] = hp7_v(&s.cfa, next + col);
        }
        let written = packed!(kernel, vh(
            [&buffer_v[v0], &buffer_v[v1], &buffer_v[v2]], &buffer_h,
            &mut s.vh[base + 4..base + 4 + vh_cols]
        ), 0);
        for col in 4 + written..4 + vh_cols {
            let indx = row * TILESIZE + col;
            // gcc groups the three-term sums right-nested: `V2 + (V1 + V0)` and
            // `h2 + (h3 + h4)`, not the source's left-associative `V0 + V1 + V2`
            // (`cref/probe/forest.py --bb 133`).
            let v_stat =
                EPSSQ.max(buffer_v[v2][col - 4] + (buffer_v[v1][col - 4] + buffer_v[v0][col - 4]));
            let h_stat = EPSSQ.max(buffer_h[col - 2] + (buffer_h[col - 3] + buffer_h[col - 4]));
            s.vh[indx] = div_rcp(v_stat, v_stat + h_stat);
        }
        // `tmp = V0; V0 = V1; V1 = V2; V2 = tmp`.
        core::mem::swap(&mut v0, &mut v1);
        core::mem::swap(&mut v1, &mut v2);
    }
    trace.vh(&s.vh);

    // ---- STEP 2: the low pass on the colour-difference plane (rcd.c:221-231).
    for row in 2..tile_rows.saturating_sub(2) {
        let start = 2 + (fc(filters, row as i64, 0) & 1);
        let mut indx = row * TILESIZE + start;
        let mut lp = indx / 2;
        // Two cells of this row's loop take `bb 115`'s tree instead - see `lpf_epilogue_cells`.
        let (epi_first, epi_last) = lpf_epilogue_cells(tile_cols, start);
        let mut cell = packed!(kernel, low_pass(&s.cfa, indx, epi_first, &mut s.pq), 0);
        indx += cell * 2;
        lp += cell;
        for _ in (start + 2 * cell..tile_cols.saturating_sub(2)).step_by(2) {
            s.pq[lp] = if cell >= epi_first && cell < epi_last {
                lpf_epilogue(&s.cfa, indx)
            } else {
                lpf_body(&s.cfa, indx)
            };
            indx += 2;
            lp += 1;
            cell += 1;
        }
    }
    trace.lpf(&s.pq);

    // ---- STEP 3: green at red and blue sites (rcd.c:233-265).
    for row in 4..tile_rows.saturating_sub(4) {
        let start = 4 + (fc(filters, row as i64, 0) & 1);
        let mut indx = row * TILESIZE + start;
        let written = packed!(
            kernel,
            green(&s.cfa, &s.pq, &s.vh, &mut s.r1, indx,
                  tile_cols.saturating_sub(4 + start).div_ceil(2)),
            0
        );
        indx += 2 * written;
        let mut lpindx = indx / 2;
        for _ in (start + 2 * written..tile_cols.saturating_sub(4)).step_by(2) {
            let cfai = s.cfa[indx];
            // The four cardinal gradients are gcc `.REDUC_PLUS` vectors, so they do not carry
            // the source's left-associative `eps + a + b + c + d` order (`grad4`).
            let n_grad = grad4(
                s.cfa[indx - W1] - s.cfa[indx + W1],
                cfai - s.cfa[indx - W2],
                s.cfa[indx - W1] - s.cfa[indx - W3],
                s.cfa[indx - W2] - s.cfa[indx - W4],
            );
            let s_grad = grad4(
                s.cfa[indx + W1] - s.cfa[indx - W1],
                cfai - s.cfa[indx + W2],
                s.cfa[indx + W1] - s.cfa[indx + W3],
                s.cfa[indx + W2] - s.cfa[indx + W4],
            );
            let w_grad = grad4(
                s.cfa[indx - 1] - s.cfa[indx + 1],
                cfai - s.cfa[indx - 2],
                s.cfa[indx - 1] - s.cfa[indx - 3],
                s.cfa[indx - 2] - s.cfa[indx - 4],
            );
            let e_grad = grad4(
                s.cfa[indx + 1] - s.cfa[indx - 1],
                cfai - s.cfa[indx + 2],
                s.cfa[indx + 1] - s.cfa[indx + 3],
                s.cfa[indx + 2] - s.cfa[indx + 4],
            );

            let lpfi = s.pq[lpindx];
            // The four cardinal estimates. gcc keeps `(lpfi * 2) * cfa` and pairs the
            // denominator's two non-`eps` terms in a fixed order, but only `N_Est` keeps the
            // source's `(eps + lpfi) + lpf`; the other three put the `lpf` tap first
            // (`cref/probe/forest.py --bb 101`).
            let two_lpfi = lpfi + lpfi;
            let lpf_plus_eps = lpfi + EPS;
            let n_est = div(s.cfa[indx - W1] * two_lpfi, lpf_plus_eps + s.pq[lpindx - W1]);
            let s_est = div(s.cfa[indx + W1] * two_lpfi, s.pq[lpindx + W1] + lpf_plus_eps);
            let w_est = div(s.cfa[indx - 1] * two_lpfi, s.pq[lpindx - 1] + lpf_plus_eps);
            let e_est = div(s.cfa[indx + 1] * two_lpfi, s.pq[lpindx + 1] + lpf_plus_eps);

            let v_est = div(s_grad * n_est + n_grad * s_est, n_grad + s_grad);
            let h_est = div(w_grad * e_est + e_grad * w_est, e_grad + w_grad);

            let vh_central = s.vh[indx];
            // gcc pairs the four neighbours as `(nw + ne) + (se + sw)` before scaling, not the
            // source's left-associative `nw + ne + sw + se` (`quarter4`, `forest.py --bb 65`).
            let vh_nb = quarter4(
                s.vh[indx - W1 - 1],
                s.vh[indx - W1 + 1],
                s.vh[indx + W1 - 1],
                s.vh[indx + W1 + 1],
            );
            let vh_disc = if (0.5 - vh_central).abs() < (0.5 - vh_nb).abs() { vh_nb } else { vh_central };
            s.r1[indx] = interpolatef(clip01(vh_disc), h_est, v_est);
            indx += 2;
            lpindx += 1;
        }
    }
    trace.g(&s.r1);

    // ---- Step 4.0: the squared P/Q diagonal high-pass (rcd.c:269-277).
    for row in 3..tile_rows.saturating_sub(3) {
        let base = row * TILESIZE;
        let mut indx = base + 3;
        let written = packed!(
            kernel,
            diagonal_hp(&s.cfa, indx, tile_cols.saturating_sub(6).div_ceil(2),
                        &mut s.p_cd, &mut s.q_cd),
            0
        );
        indx += 2 * written;
        let mut indx2 = indx / 2;
        for _ in (3 + 2 * written..tile_cols.saturating_sub(3)).step_by(2) {
            s.p_cd[indx2] = sqrf(hp7(
                s.cfa[indx - W3 - 3],
                s.cfa[indx - W1 - 1],
                s.cfa[indx + W1 + 1],
                s.cfa[indx + W3 + 3],
                s.cfa[indx - W2 - 2],
                s.cfa[indx + W2 + 2],
                s.cfa[indx],
            ));
            s.q_cd[indx2] = sqrf(hp7(
                s.cfa[indx - W3 + 3],
                s.cfa[indx - W1 + 1],
                s.cfa[indx + W1 - 1],
                s.cfa[indx + W3 - 3],
                s.cfa[indx - W2 + 2],
                s.cfa[indx + W2 - 2],
                s.cfa[indx],
            ));
            indx += 2;
            indx2 += 1;
        }
    }
    trace.pq0(&s.p_cd, &s.q_cd);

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
        // `Q_Stat` is lane-keyed: `bb 82`'s SLP body pairs the upper two taps, and `bb 86`'s
        // two-cell epilogue and `bb 88`'s scalar tail pair the lower two (see `q_stat_epilogue`).
        // `P_Stat` is the same value in all three shapes, so it needs no arm.
        let body_cells = q_stat_body_cells(tile_cols, start);
        let mut cell = packed!(kernel, pq(&s.p_cd, &s.q_cd, &mut s.pq, indx, body_cells), 0);
        indx2 += cell;
        indx3 += cell;
        indx4 += cell;
        for _ in (start + 2 * cell..tile_cols.saturating_sub(4)).step_by(2) {
            let p_stat = EPSSQ.max(s.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]);
            let q = if cell < body_cells {
                q_stat_body(s.q_cd[indx3 + 1], s.q_cd[indx2], s.q_cd[indx4])
            } else {
                q_stat_epilogue(s.q_cd[indx3 + 1], s.q_cd[indx2], s.q_cd[indx4])
            };
            let q_stat = EPSSQ.max(q);
            s.pq[indx2] = div_rcp(p_stat, p_stat + q_stat);
            indx2 += 1;
            indx3 += 1;
            indx4 += 1;
            cell += 1;
        }
    }
    trace.pq1(&s.pq);

    // ---- Step 4.2: red at blue sites and blue at red sites (rcd.c:289-319).
    for row in 4..tile_rows.saturating_sub(4) {
        let start = 4 + (fc(filters, row as i64, 0) & 1);
        // `c = 2 - FC(row, col, filters)`: the opposite colour of this site. The step only
        // visits red (0) and blue (2) sites, and every site in the row shares one colour, so
        // one read serves the whole row.
        let c = 2 - fc(filters, row as i64, start as i64);
        let mut indx = row * TILESIZE + start;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let plane = if c == 0 { &mut s.r0 } else { &mut s.r2 };
        let written = packed!(
            kernel,
            opposite(&s.pq, &s.r1, plane, indx, tile_cols.saturating_sub(4 + start).div_ceil(2)),
            0
        );
        indx += 2 * written;
        let mut pqindx = indx / 2;
        let mut pqindx2 = (indx - W1 - 1) / 2;
        let mut pqindx3 = (indx + W1 - 1) / 2;
        for _ in (start + 2 * written..tile_cols.saturating_sub(4)).step_by(2) {
            let pq_central = s.pq[pqindx];
            // `quarter4`'s four arguments are the taps in the order the sum is paired:
            // `(a + b) + (d + c)`. gcc's tree is `(pq2+1 + pq2) + (pq3+1 + pq3)`
            // (`cref/probe/forest.py --bb 72`), so the `+1` taps come first in each pair.
            let pq_nb = quarter4(
                s.pq[pqindx2 + 1],
                s.pq[pqindx2],
                s.pq[pqindx3 + 1],
                s.pq[pqindx3],
            );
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

            // Each diagonal gradient is `eps + |t1| + |t2| + |t3|` in the source, and gcc gives
            // the four sites two shapes (`cref/probe/forest.py --bb 74`, resolved to the taps):
            // NW and SW keep `eps` with `t1` and leave `t2` outside; NE and SE pair `t2` with
            // `t3` and keep `eps` with `t1`.
            let nw_grad = grad3_t2_out(nw_c - se_c, nw_c - far_nw, g - g_n2);
            let ne_grad = grad3_pair(ne_c - sw_c, ne_c - far_ne, g - g_n2e);
            let sw_grad = grad3_t2_out(ne_c - sw_c, sw_c - far_sw, g - g_s2);
            let se_grad = grad3_pair(nw_c - se_c, se_c - far_se, g - g_s2e);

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
    trace.rb(&s.r0, &s.r2);

    // ---- Step 4.3: red and blue at green sites (rcd.c:321-365).
    for row in 4..tile_rows.saturating_sub(4) {
        let start = 4 + (fc(filters, row as i64, 1) & 1);
        let mut indx = row * TILESIZE + start;
        let written = packed!(
            kernel,
            at_green(&s.vh, &s.r1, [&mut s.r0, &mut s.r2], indx,
                     tile_cols.saturating_sub(4 + start).div_ceil(2)),
            0
        );
        indx += 2 * written;
        for _ in (start + 2 * written..tile_cols.saturating_sub(4)).step_by(2) {
            let vh_central = s.vh[indx];
            // gcc's tree is `(nw + ne) + (se + sw)`; `quarter4(a, b, c, d)` is `(a + b) + (d + c)`
            // (`cref/probe/forest.py --bb 65`).
            let vh_nb = quarter4(
                s.vh[indx - W1 - 1],
                s.vh[indx - W1 + 1],
                s.vh[indx + W1 - 1],
                s.vh[indx + W1 + 1],
            );
            let vh_disc = if (0.5 - vh_central).abs() < (0.5 - vh_nb).abs() { vh_nb } else { vh_central };
            let g = s.r1[indx];
            // The source writes `N1 + SNabs + |n_c - far_n|` with `N1 = eps + |g - r1[-w2]|`;
            // gcc pairs the two shared terms and adds the `N1` term last, and groups `W_Grad`
            // the other way round - the only one of the four that keeps it inside
            // (`cref/probe/forest.py --bb 67`).
            let n1 = g - s.r1[indx - W2];
            let s1 = g - s.r1[indx + W2];
            let w1 = g - s.r1[indx - 2];
            let e1 = g - s.r1[indx + 2];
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

                let snabs = n_c - s_c;
                let ewabs = w_c - e_c;
                let n_grad = grad3_pair(n1, snabs, n_c - far_n);
                let s_grad = grad3_pair(s1, snabs, s_c - far_s);
                let w_grad = grad3_t3_out(w1, ewabs, w_c - far_w);
                let e_grad = grad3_pair(e1, ewabs, e_c - far_e);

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
    trace.rgb(&s.r0, &s.r1, &s.r2);

    // ---- write the interior back (rcd.c:368-381). The outermost tiles keep a smaller outer
    // margin than the internal ones.
    let first_vertical = row_start + if tv == 0 { MARGIN } else { BORDER };
    let last_vertical = row_end - if tv + 1 == num_vertical { MARGIN } else { BORDER };
    let first_horizontal = col_start + if th == 0 { MARGIN } else { BORDER };
    let last_horizontal = col_end - if th + 1 == num_horizontal { MARGIN } else { BORDER };
    for row in first_vertical..last_vertical {
        let o_base = (row - band_start) * width * 4;
        let t_base = (row - row_start) * TILESIZE;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let plane_start = t_base + first_horizontal - col_start;
        let written = packed!(kernel, write(
            [&s.r0[plane_start..], &s.r1[plane_start..], &s.r2[plane_start..]],
            &mut band[o_base + first_horizontal * 4..o_base + last_horizontal * 4],
            scaler
        ), 0);
        for col in first_horizontal + written..last_horizontal {
            let idx = t_base + col - col_start;
            let o_idx = o_base + col * 4;
            band[o_idx] = scaler * s.r0[idx].max(0.0);
            band[o_idx + 1] = scaler * s.r1[idx].max(0.0);
            band[o_idx + 2] = scaler * s.r2[idx].max(0.0);
            band[o_idx + 3] = 0.0;
        }
    }
}

#[cfg(all(test, any(target_arch = "x86", target_arch = "x86_64")))]
mod tests {
    use super::*;

    #[test]
    fn simd_matches_scalar_on_every_tile_lane() {
        let Some(kernel) = Kernel::detect() else {
            eprintln!("SSE reciprocal table differs from the oracle or SSE is unavailable");
            return;
        };

        let filters = [0x94949494, 0x16161616, 0x61616161, 0x49494949];
        let widths = TILESIZE - 20;
        // All reachable last-tile widths, all Bayer phases, and bottom-edge
        // heights. Use the configured pool so the comparison also runs on workers.
        lx_par::par_index(filters.len() * widths, 0, |case| {
            let filters = filters[case / widths];
            let width = 21 + case % widths;
            let height = if width % 2 == 0 { TILESIZE } else { width };
            let mut seed = 0x3920_6801u32 + case as u32;
            let input: Vec<_> = (0..width * height)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    match seed & 15 {
                        0 => -1.0,
                        1 => -0.0,
                        2 => 1e-12,
                        _ => (seed >> 8) as f32 / 4194304.0,
                    }
                })
                .collect();
            let render = |backend| {
                let mut trace = TraceDump::new();
                let mut band = vec![0.0; width * (height - MARGIN) * 4];
                run_tile(
                    &mut Scratch::new(),
                    &mut band,
                    MARGIN,
                    &input,
                    width,
                    height,
                    filters,
                    2.078125,
                    1.0 / 2.078125,
                    0,
                    0,
                    1,
                    1,
                    &mut trace,
                    backend,
                );
                (trace, band)
            };
            let (scalar, scalar_out) = render(None);
            let (simd, simd_out) = render(Some(kernel));
            let assert_plane = |plane: &str, a: &[f32], b: &[f32]| {
                assert_eq!(a.len(), b.len(), "{plane}");
                for (i, (a, b)) in a.iter().zip(b).enumerate() {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "{plane} lane {i}, {width}x{height}, filters {filters:#x}: {a} vs {b}"
                    );
                }
            };
            // Compare the high pass itself, before the EPS clamp and the VH ratio.
            let row = 4 * TILESIZE;
            let body_cols = hp7_h_body_cols(width);
            let mut expected = [0.0; TILESIZE];
            let mut actual = [0.0; TILESIZE];
            for off in (0..body_cols).step_by(4) {
                expected[off..off + 4].copy_from_slice(&hp7_h_group(&scalar.cfa, row + off + 3));
            }
            kernel.horizontal(&scalar.cfa, row, body_cols, &mut actual);
            assert_plane("horizontal high pass", &expected, &actual);
            for (name, a, b) in [
                ("cfa", &scalar.cfa, &simd.cfa),
                ("vh", &scalar.vh, &simd.vh),
                ("lpf", &scalar.lpf, &simd.lpf),
                ("g", &scalar.g, &simd.g),
                ("pcd", &scalar.pcd, &simd.pcd),
                ("qcd", &scalar.qcd, &simd.qcd),
                ("pq", &scalar.pq, &simd.pq),
                ("r0a", &scalar.r0a, &simd.r0a),
                ("r2a", &scalar.r2a, &simd.r2a),
                ("r0", &scalar.r0, &simd.r0),
                ("r1", &scalar.r1, &simd.r1),
                ("r2", &scalar.r2, &simd.r2),
            ] {
                assert_plane(name, a, b);
            }
            assert_plane("output", &scalar_out, &simd_out);
        });
    }
}
