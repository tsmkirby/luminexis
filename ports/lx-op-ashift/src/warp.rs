use crate::Data;
pub use lx_op_finalscale::{Interpolator, Roi};
use lx_par::par_bands_mut;
#[path = "autocrop.rs"]
mod autocrop;
#[path = "sample.rs"]
mod sample;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

type Matrix = [[f32; 3]; 3];
/// plugins/lighttable/export/pixel_interpolator_warp in darktableconfig.xml.in.
/// The final resize has a different default.
pub const DEFAULT_WARP_FILTER: Interpolator = Interpolator::Bicubic;
const ID: Matrix = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
const SWAP: Matrix = [ID[1], ID[0], ID[2]];

fn mul(a: Matrix, b: Matrix) -> Matrix {
    a.map(|r| std::array::from_fn(|j| r[0] * b[0][j] + r[1] * b[1][j] + r[2] * b[2][j]))
}

#[inline]
fn project(m: &Matrix, [x, y]: [f32; 2]) -> [f32; 2] {
    // process._omp_fn.0 (0x3484): accumulate y and translation first.
    let dot = |r: [f32; 3]| r[0] * x + (r[1] * y + r[2]);
    let z = dot(m[2]);
    [dot(m[0]) / z, dot(m[1]) / z]
}

// common/matrices.c, mat3inv_float.
fn inverse([[a, b, c], [d, e, f], [g, h, i]]: Matrix) -> Matrix {
    let det = d * (h * c - i * b) + g * (f * b - e * c) + a * (i * e - h * f);
    if det.abs() < 1e-7 {
        return ID;
    }
    let k = 1. / det;
    [
        [
            k * (i * e - h * f),
            -k * (i * b - h * c),
            k * (f * b - e * c),
        ],
        [
            -k * (i * d - g * f),
            k * (i * a - g * c),
            -k * (f * a - d * c),
        ],
        [
            k * (h * d - g * e),
            -k * (h * a - g * b),
            k * (e * a - d * b),
        ],
    ]
}

