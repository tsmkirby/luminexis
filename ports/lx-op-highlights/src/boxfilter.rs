// SPDX-License-Identifier: GPL-3.0-or-later
//! Single-channel box mean, box_filters.cc:185?334, shipped assembly 440?674 and 740?1095.

fn scan(input: &[f32], output: &mut [f32], radius: usize, horizontal: bool, scalar: bool) {
    let n = input.len();
    let initial = radius.min(n);
    let mut hits = initial;
    let mut sum = 0.0;
    let mut start = 0;
    if horizontal && initial >= 4 {
        let mut lanes = [0.0; 4];
        while start + 4 <= initial {
            for lane in 0..4 {
                lanes[lane] += input[start + lane];
            }
            start += 4;
        }
        sum = (lanes[0] + lanes[2]) + (lanes[1] + lanes[3]);
    }
    for &value in &input[start..initial] {
        sum += value;
    }
    for index in 0..n {
        let add = index + radius < n;
        let sub = index > radius;
        if add && sub {
            let old = input[index - radius - 1];
            let new = input[index + radius];
            if scalar {
                sum += new - old;
            } else {
                sum -= old;
                sum += new;
            }
        } else if add {
            sum += input[index + radius];
            hits += 1;
        } else if sub {
            sum -= input[index - radius - 1];
            hits -= 1;
        }
        output[index] = if scalar && !(add && sub) && (add || sub) {
            sum / hits as f32
        } else {
            sum * (1.0 / hits as f32)
        };
    }
}

pub(super) fn box_mean(
    buf: &mut [f32],
    h: usize,
    w: usize,
    ch: usize,
    radius: usize,
    iterations: u32,
) {
    assert_eq!(ch, 1);
    let mut row = vec![0.0; w];
    let mut col = vec![0.0; h];
    let mut result = vec![0.0; h];
    for _ in 0..iterations {
        for y in 0..h {
            scan(&buf[y * w..(y + 1) * w], &mut row, radius, true, true);
            buf[y * w..(y + 1) * w].copy_from_slice(&row);
        }
        for x in 0..w {
            for y in 0..h {
                col[y] = buf[y * w + x];
            }
            scan(&col, &mut result, radius, false, x >= w / 4 * 4);
            for y in 0..h {
                buf[y * w + x] = result[y];
            }
        }
    }
}
