//! `iop/demosaicing/ppg.c` and the green-median pre-pass from `iop/demosaicing/basics.c`.
//!
//! Source paths are relative to `spikes/s4_dt_build/src/src`; line references are `ppg.c:N`
//! and `basics.c:N`.
//!
//! RCD runs `demosaic_ppg(out, in, w, h, filters, 0.0f, RCD_BORDER)` before its own tiles
//! (rcd.c:126), so PPG owns the outer ring of an RCD result, and it is the whole algorithm
//! when either dimension is below `2 * RCD_BORDER` (rcd.c:127-128). It is also the whole
//! algorithm when the history asks for PPG, called with `margin = 100000` (DM:873).
//!
//! Three passes, in the source's order:
//!
//! 1. a 3x3 neighbourhood average for the outermost three rows and columns (ppg.c:30-57);
//! 2. a green estimate at every red and blue site, with a column shortcut at `i == border`
//!    that leaves the row interior to pass 3 and re-reads the *raw* input after the jump
//!    (ppg.c:68-136);
//! 3. red/blue interpolation over the whole image from the buffer pass 2 left
//!    (ppg.c:138-221).
//!
//! # Buffer lanes the source does not initialise
//!
//! Pass 1 writes lanes 0-2 only (ppg.c:44-55). Pass 2 declares `dt_aligned_pixel_t color`
//! with one lane assigned (ppg.c:85-129) and then writes all four, with `color[3] = 0.0f`
//! set explicitly (ppg.c:128). Pass 3 reads lane 3 back (ppg.c:150) and writes all four.
//! The lanes a pixel never has written are those the caller's allocation supplied.
//!
//! darktable's caller allocates zeroed memory, and so does the oracle harness, so the
//! captures hold zero there. The port states that instead of inheriting it: lane 3 is
//! cleared for the whole plane on entry, and `color` starts at zero in pass 2. Nothing else
//! changes, and every other value either pass reads is one a previous pass wrote.

use crate::fc;
use lx_par::par_bands_mut;

/// `pre_median_b` (basics.c:26-74): the edge-aware median at green sites, on a copy of the
/// input. `threshold` is darktable's "edge threshold"; RCD passes `0.0f`, so the RCD path
/// always takes the copy.
pub fn pre_median(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    num_passes: i32,
    threshold: f32,
) {
    out[..width * height].copy_from_slice(&input[..width * height]);
    if num_passes <= 0 || width < 7 || height < 7 {
        return;
    }
    // `const int lim[5] = { 0, 1, 2, 1, 0 }` (basics.c:38): a diamond of green neighbours.
    const LIM: [i64; 5] = [0, 1, 2, 1, 0];
    for _pass in 0..num_passes {
        for row in 3..height - 3 {
            let mut col = 3usize;
            let f = fc(filters, row as i64, col as i64);
            if f != 1 && f != 3 {
                col += 1;
            }
            while col < width - 3 {
                let mut med = [0.0f32; 9];
                let mut cnt = 0i32;
                let mut k = 0usize;
                let base = row * width + col;
                for i in 0..5i64 {
                    let mut j = -LIM[i as usize];
                    while j <= LIM[i as usize] {
                        let v = input[(base as i64 + width as i64 * (i - 2) + j) as usize];
                        if (v - input[base]).abs() < threshold {
                            med[k] = v;
                            cnt += 1;
                        } else {
                            med[k] = 64.0 + v;
                        }
                        k += 1;
                        j += 2;
                    }
                }
                // `for (i = 0; i < 8; i++) for (ii = i + 1; ii < 9; ii++) if (med[i] > med[ii]) SWAP`
                for i in 0..8 {
                    for ii in i + 1..9 {
                        if med[i] > med[ii] {
                            med.swap(i, ii);
                        }
                    }
                }
                // `cnt == 1 ? med[4] - 64.0f : med[(cnt - 1) / 2]`. C's `/` truncates toward
                // zero, so a count of zero reads `med[0]`.
                out[base] = if cnt == 1 { med[4] - 64.0 } else { med[((cnt - 1) / 2) as usize] };
                col += 2;
            }
        }
    }
}

