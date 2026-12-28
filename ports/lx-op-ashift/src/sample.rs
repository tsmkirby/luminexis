use crate::{Interpolator, Roi, Warp};
use lx_par::par_bands_mut;
#[cfg(target_arch = "x86_64")]
#[path = "bicubic.rs"]
mod bicubic;

impl Warp {
    pub fn process(
        &self,
        src: &[f32],
        input: Roi,
        dst: &mut [f32],
        out: Roi,
        filter: Interpolator,
    ) -> Result<(), &'static str> {
        self.render::<4>(src, input, dst, out, filter)
    }

    pub fn distort_mask(
        &self,
        src: &[f32],
        input: Roi,
        dst: &mut [f32],
        out: Roi,
        filter: Interpolator,
    ) -> Result<(), &'static str> {
        self.render::<1>(src, input, dst, out, filter)
    }

    fn render<const C: usize>(
        &self,
        src: &[f32],
        input: Roi,
        dst: &mut [f32],
        out: Roi,
        filter: Interpolator,
    ) -> Result<(), &'static str> {
        let valid = |r: Roi, n: usize| {
            r.width > 0
                && r.height > 0
                && r.scale.is_finite()
                && r.scale > 0.
                && r.samples() <= n / C
        };
        if !valid(input, src.len()) || !valid(out, dst.len()) {
            return Err("invalid ashift buffer or ROI");
        }
        let [cx, cy] = self.offset(out.scale);
        let stride = out.width as usize * C;
        par_bands_mut(&mut dst[..out.samples() * C], stride, 4, |start, band| {
            for (j, row) in band.chunks_exact_mut(stride).enumerate() {
                let y = (out.y as f32 + (start + j) as f32 + cy) / out.scale;
                let scalar = |i: usize, pixel: &mut [f32]| {
                    let x = (out.x as f32 + i as f32 + cx) / out.scale;
                    let [u, v] = super::project(&self.back, [x, y]);
                    let p = [
                        u * input.scale - input.x as f32,
                        v * input.scale - input.y as f32,
                    ];
                    let value = match filter.half_width() {
                        1 => sample::<C, 2>(src, input, filter, p),
                        2 => sample::<C, 4>(src, input, filter, p),
                        _ => sample::<C, 6>(src, input, filter, p),
                    };
                    if C == 1 {
                        pixel[0] = value[0].clamp(0., 1.)
                    } else {
                        pixel.copy_from_slice(&value)
                    }
                };
                #[cfg(target_arch = "x86_64")]
                if filter == Interpolator::Bicubic
                    && lx_vmath::available()
                    && src.len() <= i32::MAX as usize
                {
                    // SAFETY: CPU features, row shape and image extent checked above.
                    unsafe { bicubic::row::<C>(&self.back, src, input, row, out, [cx, y], scalar) };
                    continue;
                }
                for (i, pixel) in row.as_chunks_mut::<C>().0.iter_mut().enumerate() {
                    scalar(i, pixel)
                }
            }
        });
        Ok(())
    }
}

// common/interpolation.c:502-673. Tap phase uses floor, but the source
// address uses truncation, including for coordinates between -1 and 0.
pub(super) fn sample<const C: usize, const N: usize>(
    src: &[f32],
    roi: Roi,
    filter: Interpolator,
    [x, y]: [f32; 2],
) -> [f32; C] {
    let (ix, iy) = (x as i32, y as i32);
    if !x.is_finite() || !y.is_finite() || ix < 0 || iy < 0 || ix >= roi.width || iy >= roi.height {
        return [0.; C];
    }
    let half = N as i32 / 2;
    let kernel = |p: f32| {
        let mut k = [0.; 8];
        let phase = p - (p.floor() as i32 - half + 1) as f32;
        let norm = filter.make_taps(&mut k, N, half as f32, phase, -1.);
        (k, norm)
    };
    let (kx, nx) = kernel(x);
    let (ky, ny) = kernel(y);
    let inv = 1. / (nx * ny);
    let mirror = |i: i32, n: i32| {
        let i = if i < 0 {
            -i
        } else if i >= n {
            n - 1 - (i - (n - 1))
        } else {
            i
        };
        i.clamp(0, n - 1) as usize
    };
    let cols: [usize; N] = std::array::from_fn(|j| mirror(ix - half + 1 + j as i32, roi.width));
    let mut value = [0.; C];
    for (i, &wy) in ky[..N].iter().enumerate() {
        let row = mirror(iy - half + 1 + i as i32, roi.height) * roi.width as usize;
        let mut h = [0.; C];
        for (j, &col) in cols.iter().enumerate() {
            let base = (row + col) * C;
            for c in 0..C {
                h[c] += kx[j] * src[base + c]
            }
        }
        for c in 0..C {
            value[c] += wy * h[c]
        }
    }
    value.map(|v| v * inv)
}
