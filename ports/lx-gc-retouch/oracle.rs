// Compiled by oracle.py. Only the image container and unused editor services are stubs.
#![allow(dead_code)]
extern crate self as greycard_core;
use lx_gc_retouch as lx;
use std::hash::{Hash, Hasher};
pub mod image {
    pub struct WorkingImage {
        pub width: usize,
        pub height: usize,
        pub data: Vec<f32>,
    }
}
pub mod develop {
    #[path = "@GC@/greycard-core/src/develop/retouch.rs"]
    pub mod retouch;
}
#[path = "@GC@/greycard-edit/src/retouch.rs"]
mod edit;
mod meta {
    pub fn newer_loose<'de, T: serde::Deserialize<'de>, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<T, D::Error> {
        T::deserialize(d)
    }
}
mod mask {
    pub type Pos = [f32; 2];
    #[derive(Clone, Copy)]
    pub struct Turned;
    impl Turned {
        pub fn is_identity(self) -> bool {
            unreachable!()
        }
        pub fn pos(self, _: Pos) -> Pos {
            unreachable!()
        }
        pub fn offset(self, _: Pos) -> Pos {
            unreachable!()
        }
        pub fn scale(self) -> f32 {
            unreachable!()
        }
    }
}

fn main() {
    assert_eq!(
        rayon::current_num_threads(),
        std::env::var("LX_THREADS")
            .unwrap()
            .parse::<usize>()
            .unwrap()
    );
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    let mut cases = 0;
    for (w, h) in [(257, 173), (167, 351), (913, 639)] {
        let rgb: Vec<_> = (0..w * h * 3)
            .map(|i| ((i as u32).wrapping_mul(2654435761) >> 9) as f32 / 4194304. - 0.2)
            .collect();
        let mut rgba: Vec<_> = rgb
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], -0.0])
            .collect();
        let mut im = image::WorkingImage {
            width: w,
            height: h,
            data: rgb,
        };
        let mut out = lx::Image {
            w,
            h,
            data: &mut rgba,
        };
        let bottom = h as f32 / w as f32;
        for (i, points) in [
            vec![[0.431, 0.327]],
            vec![[0.438, 0.333], [0.502, 0.351], [0.502, 0.351]],
            vec![[0., 0.]],
            vec![[0.996, bottom - 0.002]],
            vec![[0.17, 0.1], [0.61, 0.46], [0.35, 0.13]],
            vec![[0.49, 0.31], [0.47, 0.31]],
            vec![[-0.04, 0.4], [0.11, 0.37]],
        ]
        .into_iter()
        .enumerate()
        {
            for clone in [false, true] {
                let mut a = edit::Patch {
                    points: points.clone(),
                    ..Default::default()
                };
                let mut b = lx::Patch {
                    points: points.clone(),
                    ..Default::default()
                };
                if clone {
                    a.method = edit::Method::Clone;
                    b.method = lx::Method::Clone;
                }
                if i != 0 {
                    a.feather = [0., 1., 0.57][i % 3];
                    b.feather = a.feather;
                    a.radius = if i == 5 { 0.083 } else { 0.037 };
                    b.radius = a.radius;
                    a.opacity = 0.63;
                    b.opacity = a.opacity;
                }
                if i == 5 {
                    a.more.push(edit::Stroke {
                        points: vec![[0.524, 0.39]],
                        radius: 0.057,
                    });
                    b.more.push(lx::Stroke {
                        points: vec![[0.524, 0.39]],
                        radius: 0.057,
                    });
                }
                let r = a.region(w, h).unwrap();
                let s = b.region(w, h).unwrap();
                assert_eq!((r.x, r.y, r.width, r.height), (s.x, s.y, s.width, s.height));
                assert_eq!((r.cover.len(), r.ring.len()), (s.cover.len(), s.ring.len()));
                assert_eq!(
                    develop::retouch::find_source(&im, &r),
                    lx::find_source(&out, &s)
                );
                for (p, q) in r
                    .cover
                    .iter()
                    .chain(&r.ring)
                    .zip(s.cover.iter().chain(&s.ring))
                {
                    assert_eq!(p.to_bits(), q.to_bits());
                    p.to_bits().hash(&mut hash);
                }
                let mut original = edit::Retouch {
                    patches: vec![a],
                    ..Default::default()
                };
                let chosen = original.choose_sources(&im)[0].1;
                b.choose_source(&out);
                assert_eq!(
                    chosen.map(f32::to_bits),
                    b.source.unwrap().map(f32::to_bits)
                );
                chosen.map(f32::to_bits).hash(&mut hash);
                if i >= 2 {
                    b.source = Some([-0.097, -0.068]);
                }
                original.patches[0].source = b.source;
                original.apply(&mut im);
                lx::Retouch {
                    patches: vec![b],
                    ..Default::default()
                }
                .apply(&mut out);
                for (u, v) in im.data.chunks_exact(3).zip(out.data.chunks_exact(4)) {
                    for c in 0..3 {
                        assert_eq!(u[c].to_bits(), v[c].to_bits());
                        v[c].to_bits().hash(&mut hash);
                    }
                    assert_eq!(v[3].to_bits(), (-0.0f32).to_bits());
                }
                cases += 1;
            }
        }
    }
    println!("{cases} exact comparisons, digest {:016x}", hash.finish());
}
