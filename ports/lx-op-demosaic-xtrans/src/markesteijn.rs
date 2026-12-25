// Transcribed from darktable xtrans.c, GPL-3.0-or-later.
use crate::{fc, vng::linear_pixel, XTrans, BORDER, TILESIZE as TS};
pub(crate) const N: usize = (TS * TS) as usize;
const ORTH: [i32; 12] = [1, 0, 0, 1, -1, 0, 0, -1, 1, 0, 0, 1];
const PATT: [[i32; 16]; 2] = [
    [0, 1, 0, -1, 2, 0, -1, 0, 1, 1, 1, -1, 0, 0, 0, 0],
    [0, 1, 0, -2, 1, 0, -2, 0, 1, 1, -2, -2, 1, -1, -1, 1],
];
type Hex = [[[i32; 8]; 3]; 3];
pub(crate) fn hexmap(pattern: &XTrans) -> (Hex, i32, i32) {
    let mut hex = [[[0; 8]; 3]; 3];
    let (mut sgrow, mut sgcol) = (0, 0);
    for row in 0..3 {
        for col in 0..3 {
            let g = usize::from(fc(pattern, row, col) == 1);
            let mut ng = 0;
            for d in (0..10).step_by(2) {
                if fc(pattern, row + ORTH[d], col + ORTH[d + 2]) == 1 {
                    ng = 0;
                } else {
                    ng += 1;
                }
                if ng == 4 {
                    sgrow = row;
                    sgcol = col;
                }
                if ng == g + 1 {
                    for c in 0..8 {
                        let v = ORTH[d] * PATT[g][c * 2] + ORTH[d + 1] * PATT[g][c * 2 + 1];
                        let h = ORTH[d + 2] * PATT[g][c * 2] + ORTH[d + 3] * PATT[g][c * 2 + 1];
                        hex[row as usize][col as usize][c ^ (g * 2 & d)] = h + v * TS;
                    }
                }
            }
        }
    }
    (hex, sgrow, sgcol)
}
fn hex_at(hex: &Hex, row: i32, col: i32) -> [i32; 8] {
    hex[row.rem_euclid(3) as usize][col.rem_euclid(3) as usize]
}
pub(crate) fn offset(p: usize, delta: i32) -> usize {
    (p as i32 + delta) as usize
}
pub(crate) fn sq(x: f32) -> f32 {
    x * x
}
fn mirror(n: i32, size: i32) -> i32 {
    if n >= size {
        2 * size - n - 2
    } else {
        n.abs()
    }
}

/// Full-resolution core, including the linear border interpolation.
/// The CFA matrix is phased to the supplied image's origin.
/// Width and height must be at least 24; the caller handles smaller ROIs.
pub fn markesteijn_1pass(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
) {
    markesteijn::<1>(out, input, width, height, pattern);
}

/// Three-pass full-resolution core with the 17-pixel linear border.
/// The CFA matrix is phased to the supplied image's origin.
/// Width and height must be at least 24; the caller handles smaller ROIs.
pub fn markesteijn_3pass(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
) {
    markesteijn::<3>(out, input, width, height, pattern);
}

fn recalculate_green(
    rgb: &mut [Vec<[f32; 3]>],
    p: usize,
    color: usize,
    hex: [i32; 8],
    solitary_green_row: bool,
    min: f32,
    max: f32,
) {
    for (direction, &delta) in hex[3..6].iter().enumerate() {
        let r = &mut rgb[(direction + 1) ^ usize::from(solitary_green_row)];
        let near = r[offset(p, delta)];
        let far = r[offset(p, -2 * delta)];
        // Shipped GIMPLE val_1526, val_1577 and val_1628.
        let val = (far[1] - 2.0 * near[color]) + ((2.0 * near[1] + 3.0 * r[p][color]) - far[color]);
        r[p][1] = (val * (1.0 / 3.0)).max(min).min(max);
    }
}

pub(crate) struct Tile {
    pub top: i32,
    pub left: i32,
    pub mrow: i32,
    pub mcol: i32,
}

impl Tile {
    fn position(&self, row: i32, col: i32) -> usize {
        ((row - self.top) * TS + col - self.left) as usize
    }

