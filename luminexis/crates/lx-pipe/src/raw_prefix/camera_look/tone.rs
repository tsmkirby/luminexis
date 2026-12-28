// Adapted from GreyCard (Jess Olmstead, GPL-3), greycard-core/src/tone_curve.rs.
// Natural cubic spline and ToneCurve::default_render points.
// This product includes DNG technology under license by Adobe.
//
// The spline is the natural cubic spline through the points: one cubic
// between each pair, the whole twice continuously differentiable, its
// second derivative zero at both ends. The curve's second derivatives
// at the points come from the tridiagonal system that continuity
// gives, solved by elimination down the diagonal and substitution back
// up (the natural cubic spline as Burden and Faires, *Numerical
// Analysis*, set it out). Before the first point and past the last the
// curve holds the end point's value.
//
// A file's own render with a negative `BaselineExposure` puts that
// exposure in its curve rather than before it
// ([`ToneCurve::after_negative_exposure`]): a ramp that keeps white at
// one, ported from rawler's `ToneCurve::negative_exposure`
// (`dng/profile_render/tone_curve.rs` in dnglab's rawler, LGPL-2.1,
// copyright 2026 Daniel Vogelbacher), which follows the DNG SDK's
// exposure tone (Adobe).
//
// A file's own render whose file carries no curve takes
// [`ToneCurve::default_render`]: the points of rawler's
// `DEFAULT_RENDER_POINTS` (the same file, LGPL-2.1, copyright 2026
// Daniel Vogelbacher), the curve rawler's reference render takes in
// the same place.
//

use super::*;
use std::sync::Mutex;

const N: usize = 4096;
const DEFAULT: &[(f32, f32)] = &[
    (0., 0.),
    (0.02, 0.012),
    (0.08, 0.073),
    (0.25, 0.291),
    (0.55, 0.655),
    (1., 1.),
];
const LINE: &[(f32, f32)] = &[(0., 0.), (1., 1.)];

pub(crate) struct Tone {
    pub hash: [u8; 32],
    pub input: [f32; 9],
    pub output: [f32; 9],
    pub table: Vec<f32>,
    pub knee: f32,
    pub room: f32,
    pub rate: f32,
}

pub(crate) fn prepare(history: &History) -> Option<Arc<Tone>> {
    if !history.uses_profile_curve() {
        return None;
    }
    let (hash, profile) = history.camera_profile.as_ref()?;
    // One bounded cache shared across strip walks, export bands and GPU sessions.
    static LAST: Mutex<Option<Arc<Tone>>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = last.as_ref().filter(|t| t.hash == *hash) {
        return Some(t.clone());
    }
    let t = Arc::new(Tone::new(*hash, profile.tone_curve.as_deref()));
    *last = Some(t.clone());
    Some(t)
}

