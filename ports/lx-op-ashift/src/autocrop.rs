//! ashift.c:2540-2795. The crop optimizer uses the full endpoints,
//! unlike raster projection, which uses the last pixel index.
use super::project;
use crate::{simplex, Warp};

fn cross([a, b, c]: [f32; 3], [d, e, f]: [f32; 3]) -> [f32; 3] {
    let v = [b * f - c * e, c * d - a * f, a * e - b * d];
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let factor = if len > 0. { 1. / len } else { 1. };
    v.map(|x| x * factor)
}

fn constrain(p: &mut [f64]) {
    for (i, v) in p.iter_mut().enumerate() {
        let limit = if i == 2 {
            std::f64::consts::FRAC_PI_2
        } else {
            1.
        };
        *v = v.abs();
        if *v > limit {
            *v = limit - *v;
        }
    }
}

impl Warp {
    /// Unconstrained largest area, or a fixed width and height ratio.
    /// Pass the original dimensions for ASHIFT_CROP_ASPECT.
    /// None on failure lets the caller keep the previous crop.
    pub fn automatic_crop(&self, aspect: Option<[f32; 2]>) -> Option<[f32; 4]> {
        let (w, h) = (self.input.width as f32, self.input.height as f32);
        let [aw, ah] = aspect.unwrap_or([w, h]);
        if !(aw > 0. && ah > 0. && aw.is_finite() && ah.is_finite()) {
            return None;
        }
        let angle = ah.atan2(aw);
        let corners = [[0., 0.], [0., h], [w, h], [w, 0.]].map(|p| {
            let [x, y] = project(&self.forward, p);
            [x, y, 1.]
        });
        let span = |i: usize| {
            let values = corners.map(|v| v[i]);
            values.into_iter().fold(f32::MIN_POSITIVE, f32::max)
                - values.into_iter().fold(f32::MAX, f32::min)
        };
        let edges = [0, 1, 2, 3].map(|i| cross(corners[i], corners[(i + 1) % 4]));
        let center = |p: &[f64]| project(&self.forward, [p[0] as f32 * w, p[1] as f32 * h]);
        let alpha = |p: &[f64]| if aspect.is_none() { p[2] as f32 } else { angle };
        let area = |p: &[f64]| {
            let [x, y] = center(p);
            let a = alpha(p);
            let (s, c) = a.sin_cos();
            let lines = [s, -s].map(|dy| cross([x, y, 1.], [x + 10. * c, y + 10. * dy, 1.]));
            let mut d2 = f32::MAX;
            for edge in edges {
                for line in lines {
                    let [u, v, z] = cross(edge, line);
                    if u.abs() < 1e-10 && v.abs() < 1e-10 && z.abs() < 1e-10 {
                        return 0.;
                    }
                    if z == 0. {
                        continue;
                    }
                    let dx = x - u / z;
                    let dy = y - v / z;
                    d2 = d2.min(dx * dx + dy * dy);
                }
            }
            2. * d2 * (2. * a).sin()
        };
        let mut start = [0.5, 0.5, angle as f64];
        let n = if aspect.is_none() { 3 } else { 2 };
        let p = &mut start[..n];
        if simplex::minimize(p, 100., 0.5, 100, Some(constrain), |p| -f64::from(area(p))) >= 100 {
            return None;
        }
        let a = alpha(p);
        let d = (area(p).abs() / (2. * (2. * a).sin())).sqrt();
        let [x, y] = center(p);
        let (s, c) = a.sin_cos();
        let (ow, oh) = (span(0), span(1));
        let bounds = [
            (x - d * c) / ow,
            (x + d * c) / ow,
            (y - d * s) / oh,
            (y + d * s) / oh,
        ]
        .map(|x| x.clamp(0., 1.));
        (bounds[1] > bounds[0] && bounds[3] > bounds[2]).then_some(bounds)
    }
}

impl Warp {
    /// Preserve the requested rectangle when possible. Otherwise find the
    /// largest uniform scale with a feasible centre, then project the old
    /// centre onto that convex set in pixel space. Bounds are L,R,T,B.
    pub fn constrain_crop(&self, [l,r,t,b]: [f32;4]) -> [f32;4] {
        let (w,h) = (self.input.width as f32, self.input.height as f32);
        let (ow,oh) = (self.output.width as f64,self.output.height as f64);
        let mut corners = [[0.,0.],[w-1.,0.],[w-1.,h-1.],[0.,h-1.]];
        self.distort_transform(&mut corners);
        let corners = corners.map(|p| p.map(f64::from));
        let [l,r,t,b] = [l,r,t,b].map(f64::from);
        let (cx,cy) = ((l+r)*ow/2.,(t+b)*oh/2.);
        let (rx,ry) = ((r-l)*ow/2.,(b-t)*oh/2.);
        let nearest = |scale: f64| {
            let edges = [0,1,2,3].map(|i| {
                let [x,y] = corners[i];
                let [u,v] = corners[(i+1)%4];
                let (a,b) = (v-y,x-u);
                let norm = a.hypot(b);
                let (a,b) = (a/norm,b/norm);
                [a,b,a*x+b*y-scale*(a.abs()*rx+b.abs()*ry)]
            });
            let valid = |x:f64,y:f64| edges.iter().all(|&[a,b,c]| a*x+b*y <= c+1e-8);
            if valid(cx,cy) {return Some((cx,cy));}
            let mut best = None;
            let mut distance = f64::INFINITY;
            let mut offer = |x:f64,y:f64| {
                let d = (x-cx).hypot(y-cy);
                if d < distance && valid(x,y) { best=Some((x,y)); distance=d; }
            };
            for (i,&[a,b,c]) in edges.iter().enumerate() {
                let d = a*cx+b*cy-c;
                offer(cx-a*d,cy-b*d);
                for &[u,v,z] in &edges[..i] {
                    let det = a*v-u*b;
                    if det.abs()>1e-12 { offer((c*v-z*b)/det,(a*z-u*c)/det); }
                }
            }
            best
        };
        let mut scale = 1.;
        let (x,y) = nearest(scale).unwrap_or_else(|| {
            let mut hi=1.;
            scale=0.;
            let mut centre=nearest(0.).unwrap_or((cx,cy));
            for _ in 0..32 {
                let mid=(scale+hi)*0.5;
                if let Some(p)=nearest(mid) { centre=p; scale=mid; } else { hi=mid; }
            }
            centre
        });
        [(x-rx*scale)/ow,(x+rx*scale)/ow,(y-ry*scale)/oh,(y+ry*scale)/oh]
            .map(|x| x.clamp(0.,1.) as f32)
    }
}

#[test]
fn shipped_crop() {
    // p623_ashift_oracle.py --fit-only, fit-crop.1.out and fit-crop.8.out
    let w = crate::Data {
        rotation: 11.,
        lens_shift_v: -0.34,
        lens_shift_h: 0.25,
        shear: 0.08,
        focal_length: 28.,
        orthocorrection: 0.,
        aspect: 1.,
        crop: [0., 1., 0., 1.],
    }
    .warp(192, 144)
    .unwrap();
    for (aspect, expected) in [
        (None, [0.040838465, 0.7524092, 0.013982261, 0.77433544]),
        (
            Some([192., 144.]),
            [0.03737103, 0.76723105, 0.07819193, 0.7511756],
        ),
    ] {
        let actual = w.automatic_crop(aspect).unwrap();
        println!("{actual:?}");
        for (a, b) in actual.into_iter().zip(expected) {
            assert!((a - b).abs() <= 1e-5, "{actual:?} vs {expected:?}")
        }
    }
}