    pub(crate) fn sample(
        &self,
        rgb: &mut [[f32; 3]],
        mut mosaic: Option<&mut [f32]>,
        input: &[f32],
        w: i32,
        h: i32,
        pattern: &XTrans,
    ) {
        let Self {
            top,
            left,
            mrow,
            mcol,
        } = *self;
        let pos = |row, col| self.position(row, col);
        let fdc = mosaic.is_some();
        let sample = |r, c| {
            let value = input[(r * w + c) as usize];
            if fdc {
                value
            } else {
                value.max(0.0)
            }
        };
        for row in top..mrow {
            for col in left..mcol {
                let c = fc(pattern, row, col);
                let value = if (0..h).contains(&row) && (0..w).contains(&col) {
                    sample(row, col)
                } else {
                    let (cy, cx) = (mirror(row, h), mirror(col, w));
                    if c == fc(pattern, cy, cx) {
                        sample(cy, cx)
                    } else {
                        let (mut sum, mut count) = (0.0, 0);
                        for y in row - 1..=row + 1 {
                            for x in col - 1..=col + 1 {
                                let (yy, xx) = (mirror(y, h), mirror(x, w));
                                if fc(pattern, yy, xx) == c {
                                    sum += sample(yy, xx);
                                    count += 1;
                                }
                            }
                        }
                        sum / count as f32
                    }
                };
                let p = pos(row, col);
                rgb[p] = [0.0; 3];
                rgb[p][c] = value;
                if let Some(mosaic) = &mut mosaic {
                    mosaic[p] = value;
                }
            }
        }
    }

