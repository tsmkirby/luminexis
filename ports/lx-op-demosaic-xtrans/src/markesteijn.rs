// Transcribed from darktable xtrans.c, GPL-3.0-or-later.
use crate::{fc, vng::linear_pixel, XTrans, BORDER, TILESIZE as TS};
const N: usize = (TS * TS) as usize;
const ORTH: [i32; 12] = [1, 0, 0, 1, -1, 0, 0, -1, 1, 0, 0, 1];
const PATT: [[i32; 16]; 2] = [
    [0, 1, 0, -1, 2, 0, -1, 0, 1, 1, 1, -1, 0, 0, 0, 0],
    [0, 1, 0, -2, 1, 0, -2, 0, 1, 1, -2, -2, 1, -1, -1, 1],
];
type Hex = [[[i32; 8]; 3]; 3];
fn hexmap(pattern: &XTrans) -> (Hex, i32, i32) {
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
fn offset(p: usize, delta: i32) -> usize {
    (p as i32 + delta) as usize
}
fn sq(x: f32) -> f32 {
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
    markesteijn(out, input, width, height, pattern, 1);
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
    markesteijn(out, input, width, height, pattern, 3);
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

fn markesteijn(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
    passes: usize,
) {
    assert!(width >= 24 && height >= 24);
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), width * height * 4);
    let (w, h) = (width as i32, height as i32);
    let (hex, sgrow, sgcol) = hexmap(pattern);
    let (ndir, pad_tile, pad_rb, pad_g22, pad_yuv) = if passes == 1 {
        (4, BORDER, 6, 8, 8)
    } else {
        (8, 17, 5, 4, 13)
    };
    let stride = (TS - 2 * pad_tile) as usize;
    let sample = |r: i32, c: i32| input[(r * w + c) as usize].max(0.0);
    let render_band = |tile_row: usize, band: &mut [f32]| {
        let top = (tile_row * stride) as i32 - pad_tile;
        for left in (-pad_tile..w - pad_tile).step_by(stride) {
            let mrow = (top + TS).min(h + pad_tile);
            let mcol = (left + TS).min(w + pad_tile);
            let pos = |r: i32, c: i32| ((r - top) * TS + c - left) as usize;
            let mut rgb = vec![vec![[0.0; 3]; N]; ndir];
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
                    rgb[0][pos(row, col)][c] = value;
                }
            }
            let (base, copies) = rgb.split_at_mut(1);
            for candidate in &mut copies[..3] {
                candidate.copy_from_slice(&base[0]);
            }
            // Green bounds for adjacent red/blue pairs. Preserve C's mutable loop counters.
            let mut gmin = vec![0.0; N];
            let mut gmax = vec![0.0; N];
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
                        for delta in &hex_at(&hex, row, col)[..6] {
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
                    let hx = hex_at(&hex, row, col);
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
                        rgb[c ^ usize::from((row - sgrow) % 3 == 0)][p][1] =
                            color[c].max(gmin[p]).min(gmax[p]);
                    }
                }
            }
            for pass in 0..passes {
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
                                    hex_at(&hex, row, col),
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
                    for col in
                        ((left - sgcol + pad_rb + 2) / 3 * 3 + sgcol..mcol - pad_rb).step_by(3)
                    {
                        let p = pos(row, col);
                        let mut hcolor = fc(pattern, row, col + 1);
                        let mut diff = [0.0; 6];
                        let mut color = [[0.0; 6]; 2];
                        let (mut i, mut dir) = (1, 0);
                        for d in 0..6 {
                            for c in 0..2 {
                                let r = &rgb[dir];
                                let (a, b) = (offset(p, i << c), offset(p, -(i << c)));
                                let g = 2.0 * r[p][1] - r[a][1] - r[b][1];
                                color[usize::from(hcolor != 0)][d] =
                                    (r[a][hcolor] + r[b][hcolor]) + g;
                                if d > 1 {
                                    diff[d] +=
                                        sq(r[a][1] - r[b][1] - r[a][hcolor] + r[b][hcolor]) + sq(g);
                                }
                                hcolor ^= 2;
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
                        let hx = hex_at(&hex, row, col);
                        // C advances the hex index by two and the RGB pointer by one.
                        for (d, r) in rgb.iter_mut().take(ndir / 2).enumerate() {
                            let (a, b) = (offset(p, hx[d * 2]), offset(p, hx[d * 2 + 1]));
                            if hx[d * 2] + hx[d * 2 + 1] != 0 {
                                // Shipped lowering: GIMPLE g_542, _1184, _1185.
                                let g = 3.0 * r[p][1] - (2.0 * r[a][1] + r[b][1]);
                                for c in [0, 2] {
                                    r[p][c] = (2.0 * r[a][c] + r[b][c] + g) * (1.0 / 3.0);
                                }
                            } else {
                                let g = 2.0 * r[p][1] - r[a][1] - r[b][1];
                                for c in [0, 2] {
                                    r[p][c] = (r[a][c] + r[b][c] + g) / 2.0;
                                }
                            }
                        }
                    }
                }
            }
            let (mr, mc) = (mrow - top, mcol - left);
            let mut drv = vec![vec![0.0; N]; ndir];
            let pad_drv = pad_yuv + 1;
            let drv_cols = mc - 2 * pad_drv;
            for d in 0..ndir {
                let f = [1, TS, TS + 1, TS - 1][d % 4];
                let mut yuv = vec![[0.0; 3]; N];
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
            let mut homo = vec![vec![0; N]; ndir];
            let pad_homo = pad_drv + 1;
            for row in pad_homo..mr - pad_homo {
                for col in pad_homo..mc - pad_homo {
                    let p = (row * TS + col) as usize;
                    let tr = drv.iter().fold(f32::MAX, |a, d| a.min(d[p])) * 8.0;
                    for d in 0..ndir {
                        for v in -1..=1 {
                            for h in -1..=1 {
                                homo[d][p] += u8::from(drv[d][offset(p, v * TS + h)] <= tr);
                            }
                        }
                    }
                }
            }
            for row in pad_tile..mr - pad_tile {
                for col in pad_tile..mc - pad_tile {
                    let p = (row * TS + col) as usize;
                    let mut hm = [0u8; 8];
                    let hm = &mut hm[..ndir];
                    for d in 0..ndir {
                        for v in -2..=2 {
                            for h in -2..=2 {
                                hm[d] += homo[d][offset(p, v * TS + h)];
                            }
                        }
                    }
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
                    let dest = 4 * ((row - pad_tile) * w + col + left) as usize;
                    for c in 0..3 {
                        band[dest + c] = (avg[c] * (1.0 / avg[3])).max(0.0);
                    }
                }
            }
        }
    };
    // Full output bands are disjoint; the remainder owns the last partial tile row.
    let group = stride * width * 4;
    let complete = out.len() / group;
    let (full, tail) = out.split_at_mut(complete * group);
    lx_par::par_bands_mut(full, group, 1, |start, bands| {
        for (index, band) in bands.chunks_mut(group).enumerate() {
            render_band(start + index, band);
        }
    });
    if !tail.is_empty() {
        render_band(complete, tail);
    }
    linear_border(out, input, w, h, pattern, pad_tile);
}

// vng.c:20-141, only the linear interpolation invoked at the Markesteijn border.
fn linear_border(out: &mut [f32], input: &[f32], w: i32, h: i32, pattern: &XTrans, border: i32) {
    for row in 0..h {
        for col in 0..w {
            let edge = row == 0 || row == h - 1 || col == 0 || col == w - 1;
            if !edge && row >= border && row < h - border && col >= border && col < w - border {
                continue;
            }
            let p = (row * w + col) as usize;
            out[4 * p..4 * p + 3].copy_from_slice(&linear_pixel(input, w, h, pattern, row, col));
            if !edge {
                out[4 * p + 3] = out[4 * p + 3].max(0.0);
            }
        }
    }
}
