//! `iop/demosaicing/basics.c` and `iop/demosaicing/passthrough.c`.
//!
//! Line references are `basics.c:N` and `passthrough.c:N`, relative to
//! `spikes/s4_dt_build/src/src`.
//!
//! Ported: `color_smoothing` (basics.c:92-147), `green_equilibration_lavg`
//! (basics.c:148-197), `passthrough_monochrome` (passthrough.c:20-37) and
//! `passthrough_color` (passthrough.c:39-59).
//!
//! Not ported: `pre_median` lives in `ppg.rs` with the only caller that can reach it,
//! `green_equilibration_favg` (basics.c:199-234) is refused by the dispatcher because its
//! `double` sums are reduced in OpenMP thread order, and the `_cl` twins are OpenCL.

use crate::fcol_bayer;

/// `passthrough_monochrome` (passthrough.c:20-37): copy the photosite to RGB.
pub fn passthrough_monochrome(out: &mut [f32], input: &[f32], width: usize, height: usize) {
    let input = &input[..width * height];
    lx_par::par_bands_mut(&mut out[..input.len() * 4], 4, 4096, |start, band| {
        for (pixel, &sample) in band.chunks_exact_mut(4).zip(&input[start..]) {
            pixel.copy_from_slice(&[sample, sample, sample, 0.0]);
        }
    });
}

/// `passthrough_color` (passthrough.c:39-59): the sample goes to its own CFA lane only.
pub fn passthrough_color(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    xtrans: &[[u8; 6]; 6],
) {
    let color = |row, col| {
        if filters == 9 {
            crate::fc_xtrans(xtrans, row, col)
        } else {
            fcol_bayer(filters, row, col)
        }
    };
    lx_par::par_bands_mut(&mut out[..width * height * 4], width * 4, 8, |start, band| {
        for (y, line) in band.chunks_exact_mut(width * 4).enumerate() {
            let row = start + y;
            let samples = &input[row * width..(row + 1) * width];
            for (col, (pixel, &sample)) in line.chunks_exact_mut(4).zip(samples).enumerate() {
                pixel.fill(0.0);
                pixel[color(row as i64, col as i64)] = sample;
            }
        }
    });
}

/// `color_smoothing` (basics.c:92-147): a 3x3 median of the colour-difference planes, with
/// lane 3 as scratch for the plane being smoothed.
///
/// `SWAPmed` is a fixed nineteen-comparison median network (basics.c:124-141), not a sort, so
/// the tie behaviour has to be reproduced comparison by comparison.
pub fn color_smoothing(out: &mut [f32], width: usize, height: usize, num_passes: i32) {
    if width < 3 || height < 3 {
        return;
    }
    let width4 = 4 * width;
    for _pass in 0..num_passes {
        for c in [0usize, 2] {
            // `outp[3] = outp[c]` over the whole image.
            for j in 0..height {
                for i in 0..width {
                    out[(j * width + i) * 4 + 3] = out[(j * width + i) * 4 + c];
                }
            }
            for j in 1..height - 1 {
                for i in 1..width - 1 {
                    let o = (j * width + i) * 4;
                    let mut med = [
                        out[o - width4 - 4 + 3] - out[o - width4 - 4 + 1],
                        out[o - width4 + 3] - out[o - width4 + 1],
                        out[o - width4 + 4 + 3] - out[o - width4 + 4 + 1],
                        out[o - 4 + 3] - out[o - 4 + 1],
                        out[o + 3] - out[o + 1],
                        out[o + 4 + 3] - out[o + 4 + 1],
                        out[o + width4 - 4 + 3] - out[o + width4 - 4 + 1],
                        out[o + width4 + 3] - out[o + width4 + 1],
                        out[o + width4 + 4 + 3] - out[o + width4 + 4 + 1],
                    ];
                    // The source's network, in its own order.
                    const NET: [(usize, usize); 19] = [
                        (1, 2),
                        (4, 5),
                        (7, 8),
                        (0, 1),
                        (3, 4),
                        (6, 7),
                        (1, 2),
                        (4, 5),
                        (7, 8),
                        (0, 3),
                        (5, 8),
                        (4, 7),
                        (3, 6),
                        (1, 4),
                        (2, 5),
                        (4, 7),
                        (4, 2),
                        (6, 4),
                        (4, 2),
                    ];
                    for (a, b) in NET {
                        if med[a] > med[b] {
                            med.swap(a, b);
                        }
                    }
                    out[o + c] = (med[4] + out[o + 1]).max(0.0);
                }
            }
        }
    }
}

/// `green_equilibration_lavg` (basics.c:148-197): scale each green site by the ratio of its
/// four diagonal green neighbours to its four cardinal ones, inside a variance guard.
///
/// `maximum = 1.0f` is a constant in the source, so the guards are `1.0f`, `2.0f`, `0.95f`
/// and `thr` itself.
pub fn green_equilibration_lavg(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    thr: f32,
) {
    out[..width * height].copy_from_slice(&input[..width * height]);
    let maximum = 1.0f32;
    let mut oj = 2i64;
    let mut oi = 2i64;
    let green = 1usize;
    if fcol_bayer(filters, oj, oi) != green {
        oj += 1;
    }
    if fcol_bayer(filters, oj, oi) != green {
        oi += 1;
    }
    if fcol_bayer(filters, oj, oi) != green {
        oj -= 1;
    }
    if height <= 2 || width <= 2 {
        return;
    }
    let mut j = oj;
    while j < height as i64 - 2 {
        let mut i = oi;
        while i < width as i64 - 2 {
            let (w, jj, ii) = (width as i64, j, i);
            let o1_1 = input[((jj - 1) * w + ii - 1) as usize];
            let o1_2 = input[((jj - 1) * w + ii + 1) as usize];
            let o1_3 = input[((jj + 1) * w + ii - 1) as usize];
            let o1_4 = input[((jj + 1) * w + ii + 1) as usize];
            let o2_1 = input[((jj - 2) * w + ii) as usize];
            let o2_2 = input[((jj + 2) * w + ii) as usize];
            let o2_3 = input[(jj * w + ii - 2) as usize];
            let o2_4 = input[(jj * w + ii + 2) as usize];

            let m1 = (o1_1 + o1_2 + o1_3 + o1_4) / 4.0;
            let m2 = (o2_1 + o2_2 + o2_3 + o2_4) / 4.0;

            if m2 > 0.0 && m1 > 0.0 && m1 / m2 < maximum * 2.0 {
                let c1 = ((o1_1 - o1_2).abs()
                    + (o1_1 - o1_3).abs()
                    + (o1_1 - o1_4).abs()
                    + (o1_2 - o1_3).abs()
                    + (o1_3 - o1_4).abs()
                    + (o1_2 - o1_4).abs())
                    / 6.0;
                let c2 = ((o2_1 - o2_2).abs()
                    + (o2_1 - o2_3).abs()
                    + (o2_1 - o2_4).abs()
                    + (o2_2 - o2_3).abs()
                    + (o2_3 - o2_4).abs()
                    + (o2_2 - o2_4).abs())
                    / 6.0;
                let centre = input[(jj * w + ii) as usize];
                if centre < maximum * 0.95 && c1 < maximum * thr && c2 < maximum * thr {
                    out[(jj * w + ii) as usize] = (centre * m1 / m2).max(0.0);
                }
            }
            i += 2;
        }
        j += 2;
    }
}

/// `pre_median` (basics.c:76-84): the wrapper that RCD's PPG call can reach. Kept here so
/// the name in the source maps to a name here; the body lives in `ppg.rs` with its caller.
pub use crate::ppg::pre_median;