    pub(crate) fn interpolate<const PASSES: usize, const FDC: bool>(
        &self,
        rgb: &mut [Vec<[f32; 3]>],
        gmin: &mut [f32],
        gmax: &mut [f32],
        pattern: &XTrans,
        (hex, sgrow, sgcol): &(Hex, i32, i32),
    ) {
        let Self {
            top,
            left,
            mrow,
            mcol,
        } = *self;
        let (sgrow, sgcol) = (*sgrow, *sgcol);
        let pos = |row, col| self.position(row, col);
        let ndir = rgb.len();
        let (pad_rb, pad_g22) = if PASSES == 1 { (6, 8) } else { (5, 4) };
        let (base, copies) = rgb.split_at_mut(1);
        for candidate in &mut copies[..3] {
            candidate.copy_from_slice(&base[0]);
        }
        // Green bounds for adjacent red/blue pairs. Preserve C's mutable loop counters.
        let mut row = top + 3;
        while row < mrow - 3 {
            let (mut min, mut max) = (f32::MAX, 0.0f32);
            let mut col = left + 3;
            while col < mcol - 3 {
                if fc(pattern, row, col) == 1 {
                    min = f32::MAX;
                    max = 0.0;
                    col += 1;
                    continue;
                }
                let p = pos(row, col);
                if max == 0.0 {
                    for delta in &hex_at(hex, row, col)[..6] {
                        let val = rgb[0][offset(p, *delta)][1];
                        min = min.min(val);
                        max = max.max(val);
                    }
                }
                gmin[p] = min;
                gmax[p] = max;
                match (row - sgrow) % 3 {
                    1 => {
                        if row < mrow - 4 {
                            row += 1;
                            col -= 1;
                        }
                    }
                    2 => {
                        min = f32::MAX;
                        max = 0.0;
                        col += 2;
                        if col < mcol - 4 && row > top + 3 {
                            row -= 1;
                        }
                    }
                    _ => {}
                }
                col += 1;
            }
            row += 1;
        }
        for row in top + 3..mrow - 3 {
            for col in left + 3..mcol - 3 {
                let f = fc(pattern, row, col);
                if f == 1 {
                    continue;
                }
                let p = pos(row, col);
                let hx = hex_at(hex, row, col);
                let px = |delta: i32, c: usize| rgb[0][offset(p, delta)][c];
                let mut color = [0.0; 4];
                color[0] = 0.6796875 * (px(hx[1], 1) + px(hx[0], 1))
                    - 0.1796875 * (px(2 * hx[1], 1) + px(2 * hx[0], 1));
                color[1] = 0.87109375 * px(hx[3], 1)
                    + px(hx[2], 1) * 0.13
                    + 0.359375 * (px(0, f) - px(-hx[2], f));
                for c in 0..2 {
                    let k = hx[4 + c];
                    color[2 + c] = 0.640625 * px(k, 1)
                        + 0.359375 * px(-2 * k, 1)
                        + 0.12890625 * (2.0 * px(0, f) - px(3 * k, f) - px(-3 * k, f));
                }
                for c in 0..4 {
                    let limit = if FDC && color[c] <= gmin[p] {
                        gmin[p]
                    } else {
                        color[c].max(gmin[p]).min(gmax[p])
                    };
                    rgb[c ^ usize::from((row - sgrow) % 3 == 0)][p][1] = limit;
                }
            }
        }
        for pass in 0..PASSES {
            if pass == 1 {
                let (first, refined) = rgb.split_at_mut(4);
                for (src, dst) in first.iter().zip(refined) {
                    dst.copy_from_slice(src);
                }
            }
            let active = if pass == 0 { 0 } else { 4 };
            let rgb = &mut rgb[active..];
            if pass != 0 {
                for row in top + 6..mrow - 6 {
                    for col in left + 6..mcol - 6 {
                        let f = fc(pattern, row, col);
                        if f != 1 {
                            let p = pos(row, col);
                            recalculate_green(
                                rgb,
                                p,
                                f,
                                hex_at(hex, row, col),
                                (row - sgrow) % 3 == 0,
                                gmin[p],
                                gmax[p],
                            );
                        }
                    }
                }
            }
            // Red and blue at solitary greens.
            for row in ((top - sgrow + pad_rb + 2) / 3 * 3 + sgrow..mrow - pad_rb).step_by(3) {
                for col in ((left - sgcol + pad_rb + 2) / 3 * 3 + sgcol..mcol - pad_rb).step_by(3) {
                    let p = pos(row, col);
                    let mut hcolor = fc(pattern, row, col + 1);
                    let mut diff = [0.0; 6];
                    let mut color = [[0.0; 6]; 2];
                    let (mut i, mut dir) = (1, 0);
                    for d in 0..6 {
                        let mut terms = [[0.0; 2]; 2];
                        for c in 0..2 {
                            let r = &rgb[dir];
                            let (a, b) = (offset(p, i << c), offset(p, -(i << c)));
                            let g = 2.0 * r[p][1] - r[a][1] - r[b][1];
                            color[usize::from(hcolor != 0)][d] = (r[a][hcolor] + r[b][hcolor]) + g;
                            if d > 1 {
                                let chroma = if d % 2 == 0 {
                                    ((r[a][1] + r[b][hcolor]) - r[a][hcolor]) - r[b][1]
                                } else {
                                    (r[a][1] - r[b][1]) + (r[b][hcolor] - r[a][hcolor])
                                };
                                terms[c as usize] = [sq(chroma), sq(g)];
                            }
                            hcolor ^= 2;
                        }
                        if d > 1 {
                            let [[chroma_near, green_near], [chroma_far, green_far]] = terms;
                            // Markesteijn's even direction reduces lanes [far
                            // chroma, far green, near green, near chroma] with
                            // movhlps/addps and a final horizontal addition.
                            diff[d] = if !FDC && d % 2 == 0 {
                                (chroma_far + green_near) + (green_far + chroma_near)
                            } else {
                                (chroma_near + chroma_far) + (green_near + green_far)
                            };
                        }
                        if d < 2 || d & 1 != 0 {
                            let choice = d - usize::from(d > 1 && diff[d - 1] < diff[d]);
                            rgb[dir][p][0] = color[0][choice] / 2.0;
                            rgb[dir][p][2] = color[1][choice] / 2.0;
                            dir += 1;
                        }
                        i ^= TS ^ 1;
                        hcolor ^= 2;
                    }
                }
            }
            for row in top + pad_rb..mrow - pad_rb {
                for col in left + pad_rb..mcol - pad_rb {
                    let f = 2 - fc(pattern, row, col);
                    if f == 1 {
                        continue;
                    }
                    let p = pos(row, col);
                    let c = if (row - sgrow) % 3 != 0 { TS } else { 1 };
                    let h = 3 * (c ^ TS ^ 1);
                    for (d, r) in rgb.iter_mut().take(4).enumerate() {
                        let g = |delta: i32| r[offset(p, delta)][1];
                        let i = if d > 1
                            || ((d as i32 ^ c) & 1) != 0
                            || (g(0) - g(c)).abs() + (g(0) - g(-c)).abs()
                                < 2.0 * ((g(0) - g(h)).abs() + (g(0) - g(-h)).abs())
                        {
                            c
                        } else {
                            h
                        };
                        // GCC groups the two neighbor greens (GIMPLE _3158, _3143).
                        r[p][f] = (r[offset(p, i)][f] + r[offset(p, -i)][f] + 2.0 * g(0)
                            - (g(i) + g(-i)))
                            / 2.0;
                    }
                }
            }
            for row in top + pad_g22..mrow - pad_g22 {
                if (row - sgrow) % 3 == 0 {
                    continue;
                }
                for col in left + pad_g22..mcol - pad_g22 {
                    if (col - sgcol) % 3 == 0 {
                        continue;
                    }
                    let p = pos(row, col);
                    let hx = hex_at(hex, row, col);
                    // C advances the hex index by two and the RGB pointer by one.
                    for (d, r) in rgb.iter_mut().take(ndir / 2).enumerate() {
                        let (a, b) = (offset(p, hx[d * 2]), offset(p, hx[d * 2 + 1]));
                        if hx[d * 2] + hx[d * 2 + 1] != 0 {
                            // Shipped lowering: GIMPLE g_542, _1184, _1185.
                            let g = if FDC {
                                (3.0 * r[p][1] - r[b][1]) - 2.0 * r[a][1]
                            } else {
                                3.0 * r[p][1] - (2.0 * r[a][1] + r[b][1])
                            };
                            for c in [0, 2] {
                                r[p][c] = (2.0 * r[a][c] + r[b][c] + g) * (1.0 / 3.0);
                            }
                        } else {
                            let g = if FDC {
                                2.0 * r[p][1] - (r[a][1] + r[b][1])
                            } else {
                                2.0 * r[p][1] - r[a][1] - r[b][1]
                            };
                            for c in [0, 2] {
                                r[p][c] = (r[a][c] + r[b][c] + g) / 2.0;
                            }
                        }
                    }
                    if FDC {
                        for c in [0, 2] {
                            let diagonal = (rgb[0][p][c] + rgb[1][p][c]) * 0.5;
                            rgb[2][p][c] = diagonal;
                            rgb[3][p][c] = diagonal;
                        }
                    }
                }
            }
        }
    }
}