impl Tone {
    fn new(hash: [u8; 32], points: Option<&[(f32, f32)]>) -> Self {
        let p = points.unwrap_or(DEFAULT);
        let p = if (2..=65536).contains(&p.len())
            && p.windows(2).all(|w| w[0].0 < w[1].0)
            && p.iter()
                .all(|&(x, y)| (0.0..=1.).contains(&x) && (0.0..=1.).contains(&y))
        {
            p
        } else {
            LINE
        };
        let spline = Spline::through(&p.iter().map(|&(x, y)| [x, y]).collect::<Vec<_>>());
        let table: Vec<_> = (0..=N)
            .map(|i| spline.at(i as f64 / N as f64).clamp(0., 1.) as f32)
            .collect();
        // The last rising chord at or before 90% input and 95% output.
        // 1 - room / (1 + rate * dx) matches its value and derivative.
        let k = (1..=N * 9 / 10)
            .rev()
            .find(|&i| table[i] <= 0.95 && table[i] > table[i - 1])
            .unwrap_or(N);
        let room = 1. - table[k];
        let rate = if k == N {
            0.
        } else {
            (table[k] - table[k - 1]) * N as f32 / room
        };
        let m = lx_op_filmicrgb::color::LIN_REC2020.matrix_in;
        let work = std::array::from_fn(|i| m[i / 3][i % 3] as f64);
        let input = normalize(mul(inv(PRO_TO_XYZ).unwrap(), work));
        let output = inv(input).unwrap();
        Self {
            hash,
            input: input.map(|v| v as f32),
            output: output.map(|v| v as f32),
            table,
            knee: k as f32 / N as f32,
            room,
            rate,
        }
    }
    pub(crate) fn apply(&self, src: &[f32], dst: &mut [f32]) {
        // Chunk sizes in floats can split RGBA pixels at uneven Fit sizes.
        lx_par::par_bands_mut(dst, 4, 1024, |first, d| {
            let start = first * 4;
            self.strip(&src[start..start + d.len()], d);
        });
    }
    pub(crate) fn strip(&self, src: &[f32], dst: &mut [f32]) {
        assert_eq!(src.len(), dst.len());
        #[cfg(target_arch = "x86_64")]
        let n = if lx_vmath::available() {
            unsafe { wide::run(self, src, dst) }
        } else {
            0
        };
        #[cfg(not(target_arch = "x86_64"))]
        let n = 0;
        for (s, d) in src[n..].chunks_exact(4).zip(dst[n..].chunks_exact_mut(4)) {
            d[..3].copy_from_slice(&scalar::pixel(self, [s[0], s[1], s[2]]));
            d[3] = s[3];
        }
    }
}
struct Spline {
    x: Vec<f64>,
    y: Vec<f64>,
    m: Vec<f64>,
}

impl Spline {
    /// The natural cubic spline through `points`, whose inputs rise.
    ///
    /// Between points `i` and `i + 1`, `h_i` apart, continuity of the
    /// slope gives for each inner point
    /// `h_{i-1} m_{i-1} + 2 (h_{i-1} + h_i) m_i + h_i m_{i+1} = 6 (d_i - d_{i-1})`,
    /// `d_i` the chord's slope, with `m` zero at both ends: a
    /// tridiagonal system, diagonally dominant, solved without pivots.
    fn through(points: &[[f32; 2]]) -> Spline {
        let x: Vec<f64> = points.iter().map(|p| f64::from(p[0])).collect();
        let y: Vec<f64> = points.iter().map(|p| f64::from(p[1])).collect();
        let n = x.len();
        let mut m = vec![0.0; n];
        if n > 2 {
            let h: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
            let d: Vec<f64> = (0..n - 1).map(|i| (y[i + 1] - y[i]) / h[i]).collect();
            // The inner rows, 1..n-1: below, on, and above the diagonal,
            // and the right side, eliminated downward as they are made.
            let inner = n - 2;
            let mut on = vec![0.0; inner];
            let mut rhs = vec![0.0; inner];
            for k in 0..inner {
                let i = k + 1;
                on[k] = 2.0 * (h[i - 1] + h[i]);
                rhs[k] = 6.0 * (d[i] - d[i - 1]);
                if k > 0 {
                    // The row above, scaled to clear this row's left.
                    let w = h[i - 1] / on[k - 1];
                    on[k] -= w * h[i - 1];
                    rhs[k] -= w * rhs[k - 1];
                }
            }
            // Back up from the last inner row.
            for k in (0..inner).rev() {
                let i = k + 1;
                let next = if k + 1 < inner { m[i + 1] } else { 0.0 };
                m[i] = (rhs[k] - h[i] * next) / on[k];
            }
        }
        Spline { x, y, m }
    }

    /// The spline at `t`: the end point's value outside the points.
    fn at(&self, t: f64) -> f64 {
        let n = self.x.len();
        if t <= self.x[0] {
            return self.y[0];
        }
        if t >= self.x[n - 1] {
            return self.y[n - 1];
        }
        // The piece holding `t`: the last point at or under it.
        let i = self
            .x
            .partition_point(|&x| x <= t)
            .saturating_sub(1)
            .min(n - 2);
        let h = self.x[i + 1] - self.x[i];
        let (a, b) = (self.x[i + 1] - t, t - self.x[i]);
        (self.m[i] * a * a * a + self.m[i + 1] * b * b * b) / (6.0 * h)
            + (self.y[i] / h - self.m[i] * h / 6.0) * a
            + (self.y[i + 1] / h - self.m[i + 1] * h / 6.0) * b
    }
}

