use super::{clamp, FloatMode};

struct Grid {
    nx: usize,
    ny: usize,
    inv_s: f32,
    sigma_s: f32,
    values: Vec<f32>,
}

impl Grid {
    const NZ: usize = 5;

    fn new(width: usize, height: usize, sigma: f32) -> Self {
        let sigma = sigma.max(0.5);
        let x = (width as f32 / sigma).round().clamp(4.0, 3000.0);
        let y = (height as f32 / sigma).round().clamp(4.0, 3000.0);
        let sigma_s = (height as f32 / y).max(width as f32 / x);
        let inv_s = 1.0 / sigma_s;
        let nx = (width as f32 * inv_s).ceil() as usize + 1;
        let ny = (height as f32 * inv_s).ceil() as usize + 1;
        // The source blur_line assumes at least four samples. The safe
        // narrow-grid fallback below is pending isolated oracle probes.
        let values = vec![0.0; nx * ny * Self::NZ];
        Self {
            nx,
            ny,
            inv_s,
            sigma_s,
            values,
        }
    }

    fn coordinate(value: f32, size: usize) -> (usize, f32, f32) {
        let value = clamp(value, 0.0, (size - 1) as f32);
        let index = (value as usize).min(size - 2);
        (index, value - index as f32, (1.0 - value) + index as f32)
    }

    fn position(&self, x: usize, y: usize, l: f32) -> (usize, f32, f32, f32, f32, f32, f32) {
        let (xi, xf, xc) = Self::coordinate(x as f32 * self.inv_s, self.nx);
        let (yi, yf, yc) = Self::coordinate(y as f32 * self.inv_s, self.ny);
        let (zi, zf, zc) = Self::coordinate(l * (1.0 / 25.0), Self::NZ);
        ((xi + yi * self.nx) * Self::NZ + zi, xf, yf, zf, xc, yc, zc)
    }

    fn offsets(&self) -> [usize; 8] {
        let ox = Self::NZ;
        let oy = self.nx * ox;
        [0, ox, oy, ox + oy, 1, ox + 1, oy + 1, ox + oy + 1]
    }

    fn splat(&mut self, input: &[f32], width: usize) {
        let offsets = self.offsets();
        let inv_sigma2 = 1.0 / (self.sigma_s * self.sigma_s);
        for (index, pixel) in input.chunks_exact(4).enumerate() {
            let (base, xf, yf, zf, xc, yc, zc) =
                self.position(index % width, index / width, pixel[0]);
            let contrib = [
                (inv_sigma2 * (yc * 100.0)) * xc,
                (inv_sigma2 * (yc * 100.0)) * xf,
                (inv_sigma2 * (yf * 100.0)) * xc,
                (inv_sigma2 * (yf * 100.0)) * xf,
            ];
            for k in 0..4 {
                self.values[base + offsets[k]] += contrib[k] * zc;
                self.values[base + offsets[k + 4]] += contrib[k] * zf;
            }
        }
    }

    fn blur(&mut self) {
        let ox = Self::NZ;
        let oy = self.nx * ox;
        for z in 0..Self::NZ {
            for y in 0..self.ny {
                filter(&mut self.values, z + y * oy, ox, self.nx, false);
            }
        }
        for z in 0..Self::NZ {
            for x in 0..self.nx {
                filter(&mut self.values, z + x * ox, oy, self.ny, false);
            }
        }
        for x in 0..self.nx {
            for y in 0..self.ny {
                filter(&mut self.values, x * ox + y * oy, 1, Self::NZ, true);
            }
        }
    }

    fn slice(&self, input: &[f32], output: &mut [f32], width: usize) {
        let offsets = self.offsets();
        lx_par::par_bands_mut(output, width * 4, 2, |y0, band| {
            let _float_mode = FloatMode::enter();
            let start = y0 * width * 4;
            for (index, (src, dst)) in input[start..start + band.len()]
                .chunks_exact(4)
                .zip(band.chunks_exact_mut(4))
                .enumerate()
            {
                let (base, xf, yf, zf, xc, yc, zc) =
                    self.position(index % width, y0 + index / width, src[0]);
                let at = |k: usize| self.values[base + offsets[k]];
                let lower = ((at(0) * xc + at(1) * xf) * yc + (at(2) * xc + at(3) * xf) * yf) * zc;
                let upper = ((at(4) * xc + at(5) * xf) * yc + (at(6) * xc + at(7) * xf) * yf) * zf;
                let sum = lower + upper;
                dst.copy_from_slice(src);
                dst[0] = (src[0] + (25.0 * 0.04) * sum).max(0.0);
            }
        });
    }
}

fn filter(buf: &mut [f32], start: usize, stride: usize, count: usize, derivative: bool) {
    let mut prev2 = 0.0;
    let mut prev1 = 0.0;
    for i in 0..count {
        let at = start + i * stride;
        let current = buf[at];
        let next1 = if i + 1 < count { buf[at + stride] } else { 0.0 };
        let next2 = if i + 2 < count {
            buf[at + 2 * stride]
        } else {
            0.0
        };
        buf[at] = if derivative {
            0.25 * (next1 - prev1) + 0.125 * (next2 - prev2)
        } else {
            let center = current * 0.375;
            let near = 0.25 * (next1 + prev1);
            let far = 0.0625 * (next2 + prev2);
            if i == 0 || i + 1 == count {
                center + (near + far)
            } else if i == 1 || i + 2 == count {
                (center + far) + near
            } else {
                (center + near) + far
            }
        };
        prev2 = prev1;
        prev1 = current;
    }
}

pub(crate) fn blur(input: &[f32], output: &mut [f32], width: usize, height: usize, sigma: f32) {
    let mut grid = Grid::new(width, height, sigma);
    grid.splat(input, width);
    grid.blur();
    grid.slice(input, output, width);
}
