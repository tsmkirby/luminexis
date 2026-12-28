// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from GreyCard by Jess Olmstead and contributors.
#[derive(Clone, Copy, Debug)]
pub struct Vignette {
    pub center: [f32; 2],
    pub roundness: f32,
    pub midpoint: f32,
    pub feather: f32,
}

impl Vignette {
    pub fn at(&self, u: f32, v: f32, aspect: f32) -> f32 {
        let (p, q) = (2.0 * (u - self.center[0]), 2.0 * (v - self.center[1]));
        let r = self.roundness.clamp(-1.0, 1.0);
        // Towards a circle: the long side stretched by the aspect's
        // power, then the whole scaled so the long side's middle stays
        // at one.
        let stretch = if aspect >= 1.0 { aspect } else { 1.0 / aspect }.powf(r.max(0.0));
        let (x, y) = if aspect >= 1.0 {
            (p, q / stretch)
        } else {
            (p / stretch, q)
        };
        // Towards a rectangle: a superellipse.
        let n = if r < 0.0 { 2.0 / (1.0 + 0.85 * r) } else { 2.0 };
        let d = (x.abs().powf(n) + y.abs().powf(n)).powf(1.0 / n) / std::f32::consts::SQRT_2;
        let m = self.midpoint.clamp(0.0, 1.0);
        smoothstep(m, m + self.feather.clamp(0.0, 1.0), d)
    }

    /// The vignette on a display-referred color `c`, linear, at `stops`
    /// of it (the amount times [`Vignette::at`]): darkening scales the
    /// light by `2^stops`, toward black, so hue and chroma hold as on a
    /// multiply. Lightening is the same stops in the shadows, rolled
    /// off toward display white, `v / (k + v (1 - k))` with `k` the
    /// darkening's scale: black stays black, white stays white, and
    /// nothing between clips, where a multiply up would clip the sky
    /// and a paint toward white would wash the shadows grey. Under black
    /// (a color outside the space, which the output's rail or clip
    /// takes) the shadows' slope goes on. Nothing at zero. The shader's
    /// `vignette_shown` is this.
    #[inline]
    pub fn shown(c: [f32; 3], stops: f32) -> [f32; 3] {
        let k = (-stops.abs()).exp2();
        if stops < 0.0 {
            c.map(|v| v * k)
        } else if stops > 0.0 {
            c.map(|v| {
                if v > 0.0 {
                    v / (k + v * (1.0 - k))
                } else {
                    v / k
                }
            })
        } else {
            c
        }
    }
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if e1 - e0 < 1e-6 {
        return if x < e1 { 0.0 } else { 1.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Full cropped frame in pixels, and the origin of this window in it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plan(pub [f32; 12]);

impl Plan {
    pub fn new(v: crate::Values, full: [u32; 2], origin: [u32; 2]) -> Option<Self> {
        if v.vignette_amount == 0. {
            return None;
        }
        let [w, h] = full.map(|x| x as f32);
        let aspect = w / h;
        let r = v.roundness / 100.;
        let shape = Vignette {
            center: [0.5; 2],
            roundness: r,
            midpoint: v.midpoint / 100.,
            feather: v.feather / 100.,
        };
        let stretch = aspect.max(1. / aspect).powf(r.max(0.));
        let n = if r < 0. { 2. / (1. + 0.85 * r) } else { 2. };
        let corner = shape.at(0., 0., aspect);
        if corner == 0. {
            return None;
        }
        Some(Self([
            w,
            h,
            origin[0] as f32,
            origin[1] as f32,
            stretch,
            n,
            shape.midpoint,
            shape.midpoint + shape.feather,
            v.vignette_amount / 100. / corner,
            v.vignette_highlights / 100.,
            v.vignette_style as u32 as f32,
            0.,
        ]))
    }
    pub fn scene(self) -> bool {
        self.0[10] == 0.
    }
    pub fn apply(self, pixels: &mut [f32], stride: usize) {
        lx_par::par_bands_mut(pixels, 4, 1024, |first, p| self.strip(p, first, stride));
    }
    pub fn strip(self, pixels: &mut [f32], first: usize, stride: usize) {
        let [w, h, ox, oy, s, n, m, end, amount, high, style, _] = self.0;
        let power = |x: f32| if n == 2. { x * x } else { x.abs().powf(n) };
        for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
            let k = first + i;
            let x = 2. * ((ox + (k % stride) as f32 + 0.5) / w - 0.5);
            let y = 2. * ((oy + (k / stride) as f32 + 0.5) / h - 0.5);
            let d = if w >= h {
                power(x) + power(y / s)
            } else {
                power(x / s) + power(y)
            };
            let d = if n == 2. { d.sqrt() } else { d.powf(1. / n) } / std::f32::consts::SQRT_2;
            let a = amount * smoothstep(m, end, d);
            if a == 0. {
                continue;
            }
            if style == 2. {
                for c in &mut p[..3] {
                    *c += (f32::from(a > 0.) - *c) * a.abs();
                }
                continue;
            }
            let mut stops = 2. * a;
            if a < 0. && high > 0. {
                let l = p[0] * 0.2627 + p[1] * 0.678 + p[2] * 0.0593;
                stops *= 1.
                    - high
                        * if style == 0. {
                            smoothstep(0.18, 2., l)
                        } else {
                            smoothstep(0.35, 1., l)
                        };
            }
            let gain = if style == 1. && a > 0. {
                let k = (-stops).exp2();
                1. / (k + p[0].max(p[1]).max(p[2]).clamp(0., 1.) * (1. - k))
            } else {
                stops.exp2()
            };
            for c in &mut p[..3] {
                *c *= gain;
            }
        }
    }
}

#[test]
fn oracle_window() {
    for roundness in [-80., 0., 70.] {
        let shape = Vignette {
            center: [0.5; 2],
            midpoint: 0.2,
            roundness: roundness / 100.,
            feather: 0.6,
        };
        let values = crate::Values {
            roundness,
            midpoint: 20.,
            feather: 60.,
            vignette_amount: -50.,
            ..Default::default()
        };
        let mut frame = vec![1.; 137 * 99 * 4];
        Plan::new(values, [137, 99], [0, 0])
            .unwrap()
            .apply(&mut frame, 137);
        let mut window = vec![1.; 43 * 29 * 4];
        Plan::new(values, [137, 99], [15, 19])
            .unwrap()
            .apply(&mut window, 43);
        for y in 0..29 {
            for x in 0..43 {
                let a = shape.at(
                    (x as f32 + 15.5) / 137.,
                    (y as f32 + 19.5) / 99.,
                    137. / 99.,
                );
                let expected = Vignette::shown([1.; 3], -a / shape.at(0., 0., 137. / 99.))[0];
                let p = window[4 * (y * 43 + x)];
                assert_eq!(p.to_bits(), frame[4 * ((y + 19) * 137 + x + 15)].to_bits());
                assert!((p - expected).abs() <= 1e-5);
            }
        }
    }
}