macro_rules! kernel {
    () => {
        #[inline(always)]
        fn lerp(a: F, b: F, t: F) -> F {
            a + (b - a) * t
        }
        #[inline(always)]
        fn clean(x: F) -> F {
            pick(le(x.abs(), f(f32::MAX)), x, f(0.))
        }
        #[inline(always)]
        fn row(m: &[f32], v: [F; 3]) -> F {
            v[0] * m[0] + v[1] * m[1] + v[2] * m[2]
        }
        #[inline(always)]
        fn matrix(m: &[f32; 9], v: [F; 3]) -> [F; 3] {
            [row(m, v), row(&m[3..], v), row(&m[6..], v)]
        }

        #[inline(always)]
        pub(super) fn value(t: &Tone, x: F) -> F {
            let u = min(f(t.knee), max(f(0.), x)) * N as f32;
            let i = min(u.floor(), f((N - 1) as f32));
            let y = lerp(get(&t.table, i), get(&t.table, i + 1.), u - i);
            let tail = f(1.) - f(t.room) / (f(1.) + max(f(0.), x - t.knee) * t.rate);
            pick(le(x, f(t.knee)), y, tail)
        }
        #[inline(always)]
        pub(super) fn pixel(t: &Tone, rgb: [F; 3]) -> [F; 3] {
            let v = matrix(&t.input, [clean(rgb[0]), clean(rgb[1]), clean(rgb[2])]);
            let (r, g, b) = (clean(v[0]), clean(v[1]), clean(v[2]));
            let lo = min(r, min(g, b));
            let hi = max(r, max(g, b));
            let y = value(t, lo);
            let z = value(t, hi);
            let span = hi - lo;
            let scale = (z - y) / pick(le(span, f(0.)), f(1.), span);
            matrix(
                &t.output,
                [
                    y + (r - lo) * scale,
                    y + (g - lo) * scale,
                    y + (b - lo) * scale,
                ],
            )
        }
    };
}
pub(super) mod scalar {
    use super::{N, Tone};
    type F = f32;
    fn f(x: f32) -> F {
        x
    }
    fn min(a: F, b: F) -> F {
        a.min(b)
    }
    fn max(a: F, b: F) -> F {
        a.max(b)
    }
    fn le(a: F, b: F) -> bool {
        a <= b
    }
    fn pick(m: bool, a: F, b: F) -> F {
        if m { a } else { b }
    }
    fn get(t: &[f32], i: F) -> F {
        t[i as usize]
    }
    kernel!();
}
#[cfg(target_arch = "x86_64")]
pub(super) mod wide {
    use super::{N, Tone};
    use lx_vmath::lanes::*;
    use std::arch::x86_64::*;
    #[inline(always)]
    fn le(a: F, b: F) -> F {
        a.le(b)
    }
    #[inline(always)]
    fn get(t: &[f32], i: F) -> F {
        // Keep the gather bounded even if a caller constructed an invalid profile by hand.
        if t.is_empty() {
            return f(0.);
        }
        let i = min(max(i, f(0.)), f((t.len() - 1).min(0xffffff) as f32));
        unsafe {
            F(_mm256_i32gather_ps::<4>(
                t.as_ptr(),
                _mm256_cvttps_epi32(i.0),
            ))
        }
    }
    kernel!();

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn run(t: &Tone, src: &[f32], dst: &mut [f32]) -> usize {
        for (s, d) in src.chunks_exact(32).zip(dst.chunks_exact_mut(32)) {
            let [r, g, b, a] = load(s.try_into().unwrap());
            let [r, g, b] = pixel(t, [r, g, b]);
            store([r, g, b, a], d.try_into().unwrap());
        }
        src.len() / 32 * 32
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{compare, pixels};
    use super::*;
    const POINTS: &[(f32, f32)] = &[(0., 0.), (0.5, 0.625), (1., 1.)];

    #[test]
    fn profile_curve_reference() {
        let t = Tone::new([3; 32], Some(POINTS));
        let k = t.knee as f64;
        // Three knots: the middle second derivative is -1.5.
        let spline = |x: f64| {
            if x <= 0.5 {
                1.375 * x - 0.5 * x.powi(3)
            } else {
                1. - 0.625 * (1. - x) - 0.5 * (1. - x).powi(3)
            }
        };
        let room = 1. - spline(k);
        let slope = (spline(k) - spline(k - 1. / 4096.)) * 4096.;
        let reference = |x: f64| {
            if x <= k {
                spline(x.max(0.))
            } else {
                1. - room / (1. + slope * (x - k) / room)
            }
        };
        let mut worst = 0f64;
        for i in 0..100001 {
            let x = i as f32 / 16384.;
            worst = worst.max((scalar::value(&t, x) as f64 - reference(x as f64)).abs());
        }
        eprintln!("f64 max {worst}, knee {k}");
        assert!(worst < 1e-5);
        let h = 1. / 4096.;
        let y = scalar::value(&t, t.knee);
        assert_eq!(y, t.table[(k * 4096.) as usize]);
        assert!(((y - scalar::value(&t, t.knee - h)) / h - t.rate * t.room).abs() < 1e-5);
        assert!(scalar::value(&t, 2.) > scalar::value(&t, 1.));
        assert!(scalar::value(&t, 100.) < 1.);
        let d = Tone::new([4; 32], None);
        for x in [0.18f32, 1.] {
            let v = (x + 1. / 4096.) / ((-0.7f32).exp2() + 1. / 4096.);
            eprintln!("{x} -> {v} -> {}", scalar::value(&d, v));
        }
        for p in [LINE, &[]] {
            let line = Tone::new([5; 32], Some(p));
            assert_eq!(scalar::value(&line, 0.18), 0.18);
            assert_ne!(scalar::value(&d, 0.18), 0.18);
        }
        let src = pixels(4101);
        let mut dst = src.clone();
        t.apply(&src, &mut dst);
        let mut expected = src.clone();
        for (s, d) in src.chunks_exact(4).zip(expected.chunks_exact_mut(4)) {
            t.strip(s, d);
        }
        compare(&dst, &expected);
        for (s, d) in src[12..]
            .chunks_exact(4)
            .zip(expected[12..].chunks_exact_mut(4))
        {
            let v = mv(
                t.input.map(f64::from),
                [s[0] as f64, s[1] as f64, s[2] as f64],
            );
            let mut order = [0, 1, 2];
            order.sort_by(|&a, &b| v[a].total_cmp(&v[b]));
            let [a, b, c] = order;
            let mut mapped = v.map(reference);
            if v[c] > v[a] {
                mapped[b] = mapped[a] + (mapped[c] - mapped[a]) * (v[b] - v[a]) / (v[c] - v[a]);
            }
            d[..3].copy_from_slice(&mv(t.output.map(f64::from), mapped).map(|x| x as f32));
        }
        compare(&dst, &expected);
        if std::env::var_os("LX_DCP_KERNEL_MS").is_some() {
            let input = pixels(1024 * 1024);
            let mut out = input.clone();
            let mut ms = Vec::new();
            for _ in 0..9 {
                let now = std::time::Instant::now();
                t.apply(&input, &mut out);
                ms.push(now.elapsed().as_secs_f64() * 1000.);
            }
            ms.sort_by(f64::total_cmp);
            eprintln!(
                "{} workers {ms:?} {}",
                lx_par::threads(),
                lx_profiles::hex_hash(&lx_profiles::hash_bytes(bytemuck::cast_slice(&out)))
            );
        }
    }
    #[test]
    fn profile_curve_gpu() {
        let mut pipe = crate::gpu::GpuPipe::new().unwrap();
        let src = pixels(1031);
        for t in [Tone::new([4; 32], None), Tone::new([3; 32], Some(POINTS))] {
            let actual = pipe.eval_profile_curve(&src, 1031, 1, &t).unwrap();
            let mut expected = src.clone();
            t.apply(&src, &mut expected);
            compare(&actual, &expected);
        }
    }
}
