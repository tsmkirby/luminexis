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
    for _ in 0..iterations {
        lx_par::par_bands_mut(buf,w.max(1),4,|_y0,band| for rowbuf in band.chunks_exact_mut(w.max(1)) {
            let mut row=vec![0.0;w];
            scan(rowbuf, &mut row, radius, true, true);
            rowbuf.copy_from_slice(&row);
        });
        let mut columns=vec![0.0;w*h];
        for x in 0..w {for y in 0..h {columns[x*h+y]=buf[y*w+x];}}
        lx_par::par_bands_mut(&mut columns,h.max(1),4,|x0,band| for (local,col) in band.chunks_exact_mut(h.max(1)).enumerate() {
            let x=x0+local;
            let mut result=vec![0.0;h];
            scan(col, &mut result, radius, false, x >= w / 4 * 4);
            col.copy_from_slice(&result);
        });
        for x in 0..w {for y in 0..h {buf[y*w+x]=columns[x*h+y];}}
    }
}
