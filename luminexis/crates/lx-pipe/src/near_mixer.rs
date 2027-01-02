//! Which part of the photo a zoomed drag mixes at full size when Clarity
//! follows, and the CPU walk. See `gpu/pipe/near_mixer.rs`.
use lx_op_colorequal::{process_preview, Data, Profile, Work};

/// Around the visible part. Beyond it only Clarity's coarse levels read.
pub const REACH: u32 = 256;
/// The rest of the photo is mixed at a quarter of its size.
pub const REDUCTION: u32 = 4;
/// Support of the Mixer's own filters, see `raw_prefix::mixer_halo`.
const SUPPORT: u32 = 64;

fn grow([x, y, w, h]: [u32; 4], by: u32, full: [u32; 2]) -> [u32; 4] {
    let (left, top) = (x.saturating_sub(by), y.saturating_sub(by));
    [left, top, (x + w + by).min(full[0]) - left, (y + h + by).min(full[1]) - top]
}

/// The part to keep exact for a visible rectangle. None when it is so large
/// that the ordinary Mixer costs about the same.
pub fn plan(inner: [u32; 4], full: [u32; 2]) -> Option<[u32; 4]> {
    let keep = grow(inner, REACH, full);
    let [_, _, w, h] = input(keep, full);
    (2 * u64::from(w) * u64::from(h) <= u64::from(full[0]) * u64::from(full[1])).then_some(keep)
}

pub(crate) fn input(keep: [u32; 4], full: [u32; 2]) -> [u32; 4] { grow(keep, SUPPORT, full) }

pub(crate) fn covers(keep: [u32; 4], inner: [u32; 4], full: [u32; 2]) -> bool {
    (0..2).all(|a| keep[a] <= inner[a] && inner[a] + inner[a + 2] <= keep[a] + keep[a + 2] && keep[a] + keep[a + 2] <= full[a])
}

/// Memory kept between the steps of a drag.
#[derive(Default)]
pub(crate) struct Kept {
    work: [Work; 2],
    planes: [Vec<f32>; 4],
}

