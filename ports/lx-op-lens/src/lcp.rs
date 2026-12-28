// SPDX-License-Identifier: GPL-3.0-or-later
//! Rectilinear mapping adapted from RawTherapee rtengine/lcp.cc
//! Copyright (c) 2012 Oliver Duis. Coordinates precede camera rotation.
use crate::{par_bands_mut, sample::Sampler, sample_count, Pipe, ProcessError, Roi, SubpixelCoord};

#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub center: [f32; 2],
    pub focal: [f32; 2],
    pub radial: [f32; 3],
    /// Adobe order is Y, X.
    pub tangent: [f32; 2],
    pub scale: f32,
}
impl Plane {
    fn normalized(self, p: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - self.center[0]) * self.focal[0].recip(),
            (p[1] - self.center[1]) * self.focal[1].recip(),
        ]
    }
    fn polynomial(self, r: f32) -> f32 {
        let [a, b, c] = self.radial;
        1. + r * (a + r * (b + r * c))
    }
    fn project(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [ty, tx] = self.tangent;
        let r = x * x + y * y;
        let k = self.polynomial(r) + 2. * (ty * y + tx * x);
        [
            self.center[0] + self.focal[0] * (self.scale * (x * k + tx * r)),
            self.center[1] + self.focal[1] * (self.scale * (y * k + ty * r)),
        ]
    }
    pub fn words(self) -> [f32; 12] {
        let [x, y] = self.center;
        let [u, v] = self.focal;
        let [a, b, c] = self.radial;
        let [ty, tx] = self.tangent;
        [
            x,
            y,
            u,
            v,
            a,
            b,
            c,
            ty,
            tx,
            self.scale,
            u.recip(),
            v.recip(),
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lcp {
    pub base: Option<Plane>,
    pub ca: Option<[Plane; 3]>,
    pub vignette: Option<Plane>,
    pub center: [f32; 2],
    pub inverse_scale: f32,
}
impl Lcp {
    pub fn new(
        size: [i32; 2],
        base: Option<Plane>,
        ca: Option<[Plane; 3]>,
        vignette: Option<Plane>,
    ) -> Self {
        let center = size.map(|n| (n - 1) as f32 * 0.5);
        let mut m = Self {
            base,
            ca,
            vignette,
            center,
            inverse_scale: 1.,
        };
        // Only zoom in if the unscaled border would leave the image.
        let fits = |m: Self| {
            (0..=128).all(|i| {
                let [w, h] = center.map(|c| 2. * c);
                let t = i as f32 / 128.;
                [[w * t, 0.], [w * t, h], [0., h * t], [w, h * t]]
                    .into_iter()
                    .all(|p| {
                        m.map(p).into_iter().all(|[x, y]| {
                            x >= -0.001 && y >= -0.001 && x <= w + 0.001 && y <= h + 0.001
                        })
                    })
            })
        };
        if m.base.is_some() && !fits(m) {
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..18 {
                m.inverse_scale = (lo + hi) * 0.5;
                if fits(m) {
                    lo = m.inverse_scale
                } else {
                    hi = m.inverse_scale
                }
            }
            m.inverse_scale = lo.max(0.01);
        }
        m
    }
    pub fn warps(self) -> bool {
        self.base.is_some() || self.ca.is_some()
    }
    pub fn scaled(mut self, s: f32) -> Self {
        let scale = |mut p: Plane| {
            p.center = p.center.map(|x| x * s);
            p.focal = p.focal.map(|x| x * s);
            p
        };
        self.center = self.center.map(|x| x * s);
        self.base = self.base.map(scale);
        self.ca = self.ca.map(|a| a.map(scale));
        self.vignette = self.vignette.map(scale);
        self
    }
    pub fn map(&self, p: [f32; 2]) -> SubpixelCoord {
        let q =
            std::array::from_fn(|i| self.center[i] + (p[i] - self.center[i]) * self.inverse_scale);
        let green = self.base.map_or(q, |d| d.project(d.normalized(q)));
        if let Some([r, g, b]) = self.ca {
            let xy = g.normalized(green);
            [r.project(xy), green, b.project(xy)]
        } else {
            [green; 3]
        }
    }
    pub fn gain(&self, p: [f32; 2]) -> f32 {
        self.vignette.map_or(1., |v| {
            let [x, y] = v.normalized(p);
            1. / v.polynomial(x * x + y * y).max(1e-4)
        })
    }
    pub fn transform(self, points: &mut [[f32; 2]], forward: bool) -> bool {
        if !self.warps() {
            return false;
        }
        for p in points {
            if !forward {
                *p = self.map(*p)[1];
                continue;
            }
            // Invert the green mapping for source-space control points.
            let target = *p;
            for _ in 0..12 {
                let [x, y] = *p;
                let [u, v] = self.map(*p)[1];
                let (dx, dy) = (target[0] - u, target[1] - v);
                if dx.abs().max(dy.abs()) < 0.0001 {
                    break;
                }
                let [a, b] = self.map([x + 1., y])[1];
                let [c, d] = self.map([x, y + 1.])[1];
                let det = (a - u) * (d - v) - (b - v) * (c - u);
                if det.abs() < 1e-7 {
                    break;
                }
                *p = [
                    x + (dx * (d - v) - dy * (c - u)) / det,
                    y + (dy * (a - u) - dx * (b - v)) / det,
                ];
            }
        }
        true
    }
    pub fn roi(self, pipe: Pipe, mut r: Roi) -> Roi {
        if !self.warps() {
            return r;
        }
        let m = self.scaled(r.scale);
        let mut low = [f32::MAX; 2];
        let mut high = [f32::MIN; 2];
        let mut visit = |x, y| {
            for p in m.map([x as f32, y as f32]) {
                for i in 0..2 {
                    low[i] = low[i].min(p[i]);
                    high[i] = high[i].max(p[i]);
                }
            }
        };
        for x in r.x..r.x + r.width {
            visit(x, r.y);
            visit(x, r.y + r.height - 1)
        }
        for y in r.y..r.y + r.height {
            visit(r.x, y);
            visit(r.x + r.width - 1, y)
        }
        let bounds = |i: usize| {
            // Down, as in the other methods: one more pixel lies outside the photo.
            let n = (pipe.dimensions[i] as f32 * r.scale).floor().max(1.) as i32;
            let k = pipe.interpolation.half_width() as f32;
            let a = ((low[i] - k).floor() as i32).clamp(0, n - 1);
            let b = ((high[i] + k + 1.).ceil() as i32).clamp(a + 1, n);
            if r.scale != 1. {
                return (a, b - a);
            }
            // The demosaic supplies this window. RCD's fine detail depends on
            // where its tiles start, and its outer pixels are interpolated more
            // simply, so start on the tile grid and keep that border outside.
            // Every route then samples the pixels of a whole-frame demosaic.
            const TILE: i32 = 92;
            const BORDER: i32 = 20;
            let a = (a - BORDER).max(0) / TILE * TILE;
            let b = (b + BORDER).min(n);
            let b = if n - b < TILE { n } else { b };
            (a, b - a)
        };
        (r.x, r.width) = bounds(0);
        (r.y, r.height) = bounds(1);
        r
    }
    /// Correct a uniquely held demosaic buffer before the warp. Shared
    /// checkpoints instead use the separate destination in process().
    pub fn correct_input(&self, roi: Roi, pixels: &mut [f32]) -> Result<(), ProcessError> {
        let pixels = pixels
            .get_mut(..sample_count(roi, 4)?)
            .ok_or(ProcessError::BufferTooShort)?;
        self.scaled(roi.scale).apply_gain(roi, pixels, None);
        Ok(())
    }

    fn apply_gain(&self, roi: Roi, dst: &mut [f32], src: Option<&[f32]>) {
        let stride = roi.width as usize * 4;
        par_bands_mut(dst, stride, 16, |first, band| {
            if let Some(src) = src {
                let offset = first * stride;
                band.copy_from_slice(&src[offset..offset + band.len()]);
            }
            for (y, row) in band.chunks_exact_mut(stride).enumerate() {
                let y = (roi.y + (first + y) as i32) as f32;
                for (x, p) in row.chunks_exact_mut(4).enumerate() {
                    let gain = self.gain([(roi.x + x as i32) as f32, y]);
                    p[0] *= gain;
                    p[1] *= gain;
                    p[2] *= gain;
                }
            }
        });
    }

    pub fn process(
        self,
        pipe: Pipe,
        input: &[f32],
        ri: Roi,
        out: &mut [f32],
        ro: Roi,
        ch: usize,
        scratch: &mut Vec<f32>,
    ) -> Result<(), ProcessError> {
        if ch != 1 && ch != 4 {
            return Err(ProcessError::InvalidChannels);
        }
        let input = input
            .get(..sample_count(ri, ch)?)
            .ok_or(ProcessError::BufferTooShort)?;
        let out = out
            .get_mut(..sample_count(ro, ch)?)
            .ok_or(ProcessError::BufferTooShort)?;
        let m = self.scaled(ri.scale);
        let source = if ch == 4 && m.vignette.is_some() && pipe.mask_display != 128 {
            scratch.resize(input.len(), 0.);
            m.apply_gain(ri, scratch, Some(input));
            &scratch[..]
        } else {
            input
        };
        if !m.warps() {
            return crate::vignette::copy_roi(source, ri, out, ro, ch);
        }
        let sampler = Sampler::new(pipe.interpolation, source, ch, ri);
        let stride = ro.width as usize * ch;
        par_bands_mut(out, stride, 16, |first, band| {
            for (y, row) in band.chunks_exact_mut(stride).enumerate() {
                for (x, p) in row.chunks_exact_mut(ch).enumerate() {
                    let [r, g, b] = m
                        .map([(ro.x + x as i32) as f32, (ro.y + (first + y) as i32) as f32])
                        .map(|[u, v]| {
                            [
                                (u - ri.x as f32).clamp(0., (ri.width - 1) as f32),
                                (v - ri.y as f32).clamp(0., (ri.height - 1) as f32),
                            ]
                        });
                    if ch == 1 {
                        p[0] = sampler.at(g[0], g[1], 0).clamp(0., 1.)
                    } else if pipe.mask_display == 128 {
                        p.copy_from_slice(&sampler.rgba([g; 4]))
                    } else {
                        p.copy_from_slice(&sampler.rgba([r, g, b, g]))
                    }
                }
            }
        });
        Ok(())
    }
}

/// Calibration in fractions of the long side, centred on the sensor.
#[derive(Clone, Copy)]
pub struct Calibration {
    pub base: Option<Plane>,
    pub ca: Option<[Plane; 3]>,
    pub vignette: Option<Plane>,
}
impl Calibration {
    pub fn prepare(self, size: [i32; 2]) -> Lcp {
        let d = size[0].max(size[1]) as f32;
        let pixel = |mut m: Plane| {
            m.center = std::array::from_fn(|i| (size[i] - 1) as f32 * 0.5 + m.center[i] * d);
            m.focal = m.focal.map(|f| f * d);
            m
        };
        Lcp::new(
            size,
            self.base.map(pixel),
            self.ca.map(|a| a.map(pixel)),
            self.vignette.map(pixel),
        )
    }
}
