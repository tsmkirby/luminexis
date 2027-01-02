use lx_op_colorequal::{
    commit_single_thread_reference, process, process_preview, Params, Work, WORK_REC2020,
};

fn compare(input: &[f32], w: usize, h: usize, scales: &[f32]) {
    let profile = Some(&WORK_REC2020);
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
    let data = commit_single_thread_reference(&p, profile);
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
