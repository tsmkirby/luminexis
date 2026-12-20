// SPDX-License-Identifier: GPL-3.0-or-later
//! Darktable hlreconstruct/inpaint.c:19–290, four directional scans.

use crate::{fcol, Ctx, Roi};

const EPS: f32 = 1e-5;
const ROFF: [[i32; 3]; 3] = [[0, -1, -2], [1, 0, -3], [2, 3, 0]];

fn interpolate(next: f32, clip: f32, clip_next: f32, ratio: i32, ratios: &[f32; 4]) -> f32 {
    let limit = clip.max(clip_next);
    if next >= clip_next - EPS {
        limit
    } else if ratio > 0 {
        (next / ratios[ratio as usize]).min(limit)
    } else {
        (next * ratios[(-ratio) as usize]).min(limit)
    }
}

pub(crate) fn process(ctx: &Ctx, roi_in: &Roi, input: &[f32], roi_out: &Roi, output: &mut [f32], clipper: f32) {
    let w = roi_out.width;
    let h = roi_out.height;
    let xtrans = ctx.filters == 9;
    let stride = if xtrans { roi_in.width } else { w };
    let clips = [clipper * ctx.processed_maximum[0], clipper * ctx.processed_maximum[1],
        clipper * ctx.processed_maximum[2], 1.0];
    let clip_max = clips[0].max(clips[1]).max(clips[2]);
    let colour = |row, col| fcol(ctx.filters, &ctx.xtrans, row, col);
    for dim in 0..2 {
        let (lines, length) = if dim == 0 { (h, w) } else { (w, h) };
        let line_outputs=lx_par::par_map_index(lines as usize,4,|other| {
            let other=other as i64;
            let mut line_values: Vec<f32>=(0..length).map(|k| {
                let (j,i)=if dim==0 {(other,k)} else {(k,other)};
                output[(j*w+i) as usize]
            }).collect();
            for reverse in 0..2 {
                let pass = dim * 2 + reverse;
                let dir = if reverse == 0 { 1 } else { -1 };
                let offset = if dim == 0 { dir } else { dir * w };
                let cross = if dim == 0 { w } else { 1 };
                let mut ratio = 1.0;
                let mut ratios = [1.0; 4];
                for step in 0..length {
                    let k = if reverse == 0 { step } else { length - 1 - step };
                    let (j, i) = if dim == 0 { (other, k) } else { (k, other) };
                    let p = j * stride + i;
                    let out = &mut line_values[k as usize];
                    let value = input[p as usize];
                    if i == 0 || i == w - 1 || j == 0 || j == h - 1 {
                        if pass == 3 {
                            *out = if xtrans { value.min(clip_max) } else { value };
                        }
                        continue;
                    }
                    let f0 = colour(j, i);
                    let next_dir = if xtrans { dir } else { 1 };
                    let (nj, ni) = if dim == 0 { (j, i + next_dir) } else { (j + next_dir, i) };
                    let f1 = colour(nj, ni);
                    let (c0, c1) = (clips[f0], clips[f1]);
                    let next = input[(p + offset) as usize];
                    let unclipped = value < c0 && value > EPS && next < c1 && next > EPS;
                    let mut add = 0.0;
                    if xtrans {
                        if f0 != f1 && unclipped {
                            let r = ROFF[f0][f1];
                            let idx = r.unsigned_abs() as usize;
                            let sample = if r > 0 { next / value } else { value / next };
                            ratios[idx] = (3.0 * ratios[idx] + sample) * 0.25;
                        }
                        if value >= c0 - EPS {
                            let (neighbour, f) = if f0 != f1 {
                                (next, f1)
                            } else {
                                let (lj, li) = if dim == 0 { (j - 1, i + dir) } else { (j + dir, i - 1) };
                                let fl = colour(lj, li);
                                if fl != f0 {
                                    (input[(p + offset - cross) as usize], fl)
                                } else {
                                    let (rj, ri) = if dim == 0 { (j + 1, i + dir) } else { (j + dir, i + 1) };
                                    (input[(p + offset + cross) as usize], colour(rj, ri))
                                }
                            };
                            add = interpolate(neighbour, c0, clips[f], ROFF[f0][f], &ratios);
                        }
                    } else {
                        if unclipped {
                            let sample = if k & 1 != 0 { value / next } else { next / value };
                            ratio = (3.0 * ratio + sample) * 0.25;
                        }
                        if value >= c0 - EPS {
                            add = if next >= c1 - EPS { c0.max(c1) }
                                  else if k & 1 != 0 { next * ratio }
                                  else { next / ratio };
                        }
                    }
                    if value >= c0 - EPS {
                        if pass == 0 {
                            *out = add;
                        } else if pass == 3 {
                            let avg = (*out + add) * 0.25;
                            *out = if xtrans { avg.min(clip_max) } else { avg };
                        } else {
                            *out += add;
                        }
                    } else if pass == 3 {
                        *out = value;
                    }
                }
            }
            line_values
        });
        for (other,line_values) in line_outputs.into_iter().enumerate() {
            for (k,value) in line_values.into_iter().enumerate() {
                let (j,i)=if dim==0 {(other as i64,k as i64)} else {(k as i64,other as i64)};
                output[(j*w+i) as usize]=value;
            }
        }
    }
}