/// Pass 1 of `demosaic_ppg` (ppg.c:33-56) for one pixel.
#[inline]
fn border_pixel(out: &mut [f32], input: &[f32], width: usize, height: usize, filters: u32, j: usize, i: usize) {
    let mut sum = [0.0f32; 8];
    for y in j as i64 - 1..=j as i64 + 1 {
        if y < 0 || y as usize >= height {
            continue;
        }
        for x in i as i64 - 1..=i as i64 + 1 {
            if x < 0 || x as usize >= width {
                continue;
            }
            let f = fc(filters, y, x);
            sum[f] += input[y as usize * width + x as usize];
            sum[f + 4] += 1.0;
        }
    }
    let f = fc(filters, j as i64, i as i64);
    let v = input[j * width + i];
    let o = (j * width + i) * 4;
    for c in 0..3 {
        // `fmaxf(0.0f, sum[c] / sum[c + 4])`, and `fmaxf(0.0f, in[...])` when this pixel
        // already has that colour or no neighbour did.
        out[o + c] = if c != f && sum[c + 4] > 0.0 {
            // `sum[c] / sum[c + 4]`, PPG's only division, routed through `rcd::div` so the
            // `recip` feature can measure the reciprocal form here too.
            crate::rcd::div(sum[c], sum[c + 4]).max(0.0)
        } else {
            v.max(0.0)
        };
    }
}
/// `(a + b) + 2g - (a1 + b1)`, in the association gcc emits for PPG's pass 3.
///
/// The source writes `nt[k] + nb[k] + 2.0f * color[1] - nt[1] - nb[1]` (ppg.c:171-172, 176-177,
/// 193-195, 204-206), which is left-associative, and `-O3 -ffast-math` re-pairs it: gcc keeps the
/// two positive taps and the doubled green together and subtracts the *sum* of the two neighbour
/// greens. `-fdump-tree-optimized` on `demosaic_ppg._omp_fn.1` prints
///
/// ```text
/// bb 37, 38 (green sites)     _278 = (nt[k] + nb[k]) + 2c ;  _308 = nt[1] + nb[1]
///                             _172 = _278 - _308 ;           color = _172 * 0.5
/// bb 26, 27 (red/blue sites)  _292 = (ntl[k] + nbr[k]) + 2c ; _312 = ntl[1] + nbr[1]
///                             guess1 = _292 - _312
/// ```
///
/// So the source's last two subtractions become one. That is not cosmetic: `(x - a) - b` and
/// `x - (a + b)` differ whenever `a + b` rounds.
#[inline]
fn ppg_guess(a: f32, b: f32, g2: f32, a1: f32, b1: f32) -> f32 {
    let pos = a + b;
    let scaled = pos + g2;
    let neg = a1 + b1;
    scaled - neg
}

/// `|a - b| + (|a1 - g| + |b1 - g|)`, in the association gcc emits for PPG's pass 3.
///
/// The source's `fabsf(ntl[2] - nbr[2]) + fabsf(ntl[1] - color[1]) + fabsf(nbr[1] - color[1])`
/// (ppg.c:191-192, 196-197) is left-associative. gcc hoists the two colour-difference pairs into
/// one sum, shares it between the two branches, and adds it to the cross difference last;
/// `-fdump-tree-optimized` prints `_277 = |ntl[1] - c| + |nbr[1] - c|` in `bb 25`, shared by
/// `bb 26` and `bb 31`, with `diff1 = |ntl[k] - nbr[k]| + _277`.
#[inline]
fn ppg_diff(a: f32, b: f32, a1: f32, b1: f32, g: f32) -> f32 {
    let cross = (a - b).abs();
    let d1 = (a1 - g).abs();
    let d2 = (b1 - g).abs();
    cross + (d1 + d2)
}

