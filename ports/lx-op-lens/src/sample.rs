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

    #[inline]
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
        if self.kernel == Interpolator::Bicubic
            && self.stride == 4
            && ix >= 1
            && iy >= 1
            && ix < self.width - 2
            && iy < self.height - 2
        {
            return self.bicubic_rgba(x, y, ix, iy, channel);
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

    #[inline]
    pub fn rgba(&self, coords: [[f32; 2]; 4]) -> [f32; 4] {
        let indices = coords.map(|pair| pair.map(|p| p as i32));
        if self.kernel != Interpolator::Bicubic
            || indices.iter().zip(coords).any(|(&[ix, iy], [x, y])| {
                !x.is_finite()
                    || !y.is_finite()
                    || ix < 1
                    || ix >= self.width - 2
                    || iy < 1
                    || iy >= self.height - 2
            })
        {
            return std::array::from_fn(|c| self.at(coords[c][0], coords[c][1], c));
        }

        let rows = self.width as usize * 4;
        let starts = std::array::from_fn::<_, 4, _>(|c| {
            let [ix, iy] = indices[c];
            (iy - 1) as usize * rows + (ix - 1) as usize * 4 + c
        });
        let taps = |axis| {
            let phase: [f32; 4] = std::array::from_fn(|c| {
                let xy: [f32; 2] = coords[c];
                let index: [i32; 2] = indices[c];
                xy[axis] - (index[axis] - 1) as f32
            });
            std::array::from_fn::<_, 4, _>(|tap| phase.map(|p| cubic_weight(p - tap as f32)))
        };
        let h = taps(0);
        let v = taps(1);
        let mut sum = [0.0; 4];
        for (row, weight) in v.into_iter().enumerate() {
            let base = starts.map(|start| start + row * rows);
            let product = |tap: usize| {
                let weights = h[tap];
                std::array::from_fn::<_, 4, _>(|c| {
                    flush_word(weights[c] * self.input[base[c] + 4 * tap])
                })
            };
            let a = product(0);
            let b = product(1);
            let c = product(2);
            let d = product(3);
            sum = std::array::from_fn(|lane| {
                let even = flush_word(a[lane] + c[lane]);
                let odd = flush_word(b[lane] + d[lane]);
                let horizontal = flush_word(even + odd);
                flush_word(sum[lane] + flush_word(weight[lane] * horizontal))
            });
        }
        sum
    }

    #[inline]
    fn bicubic_rgba(&self, x: f32, y: f32, ix: i32, iy: i32, channel: usize) -> f32 {
        let h = cubic_taps(x - (ix - 1) as f32);
        let v = cubic_taps(y - (iy - 1) as f32);
        let row_stride = self.width as usize * 4;
        let first = (iy - 1) as usize * row_stride + (ix - 1) as usize * 4 + channel;
        let mut sum = 0.0;
        for (row, weight) in v.into_iter().enumerate() {
            let start = first + row * row_stride;
            let samples = &self.input[start..start + 13];
            let products = [
                flush_word(h[0] * samples[0]),
                flush_word(h[1] * samples[4]),
                flush_word(h[2] * samples[8]),
                flush_word(h[3] * samples[12]),
            ];
            let even = flush_word(products[0] + products[2]);
            let odd = flush_word(products[1] + products[3]);
            let horizontal = flush_word(even + odd);
            sum = flush_word(sum + flush_word(weight * horizontal));
        }
        sum
    }
}

// Same four lanes as make_taps, specialized for the one-batch bicubic kernel.
#[inline]
fn cubic_taps(first: f32) -> [f32; 4] {
    [first, first - 1.0, first - 2.0, first - 3.0].map(cubic_weight)
}

#[inline]
fn cubic_weight(v: f32) -> f32 {
    let magnitude = v.abs();
    let square = v * v;
    if magnitude <= 1.0 {
        ((3.0 * square - 5.0 * magnitude) * magnitude + 2.0) * 0.5
    } else {
        (magnitude * ((5.0 * magnitude - square) - 8.0) + 4.0) * 0.5
    }
}

// Zero the mantissa only when the exponent is zero. The integer mask keeps
// these independent corrections vectorizable and preserves the sign of zero.
#[inline]
fn flush_word(value: f32) -> f32 {
    let bits = value.to_bits();
    let keep = 0u32.wrapping_sub(u32::from(bits & 0x7f80_0000 != 0));
    f32::from_bits(bits & (keep | 0x8000_0000))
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
