// SPDX-License-Identifier: GPL-3.0-or-later

use lx_op_finalscale::{interp::flush, Interpolator, Roi};

pub(crate) struct Sampler<'a> {
    kernel: Interpolator,
    input: &'a [f32],
    stride: usize,
    width: i32,
    height: i32,
}

impl<'a> Sampler<'a> {
    pub fn new(kernel: Interpolator, input: &'a [f32], stride: usize, roi: Roi) -> Self {
        Self {
            kernel,
            input,
            stride,
            width: roi.width,
            height: roi.height,
        }
    }

    pub fn at(&self, x: f32, y: f32, channel: usize) -> f32 {
        let [ix, iy] = [x, y].map(|p| p as i32);
        if !x.is_finite()
            || !y.is_finite()
            || ix < 0
            || iy < 0
            || ix >= self.width
            || iy >= self.height
        {
            return 0.0;
        }
        let half = self.kernel.half_width();
        let count = (2 * half) as usize;
        let [fx, fy] = [x, y].map(|p| p.floor() as i32 - half + 1);
        let mut h = [0.0; 8];
        let mut v = [0.0; 8];
        let norm_h = self
            .kernel
            .make_taps(&mut h, count, half as f32, x - fx as f32, -1.0);
        let norm_v = self
            .kernel
            .make_taps(&mut v, count, half as f32, y - fy as f32, -1.0);
        let interior =
            ix >= half - 1 && iy >= half - 1 && ix < self.width - half && iy < self.height - half;
        let mut sum = 0.0;
        for (row, &tap) in v[..count].iter().enumerate() {
            let y = mirror(iy - half + 1 + row as i32, self.height);
            let mut products = [0.0; 6];
            for (col, &weight) in h[..count].iter().enumerate() {
                let x = mirror(ix - half + 1 + col as i32, self.width);
                let index = (y * self.width + x) as usize * self.stride + channel;
                products[col] = flush(weight * self.input[index]);
            }
            let (mut horizontal, tail) = if interior && count >= 4 {
                let lanes =
                    flush(flush(products[0] + products[2]) + flush(products[1] + products[3]));
                (lanes, &products[4..count])
            } else {
                (products[0], &products[1..count])
            };
            for &product in tail {
                horizontal = flush(horizontal + product);
            }
            sum = flush(sum + flush(tap * horizontal));
        }
        flush(sum * (1.0 / (norm_h * norm_v)))
    }
}

fn mirror(index: i32, extent: i32) -> i32 {
    let last = extent - 1;
    let reflected = if index < 0 {
        -index
    } else if index > last {
        2 * last - index
    } else {
        index
    };
    reflected.clamp(0, last)
}
