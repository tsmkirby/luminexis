//! Eight adjacent destinations. Mirror boundaries and tails use the scalar sampler.
use crate::Roi;
use lx_vmath::lanes::{f, pick, store, F};
use std::arch::x86_64::*;

#[inline(always)]
fn weight(t: F) -> F {
    let a = t.abs();
    let t2 = t * t;
    let inner = ((3. * t2 - 5. * a) * a + 2.) * 0.5;
    let outer = (a * ((5. * a - t2) - 8.) + 4.) * 0.5;
    pick(a.le(f(1.)), inner, outer)
}

#[inline(always)]
fn weights(x: F) -> [F; 4] {
    let phase = x - (x.floor() - 1.);
    [
        weight(phase),
        weight(phase - 1.),
        weight(phase - 2.),
        weight(phase - 3.),
    ]
}

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn row<const C: usize>(
    m: &[[f32; 3]; 3],
    src: &[f32],
    input: Roi,
    row: &mut [f32],
    out: Roi,
    [cx, y]: [f32; 2],
    scalar: impl Fn(usize, &mut [f32]),
) {
    let offsets = F(_mm256_setr_ps(0., 1., 2., 3., 4., 5., 6., 7.));
    for (block, group) in row.chunks_mut(8 * C).enumerate() {
        let start = block * 8;
        let x = (out.x as f32 + (start as f32 + offsets) + cx) / out.scale;
        let dot = |r: [f32; 3]| x * r[0] + (y * r[1] + r[2]);
        let z = dot(m[2]);
        let u = dot(m[0]) / z * input.scale - input.x as f32;
        let v = dot(m[1]) / z * input.scale - input.y as f32;
        let ix = _mm256_cvttps_epi32(u.0);
        let iy = _mm256_cvttps_epi32(v.0);
        // Compare integer indices so even coordinates above f32's exact
        // integer range cannot round an out-of-bounds gather into the image.
        let interior = |i: __m256i, n: i32| {
            let positive = _mm256_cmpgt_epi32(i, _mm256_setzero_si256());
            let below = _mm256_cmpgt_epi32(_mm256_set1_epi32(n - 2), i);
            _mm256_movemask_epi8(_mm256_and_si256(positive, below)) == -1
        };
        if group.len() != 8 * C || !interior(ix, input.width) || !interior(iy, input.height) {
            for (j, pixel) in group.as_chunks_mut::<C>().0.iter_mut().enumerate() {
                scalar(start + j, pixel)
            }
            continue;
        }
        let wx = weights(u);
        let wy = weights(v);
        let width = _mm256_set1_epi32(input.width);
        let base = _mm256_add_epi32(_mm256_mullo_epi32(iy, width), ix);
        let mut sum = [f(0.); C];
        for (i, ky) in wy.iter().enumerate() {
            let mut h = [f(0.); C];
            for (j, kx) in wx.iter().enumerate() {
                let offset = (i as i32 - 1) * input.width + (j as i32 - 1);
                let pixel = _mm256_add_epi32(base, _mm256_set1_epi32(offset));
                let index = _mm256_mullo_epi32(pixel, _mm256_set1_epi32(C as i32));
                for (c, channel) in h.iter_mut().enumerate() {
                    // All 4x4 taps are in bounds. The caller restricts the
                    // validated source length in floats to signed i32.
                    let tap = F(_mm256_i32gather_ps::<4>(src.as_ptr().add(c), index));
                    *channel = *channel + *kx * tap;
                }
            }
            for c in 0..C {
                sum[c] = sum[c] + *ky * h[c]
            }
        }
        if C == 4 {
            store([sum[0], sum[1], sum[2], sum[3]], group.try_into().unwrap())
        } else {
            let s = sum[0];
            let clipped = pick(s.lt(f(0.)), f(0.), pick(s.gt(f(1.)), f(1.), s));
            _mm256_storeu_ps(group.as_mut_ptr(), clipped.0);
        }
    }
}
