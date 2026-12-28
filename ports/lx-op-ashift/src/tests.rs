use super::*;
const DEFAULT: Data = Data {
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
fn bypass_and_invalid_buffers() {
    assert!(DEFAULT.warp(8000, 6000).is_none());
    assert!(Data {
        rotation: 0.00009,
        ..DEFAULT
    }
    .warp(8000, 6000)
    .is_none());
    assert!(Data {
        crop: [0.5, 0.5, 0., 1.],
        ..DEFAULT
    }
    .warp(81, 63)
    .is_none());
    let warp = Data {
        rotation: 0.1,
        ..DEFAULT
    }
    .warp(81, 63)
    .unwrap();
    let roi = Roi::new(0, 0, 81, 63, 1.);
    assert!(warp
        .process(&[], roi, &mut [], roi, Interpolator::Bicubic)
        .is_err());
}

#[test]
fn all_extremes_keep_positive_depth_and_round_trip() {
    for (w, h) in [(8257, 5505), (5505, 8257), (6001, 6001)] {
        for bits in 0..16 {
            let sign = |n: i32| if bits & (1i32 << n) == 0 { -1. } else { 1. };
            let d = Data {
                rotation: 45. * sign(0),
                lens_shift_v: 0.32 * sign(1),
                lens_shift_h: 0.32 * sign(2),
                shear: 0.15 * sign(3),
                ..DEFAULT
            };
            let warp = d.warp(w, h).unwrap();
            let m = warp.forward[2];
            let mut points = [[0.; 2]; 25];
            for (i, p) in points.iter_mut().enumerate() {
                *p = [
                    (i % 5) as f32 * (w - 1) as f32 / 4.,
                    (i / 5) as f32 * (h - 1) as f32 / 4.,
                ];
                assert!(p[0] * m[0] + p[1] * m[1] + m[2] > 0.);
            }
            let original = points;
            warp.distort_transform(&mut points);
            warp.distort_backtransform(&mut points);
            for (a, b) in points.iter().flatten().zip(original.iter().flatten()) {
                assert!((a - b).abs() < 0.01, "{a} vs {b}")
            }
        }
    }
}

#[test]
fn masks_and_strips_follow_rgba() {
    let input = Roi::new(0, 0, 257, 193, 1.);
    let warp = Data {
        rotation: 21.,
        lens_shift_v: -0.24,
        lens_shift_h: 0.18,
        shear: 0.08,
        crop: [0.15, 0.8, 0.2, 0.9],
        ..DEFAULT
    }
    .warp(input.width, input.height)
    .unwrap();
    let out = warp.output();
    let mask: Vec<_> = (0..input.samples())
        .map(|i| (i * 13 % 251) as f32 / 250.)
        .collect();
    let src: Vec<_> = mask.iter().flat_map(|&x| [x; 4]).collect();
    let mut rgba = vec![0.; out.samples() * 4];
    let mut alpha = vec![0.; out.samples()];
    let filter = Interpolator::Bicubic;
    warp.process(&src, input, &mut rgba, out, filter).unwrap();
    warp.distort_mask(&mask, input, &mut alpha, out, filter)
        .unwrap();
    for (v, p) in alpha.iter().zip(rgba.as_chunks::<4>().0) {
        assert_eq!(*v, p[0].clamp(0., 1.))
    }
    let stride = out.width as usize * 4;
    for (i, part) in rgba.chunks(17 * stride).enumerate() {
        let strip = Roi {
            y: i as i32 * 17,
            height: (part.len() / stride) as i32,
            ..out
        };
        let mut pixels = vec![0.; part.len()];
        warp.process(&src, input, &mut pixels, strip, filter)
            .unwrap();
        assert_eq!(pixels, part);
    }
}

#[test]
fn eight_lane_bicubic_matches_scalar() {
    let input = Roi::new(0, 0, 73, 51, 1.);
    let warp = Data {
        rotation: 13.25,
        lens_shift_v: 0.12,
        ..DEFAULT
    }
    .warp(73, 51)
    .unwrap();
    let out = warp.output();
    let mut src: Vec<_> = (0..input.samples() * 4)
        .map(|i| (i * 83 % 251) as f32 / 250.)
        .collect();
    src[4000] = f32::NAN;
    src[4200] = -0.;
    let mut pixels = vec![0.; out.samples() * 4];
    warp.process(&src, input, &mut pixels, out, Interpolator::Bicubic)
        .unwrap();
    for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let w = out.width as usize;
        let xy = project(&warp.back, [(i % w) as f32, (i / w) as f32]);
        let reference = sample::sample::<4, 4>(&src, input, Interpolator::Bicubic, xy);
        for (&v, r) in p.iter().zip(reference) {
            assert!(v.to_bits() == r.to_bits() || (v.is_nan() && r.is_nan()))
        }
    }
    println!("AVX2 dispatch {}", lx_vmath::available());
}

