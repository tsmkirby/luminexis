//! Same arithmetic for the scalar tail and eight AVX2 lanes. Table storage is
//! value-major, with adjacent saturation cells and three floats per cell.
use super::Look;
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
        fn unit(x: F) -> F {
            min(f(1.), max(f(0.), x))
        }
        #[inline(always)]
        fn plane(data: &[f32], a: F, b: F, h: F, s: F, c: f32) -> F {
            let x = lerp(get(data, a + c), get(data, b + c), h);
            let y = lerp(get(data, a + (c + 3.)), get(data, b + (c + 3.)), h);
            lerp(x, y, s)
        }
        #[inline(always)]
        fn encode(v: F) -> F {
            pick(
                le(v, f(0.0031308)),
                v * 12.92,
                max(v, f(0.0031308)).powf(1. / 2.4) * 1.055 - 0.055,
            )
        }
        #[inline(always)]
        fn decode(v: F) -> F {
            pick(
                le(v, f(0.04045)),
                v / 12.92,
                ((max(v, f(0.04045)) + 0.055) / 1.055).powf(2.4),
            )
        }
        #[inline(always)]
        fn sample(data: &[f32], dims: [u32; 4], h: F, s: F, v: F) -> [F; 3] {
            let [nh, ns, nv, enc] = dims;
            let hx = h * (nh as f32 / 6.);
            let sx = s * ((ns - 1) as f32);
            let h0 = min(hx.floor(), f((nh - 1) as f32));
            let h1 = pick(le(f(nh as f32), h0 + 1.), f(0.), h0 + 1.);
            let s0 = min(sx.floor(), f((ns - 2) as f32));
            let mut value = unit(v);
            if enc == 1 && nv > 1 {
                value = encode(value);
            }
            let vx = unit(value) * ((nv - 1) as f32);
            let v0 = min(vx.floor(), f(nv.saturating_sub(2) as f32));
            let base = v0 * ((ns * nh) as f32) + s0;
            let a = (base + h0 * (ns as f32)) * 3.;
            let b = (base + h1 * (ns as f32)) * 3.;
            let mut out = [f(0.); 3];
            for c in 0..3 {
                let low = plane(data, a, b, hx - h0, sx - s0, c as f32);
                out[c] = if nv == 1 {
                    low
                } else {
                    let step = (ns * nh * 3) as f32;
                    lerp(
                        low,
                        plane(data, a + step, b + step, hx - h0, sx - s0, c as f32),
                        vx - v0,
                    )
                };
            }
            out
        }
        #[inline(always)]
        fn channel(h: F, s: F, v: F) -> F {
            let x = h - (h / 6.).floor() * 6.;
            v * (f(1.) - s * unit(f(2.) - (x - 3.).abs()))
        }
        #[inline(always)]
        fn table(
            rgb: [F; 3],
            dims: [u32; 4],
            data: &[f32],
            second: Option<&[f32]>,
            w: f32,
        ) -> [F; 3] {
            let r = max(clean(rgb[0]), f(0.));
            let g = max(clean(rgb[1]), f(0.));
            let b = max(clean(rgb[2]), f(0.));
            let v = max(r, max(g, b));
            let gap = v - min(r, min(g, b));
            let d = max(gap, f(f32::MIN_POSITIVE));
            let h = pick(
                le(v, r),
                (g - b) / d,
                pick(le(v, g), (b - r) / d + 2., (r - g) / d + 4.),
            );
            let h = pick(le(f(0.), h), h, h + 6.);
            let s = gap / max(v, f(f32::MIN_POSITIVE));
            let mut adj = sample(data, dims, h, s, v);
            if let Some(other) = second {
                let next = sample(other, dims, h, s, v);
                for i in 0..3 {
                    adj[i] = lerp(adj[i], next[i], f(w));
                }
            }
            let h = h + adj[0] / 60.;
            let s = unit(s * adj[1]);
            // An encoded value axis is also the domain the value scale works in.
            let v = if dims[3] == 1 && dims[2] > 1 {
                decode(max(f(0.), encode(v) * adj[2]))
            } else {
                max(f(0.), v * adj[2])
            };
            [
                channel(h, s, v),
                channel(h + 4., s, v),
                channel(h + 2., s, v),
            ]
        }
        #[inline(always)]
        pub(crate) fn pixel(look: &Look, rgb: [F; 3]) -> [F; 3] {
            let mut v = matrix(&look.input, [clean(rgb[0]), clean(rgb[1]), clean(rgb[2])]);
            if let Some(t) = look.profile.as_ref().and_then(|p| p.huesat.as_ref()) {
                v = table(
                    v,
                    [t.hue_divs, t.sat_divs, t.val_divs, t.encoding],
                    &t.data1,
                    t.data2.as_deref(),
                    look.weight,
                );
            }
            for x in &mut v {
                *x = *x * look.gain;
            }
            if let Some(t) = look.profile.as_ref().and_then(|p| p.look.as_ref()) {
                v = table(
                    v,
                    [t.hue_divs, t.sat_divs, t.val_divs, t.encoding],
                    &t.data,
                    None,
                    0.,
                );
            }
            if let Some((l, amount)) = &look.extra
                && let Some(t) = l.table()
            {
                let y = table(
                    v,
                    [t.hue_divs, t.sat_divs, t.val_divs, t.encoding],
                    &t.data,
                    None,
                    0.,
                );
                for i in 0..3 {
                    v[i] = lerp(v[i], y[i], f(*amount));
                }
            }
            let out = matrix(&look.output, v);
            [clean(out[0]), clean(out[1]), clean(out[2])]
        }
    };
}
pub(super) mod scalar {
    use super::Look;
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
    use super::Look;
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
    pub(crate) unsafe fn run(look: &Look, pixels: &mut [f32]) -> usize {
        for chunk in pixels.chunks_exact_mut(32) {
            let dst: &mut [f32; 32] = chunk.try_into().unwrap();
            let [r, g, b, a] = load(dst);
            let [r, g, b] = pixel(look, [r, g, b]);
            store([r, g, b, a], dst);
        }
        pixels.len() / 32 * 32
    }
}
