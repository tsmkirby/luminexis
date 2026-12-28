//! Immutable per-revision data shared by render strips and the resident shader.
use crate::look::multiply;
use crate::{
    CubeLut, LookError, LookProfile, LookTable, RgbTableSpace, apply_amount, apply_look_table,
};
type Matrix = [[f32; 3]; 3];
const SRGB: RgbTableSpace = RgbTableSpace {
    primaries: 0,
    gamma: 1,
};
const PRO: RgbTableSpace = RgbTableSpace {
    primaries: 2,
    gamma: 0,
};
#[derive(Debug)]
pub struct PreparedLook {
    pub base: Option<String>,
    default_amount: f32,
    adjustable: bool,
    cube: bool,
    hsv: Option<LookTable>,
    space: RgbTableSpace,
    matrices: [Matrix; 6],
    table_amount: f32,
    lattice: Option<CubeLut>,
    curves: Vec<[f32; 3]>,
    gray: Option<[f32; 8]>,
}

fn curve(points: Option<&[(f32, f32)]>, x: f32) -> f32 {
    let Some(p) = points else { return x };
    let x = x * 255.;
    let i = p.partition_point(|v| v.0 < x).clamp(1, p.len() - 1);
    let ((a, b), (c, d)) = (p[i - 1], p[i]);
    (b + (d - b) * ((x - a) / (c - a)).clamp(0., 1.)) / 255.
}
impl PreparedLook {
    pub fn parse(bytes: &[u8], cube: bool) -> Result<Self, LookError> {
        let mut out = Self {
            base: None,
            default_amount: 1.,
            adjustable: true,
            cube,
            hsv: None,
            space: SRGB,
            matrices: [
                SRGB.from_working(),
                SRGB.to_working(),
                PRO.from_working(),
                PRO.to_working(),
                SRGB.from_working(),
                SRGB.to_working(),
            ],
            table_amount: 1.,
            lattice: None,
            curves: vec![],
            gray: None,
        };
        if cube {
            out.lattice = Some(crate::parse_cube(bytes)?);
            return Ok(out);
        }
        let LookProfile {
            camera_profile,
            amount,
            supports_amount,
            look_table,
            rgb_table,
            table_amount,
            tone_curve,
            channels,
            monochrome,
            gray_mixer,
            unresolved_tables,
            ..
        } = crate::parse_look(bytes)?;
        if !unresolved_tables.is_empty() {
            return Err(LookError::Unsupported("missing look table"));
        }
        if look_table.as_ref().is_some_and(|t| t.sat_divs < 2)
            || !amount.is_finite()
            || !table_amount.is_finite()
            || !gray_mixer.iter().all(|x| x.is_finite())
        {
            return Err(LookError::InvalidTable);
        }
        out.base = camera_profile;
        out.default_amount = amount;
        out.adjustable = supports_amount;
        out.hsv = look_table;
        out.table_amount = table_amount;
        if let Some(rgb) = rgb_table {
            out.space = rgb.space();
            out.matrices[0] = out.space.from_working();
            out.matrices[1] = out.space.to_working();
            out.lattice = Some(CubeLut {
                title: String::new(),
                size: rgb.divisions as usize,
                domain_min: [0.; 3],
                domain_max: [1.; 3],
                samples: rgb
                    .samples
                    .chunks_exact(3)
                    .map(|p| [p[0], p[1], p[2]])
                    .collect(),
            });
        }
        if tone_curve.is_some() || channels.iter().any(Option::is_some) {
            for p in channels.iter().chain([&tone_curve]).flatten() {
                if p.windows(2).any(|w| w[0].0 >= w[1].0)
                    || p.iter().any(|(x, y)| !x.is_finite() || !y.is_finite())
                {
                    return Err(LookError::InvalidTable);
                }
            }
            out.curves = (0..=4080)
                .map(|i| {
                    let y = curve(tone_curve.as_deref(), i as f32 / 4080.);
                    std::array::from_fn(|c| curve(channels[c].as_deref(), y))
                })
                .collect();
        }
        out.gray = monochrome.then_some(gray_mixer);
        Ok(out)
    }
    /// The hue and saturation table. Camera Raw runs it on the scene, right
    /// behind the table of the camera profile and before the tone curve.
    pub fn table(&self) -> Option<&LookTable> {
        self.hsv.as_ref()
    }
    pub fn with_table(mut self, table: LookTable) -> Self {
        self.hsv = Some(table);
        self
    }
    /// Work for the finished picture, besides the table.
    pub fn finishes(&self) -> bool {
        self.lattice.is_some() || !self.curves.is_empty() || self.gray.is_some()
    }
    pub fn supports_amount(&self) -> bool { self.adjustable }

