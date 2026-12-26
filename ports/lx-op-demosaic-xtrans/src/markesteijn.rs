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
    hex: &[i32; 8],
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
        // The CFA repeats every six sites and its hexagons every three. Look
        // both up by tile position instead of reducing sensor coordinates.
        let colors: [[u8; SIDE]; 6] = std::array::from_fn(|y| {
            std::array::from_fn(|x| fc(pattern, top + y as i32, left + x as i32) as u8)
        });
        let color_row = |row: i32| &colors[((row - top) % 6) as usize];
        let hexes: Hex = std::array::from_fn(|y| {
            std::array::from_fn(|x| hex_at(hex, top + y as i32, left + x as i32))
        });
        let hex_row = |row: i32| &hexes[((row - top) % 3) as usize];
        let x_of = |col: i32| (col - left) as usize;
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
                if color_row(row)[x_of(col)] == 1 {
                    min = f32::MAX;
                    max = 0.0;
                    col += 1;
                    continue;
                }
                let p = pos(row, col);
                if max == 0.0 {
                    for delta in &hex_row(row)[x_of(col) % 3][..6] {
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
            let (colors, hexes) = (color_row(row), hex_row(row));
            for col in left + 3..mcol - 3 {
                let f = usize::from(colors[x_of(col)]);
                if f == 1 {
                    continue;
                }
                let p = pos(row, col);
                let hx = &hexes[x_of(col) % 3];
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
                    let (colors, hexes) = (color_row(row), hex_row(row));
                    for col in left + 6..mcol - 6 {
                        let f = usize::from(colors[x_of(col)]);
                        if f != 1 {
                            let p = pos(row, col);
                            recalculate_green(
                                rgb,
                                p,
                                f,
                                &hexes[x_of(col) % 3],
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
                    let mut hcolor = usize::from(color_row(row)[x_of(col + 1)]);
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
            // Directions do not read each other, so finish one plane at a time.
            for (d, r) in rgb.iter_mut().take(4).enumerate() {
                for row in top + pad_rb..mrow - pad_rb {
                    let colors = color_row(row);
                    let c = if (row - sgrow) % 3 != 0 { TS } else { 1 };
                    let h = 3 * (c ^ TS ^ 1);
                    let near = d > 1 || ((d as i32 ^ c) & 1) != 0;
                    for col in left + pad_rb..mcol - pad_rb {
                        let f = 2 - usize::from(colors[x_of(col)]);
                        if f == 1 {
                            continue;
                        }
                        let p = pos(row, col);
                        let g = |delta: i32| r[offset(p, delta)][1];
                        let i = if near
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
                let hexes = hex_row(row);
                for col in left + pad_g22..mcol - pad_g22 {
                    if (col - sgcol) % 3 == 0 {
                        continue;
                    }
                    let p = pos(row, col);
                    let hx = &hexes[x_of(col) % 3];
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

// xtrans.c stores Y, Pb and Pr in separate planes. Only three rows are
// live at once. Keep the GCC pair epilogue and odd last pixel separate
// from the contiguous loops so each main loop has one arithmetic order.
const SIDE: usize = TS as usize;
type Planes = [[f32; SIDE]; 3];

fn lanes(row: &Planes, x: usize, n: usize) -> [&[f32]; 3] {
    row.each_ref().map(|plane| &plane[x..x + n])
}

fn derivatives(rgb: &[[f32; 3]], dst: &mut [f32], ring: &mut [Planes; 3],
               mr: usize, mc: usize, pad: usize, direction: usize) {
    let width = mc - 2 * pad;
    let n = width - 2;
    let (dy, dx) = [(0, 1), (1, 0), (1, 1), (1, -1)][direction];
    for row in pad..mr - pad {
        let start = row * SIDE + pad;
        let line = &rgb[start..start + width];
        let [ys, pb, pr] = &mut ring[row % 3];
        for i in 0..width / 2 * 2 {
            let [r, g, b] = line[i];
            let y = 0.0593 * b + 0.6780 * g + 0.2627 * r;
            ys[i] = y;
            pb[i] = (b - y) * 0.56433;
            pr[i] = (r - y) * 0.67815;
        }
        if width % 2 != 0 {
            let i = width - 1;
            let [r, g, b] = line[i];
            let y = 0.2627 * r + 0.6780 * g + 0.0593 * b;
            ys[i] = y;
            pb[i] = (b - y) * 0.56433;
            pr[i] = (r - y) * 0.67815;
        }
        if row < pad + 2 { continue; }
        let center = row - 1;
        let a = lanes(&ring[(center - dy) % 3], (1 - dx) as usize, n);
        let b = lanes(&ring[center % 3], 1, n);
        let c = lanes(&ring[(center + dy) % 3], (1 + dx) as usize, n);
        let first = center * SIDE + pad + 1;
        let out = &mut dst[first..first + n];
        let main = n / 4 * 4;
        let pairs = n / 2 * 2;
        let normal = |i: usize| {
            let delta = |k: usize| sq(2.0 * b[k][i] - c[k][i] - a[k][i]);
            delta(0) + delta(1) + delta(2)
        };
        for i in 0..main {
            out[i] = normal(i);
        }
        // GIMPLE vect__2382.3845 groups neighbours and adds Pr/Pb first.
        for i in main..pairs {
            let delta = |k: usize| sq(2.0 * b[k][i] - (c[k][i] + a[k][i]));
            out[i] = delta(2) + delta(1) + delta(0);
        }
        if pairs < n {
            out[pairs] = normal(pairs);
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
    render_tiles::<PASSES>(out, input, width, height, pattern, PASSES == 1);
}

type Scratch = (Vec<Vec<[f32; 3]>>, Vec<f32>, Vec<f32>, Vec<Vec<f32>>, Vec<f32>, Vec<Vec<u8>>);

/// One-pass scratch of the last render, 1.2 MB per worker. A Loupe has about
/// one tile per worker, so mapping fresh pages took as long as the tiles.
static SPARE: std::sync::Mutex<Vec<Scratch>> = std::sync::Mutex::new(Vec::new());

fn render_tiles<const PASSES: usize>(
    out: &mut [f32], input: &[f32], width: usize, height: usize, pattern: &XTrans,
    detail_jobs: bool,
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
    let started = std::env::var_os("LX_PIPE_STAGE_MS").map(|_| std::time::Instant::now());
    // linear_border replaces all RGB in a trailing strip up to pad_tile
    // wide. Exclude only tile origins, never shorten a surviving tile's halo.
    let skip = if detail_jobs { pad_tile as usize } else { 0 };
    let (end_x, end_y) = (width - skip, height - skip);
    let nx = end_x.div_ceil(stride);
    let ny = end_y.div_ceil(stride);
    // Aim for two waves on small windows. Keep the old cap for full frames.
    let tiles = if detail_jobs { (nx * ny / (2 * lx_par::threads())).clamp(1, 16) } else { 16 };
    let mut jobs = Vec::new();
    let span = stride * tiles;
    for (ty, band) in out.chunks_mut(stride * width * 4).take(ny).enumerate() {
        let mut rows: Vec<_> = band.chunks_mut(width * 4).collect();
        for x in (0..end_x).step_by(span) {
            let n = (width - x).min(span) * 4;
            let dst: Vec<_> = rows.iter_mut().map(|row| {
                let (a, b) = std::mem::take(row).split_at_mut(n);
                *row = b;
                a
            }).collect();
            jobs.push(((ty * stride) as i32, x as i32, dst));
        }
    }
    // Rayon may give one worker several batches. Return scratch between
    // batches, with no lock held during allocation or pixel processing.
    let pool = std::sync::Mutex::new(if PASSES == 1 {
        std::mem::take(&mut *SPARE.lock().unwrap_or_else(|e| e.into_inner()))
    } else {
        Vec::new()
    });
    lx_par::par_bands_mut(&mut jobs, 1, 1, |_, jobs| {
        let spare = pool.lock().unwrap().pop();
        let (mut rgb, mut gmin, mut gmax, mut drv, mut limits, mut homo) =
            spare.unwrap_or_else(|| (
                vec![vec![[0.0; 3]; N]; ndir], vec![0.0; N], vec![0.0; N],
                vec![vec![0.0; N]; ndir], vec![0.0; N], vec![vec![0u8; N]; ndir],
            ));
        let mut yuv = [[[0.0; SIDE]; 3]; 3];
        for (y, x, rows) in jobs {
            let top = *y - pad_tile;
            let stop = (*x + span as i32).min(end_x as i32) - pad_tile;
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
                for d in 0..ndir {
                    derivatives(&rgb[d], &mut drv[d], &mut yuv, mr as usize, mc as usize,
                                pad_yuv as usize, d % 4);
                }
                // Each cell consumed by the 5x5 window is overwritten below:
                // pad_homo == pad_tile - 2 for both pass counts.
                debug_assert_eq!(pad_drv + 1, pad_tile - 2);
                let pad_homo = pad_drv + 1;
                // Walk contiguous derivative rows so adjacent limits and homogeneity
                // counts can be computed together without gathers from different
                // directions.
                let cols = (mc - 2 * pad_homo).max(0) as usize;
                for row in pad_homo..mr - pad_homo {
                    let p = (row * TS + pad_homo) as usize;
                    let limits = &mut limits[p..p + cols];
                    limits.fill(f32::MAX);
                    for derivatives in &drv {
                        for (limit, &value) in limits.iter_mut().zip(&derivatives[p..p + cols]) {
                            *limit = limit.min(value);
                        }
                    }
                    for limit in limits {
                        *limit *= 8.0;
                    }
                }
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
                            // The choice is noise to a branch predictor. Adding a
                            // masked +0.0 leaves these sums, never -0.0, unchanged.
                            let mask = 0u32.wrapping_sub(u32::from(hm[d] >= maxval));
                            let kept = |value: f32| f32::from_bits(value.to_bits() & mask);
                            for c in 0..3 {
                                avg[c] += kept(rgb[d][p][c]);
                            }
                            avg[3] += kept(1.0);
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
        pool.lock().unwrap().push((rgb, gmin, gmax, drv, limits, homo));
    });
    let job_count = jobs.len();
    drop(jobs);
    let scratch = pool.into_inner().unwrap();
    let buffers = scratch.len();
    if PASSES == 1 {
        *SPARE.lock().unwrap_or_else(|e| e.into_inner()) = scratch;
    }
    let border_start = started.map(|_| std::time::Instant::now());
    linear_border(out, input, w, h, pattern, pad_tile);
    if let (Some(start), Some(border)) = (started, border_start) {
        eprintln!("lx-pipe markesteijn {w}x{h} tiles={nx}x{ny} span={tiles} jobs={job_count} buffers={buffers} tiles_ms={:.3} border_ms={:.3}",
            (border - start).as_secs_f64() * 1e3, border.elapsed().as_secs_f64() * 1e3);
    }
}

#[test]
fn trailing_border_tiles_match_complete_grid() {
    let pattern: XTrans = [
        [1, 2, 1, 1, 0, 1], [0, 1, 0, 2, 1, 2], [1, 2, 1, 1, 0, 1],
        [1, 0, 1, 1, 2, 1], [2, 1, 2, 0, 1, 0], [1, 0, 1, 1, 2, 1],
    ];
    let step = (TS - 2 * BORDER) as usize;
    for extra in [0, 1, BORDER as usize, BORDER as usize + 1] {
        let (w, h) = (3 * step + extra, 2 * step + extra);
        let src: Vec<_> = (0..w * h).map(|i| (i % 157) as f32 / 99.0 - 0.1).collect();
        let mut expected = vec![-1.0; src.len() * 4];
        let mut actual = expected.clone();
        render_tiles::<1>(&mut expected, &src, w, h, &pattern, false);
        markesteijn_1pass(&mut actual, &src, w, h, &pattern);
        for (a, b) in actual.iter().zip(expected) {
            assert_eq!(a.to_bits(), b.to_bits(), "{w}x{h}");
        }
    }
}

#[test]
fn planar_rows_match_scalar_gcc_orders() {
    let rgb: Vec<[f32; 3]> = (0..N).map(|i| {
        std::array::from_fn(|k| ((i * 73 + k * 83) % 251) as f32 / 97.0)
    }).collect();
    let mut ring = [[[f32::NAN; SIDE]; 3]; 3];
    let mut dst = vec![0.0; N];
    for pad in [8, 13] {
        for mc in [2 * pad + 9, SIDE - 3, SIDE - 2, SIDE - 1, SIDE] {
            let mr = 2 * pad + 11;
            let yuv = |p: usize| {
                let [r, g, b] = rgb[p];
                let y = if p % SIDE - pad < (mc - 2 * pad) / 2 * 2 {
                    0.0593 * b + 0.6780 * g + 0.2627 * r
                } else {
                    0.2627 * r + 0.6780 * g + 0.0593 * b
                };
                [y, (b - y) * 0.56433, (r - y) * 0.67815]
            };
            let n = mc - 2 * pad - 2;
            for (d, f) in [1, SIDE, SIDE + 1, SIDE - 1].into_iter().enumerate() {
                dst.fill(f32::NAN);
                derivatives(&rgb, &mut dst, &mut ring, mr, mc, pad, d);
                for row in pad + 1..mr - pad - 1 {
                    for i in 0..n {
                        let p = row * SIDE + pad + 1 + i;
                        let (a, b, c) = (yuv(p - f), yuv(p), yuv(p + f));
                        let expected = if (n / 4 * 4..n / 2 * 2).contains(&i) {
                            let delta = |k: usize| sq(2.0 * b[k] - (c[k] + a[k]));
                            delta(2) + delta(1) + delta(0)
                        } else {
                            let delta = |k: usize| sq(2.0 * b[k] - c[k] - a[k]);
                            delta(0) + delta(1) + delta(2)
                        };
                        assert_eq!(dst[p].to_bits(), expected.to_bits());
                    }
                }
            }
        }
    }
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

/// A detail window may start at any tile of the full frame, whatever its CFA
/// phase. Past the border it must hold the full frame's exact pixels.
#[test]
fn windows_at_any_tile_step_match_the_full_frame() {
    let pattern: XTrans = [
        [1, 2, 1, 1, 0, 1], [0, 1, 0, 2, 1, 2], [1, 2, 1, 1, 0, 1],
        [1, 0, 1, 1, 2, 1], [2, 1, 2, 0, 1, 0], [1, 0, 1, 1, 2, 1],
    ];
    fn check<const PASSES: usize>(pattern: &XTrans, border: usize) {
        let step = SIDE - 2 * border;
        let (w, h) = (5 * step + border, 4 * step + border);
        // Hashed samples give every direction and clamp a chance to win.
        let src: Vec<_> = (0..w * h)
            .map(|i| ((i as u32).wrapping_mul(2_654_435_761) >> 20) as f32 / 4096.0)
            .collect();
        let mut full = vec![0.0; w * h * 4];
        markesteijn::<PASSES>(&mut full, &src, w, h, pattern);
        for (left, top) in [(step, 0), (0, step), (2 * step, step), (3 * step, 2 * step)] {
            let (ww, hh) = (w - left, h - top);
            let crop: Vec<_> = (0..hh).flat_map(|y| &src[(y + top) * w + left..][..ww]).copied().collect();
            let phased = std::array::from_fn(|y| std::array::from_fn(|x| pattern[(y + top) % 6][(x + left) % 6]));
            let mut window = vec![0.0; ww * hh * 4];
            markesteijn::<PASSES>(&mut window, &crop, ww, hh, &phased);
            let skip = |origin: usize| if origin == 0 { 0 } else { 32 };
            for y in skip(top)..hh {
                for x in skip(left)..ww {
                    let (a, b) = (4 * (y * ww + x), 4 * ((y + top) * w + x + left));
                    for c in 0..3 {
                        assert_eq!(window[a + c].to_bits(), full[b + c].to_bits(),
                            "{PASSES}-pass window at {left},{top}: {x},{y} lane {c}");
                    }
                }
            }
        }
    }
    check::<1>(&pattern, BORDER as usize);
    check::<3>(&pattern, 17);
}
