use lx_op_colorequal::{
    commit_single_thread_reference, process, process_kept, process_preview, Params, Work, WORK_REC2020,
};

fn edit() -> lx_op_colorequal::Data {
    let p = Params {
        threshold: 0.024,
        smoothing_hue: 1.,
        contrast: 0.,
        white_level: 1.,
        chroma_size: 1.5,
        param_size: 1.,
        use_filter: 1,
        saturation: [1.4, 0.6, 1., 1., 1., 1., 1., 1.],
        hue: [15., 0., 0., -20., 0., 0., 0., 0.],
        brightness: [1., 1., 1., 1.3, 1., 0.7, 1., 1.],
        hue_shift: 0.,
    };
    commit_single_thread_reference(&p, Some(&WORK_REC2020))
}

fn compare(input: &[f32], w: usize, h: usize, scales: &[f32]) {
    let profile = Some(&WORK_REC2020);
    let data = edit();
    let mut work = Work::default();
    let mut out = vec![0.; input.len()];
    let mut tiled = vec![f32::NAN; input.len()];
    for &scale in scales {
        assert!(process(
            &data, profile, input, &mut out, w as i32, h as i32, scale, false
        ));
        tiled.fill(f32::NAN);
        assert!(process_preview(
            &data, profile, input, &mut tiled, w as i32, h as i32, scale, false, &mut work
        ));
        for (i, (&a, &b)) in out.iter().zip(&tiled).enumerate() {
            assert!(
                a.to_bits() == b.to_bits() || (a - b).abs() <= 1e-6,
                "{w}x{h} scale {scale} lane {i}: {a} vs {b}"
            );
        }
    }
}

#[test]
fn seams_and_reused_planes() {
    let mut seed = 1234567u32;
    // Every integer halo, both guide floors, the Scharr floor, and fallback.
    let mut scales = vec![0.01, 0.25, 0.2 / 0.75, 0.4, 0.5, 0.6, 1.01];
    scales.extend((13..=24).map(|i| i as f32 / 24.));
    for (w, h) in [(1, 1), (7, 11), (111, 81), (389, 263), (513, 193)] {
        let mut input = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let mut noise = || {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    seed as f32 / u32::MAX as f32
                };
                let pixel = match (y * 6 / h, x < w / 2) {
                    (0, true) => [-0., 0., 0., -0.],
                    (1, true) => [8.; 4],
                    (2, true) => [0.25; 4],
                    (3, true) => [-0.1, 0.02, 0.8, 1.],
                    _ => [noise(), noise(), noise(), noise()],
                };
                input.extend(pixel);
            }
        }
        if w > 192 {
            compare(&input, w, h, &scales);
            input[4 * (w * 96 + 159)] = f32::NAN;
            input[4 * (w * 128 + 192) + 1] = f32::INFINITY;
            input[4 * (w * 127 + 191) + 2] = f32::NEG_INFINITY;
        }
        compare(&input, w, h, &scales);
    }
}

#[test]
fn camera_input() {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/colorequal/leica_m10__q01_defaults_filter.in.f32"),
    )
    .unwrap();
    let input: Vec<_> = bytes
        .chunks_exact(4)
        .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
        .collect();
    compare(
        &input,
        512,
        341,
        &[f32::from_bits(0x3daf76eb), 0.4, 0.55, 0.8, 1.],
    );
}

/// The camera fixture repeated to another size.
fn camera(w: usize, h: usize) -> Vec<f32> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/colorequal/leica_m10__q01_defaults_filter.in.f32");
    let bytes = std::fs::read(path).unwrap();
    let source: Vec<f32> = bytes.chunks_exact(4).map(|s| f32::from_le_bytes(s.try_into().unwrap())).collect();
    (0..w * h).flat_map(|k| <[f32; 4]>::try_from(&source[4 * ((k / w % 341) * 512 + k % w % 512)..][..4]).unwrap()).collect()
}

/// Strips over several pieces, with the kept-work entry as well: the bits of the whole walk.
#[test]
fn strips_have_the_bits_of_the_whole_walk() {
    let (data, profile) = (edit(), Some(&WORK_REC2020));
    for (w, h) in [(1301, 971), (193, 1201), (1207, 77)] {
        let input = camera(w, h);
        let mut work = Work::default();
        for scale in [0.14, 0.283, 0.5, 0.533, 0.64, 0.8, 1.] {
            let mut want = vec![0.; input.len()];
            assert!(process(&data, profile, &input, &mut want, w as i32, h as i32, scale, false));
            let mut got = vec![f32::NAN; input.len()];
            assert!(process_preview(&data, profile, &input, &mut got, w as i32, h as i32, scale, false, &mut work));
            let same = |got: &[f32]| want.iter().zip(got).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
            assert_eq!(same(&got), 0, "{w}x{h} at {scale}");
            got.fill(f32::NAN);
            let mut kept = None;
            for turn in 0..2 {
                assert!(process_kept(&data, profile, &input, &mut got, w as i32, h as i32, scale, false, &mut kept, &mut work));
                assert_eq!(same(&got), 0, "{w}x{h} at {scale}, kept, turn {turn}");
            }
        }
    }
}

/// Clipped skies, borders and grey pictures keep their values over many rows.
/// A recursion can stop at either of two neighbouring values there.
#[test]
fn flat_areas_and_values_out_of_range() {
    let (w, h) = (601, 433);
    let scales = [0.2, 0.4, 0.6, 0.875, 1.];
    let mut sky = camera(w, h);
    for y in 0..h {
        for x in 0..w {
            let pixel = &mut sky[4 * (y * w + x)..][..4];
            if y < 150 + x / 9 { pixel[..3].copy_from_slice(&[1.02, 0.99, 0.97]); }
            if x >= 590 || y >= 425 { pixel[..3].fill(0.); }
        }
    }
    compare(&sky, w, h, &scales);
    // A value that only the original covers, below a column that ends its strip early.
    for bad in [f32::NAN, f32::NEG_INFINITY, 3.0e7] {
        let mut input = sky.clone();
        input[4 * (w * 420 + 300) + 1] = bad;
        compare(&input, w, h, &[0.4, 0.875]);
    }
    let mut grey = camera(w, h);
    for pixel in grey.chunks_exact_mut(4) {
        let green = pixel[1];
        pixel[..3].fill(green);
    }
    compare(&grey, w, h, &scales);
}