/// Mix `image` in place.
pub(crate) fn run(
    data: &Data, profile: &Profile, image: &mut [f32], full: [u32; 2], keep: [u32; 4], scale: f32, kept: &mut Kept,
) -> bool {
    let [w, h] = full.map(|n| n as usize);
    let k = REDUCTION as usize;
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    let [cx, cy, cw, ch] = input(keep, full).map(|n| n as usize);
    let Kept { work: [far_work, near_work], planes: [small, change, cut, near] } = kept;
    small.resize(sw * sh * 4, 0.);
    change.resize(sw * sh * 4, 0.);
    cut.resize(cw * ch * 4, 0.);
    near.resize(cw * ch * 4, 0.);
    let source = &*image;
    lx_par::par_bands_mut(small, sw * 4, 4, |first, band| {
        for (dy, out) in band.chunks_exact_mut(sw * 4).enumerate() {
            out.fill(0.);
            for j in 0..k {
                let row = &source[((first + dy) * k + j).min(h - 1) * w * 4..][..w * 4];
                let mut cells = row.chunks_exact(k * 4);
                for (sum, cell) in out.chunks_exact_mut(4).zip(&mut cells) {
                    for p in cell.chunks_exact(4) { for c in 0..4 { sum[c] += p[c]; } }
                }
                // The last cell of an odd width repeats the edge.
                if w % k != 0 {
                    let sum = &mut out[(sw - 1) * 4..];
                    for i in 0..k {
                        let p = &row[((sw - 1) * k + i).min(w - 1) * 4..][..4];
                        for c in 0..4 { sum[c] += p[c]; }
                    }
                }
            }
            for v in out { *v *= 1. / (k * k) as f32; }
        }
    });
    lx_par::par_bands_mut(cut, cw * 4, 16, |first, band| {
        for (dy, out) in band.chunks_exact_mut(cw * 4).enumerate() {
            out.copy_from_slice(&source[((cy + first + dy) * w + cx) * 4..][..cw * 4]);
        }
    });
    if !process_preview(data, Some(profile), small, change, sw as i32, sh as i32, scale / k as f32, false, far_work)
        || !process_preview(data, Some(profile), cut, near, cw as i32, ch as i32, scale, false, near_work)
    {
        return false;
    }
    let small = &*small;
    lx_par::par_bands_mut(change, sw * 4, 4, |first, band| {
        for (a, b) in band.iter_mut().zip(&small[first * sw * 4..]) { *a -= b; }
    });
    let (change, near) = (&*change, &*near);
    let [kx, ky, kw, kh] = keep.map(|n| n as usize);
    let split = |p: usize, n: usize| {
        let t = ((p as f32 + 0.5) / k as f32 - 0.5).clamp(0., (n - 1) as f32);
        let i = t as usize;
        (i, (i + 1).min(n - 1), t - i as f32)
    };
    lx_par::par_bands_mut(image, w * 4, 8, |first, band| {
        let mut line = vec![0f32; (sw + 2) * 4];
        for (dy, row) in band.chunks_exact_mut(w * 4).enumerate() {
            let y = first + dy;
            let (a, b, t) = split(y, sh);
            let (top, bottom) = (&change[a * sw * 4..][..sw * 4], &change[b * sw * 4..][..sw * 4]);
            // Both ends repeat their sample, so every pixel has two neighbours.
            for ((v, a), b) in line[4..].iter_mut().zip(top).zip(bottom) { *v = a + (b - a) * t; }
            line.copy_within(4..8, 0);
            line.copy_within(sw * 4..(sw + 1) * 4, (sw + 1) * 4);
            let inside = (ky..ky + kh).contains(&y);
            let mut add = |from: usize, to: usize| {
                for x in from..to {
                    let (cell, part) = ((x + k / 2) / k, (x + k / 2) % k);
                    let t = (part as f32 + 0.5) / k as f32;
                    let pair = &line[cell * 4..][..8];
                    let p = &mut row[x * 4..][..3];
                    for c in 0..3 { p[c] += pair[c] + (pair[c + 4] - pair[c]) * t; }
                }
            };
            if inside {
                add(0, kx);
                add(kx + kw, w);
                row[kx * 4..(kx + kw) * 4].copy_from_slice(&near[((y - cy) * cw + kx - cx) * 4..][..kw * 4]);
            } else {
                add(0, w);
            }
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_op_colorequal::{commit_single_thread_reference, process, Params, WORK_REC2020};

    /// Noise over soft colour areas, as after the camera stages.
    fn picture(w: usize, h: usize) -> Vec<f32> {
        let mut seed = 7u32;
        (0..w * h).flat_map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let base = [0.3 + 0.25 * (x * 0.011).sin(), 0.3 + 0.2 * (y * 0.017).cos(), 0.35 + 0.3 * ((x + y) * 0.007).sin()];
            let mut p = [0f32; 4];
            for c in 0..3 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                p[c] = (base[c] * (0.85 + 0.3 * (seed >> 16) as f32 / 65535.)).max(0.);
            }
            p
        }).collect()
    }

    fn params() -> Params {
        let node = |at: usize, v: f32, rest: f32| std::array::from_fn(|i| if i == at { v } else { rest });
        Params {
            threshold: 0.024, smoothing_hue: 1., contrast: 0., white_level: 1., chroma_size: 1.5, param_size: 1.,
            use_filter: 1, saturation: node(5, 1.6, 1.), hue: node(1, 20., 0.), brightness: node(5, 0.7, 1.), hue_shift: 0.,
        }
    }

    #[test]
    fn near_part_is_the_whole_mixer_and_the_rest_is_close() {
        for (full, inner) in [([2301u32, 1703u32], [900u32, 700, 200, 150]), ([2304, 1704], [0, 0, 200, 150]), ([2303, 1705], [2003, 1505, 300, 200])] {
            let source = picture(full[0] as usize, full[1] as usize);
            let data = commit_single_thread_reference(&params(), Some(&WORK_REC2020));
            let mut whole = vec![0.; source.len()];
            assert!(process(&data, Some(&WORK_REC2020), &source, &mut whole, full[0] as i32, full[1] as i32, 1., false));
            let keep = plan(inner, full).unwrap();
            let mut kept = Kept::default();
            for round in 0..2 {
                let mut image = source.clone();
                assert!(run(&data, &WORK_REC2020, &mut image, full, keep, 1., &mut kept));
                // Beyond the near part only broad changes matter: compare means over 32 x 32 pixels.
                let blocks = [full[0].div_ceil(32), full[1].div_ceil(32)];
                let mut means = vec![[0f64; 4]; (blocks[0] * blocks[1]) as usize];
                let mut near = 0f32;
                for (i, ((a, b), c)) in image.chunks_exact(4).zip(whole.chunks_exact(4)).zip(source.chunks_exact(4)).enumerate() {
                    let (x, y) = (i as u32 % full[0], i as u32 / full[0]);
                    if x >= keep[0] && y >= keep[1] && x < keep[0] + keep[2] && y < keep[1] + keep[3] {
                        near = near.max((0..3).map(|c| (a[c] - b[c]).abs()).fold(0., f32::max));
                    }
                    let cell = &mut means[(y / 32 * blocks[0] + x / 32) as usize];
                    cell[0] += f64::from(a[2] - b[2]);
                    cell[1] += f64::from(b[2] - c[2]);
                    cell[2] += 1.;
                }
                let worst = means.iter().map(|m| (m[0] / m[2]).abs()).fold(0., f64::max);
                let moved = means.iter().map(|m| (m[1] / m[2]).abs()).fold(0., f64::max);
                eprintln!("{full:?} {keep:?} round {round}: near {near:e}, far blocks {worst:e} of a change of {moved:e}");
                assert!(near < 1e-5, "{near}");
                assert!(worst < 0.25 * moved);
            }
        }
    }
}