fn bounds(roi: Roi, map: impl Fn([f32; 2]) -> [f32; 2]) -> [f32; 4] {
    let mut lo = [f32::MAX; 2];
    let mut hi = [f32::MIN; 2];
    for y in [0, roi.height - 1] {
        for x in [0, roi.width - 1] {
            let p = map([roi.x as f32 + x as f32, roi.y as f32 + y as f32]);
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
    }
    [lo[0], hi[0], lo[1], hi[1]]
}

impl Data {
    pub fn is_neutral(self) -> bool {
        let [l, r, t, b] = self.crop;
        [
            self.rotation,
            self.lens_shift_v,
            self.lens_shift_h,
            self.shear,
            self.aspect - 1.,
            l,
            r - 1.,
            t,
            b - 1.,
        ]
        .iter()
        .all(|x| x.abs() < 1e-4)
    }

    // ashift.c:755-979. Coordinates are swapped before the centre rotation.
    fn homography(self, w: i32, h: i32) -> Matrix {
        let (u, v) = (w as f32, h as f32);
        // Constant at _homography+0x6d in the pinned plugin.
        let (s, c) = (self.rotation * 0.017453294_f32).sin_cos();
        let a = self.aspect.sqrt();
        // The shipped GCC object factors v in the first translation
        // and shares reciprocals across the shift matrix entries.
        let mut m = mul(
            [
                [c, -s, (0.5 - 0.5 * c) * v + 0.5 * u * s],
                [s, c, -0.5 * v * s + 0.5 * u - 0.5 * u * c],
                ID[2],
            ],
            SWAP,
        );
        m = mul([[1., self.shear, 0.], [self.shear, 1., 0.], ID[2]], m);
        let shift = |m, amount: f32, u: f32, v: f32| {
            let e = amount.exp();
            let inv = 1. / (e + 1.);
            let fdb = self.focal_length / (14.4 + (v * (1. / u) - 1.) * 7.2);
            let rt = (0.5 * (fdb * (e - 1.) * inv).atan().clamp(-1.5, 1.5)).sin();
            let r = (-0.02 * self.orthocorrection * (rt * rt) + 1.).max(0.1);
            let k = 0.5 * ((e - 1.) * u);
            let row = [k * (1. / v), 2. * e * inv, -k * inv];
            let mut shifted = mul([[e, 0., 0.], row, [(e - 1.) * (1. / v), 0., 1.]], m);
            // Packed columns in the shipped shift products reduce the last
            // two terms first. The first column uses the scalar order.
            for j in 1..3 {
                shifted[1][j] = row[0] * m[0][j] + (row[1] * m[1][j] + row[2] * m[2][j]);
            }
            let m = shifted;
            mul([ID[0], [0., r, 0.5 * u * (1. - r)], ID[2]], m)
        };
        m = shift(m, self.lens_shift_v, u, v);
        m = shift(mul(SWAP, m), self.lens_shift_h, v, u);
        m = mul([[a, 0., 0.], [0., 1. / a, 0.], ID[2]], m);
        let [x, _, y, _] = bounds(Roi::new(0, 0, w, h, 1.), |p| project(&m, p));
        mul([[1., 0., -x], [0., 1., -y], ID[2]], m)
    }

    /// Build once for the full image. Neutral edits need no stage or buffers.
    pub fn warp(self, w: i32, h: i32) -> Option<Warp> {
        if self.is_neutral() || w < 1 || h < 1 {
            return None;
        }
        let input = Roi::new(0, 0, w, h, 1.);
        let forward = self.homography(w, h);
        let mut warp = Warp {
            input,
            output: input,
            forward,
            back: inverse(forward),
            crop: self.crop,
        };
        warp.output = warp.modify_roi_out(input)?;
        Some(warp)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Warp {
    input: Roi,
    output: Roi,
    forward: Matrix,
    back: Matrix,
    crop: [f32; 4],
}

impl Warp {
    /// Identical coefficients and offset for the device sampler.
    pub fn sampling_transform(&self, scale: f32) -> ([[f32; 3]; 3], [f32; 2]) {
        (self.back, self.offset(scale))
    }

    pub fn output(&self) -> Roi {
        self.output
    }

    fn offset(&self, scale: f32) -> [f32; 2] {
        let [l, r, t, b] = self.crop;
        [
            scale * (self.output.width as f32 / (r - l)) * l,
            scale * (self.output.height as f32 / (b - t)) * t,
        ]
    }

    pub fn distort_transform(&self, points: &mut [[f32; 2]]) {
        let [cx, cy] = self.offset(1.);
        par_bands_mut(points, 1, 100, |_, part| {
            for p in part {
                let [x, y] = project(&self.forward, *p);
                *p = [x - cx, y - cy];
            }
        });
    }

    pub fn distort_backtransform(&self, points: &mut [[f32; 2]]) {
        let [cx, cy] = self.offset(1.);
        par_bands_mut(points, 1, 100, |_, part| {
            for p in part {
                *p = project(&self.back, [p[0] + cx, p[1] + cy]);
            }
        });
    }

    /// None corresponds to the plugin disabling a piece smaller than four pixels.
    pub fn modify_roi_out(&self, input: Roi) -> Option<Roi> {
        let s = input.scale;
        let [xm, x_max, ym, y_max] = bounds(input, |[x, y]| {
            project(&self.forward, [x / s, y / s]).map(|v| v * s)
        });
        let [l, r, t, b] = self.crop;
        let width = ((x_max - xm + 1.) * (r - l)).floor() as i32;
        let height = ((y_max - ym + 1.) * (b - t)).floor() as i32;
        (width >= 4 && height >= 4).then_some(Roi {
            width,
            height,
            ..input
        })
    }

    pub fn modify_roi_in(&self, out: Roi, filter: Interpolator) -> Roi {
        let s = out.scale;
        let [cx, cy] = self.offset(s);
        let [xm, x_max, ym, y_max] = bounds(out, |[x, y]| {
            project(&self.back, [(x + cx) / s, (y + cy) / s]).map(|v| v * s)
        });
        let f = filter.half_width() as f32;
        let axis = |min: f32, max: f32, full: i32| {
            let extent = (s * full as f32).floor() as i32;
            let origin = ((min - f) as i32).max(0).min(extent);
            let size = (max + 2. * f - min + 1.) as i32;
            // GLib checks the upper bound first, even in an inverted interval.
            (
                origin,
                if size > extent - origin {
                    extent - origin
                } else {
                    size.max(4)
                },
            )
        };
        let (x, width) = axis(xm, x_max, self.input.width);
        let (y, height) = axis(ym, y_max, self.input.height);
        Roi::new(x, y, width, height, s)
    }
}
#[path = "fit.rs"]
mod fit;
pub use fit::*;