#[test]
fn inside_photo_sweep() {
    let mut empty = 0;
    let mut checked = 0;
    for (w, h) in [(321, 241), (241, 321)] {
        let input = Roi::new(0, 0, w, h, 1.);
        let src = vec![1.; input.samples()];
        for angle in [-45., -33., -17., -1., 0., 1., 17., 33., 45.] {
            let d = Data {
                rotation: angle,
                lens_shift_v: 0.12,
                lens_shift_h: -0.16,
                shear: 0.04,
                ..DEFAULT
            };
            let warp = d.warp(w, h).unwrap();
            for aspect in [
                [1., 1.],
                [4., 5.],
                [3., 2.],
                [16., 9.],
                [w as f32, h as f32],
            ] {
                let crop = warp.automatic_crop(Some(aspect)).unwrap();
                let fitted = Data { crop, ..d }.warp(w, h).unwrap();
                let out = fitted.output();
                let mut pixels = vec![0.; out.samples()];
                fitted
                    .distort_mask(&src, input, &mut pixels, out, DEFAULT_WARP_FILTER)
                    .unwrap();
                empty += pixels.iter().filter(|&&v| v == 0.).count();
                checked += pixels.len();
            }
        }
    }
    println!("{empty} empty out of {checked}");
    assert_eq!(empty, 0);
}

// Small independent regression fixture from corner05-bicubic.1.out. The
// exhaustive replay lives in examples/warp_oracle.rs and requires the DLL captures.
#[test]
fn portrait_combined_reference_pixels() {
    let input = Roi::new(0, 0, 63, 81, 1.);
    let warp = Data {
        rotation: 45.,
        lens_shift_v: -0.32,
        lens_shift_h: 0.32,
        shear: -0.15,
        ..DEFAULT
    }
    .warp(63, 81)
    .unwrap();
    let out = warp.output();
    assert_eq!(out, Roi::new(0, 0, 105, 98, 1.));
    let src: Vec<_> = (0..input.samples() * 4)
        .map(|i| ((i * 3299 % 65521) as f32 - 18034.) / 65536.)
        .collect();
    let mut rgba = vec![0.; out.samples() * 4];
    warp.process(&src, input, &mut rgba, out, DEFAULT_WARP_FILTER)
        .unwrap();
    for (x, y, expected) in [
        (0, 0, [0.; 4]),
        (30, 40, [0.5392885, 0.58962727, 0.12312484, 0.17310151]),
        (
            55,
            52,
            [-0.09436614, -0.044027373, -0.05583435, -0.00549559],
        ),
        (88, 44, [0.35781896, 0.40815774, 0.3174175, 0.36293212]),
        (37, 73, [0.43257344, 0.49457917, 0.54491794, 0.18086861]),
    ] {
        let start = 4 * (105 * y + x);
        for (&a, b) in rgba[start..start + 4].iter().zip(expected) {
            assert!((a - b).abs() <= 1e-5, "({x},{y}): {a} vs {b}");
        }
    }
}

#[test]
fn slider_depth_and_manual_crop() {
    for w in (1000..=9000).step_by(100) {
        for signs in 0..16 {
            let sign = |bit| if signs & (1i32<<bit) == 0 {1.} else {-1.};
            let d=Data { rotation:45.*sign(0),lens_shift_v:0.46*sign(1),
                lens_shift_h:0.46*sign(2),shear:0.2*sign(3),..DEFAULT };
            let [a,b,c]=d.homography(w,3000)[2];
            assert!(c + (a*w as f32).min(0.) + (b*3000.).min(0.) > 0.);
        }
    }
    let warp=Data { rotation:24.,..DEFAULT }.warp(1600,1200).unwrap();
    let small=[0.4,0.6,0.4,0.6];
    assert_eq!(warp.constrain_crop(small),small);
    let [l,r,t,b]=warp.constrain_crop([0.,0.2,0.,0.2]);
    assert!((r-l-0.2).abs()<1e-6 && (b-t-0.2).abs()<1e-6);
    assert!(l>0. || t>0.);
}
