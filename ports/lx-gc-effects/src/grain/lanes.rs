// SPDX-License-Identifier: GPL-3.0-or-later
//! Eight independent cubic crystals. Integer mixing wraps exactly as in hash().
use super::*;
use lx_vmath::lanes::{F, each3, f, pick as select};
use std::arch::x86_64::*;

type I = __m256i;
#[inline(always)]
fn int(x: u32) -> I {
    unsafe { _mm256_set1_epi32(x as i32) }
}
#[inline(always)]
fn float(x: I) -> F {
    unsafe { F(_mm256_cvtepi32_ps(x)) }
}
#[inline(always)]
fn bits<const S: i32>(x: I, m: u32) -> I {
    unsafe { _mm256_and_si256(_mm256_srli_epi32::<S>(x), int(m)) }
}
#[inline(always)]
fn mix(x: I, y: I, z: I) -> I {
    unsafe {
        let mut h = _mm256_xor_si256(
            _mm256_mullo_epi32(x, int(0x8da6b343)),
            _mm256_xor_si256(
                _mm256_mullo_epi32(y, int(0xd8163841)),
                _mm256_mullo_epi32(z, int(0xcb1ab31f)),
            ),
        );
        h = _mm256_mullo_epi32(
            _mm256_xor_si256(h, _mm256_srli_epi32::<15>(h)),
            int(0x2c1b3c6d),
        );
        h = _mm256_mullo_epi32(
            _mm256_xor_si256(h, _mm256_srli_epi32::<12>(h)),
            int(0x297a2d39),
        );
        _mm256_xor_si256(h, _mm256_srli_epi32::<15>(h))
    }
}
#[inline(always)]
fn child(x: I, b: I) -> I {
    unsafe { _mm256_add_epi32(_mm256_add_epi32(x, x), b) }
}
#[inline(always)]
fn sample(plan: &Plan, x: F, y: F) -> [F; 3] {
    unsafe {
        let (level, factor) = plan.grain.level();
        let rough = plan.grain.rough();
        let pitch = (1u32 << level) as f32;
        let ix = _mm256_cvttps_epi32((x / pitch).0);
        let iy = _mm256_cvttps_epi32((y / pitch).0);
        let fade = (4. / (factor * factor) - 1.) / 3. * rough.fade;
        let mut sum = [f(0.); 3];
        for j in 0..3 {
            let cy = _mm256_add_epi32(iy, _mm256_sub_epi32(int(j), int(1)));
            // All lanes share this row. Even the largest crystal cannot cross it.
            let dy = y - float(cy) * pitch;
            if dy
                .lt(f(-0.5 * factor * pitch))
                .or(dy.gt(f((1. + 0.5 * factor) * pitch)))
                .all()
            {
                continue;
            }
            for i in 0..3 {
                let cx = _mm256_add_epi32(ix, _mm256_sub_epi32(int(i), int(1)));
                let kept = bits::<0>(mix(cx, cy, int(256 + level)), 3);
                for d in 0..4 {
                    let (mut hx, mut hy, mut slot) = (cx, cy, int(d));
                    for l in (0..level).rev() {
                        hx = child(hx, bits::<0>(slot, 1));
                        hy = child(hy, bits::<1>(slot, 1));
                        slot = bits::<0>(mix(hx, hy, int(256 + l)), 3);
                    }
                    let h = mix(hx, hy, _mm256_add_epi32(slot, int(1)));
                    let mut ox = float(bits::<0>(h, 63)) / 63.;
                    let mut oy = float(bits::<6>(h, 63)) / 63.;
                    let mut r = float(bits::<12>(h, 31)) / 31.;
                    if rough.even > 0. {
                        r = r + rough.even * (0.5 - r);
                        let half = 0.5 * pitch;
                        let mx = float(child(cx, int(d & 1))) * half + 0.5 * half - float(hx);
                        let my = float(child(cy, int(d >> 1))) * half + 0.5 * half - float(hy);
                        ox = ox + rough.pull * (mx - ox);
                        oy = oy + rough.pull * (my - oy);
                    }
                    let radius = (0.2 + 0.3 * r) * factor * pitch;
                    let dx = float(hx) + ox - x;
                    let dy = float(hy) + oy - y;
                    let q = (dx * dx + dy * dy) / (radius * radius);
                    if q.ge(f(1.)).all() {
                        continue;
                    }
                    let amp = float(bits::<17>(h, 127)) / 127. * 2. - 1.;
                    let mut strength = amp.abs() + rough.even * (1. - amp.abs());
                    if rough.clump > 0. {
                        let px = (float(hx) + ox) / rough.clump_pitch;
                        let py = (float(hy) + oy) / rough.clump_pitch;
                        let u = _mm256_cvttps_epi32(px.0);
                        let v = _mm256_cvttps_epi32(py.0);
                        let tx = px - float(u);
                        let ty = py - float(v);
                        let sx = tx * tx * (3. - 2. * tx);
                        let sy = ty * ty * (3. - 2. * ty);
                        let a = lattice(u, v);
                        let b = lattice(_mm256_add_epi32(u, int(1)), v);
                        let c = lattice(u, _mm256_add_epi32(v, int(1)));
                        let z = lattice(_mm256_add_epi32(u, int(1)), _mm256_add_epi32(v, int(1)));
                        let top = a + (b - a) * sx;
                        let bottom = c + (z - c) * sx;
                        let g = top + (bottom - top) * sy;
                        let chance = 1. - CLUMP_THIN * rough.clump * (1. - g) * 0.5;
                        let random = float(bits::<8>(
                            mix(hx, hy, _mm256_add_epi32(slot, int(KEEP_SEED))),
                            0xffffff,
                        )) / 16777216.;
                        strength = select(
                            random.ge(chance),
                            f(0.),
                            strength * (1. + CLUMP_STRENGTH * rough.clump * g),
                        );
                    }
                    let weight = select(float(kept).eq(f(d as f32)), f(1.), f(fade));
                    let bump = (1. - q) * (1. - q);
                    let g = select(
                        q.ge(f(1.)),
                        f(0.),
                        bump * select(amp.lt(f(0.)), -strength, strength) * weight,
                    );
                    let t1 = float(bits::<24>(h, 15)) / 15. * 2. - 1.;
                    let t2 = float(bits::<28>(h, 15)) / 15. * 2. - 1.;
                    sum[0] = sum[0] + g * (1. + 0.3 * t1);
                    sum[1] = sum[1] + g * (1. + 0.3 * t2);
                    sum[2] = sum[2] + g * (1. - 0.3 * t1);
                }
            }
        }
        each3!(v in sum=>v*rough.norm)
    }
}
#[inline(always)]
fn lattice(x: I, y: I) -> F {
    float(bits::<8>(mix(x, y, int(CLUMP_SEED)), 0xffffff)) / 16777215. * 2. - 1.
}

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn row(plan: &Plan, y: usize, row: &mut [[f32; 3]]) -> usize {
    let [step, u, v] = plan.grid();
    let pitch = plan.grain.size * plan.full[0] / 1000.;
    let y = f(plan.origin[1] + y as f32);
    let mut x = plan.origin[0] + F(_mm256_setr_ps(0., 1., 2., 3., 4., 5., 6., 7.));
    for dst in row.chunks_exact_mut(8) {
        let rgb = if pitch >= 2. {
            sample(plan, (x + 0.5) * step + u, (y + 0.5) * step + v)
        } else {
            let mut total = [f(0.); 3];
            for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let s = sample(plan, (x + a) * step + u, (y + b) * step + v);
                total = each3!(k=>total[k]+s[k]);
            }
            each3!(n in total=>n*0.25*pitch.min(1.))
        };
        let channels = each3!(n in rgb=>unsafe{std::mem::transmute::<__m256,[f32;8]>(n.0)});
        for i in 0..8 {
            dst[i] = each3!(k=>channels[k][i]);
        }
        x = x + 8.;
    }
    row.len() / 8 * 8
}

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn composite(data: &mut [f32], field: &[[f32; 3]], amount: f32) -> usize {
    use lx_vmath::lanes::{load, max, min, store};
    for (dst, noise) in data.chunks_exact_mut(32).zip(field.chunks_exact(8)) {
        let dst: &mut [f32; 32] = dst.try_into().unwrap();
        let [r, g, b, a] = load(dst);
        let l = [
            1.660491 * r - 0.5876411 * g - 0.0728499 * b,
            -0.1245505 * r + 1.1328999 * g - 0.0083494 * b,
            -0.0181508 * r - 0.1005789 * g + 1.1187297 * b,
        ];
        let e = each3!(x in l=>select(x.le(f(0.0031308)),12.92*max(x,f(0.)),1.055*min(x,f(1.)).powf(1./2.4)-0.055));
        let y = min(
            f(1.),
            max(f(0.), 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2]),
        );
        let t = y / GRAIN_PEAK;
        let w = GRAIN_SCALE
            * GRAIN_PEAK_WEIGHT
            * (GRAIN_FLOOR + (1. - GRAIN_FLOOR) * (t * t.sqrt() * ((1. - y) / (1. - GRAIN_PEAK))));
        let [r, g, b] = each3!(k=>{
            let n=F(_mm256_setr_ps(noise[0][k],noise[1][k],noise[2][k],noise[3][k],noise[4][k],noise[5][k],noise[6][k],noise[7][k]));
            let v=min(f(1.),max(f(0.),e[k]+n*amount*w));
            select(v.le(f(0.04045)),v/12.92,((v+0.055)/1.055).powf(2.4))
        });
        store(
            [
                0.627404 * r + 0.329283 * g + 0.043313 * b,
                0.069097 * r + 0.91954 * g + 0.011363 * b,
                0.016391 * r + 0.088013 * g + 0.895596 * b,
                a,
            ],
            dst,
        );
    }
    data.len() / 32 * 8
}
