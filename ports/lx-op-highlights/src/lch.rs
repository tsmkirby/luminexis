// SPDX-License-Identifier: GPL-3.0-or-later
//! Darktable hlreconstruct/lch.c:33–260.

use crate::{fc, fc_xtrans, Ctx, Roi};
use lx_par::par_bands_mut;

// Shipped GIMPLE: reciprocal multiplies in f32; chroma constants and the
// red/green inverse transform use extended precision in the object.
fn reconstruct([r, g, b]: [f32; 3], [ro, go, bo]: [f32; 3]) -> [f32; 3] {
    let l = ((r + g) + b) * (1.0 / 3.0);
    let mut c = ((r - g) as f64 * 1.7320508075688772935) as f32;
    let mut h = (2.0 * b - g) - r;
    if r != g && g != b {
        let co = ((ro - go) as f64 * 1.7320508075688772935) as f32;
        let ho = (2.0 * bo - go) - ro;
        let ratio = ((ho * ho + co * co) / (h * h + c * c)).sqrt();
        c *= ratio;
        h *= ratio;
    }
    let base = (l - h * (1.0 / 6.0)) as f64;
    let chroma = c as f64 * 0.28867513459481288225;
    [(base + chroma) as f32, (base - chroma) as f32, l + h * (1.0 / 3.0)]
}

pub(crate) fn process(ctx: &Ctx, roi_in: &Roi, input: &[f32], roi_out: &Roi, output: &mut [f32], clip: f32) {
    let w = roi_out.width as usize;
    let h = roi_out.height as usize;
    if ctx.filters == 9 {
        xtrans(ctx, roi_in.width as usize, input, w, h, output, clip);
    } else {
        par_bands_mut(output, w.max(1), 4, |j0, band| {
        for (local_j, row) in band.chunks_exact_mut(w.max(1)).enumerate() {
            let j = j0 + local_j;
            for i in 0..w {
                let k = j * w + i;
                if i == w - 1 || j == h - 1 {
                    row[i] = input[k].min(clip);
                    continue;
                }
                let mut rgb = [0.0, -f32::MAX, 0.0];
                let mut gmin = f32::MAX;
                let mut clipped = false;
                for jj in j..=j + 1 {
                    for ii in i..=i + 1 {
                        let val = input[jj * w + ii];
                        clipped |= val > clip;
                        match fc(ctx.filters, jj as i64, ii as i64) {
                            0 => rgb[0] = val,
                            1 => {
                                gmin = gmin.min(val);
                                rgb[1] = rgb[1].max(val);
                            }
                            2 => rgb[2] = val,
                            _ => {}
                        }
                    }
                }
                row[i] = if clipped {
                    let clipped = [rgb[0].min(clip), gmin.min(clip), rgb[2].min(clip)];
                    reconstruct(rgb, clipped).get(fc(ctx.filters, j as i64, i as i64)).copied().unwrap_or(0.0)
                } else {
                    input[k]
                };
            }
        }
        });
    }
}

fn xtrans(ctx: &Ctx, stride: usize, input: &[f32], w: usize, h: usize, output: &mut [f32], clip: f32) {
    par_bands_mut(output, w.max(1), 4, |j0, band| {
    for (local_j, row_out) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let j = j0 + local_j;
        let mut ring = 0;
        for i in 0..w {
            let k = j * stride + i;
            ring = (ring << 1) & 6;
            if j >= 2 && j + 2 < h {
                ring |= i32::from(input[k - stride] > clip || input[k] > clip || input[k + stride] > clip);
            }
            if i < 2 || i + 2 >= w || j < 2 || j + 2 >= h {
                row_out[i] = input[k].min(clip);
                continue;
            }
            let clipped = input[k] > clip || (ring != 0 && (j - 2..=j).all(|top| {
                (i - 2..=i).all(|left| {
                    (top..top + 3).any(|row| (left..left + 3).any(|col| input[row * stride + col] > clip))
                })
            }));
            row_out[i] = if clipped {
                let mut mean = [0.0; 3];
                let mut max = [-f32::MAX; 3];
                let mut count = [0; 3];
                for row in j - 1..=j + 1 {
                    for col in i - 1..=i + 1 {
                        let c = fc_xtrans(&ctx.xtrans, row as i64, col as i64);
                        let val = input[row * stride + col];
                        mean[c] += val;
                        max[c] = max[c].max(val);
                        count[c] += 1;
                    }
                }
                let clipped = core::array::from_fn(|c| (mean[c] / count[c] as f32).min(clip));
                reconstruct(max, clipped)[fc_xtrans(&ctx.xtrans, j as i64, i as i64)]
            } else {
                input[k]
            };
        }
    }
    });
}
