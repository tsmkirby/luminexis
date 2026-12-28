use lx_op_ashift::{detect, Data, Fit, Line};

const BASE: Data = Data {
    rotation: 0.,
    lens_shift_v: 0.,
    lens_shift_h: 0.,
    shear: 0.,
    focal_length: 28.,
    orthocorrection: 0.,
    aspect: 1.,
    crop: [0., 1., 0., 1.],
};

#[test]
fn known_building() {
    for (w, h) in [(1441, 963), (963, 1441)] {
        for sign in [-1., 1.] {
            let answer = Data {
                rotation: sign * 3.2,
                lens_shift_v: sign * 0.17,
                lens_shift_h: -sign * 0.09,
                ..BASE
            };
            let warp = answer.warp(w, h).unwrap();
            let (u, v) = (warp.output().width as f32, warp.output().height as f32);
            let mut lines = Vec::new();
            for vertical in [true, false] {
                for offset in [0.23, 0.41, 0.65, 0.78] {
                    let mut pts = [0.24, 0.76].map(|z| {
                        if vertical {
                            [offset * u, z * v]
                        } else {
                            [z * u, offset * v]
                        }
                    });
                    warp.distort_backtransform(&mut pts);
                    lines.push(Line::guide(pts[0], pts[1], vertical).unwrap());
                }
            }
            let fit = BASE
                .fit(w, h, &lines, Fit::Both)
                .unwrap()
                .warp(w, h)
                .unwrap();
            for l in lines {
                let mut pts = [l.start, l.end];
                fit.distort_transform(&mut pts);
                let dx = (pts[0][0] - pts[1][0]).abs();
                let dy = (pts[0][1] - pts[1][1]).abs();
                let tilt = if l.vertical {
                    dx.atan2(dy)
                } else {
                    dy.atan2(dx)
                }
                .to_degrees();
                assert!(tilt < 0.1, "{tilt}");
            }
        }
    }
}
#[test]
fn noisy_level_and_blank() {
    for (w, h) in [(901, 601), (601, 901)] {
        let mut gray = vec![35.; w * h];
        assert!(detect(&gray, w, h).is_empty());
        let mut seed = 17u32;
        for (i, p) in gray.iter_mut().enumerate() {
            let (x, y) = ((i % w) as f64, (i / w) as f64);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *p += if (y - x * 0.05).rem_euclid(71.) < 33. {
                145.
            } else {
                0.
            } + (seed >> 24) as f64 * 0.015;
        }
        let lines = lx_op_ashift::structure(&gray, w, h);
        let fit = BASE.fit(w as i32, h as i32, &lines, Fit::Level).unwrap();
        assert!(
            (fit.rotation - 0.05f32.atan().to_degrees()).abs() < 0.1,
            "{fit:?}"
        );
        assert_eq!(fit.lens_shift_v, 0.);
        assert_eq!(fit.lens_shift_h, 0.);
    }
}
#[test]
fn no_degenerate_guides() {
    assert!(Line::guide([1., 2.], [1., 2.], true).is_none());
    assert!(Line::guide([1., 2.], [f32::NAN, 2.], true).is_none());
    assert!(BASE.fit(901, 601, &[], Fit::Both).is_none());
}
