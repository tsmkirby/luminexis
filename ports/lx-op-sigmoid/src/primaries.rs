//! darktable 5.6.2 iop/primaries.c (GPL-3.0-or-later), fixed achromatic axis.
//! Uses the same ICC colourants and custom_primaries helpers as Sigmoid.
use super::{mat_from_3, mat_mul, matrix_from_primaries, rotate_and_scale, REC2020};

/// Output rows in coordinates (R-B, G-B, B). The last column is the row
/// sum, so a balanced mix preserves a grey exactly, even above diffuse white.
#[derive(Clone, Copy, Debug)]
pub struct Matrix(pub [[f32; 3]; 3]);

fn adjusted(p: [i16; 6]) -> [[f32; 4]; 4] {
    let xy = std::array::from_fn(|i| {
        let angle = (12.0_f64.to_radians() * f64::from(p[2 * i]) / 100.) as f32;
        let purity = (1. + f64::from(p[2 * i + 1]) / 250.) as f32;
        rotate_and_scale(&REC2020, purity, angle, i)
    });
    mat_mul(
        &matrix_from_primaries(xy, REC2020.white),
        &mat_from_3(&REC2020.out),
    )
}

pub const IDENTITY: [[i16; 3]; 3] = [[100, 0, 0], [0, 100, 0], [0, 0, 100]];

impl Matrix {
    pub fn new(p: [i16; 6], mix: [[i16; 3]; 3]) -> Option<Self> {
        let base = if p == [0; 6] {
            if mix == IDENTITY {
                return None;
            }
            super::identity()
        } else {
            adjusted(p)
        };
        Some(Self(mix.map(|row| {
            let [r, g, b] = row.map(f32::from);
            let dot = |v: [f32; 4]| ((r * v[0] + g * v[1]) + b * v[2]) / 100.;
            [dot(base[0]), dot(base[1]), (r + g + b) / 100.]
        })))
    }

    pub fn pixel(&self, [r, g, b]: [f32; 3]) -> [f32; 3] {
        self.0.map(|[x, y, z]| (x * (r - b) + y * (g - b)) + z * b)
    }

    pub fn strip(&self, data: &mut [f32]) {
        let mut done = 0;
        #[cfg(target_arch = "x86_64")]
        if lx_vmath::available() {
            // SAFETY: available checks both AVX2 and FMA.
            done = unsafe { self.wide(data) };
        }
        for px in data[done..].chunks_exact_mut(4) {
            let rgb = self.pixel([px[0], px[1], px[2]]);
            px[..3].copy_from_slice(&rgb);
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn wide(&self, data: &mut [f32]) -> usize {
        use lx_vmath::lanes::{load, store};
        let (groups, _) = data.as_chunks_mut::<32>();
        for group in groups.iter_mut() {
            let [r, g, b, a] = load(group);
            let (u, v) = (r - b, g - b);
            let row = |[x, y, z]: [f32; 3]| (x * u + y * v) + z * b;
            store([row(self.0[0]), row(self.0[1]), row(self.0[2]), a], group);
        }
        groups.len() * 32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_cli() {
        let mut lines = include_str!("../tests/primaries.txt").lines();
        let decode = |s: &str| f32::from_bits(u32::from_str_radix(s, 16).unwrap());
        let input: Vec<_> = lines
            .next()
            .unwrap()
            .split_whitespace()
            .map(decode)
            .collect();
        let mut worst = 0f32;
        let mut equal = 0;
        let mut count = 0;
        for line in lines {
            let mut it = line.split_whitespace();
            let p = std::array::from_fn(|_| it.next().unwrap().parse().unwrap());
            let reference = adjusted(p);
            let matrix = Matrix::new(p, IDENTITY);
            for rgb in input.chunks_exact(3) {
                let rgb = rgb.try_into().unwrap();
                let raw = super::super::apply(&reference, rgb);
                let out = matrix.map(|m| m.pixel(rgb)).unwrap_or(raw);
                for c in 0..3 {
                    let oracle = decode(it.next().unwrap());
                    equal += usize::from(raw[c].to_bits() == oracle.to_bits());
                    for actual in [raw[c], out[c]] {
                        let err = (oracle - actual).abs();
                        assert!(err <= 1e-5, "{p:?}: {actual} vs {oracle}");
                        worst = worst.max(err);
                    }
                }
            }
            assert!(it.next().is_none());
            count += 1;
        }
        assert!(count >= 20);
        eprintln!("{count} sets, {equal} exact raw components, worst {worst:e}");
    }

    #[test]
    fn corners() {
        assert!(Matrix::new([0; 6], IDENTITY).is_none());
        let mut minimum = f32::INFINITY;
        for bits in 0..64 {
            let p = std::array::from_fn(|i| if bits & (1 << i) == 0 { -100 } else { 100 });
            let m = Matrix::new(p, IDENTITY).unwrap();
            let [[a, b, _], [c, d, _], [e, f, _]] = m.0;
            let det = (a - e) * (d - f) - (b - f) * (c - e);
            assert!(det > 0.);
            minimum = minimum.min(det);
            for grey in [-1., 0., 0.18, 1., 16.] {
                assert_eq!(m.pixel([grey; 3]), [grey; 3]);
            }
        }
        eprintln!("min determinant {minimum}");
    }

    #[test]
    fn mixed_strip() {
        let m = Matrix::new(
            [31, 12, -9, 0, 100, -24],
            [[80, 30, -10], [45, 5, 50], [0, 0, 150]],
        )
        .unwrap();
        assert_eq!(m.pixel([1.; 3]), [1., 1., 1.5]);
        let mut data: Vec<_> = (0..1031 * 4).map(|i| (i % 97) as f32 / 40. - 0.3).collect();
        data[5] = f32::NAN;
        data[8] = -0.;
        let original = data.clone();
        m.strip(&mut data);
        for (px, old) in data.chunks_exact(4).zip(original.chunks_exact(4)) {
            let expected = m.pixel([old[0], old[1], old[2]]);
            assert_eq!(
                expected.map(f32::to_bits),
                [px[0], px[1], px[2]].map(f32::to_bits)
            );
            assert_eq!(px[3].to_bits(), old[3].to_bits());
        }
    }
}