    pub fn amount(&self, percent: Option<f32>) -> f32 {
        if self.adjustable {
            percent
                .map_or(self.default_amount, |p| p / 100.)
                .clamp(0., 2.)
        } else {
            1.
        }
    }
    /// `table` is false when the camera stage has already run the table.
    pub fn pixel(&self, input: [f32; 3], amount: f32, table: bool) -> [f32; 3] {
        if amount == 0. {
            return input;
        }
        let input = input.map(|v| if v.is_finite() { v } else { 0. });
        let mut x = input;
        if let Some(t) = self.hsv.as_ref().filter(|_| table) {
            x = multiply(
                self.matrices[3],
                apply_look_table(t, multiply(self.matrices[2], x)),
            );
        }
        if let Some(lut) = &self.lattice {
            let encoded = multiply(self.matrices[0], x).map(|v| self.space.encode(v));
            let y = lut.sample(encoded);
            let y = apply_amount(
                encoded,
                y,
                if self.cube { amount } else { self.table_amount },
            );
            x = multiply(
                self.matrices[1],
                y.map(|v| self.space.decode(v.clamp(0., 1.))),
            );
            if self.cube {
                return x;
            }
        }
        if !self.curves.is_empty() || self.gray.is_some() {
            let mut y = multiply(self.matrices[4], x).map(|v| SRGB.encode(v).clamp(0., 1.));
            if !self.curves.is_empty() {
                for c in 0..3 {
                    let q = y[c] * 4080.;
                    let i = (q as usize).min(4079);
                    let a = self.curves[i][c];
                    y[c] = a + (self.curves[i + 1][c] - a) * (q - i as f32);
                }
            }
            if let Some(gray) = self.gray {
                let (h, s, _) = crate::dcp::rgb_to_hsv(y);
                let t = if h < 1. {
                    h * 2.
                } else if h < 4. {
                    h + 1.
                } else if h < 5. {
                    5. + (h - 4.) * 2.
                } else {
                    h + 2.
                };
                let i = (t as usize).min(7);
                let gain = gray[i] + (gray[(i + 1) % 8] - gray[i]) * (t - i as f32);
                y = [(y[0] * 0.2126 + y[1] * 0.7152 + y[2] * 0.0722) * (1. + s * gain / 100.); 3];
            }
            x = multiply(self.matrices[5], y.map(|v| SRGB.decode(v.clamp(0., 1.))));
        }
        apply_amount(input, x, amount).map(|v| v.clamp(0., 1.))
    }
    /// Header offsets shared with creative.wgsl. The first word is updated independently on Amount changes.
    pub fn pack(&self, amount: f32, table: bool) -> ([f32; 88], Vec<f32>) {
        let mut p = [0.; 88];
        p[0] = amount;
        p[1] = self.cube as u8 as f32;
        p[2] = self.table_amount.clamp(0., 2.);
        p[3] = self.space.gamma as f32;
        let mut data = Vec::new();
        if let Some(t) = self.hsv.as_ref().filter(|_| table) {
            p[4..8].copy_from_slice(&[
                t.hue_divs as f32,
                t.sat_divs as f32,
                t.val_divs as f32,
                t.encoding as f32,
            ]);
            data.extend_from_slice(&t.data);
        }
        if let Some(l) = &self.lattice {
            p[8] = l.size as f32;
            p[9] = (l.samples.len() == l.size) as u8 as f32;
            p[10] = data.len() as f32;
            p[11..14].copy_from_slice(&l.domain_min);
            p[14..17].copy_from_slice(&l.domain_max);
            data.extend_from_slice(l.samples.as_flattened());
        }
        if !self.curves.is_empty() {
            p[17] = 1.;
            p[18] = data.len() as f32;
            data.extend_from_slice(self.curves.as_flattened());
        }
        if let Some(g) = self.gray {
            p[19] = 1.;
            p[20..28].copy_from_slice(&g);
        }
        for (i, m) in self.matrices.iter().enumerate() {
            p[28 + i * 9..37 + i * 9].copy_from_slice(m.as_flattened());
        }
        if data.is_empty() {
            data.push(0.);
        }
        (p, data)
    }
    pub fn strip(&self, pixels: &mut [f32], amount: f32, table: bool) {
        if amount == 0. {
            return;
        }
        #[cfg(target_arch = "x86_64")]
        let pixels = if lx_vmath::available() {
            let n = pixels.len() / 32 * 32;
            unsafe {
                wide::run(self, &mut pixels[..n], amount, table);
            }
            &mut pixels[n..]
        } else {
            pixels
        };
        for p in pixels.chunks_exact_mut(4) {
            let rgb = self.pixel([p[0], p[1], p[2]], amount, table);
            p[..3].copy_from_slice(&rgb);
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod wide {
    use super::*;
    use lx_vmath::lanes::*;
    use std::arch::x86_64::*;

    #[inline(always)]
    fn unit(x: F) -> F {
        min(max(x, f(0.)), f(1.))
    }
    #[inline(always)]
    fn transform(m: Matrix, x: [F; 3]) -> [F; 3] {
        each3!(i=>x[0]*m[i][0]+x[1]*m[i][1]+x[2]*m[i][2])
    }
    #[inline(always)]
    fn transfer(x: F, g: u32, inv: bool) -> F {
        match (g, inv) {
            (0, _) => x,
            (1, false) => pick(
                x.le(f(0.0031308)),
                x * 12.92,
                max(x, f(0.0031308)).powf(1. / 2.4) * 1.055 - 0.055,
            ),
            (1, true) => pick(
                x.le(f(0.04045)),
                x / 12.92,
                ((max(x, f(0.04045)) + 0.055) / 1.055).powf(2.4),
            ),
            (4, false) => pick(
                x.lt(f(0.018053969)),
                x * 4.5,
                max(x, f(0.)).powf(0.45) * 1.0992968 - (1.0992968 - 1.),
            ),
            (4, true) => pick(
                x.lt(f(0.018053969 * 4.5)),
                x / 4.5,
                ((max(x, f(0.)) + 1.0992968 - 1.) / 1.0992968).powf(1. / 0.45),
            ),
            _ => {
                let e = if g == 2 { 1.8 } else { 2.2 };
                max(x, f(0.)).powf(if inv { e } else { 1. / e })
            }
        }
    }
    #[inline(always)]
    fn get(data: &[[f32; 3]], index: F, c: usize) -> F {
        let i = min(max(index, f(0.)), f((data.len() - 1) as f32)) * 3. + c as f32;
        // Parsed tables are nonempty. Their flattened offsets fit exactly in f32.
        unsafe {
            F(_mm256_i32gather_ps::<4>(
                data.as_flattened().as_ptr(),
                _mm256_cvttps_epi32(i.0),
            ))
        }
    }
    #[inline(always)]
    fn line(data: &[[f32; 3]], q: F, c: usize) -> F {
        let i = min(q.floor(), f((data.len() - 2) as f32));
        let a = get(data, i, c);
        a + (get(data, i + 1., c) - a) * (q - i)
    }
    #[inline(always)]
    fn sort(a: (F, F), b: (F, F)) -> ((F, F), (F, F)) {
        let m = a.0.lt(b.0);
        (
            (pick(m, b.0, a.0), pick(m, b.1, a.1)),
            (pick(m, a.0, b.0), pick(m, a.1, b.1)),
        )
    }
    #[inline(always)]
    fn sample(l: &CubeLut, v: [F; 3]) -> [F; 3] {
        let n = l.size as f32;
        let q = each3!(c=>unit((v[c]-l.domain_min[c])/(l.domain_max[c]-l.domain_min[c]).max(1e-8))*(n-1.));
        let data = &l.samples;
        if data.len() == l.size {
            return each3!(c=>line(data,q[c],c));
        }
        let i = each3!(c=>min(q[c].floor(),f(n-2.)));
        let [r, g, b] = each3!(c=>q[c]-i[c]);
        let (x, y) = sort((r, f(1.)), (g, f(n)));
        let (y, z) = sort(y, (b, f(n * n)));
        let (x, y) = sort(x, y);
        let k = i[0] + (i[1] + i[2] * n) * n;
        each3!(c=>{
            let a=get(data,k,c);
            let b=get(data,k+x.1,c);
            let d=get(data,k+x.1+y.1,c);
            let e=get(data,k+(1.+n+n*n),c);
            a+x.0*(b-a)+y.0*(d-b)+z.0*(e-d)
        })
    }
    #[inline(always)]
    fn hsv([r, g, b]: [F; 3]) -> [F; 3] {
        let v = max(r, max(g, b));
        let gap = v - min(r, min(g, b));
        let d = max(gap, f(f32::MIN_POSITIVE));
        let h = pick(
            r.eq(v),
            (g - b) / d,
            pick(g.eq(v), (b - r) / d + 2., (r - g) / d + 4.),
        );
        [
            pick(h.lt(f(0.)), h + 6., h),
            gap / max(v, f(f32::MIN_POSITIVE)),
            v,
        ]
    }
    #[inline(always)]
    fn plane(data: &[[f32; 3]], a: F, b: F, h: F, s: F, c: usize) -> F {
        let x = get(data, a, c);
        let y = get(data, a + 1., c);
        let u = x + (get(data, b, c) - x) * h;
        let v = y + (get(data, b + 1., c) - y) * h;
        u + (v - u) * s
    }
    #[inline(always)]
    fn map_hsv(t: &LookTable, rgb: [F; 3]) -> [F; 3] {
        let [h, s, v] = hsv(each3!(i=>max(rgb[i],f(0.))));
        let encoded = t.encoding == 1 && t.val_divs > 1;
        let nh = t.hue_divs as f32;
        let ns = t.sat_divs as f32;
        let nv = t.val_divs as f32;
        let hx = h * (nh / 6.);
        let sy = s * (ns - 1.);
        let vz = unit(if encoded {
            transfer(unit(v), 1, false)
        } else {
            v
        }) * (nv - 1.);
        let hi = min(hx.floor(), f(nh - 1.));
        let si = min(sy.floor(), f(ns - 2.));
        let vi = min(vz.floor(), f((nv - 2.).max(0.)));
        let next = pick((hi + 1.).ge(f(nh)), f(0.), hi + 1.);
        let stride = nh * ns;
        let a = vi * stride + hi * ns + si;
        let b = vi * stride + next * ns + si;
        let (data, _) = t.data.as_chunks::<3>();
        let adj = each3!(c=>{
            let low=plane(data,a,b,hx-hi,sy-si,c);
            if nv==1.{low}else{low+(plane(data,a+stride,b+stride,hx-hi,sy-si,c)-low)*(vz-vi)}
        });
        let hue = h + adj[0] / 60.;
        let sat = unit(s * adj[1]);
        let value = if encoded {
            transfer(max(transfer(v, 1, false) * adj[2], f(0.)), 1, true)
        } else {
            max(v * adj[2], f(0.))
        };
        each3!(c=>{
            let angle=hue+[0.,4.,2.][c];
            let wrapped=angle-(angle/6.).floor()*6.;
            value*(f(1.)-sat*unit(f(2.)-(wrapped-3.).abs()))
        })
    }
    #[inline(always)]
    fn grayscale(g: [f32; 8], y: [F; 3]) -> [F; 3] {
        let [h, s, _] = hsv(y);
        let t = pick(
            h.lt(f(1.)),
            h * 2.,
            pick(
                h.lt(f(4.)),
                h + 1.,
                pick(h.lt(f(5.)), f(5.) + (h - 4.) * 2., h + 2.),
            ),
        );
        let i = min(t.floor(), f(7.));
        let mut gain = f(0.);
        for j in 0..8 {
            let v = f(g[j]) + (t - i) * (g[(j + 1) % 8] - g[j]);
            gain = pick(i.eq(f(j as f32)), v, gain);
        }
        [(y[0] * 0.2126 + y[1] * 0.7152 + y[2] * 0.0722) * (f(1.) + s * gain / 100.); 3]
    }
    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn run(l: &PreparedLook, pixels: &mut [f32], a: f32, table: bool) {
        for p in pixels.chunks_exact_mut(32) {
            let p: &mut [f32; 32] = p.try_into().unwrap();
            let [r, g, b, alpha] = load(p);
            let rgb = [r, g, b];
            let input = each3!(c=>pick(rgb[c].abs().le(f(f32::MAX)),rgb[c],f(0.)));
            let mut x = input;
            if let Some(t) = l.hsv.as_ref().filter(|_| table) {
                x = transform(l.matrices[3], map_hsv(t, transform(l.matrices[2], x)));
            }
            if let Some(lut) = &l.lattice {
                let v = transform(l.matrices[0], x);
                let g = l.space.gamma;
                let e = each3!(c=>transfer(v[c],g,false));
                let y = sample(lut, e);
                let w = if l.cube {
                    a
                } else {
                    l.table_amount.clamp(0., 2.)
                };
                x = transform(
                    l.matrices[1],
                    each3!(c=>transfer(unit(e[c]+(y[c]-e[c])*w),g,true)),
                );
            }
            if !l.curves.is_empty() || l.gray.is_some() {
                let v = transform(l.matrices[4], x);
                let mut y = each3!(c=>unit(transfer(v[c],1,false)));
                if !l.curves.is_empty() {
                    y = each3!(c=>line(&l.curves,y[c]*4080.,c));
                }
                if let Some(g) = l.gray {
                    y = grayscale(g, y);
                }
                x = transform(l.matrices[5], each3!(c=>transfer(unit(y[c]),1,true)));
            }
            if !l.cube {
                x = each3!(c=>unit(input[c]+(x[c]-input[c])*a));
            }
            store([x[0], x[1], x[2], alpha], p);
        }
    }
}