fn markesteijn<const PASSES: usize>(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
) {
    assert!(width >= 24 && height >= 24);
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), width * height * 4);
    let (w, h) = (width as i32, height as i32);
    let hex = hexmap(pattern);
    let (ndir, pad_tile, pad_yuv) = if PASSES == 1 {
        (4, BORDER, 8)
    } else {
        (8, 17, 13)
    };
    let stride = (TS - 2 * pad_tile) as usize;
    // Split long tile rows too. This avoids leaving the last width of tiles
    // to one worker, even when height is an exact multiple of the step.
    let mut jobs = Vec::new();
    let span = stride * 16;
    for (ty, band) in out.chunks_mut(stride * width * 4).enumerate() {
        let mut rows: Vec<_> = band.chunks_mut(width * 4).collect();
        for x in (0..width).step_by(span) {
            let n = (width - x).min(span) * 4;
            let dst: Vec<_> = rows.iter_mut().map(|row| {
                let (a, b) = std::mem::take(row).split_at_mut(n);
                *row = b;
                a
            }).collect();
            jobs.push(((ty * stride) as i32, x as i32, dst));
        }
    }
    lx_par::par_bands_mut(&mut jobs, 1, 1, |_, jobs| {
        let mut rgb = vec![vec![[0.0; 3]; N]; ndir];
        let mut gmin = vec![0.0; N];
        let mut gmax = vec![0.0; N];
        let mut drv = vec![vec![0.0; N]; ndir];
        let mut yuv = vec![[0.0; 3]; N];
        let mut limits = vec![0.0; N];
        let mut homo = vec![vec![0u8; N]; ndir];
        for (y, x, rows) in jobs {
            let top = *y - pad_tile;
            let stop = (*x + span as i32).min(w) - pad_tile;
            for left in (*x - pad_tile..stop).step_by(stride) {
                let mrow = (top + TS).min(h + pad_tile);
                let mcol = (left + TS).min(w + pad_tile);
                let tile = Tile {
                    top,
                    left,
                    mrow,
                    mcol,
                };
                if top >= 0 && left >= 0 && top + TS <= h && left + TS <= w {
                    // Complete interior tiles need neither mirror interpolation
                    // nor a zero pass. Precompute the six repeating CFA lanes.
                    let start = left as usize % 6;
                    for (dy, dst) in rgb[0].chunks_exact_mut(TS as usize).enumerate() {
                        let y = top as usize + dy;
                        let line = &input[y * width + left as usize..][..TS as usize];
                        let lanes: [usize; 6] = std::array::from_fn(|i| pattern[y % 6][(start + i) % 6] as usize);
                        for (i, (pixel, &value)) in dst.iter_mut().zip(line).enumerate() {
                            *pixel = [0.0; 3];
                            pixel[lanes[i % 6]] = value.max(0.0);
                        }
                    }
                } else {
                    rgb[0].fill([0.0; 3]);
                    tile.sample(&mut rgb[0], None, input, w, h, pattern);
                }
                gmin.fill(0.0);
                gmax.fill(0.0);
                tile.interpolate::<PASSES, false>(&mut rgb, &mut gmin, &mut gmax, pattern, &hex);
                let (mr, mc) = (mrow - top, mcol - left);
                let pad_drv = pad_yuv + 1;
                let drv_cols = mc - 2 * pad_drv;
                for d in 0..ndir {
                    let f = [1, TS, TS + 1, TS - 1][d % 4];
                    for row in pad_yuv..mr - pad_yuv {
                        for col in pad_yuv..mc - pad_yuv {
                            let p = (row * TS + col) as usize;
                            let rx = rgb[d][p];
                            // GCC vectorizes pairs/quads and reassociates Y; scalar tail keeps source order.
                            let y = if col - pad_yuv < (mc - 2 * pad_yuv) / 2 * 2 {
                                0.0593 * rx[2] + 0.6780 * rx[1] + 0.2627 * rx[0]
                            } else {
                                0.2627 * rx[0] + 0.6780 * rx[1] + 0.0593 * rx[2]
                            };
                            yuv[p] = [y, (rx[2] - y) * 0.56433, (rx[0] - y) * 0.67815];
                        }
                    }
                    for row in pad_drv..mr - pad_drv {
                        for col in pad_drv..mc - pad_drv {
                            let p = (row * TS + col) as usize;
                            let before = yuv[offset(p, -f)];
                            let after = yuv[offset(p, f)];
                            let col_index = col - pad_drv;
                            // The two-lane GCC epilogue groups the neighbors and
                            // adds Pr/Pb before Y (GIMPLE vect__2382.3845).
                            drv[d][p] = if (drv_cols / 4 * 4..drv_cols / 2 * 2).contains(&col_index) {
                                let delta = |c| sq(2.0 * yuv[p][c] - (after[c] + before[c]));
                                delta(2) + delta(1) + delta(0)
                            } else {
                                let delta = |c| sq(2.0 * yuv[p][c] - after[c] - before[c]);
                                delta(0) + delta(1) + delta(2)
                            };
                        }
                    }
                }
                // Each cell consumed by the 5x5 window is overwritten below:
                // pad_homo == pad_tile - 2 for both pass counts.
                debug_assert_eq!(pad_drv + 1, pad_tile - 2);
                let pad_homo = pad_drv + 1;
                for row in pad_homo..mr - pad_homo {
                    for col in pad_homo..mc - pad_homo {
                        let p = (row * TS + col) as usize;
                        limits[p] = drv.iter().fold(f32::MAX, |a, d| a.min(d[p])) * 8.0;
                    }
                }
                // Walk contiguous derivative rows so adjacent homogeneity counts
                // can be computed together without gathers from different directions.
                let cols = (mc - 2 * pad_homo).max(0) as usize;
                for (derivatives, scores) in drv.iter().zip(&mut homo) {
                    for row in pad_homo..mr - pad_homo {
                        let p = (row * TS + pad_homo) as usize;
                        let previous = p - TS as usize - 1;
                        let current = p - 1;
                        let next = p + TS as usize - 1;
                        let above = derivatives[previous..previous + cols + 2].windows(3);
                        let center = derivatives[current..current + cols + 2].windows(3);
                        let below = derivatives[next..next + cols + 2].windows(3);
                        for ((score, &limit), ((a, b), c)) in scores[p..p + cols]
                            .iter_mut()
                            .zip(&limits[p..p + cols])
                            .zip(above.zip(center).zip(below))
                        {
                            let count = |taps: &[f32]| {
                                u8::from(taps[0] <= limit)
                                    + u8::from(taps[1] <= limit)
                                    + u8::from(taps[2] <= limit)
                            };
                            *score = count(a) + count(b) + count(c);
                        }
                    }
                }
                let columns = (pad_tile - 2) as usize..(mc - pad_tile + 2) as usize;
                let mut vertical = [[0u8; TS as usize]; 8];
                for (values, sum) in homo.iter().zip(&mut vertical) {
                    for row in pad_tile - 2..pad_tile + 3 {
                        let start = (row * TS) as usize;
                        for col in columns.clone() {
                            sum[col] += values[start + col];
                        }
                    }
                }
                for row in pad_tile..mr - pad_tile {
                    let mut row_sums = [[0u8; 8]; TS as usize];
                    for (d, (values, sum)) in homo.iter().zip(&mut vertical).enumerate() {
                        if row != pad_tile {
                            let leave = ((row - 3) * TS) as usize;
                            let enter = ((row + 2) * TS) as usize;
                            for col in columns.clone() {
                                sum[col] = sum[col] - values[leave + col] + values[enter + col];
                            }
                        }
                        let first = pad_tile as usize;
                        let last = (mc - pad_tile) as usize;
                        let mut window = sum[first - 2..first + 3].iter().sum::<u8>();
                        row_sums[first][d] = window;
                        for col in first + 1..last {
                            window = window - sum[col - 3] + sum[col + 2];
                            row_sums[col][d] = window;
                        }
                    }
                    for col in pad_tile..mc - pad_tile {
                        let p = (row * TS + col) as usize;
                        let mut hm = row_sums[col as usize];
                        let hm = &mut hm[..ndir];
                        let mut maxval = *hm.iter().max().unwrap();
                        maxval -= maxval >> 3;
                        for d in 0..ndir - 4 {
                            if hm[d] < hm[d + 4] {
                                hm[d] = 0;
                            } else if hm[d] > hm[d + 4] {
                                hm[d + 4] = 0;
                            }
                        }
                        let mut avg = [0.0; 4];
                        for d in 0..ndir {
                            if hm[d] >= maxval {
                                for c in 0..3 {
                                    avg[c] += rgb[d][p][c];
                                }
                                avg[3] += 1.0;
                            }
                        }
                        let band = &mut rows[(row - pad_tile) as usize];
                        let dest = 4 * (col + left - *x) as usize;
                        for c in 0..3 {
                            band[dest + c] = (avg[c] * (1.0 / avg[3])).max(0.0);
                        }
                    }
                }
            }
        }
    });
    linear_border(out, input, w, h, pattern, pad_tile);
}

// vng.c:20-141, only the linear interpolation invoked at the Markesteijn border.
fn linear_border(out: &mut [f32], input: &[f32], w: i32, h: i32, pattern: &XTrans, border: i32) {
    let row_size = 4 * w as usize;
    lx_par::par_bands_mut(out, row_size, 8, |start, band| {
        for (offset, output) in band.chunks_exact_mut(row_size).enumerate() {
            let row = (start + offset) as i32;
            let mut render = |col: i32| {
                let edge = row == 0 || row == h - 1 || col == 0 || col == w - 1;
                let p = col as usize * 4;
                output[p..p + 3].copy_from_slice(&linear_pixel(input, w, h, pattern, row, col));
                if !edge {
                    output[p + 3] = output[p + 3].max(0.0);
                }
            };
            if row < border || row >= h - border || w <= 2 * border {
                (0..w).for_each(render);
            } else {
                (0..border).chain(w - border..w).for_each(&mut render);
            }
        }
    });
}