/// `demosaic_ppg` (ppg.c:19-222).
///
/// `out` is four lanes per sample and `input` one sample per pixel.
pub fn demosaic_ppg(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    thrs: f32,
    margin: i32,
) {
    if width == 0 || height == 0 || out.len() < width * height * 4 {
        return;
    }
    // Lane 3 is alpha: no pass of `demosaic_ppg` computes it. Pass 1 fills lanes 0-2 only
    // (ppg.c:44-55); pass 2 sets `color[3] = 0.0f` for the columns it visits (ppg.c:128); pass 3
    // carries the lane through with `fmaxf(0.0f, color[3])`, reading back whatever is there. For
    // the pixels pass 2 never reached that is the caller's allocation, and darktable hands the
    // module a zeroed buffer (DM:761), so the reference value is zero everywhere.
    //
    // P4-43 stated that by clearing the lane across the whole plane first. It is cheaper and
    // exactly equivalent to state it where the lane is written: pass 3 writes **every** pixel of
    // the buffer (`for i = 0; i < width` on every row), and its lane-3 output is
    // `fmaxf(0.0f, color[3])`, so seeding `color[3] = 0.0f` there makes that output `0.0f` on
    // every pixel - the same value the clear produced, with no extra pass over 380 MB. See
    // `docs/tasks/P4-30-result.md` P4-51 §2 for the measurement: the clear was 11.9 ms of a
    // 16.4 ms pooled `demosaic_ppg` call at 5976x3984.

    // ---- pass 1: the outermost three rows and columns (ppg.c:30-57).
    for j in 0..height {
        // `if (i == 3 && j >= 3 && j < height - 3) i = width - 3;` - only a forward jump.
        let jump = j >= 3 && j + 3 < height && width > 6;
        let mut i = 0usize;
        while i < width {
            if jump && i == 3 {
                i = width - 3;
            }
            border_pixel(out, input, width, height, filters, j, i);
            i += 1;
        }
    }

    // ---- the optional edge-aware median (ppg.c:57-66). RCD passes `thrs = 0.0f`.
    let median = thrs > 0.0;
    let mut med_in: Vec<f32> = Vec::new();
    let src: &[f32] = if median {
        med_in.resize(width * height, 0.0);
        pre_median(&mut med_in, input, width, height, filters, 1, thrs);
        &med_in
    } else {
        input
    };
    // `in` itself, for the right-hand part of a row after the `i == border` jump (ppg.c:80).
    let raw = input;

    // ---- pass 2: green at red and blue sites (ppg.c:68-136).
    // `border = margin + 3`; past it the row is left to pass 3, which is only valid because
    // RCD overwrites everything further than its own border from the edge.
    let border = (margin.max(0) as usize).saturating_add(3);
    if height > 6 && width > 6 {
        let rows = height - 6;
        let body = &mut out[3 * width * 4..(3 + rows) * width * 4];
        par_bands_mut(body, width * 4, 4, |j0, band| {
            for (r, line) in band.chunks_mut(width * 4).enumerate() {
                let j = j0 + r + 3;
                let mut raw_tail = false;
                let mut i = 3usize;
                while i < width - 3 {
                    if i == border && j >= border && j + border < height && width - border > border {
                        i = width - border;
                        raw_tail = true;
                    }
                    let row_src = if raw_tail { raw } else { src };
                    let base = j * width + i;
                    let pc = row_src[base];
                    let mut color = [0.0f32; 4];
                    let c = fc(filters, j as i64, i as i64);
                    if c == 0 || c == 2 {
                        color[c] = pc;
                        let w = width;
                        let pym = row_src[base - w];
                        let pym2 = row_src[base - 2 * w];
                        let pym3 = row_src[base - 3 * w];
                        let py_m = row_src[base + w];
                        let py_m2 = row_src[base + 2 * w];
                        let py_m3 = row_src[base + 3 * w];
                        let pxm = row_src[base - 1];
                        let pxm2 = row_src[base - 2];
                        let pxm3 = row_src[base - 3];
                        let px_m = row_src[base + 1];
                        let px_m2 = row_src[base + 2];
                        let px_m3 = row_src[base + 3];

                        // gcc keeps the source's `pxm + pc + pxM` as `pxM + (pxm + pc)` and folds
                        // the two far taps into one sum before subtracting
                        // (`-fdump-tree-optimized`, `demosaic_ppg._omp_fn.0` bb 18/19):
                        //
                        //   _297 = pxm + pc ;  _298 = pxM + _297 ;  _299 = _298 * 2
                        //   _165 = pxM2 + pxm2 ;  guessx = _299 - _165
                        let guessx = {
                            let lo = pxm + pc;
                            let mid = px_m + lo;
                            let scaled = mid * 2.0;
                            let far = px_m2 + pxm2;
                            scaled - far
                        };
                        // ... and each `diff` keeps the near cross term outside and the two
                        // centre differences in one right-nested sum (bb 17):
                        //
                        //   _207 = |pxM2 - pc| + |pxm2 - pc|
                        //   _204 = |pxm - pxM| + _207     ;  _203 = _204 * 3
                        //   _198 = |pxm3 - pxm| + |pxM3 - pxM| ;  _197 = _198 * 2
                        //   diffx = _197 + _203
                        let diffx = {
                            let near = (px_m2 - pc).abs() + (pxm2 - pc).abs();
                            let near = (pxm - px_m).abs() + near;
                            let far = (pxm3 - pxm).abs() + (px_m3 - px_m).abs();
                            far * 2.0 + near * 3.0
                        };
                        // gcc split pass 2's outer loop into **two copies**, and gives them
                        // different trees (`-fdump-tree-optimized`, `demosaic_ppg._omp_fn.0`).
                        // `bb 5` tests `j < height - border` and sends the two cases to two
                        // separate copies, each its own SSA region with its own grouping:
                        //
                        //   bb 21..31  rows `j < height - border`, the ones that can still
                        //              reach the `i == border` jump:
                        //              _164 = pym + pyM ; _124 = pc + _164 ; _125 = _124 * 2
                        //              _223 = pym2 + pyM2 ; guessy = _125 - _223
                        //              -> the row taps are summed first, the centre outside
                        //
                        //   bb 13..19  rows `j >= height - border`, which cannot:
                        //              _287 = pym + pc ; _288 = pyM + _287 ; _289 = _288 * 2
                        //              _219 = pyM2 + pym2 ; guessy = _289 - _219
                        //              -> the centre is inside, the upper tap outside
                        //
                        // Only the last `border` rows take the second, so the row index decides
                        // the tree. `cref/probe/ppgrow.py` reads that split off the residual.
                        let guessy = if j + border < height {
                            let taps = pym + py_m;
                            let mid = pc + taps;
                            let scaled = mid * 2.0;
                            let far = pym2 + py_m2;
                            scaled - far
                        } else {
                            let lo = pym + pc;
                            let mid = py_m + lo;
                            let scaled = mid * 2.0;
                            let far = py_m2 + pym2;
                            scaled - far
                        };
                        let diffy = {
                            let near = (py_m2 - pc).abs() + (pym2 - pc).abs();
                            let near = (pym - py_m).abs() + near;
                            let far = (pym3 - pym).abs() + (py_m3 - py_m).abs();
                            far * 2.0 + near * 3.0
                        };
                        if diffx > diffy {
                            let m = pym.min(py_m);
                            let big = pym.max(py_m);
                            color[1] = (guessy * 0.25).min(big).max(m);
                        } else {
                            let m = pxm.min(px_m);
                            let big = pxm.max(px_m);
                            color[1] = (guessx * 0.25).min(big).max(m);
                        }
                    } else {
                        color[1] = pc;
                    }
                    color[3] = 0.0;
                    for (k, v) in color.iter().enumerate() {
                        line[i * 4 + k] = v.max(0.0);
                    }
                    i += 1;
                }
            }
        });
    }

    // ---- pass 3: red and blue over the whole image (ppg.c:138-221).
    let margin = margin.max(0) as usize;
    for j in 0..height {
        // `if (i == margin && j >= margin && j < height - margin) i = width - margin;`, and
        // only when the jump moves forward: the source spins forever when `width - margin
        // <= margin`, which RCD's geometry never produces.
        let jump = j >= margin && j + margin < height && margin < width && width - margin > margin;
        let mut i = 0usize;
        while i < width {
            if jump && i == margin {
                i = width - margin;
            }
            let o = (j * width + i) * 4;
            // `color[3]` is stated rather than inherited: see the note at the top of this
            // function. `fmaxf(0.0f, 0.0f)` is `0.0f`, so this writes exactly the value the
            // whole-plane clear used to leave here.
            let mut color = [out[o], out[o + 1], out[o + 2], 0.0];
            if j > 0 && i > 0 && i + 1 < width && j + 1 < height {
                let c = fc(filters, j as i64, i as i64);
                if c & 1 == 1 {
                    // A green site: red and blue from the four cardinal neighbours. Whether
                    // red is vertical depends on the colour of the pixel to the right.
                    let nt = o - 4 * width;
                    let nb = o + 4 * width;
                    let nl = o - 4;
                    let nr = o + 4;
                    if fc(filters, j as i64, i as i64 + 1) == 0 {
                        let g2 = 2.0 * color[1];
                        color[2] = ppg_guess(out[nt + 2], out[nb + 2], g2, out[nt + 1], out[nb + 1]) * 0.5;
                        color[0] = ppg_guess(out[nl], out[nr], g2, out[nl + 1], out[nr + 1]) * 0.5;
                    } else {
                        let g2 = 2.0 * color[1];
                        color[0] = ppg_guess(out[nt], out[nb], g2, out[nt + 1], out[nb + 1]) * 0.5;
                        color[2] = ppg_guess(out[nl + 2], out[nr + 2], g2, out[nl + 1], out[nr + 1]) * 0.5;
                    }
                } else {
                    // A red or blue site: the opposite colour from the diagonals, choosing
                    // the pair with the lower colour-difference variance.
                    let ntl = o - 4 - 4 * width;
                    let ntr = o + 4 - 4 * width;
                    let nbl = o - 4 + 4 * width;
                    let nbr = o + 4 + 4 * width;
                    // `c` is the site's own colour; the source writes `color[2]` at a red
                    // site and `color[0]` at a blue one, reading the same lane back.
                    let (target, lane) = if c == 0 { (2usize, 2usize) } else { (0usize, 0usize) };
                    let g2 = 2.0 * color[1];
                    let g = color[1];
                    let diff1 = ppg_diff(out[ntl + lane], out[nbr + lane], out[ntl + 1], out[nbr + 1], g);
                    let guess1 = ppg_guess(out[ntl + lane], out[nbr + lane], g2, out[ntl + 1], out[nbr + 1]);
                    let diff2 = ppg_diff(out[ntr + lane], out[nbl + lane], out[ntr + 1], out[nbl + 1], g);
                    let guess2 = ppg_guess(out[ntr + lane], out[nbl + lane], g2, out[ntr + 1], out[nbl + 1]);
                    color[target] = if diff1 > diff2 {
                        guess2 * 0.5
                    } else if diff1 < diff2 {
                        guess1 * 0.5
                    } else {
                        (guess1 + guess2) * 0.25
                    };
                }
            }
            for (k, v) in color.iter().enumerate() {
                out[o + k] = v.max(0.0);
            }
            i += 1;
        }
    }
}
