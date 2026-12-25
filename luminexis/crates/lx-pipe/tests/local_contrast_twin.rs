use lx_op_bilat::{Mode, Params, process};
use lx_pipe::gpu::{GpuPipe, NativeOptions, Stage};

fn check(pipe: &mut GpuPipe, input: &[f32], w: u32, h: u32, params: &Params) {
    let mut cpu = input.to_vec();
    process(input, &mut cpu, w as usize, h as usize, params, 1.0, 1.0);
    let gpu = pipe
        .eval_local_contrast(input, w, h, params, 1.0, 1.0)
        .unwrap();
    assert_eq!(cpu.len(), gpu.len());
    let mut worst = (0.0f32, 0);
    let mut changed = 0;
    for (i, (&a, &b)) in cpu.iter().zip(&gpu).enumerate() {
        if a.to_bits() == b.to_bits() {
            continue;
        }
        changed += 1;
        let error = (a - b).abs();
        assert!(
            error.is_finite(),
            "{w}x{h}: nonfinite difference at {i}: {a} vs {b}"
        );
        if error > worst.0 {
            worst = (error, i);
        }
    }
    let (error, i) = worst;
    eprintln!("{w}x{h} {params:?}: {changed} differing lanes, worst {error:.9} at {i}");
    assert!(
        error <= 1e-5,
        "{} vs {} at {i}, difference {error}",
        cpu[i],
        gpu[i]
    );
}

#[test]
fn local_laplacian_borders_and_dispatch_seams() {
    borders_and_dispatch_seams(Mode::LocalLaplacian);
}

#[test]
fn local_bilateral_borders_and_dispatch_seams() {
    borders_and_dispatch_seams(Mode::Bilateral);
}

/// Longer than 8,192 px, where Local Laplacian builds its remapped pyramids one
/// after the other. All lightness ranges occur, with edges near both ends.
#[test]
fn long_sides_match_the_cpu() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for mode in [Mode::LocalLaplacian, Mode::Bilateral] {
        for (w, h) in [(8_193_u32, 5_u32), (11_649, 67), (68, 11_648), (8_288, 545)] {
            let input: Vec<f32> = (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    let noise = (i.wrapping_mul(2_654_435_761) >> 16) as f32 / 65_535.0;
                    let ramp = 110.0 * (x + y) as f32 / (w + h) as f32 - 5.0;
                    let edge = if (x / 97 + y / 61) % 2 == 0 { 9.0 } else { -9.0 };
                    [ramp + edge + 4.0 * noise, 50.0 * noise, -50.0 * noise, noise]
                })
                .collect();
            check(&mut pipe, &input, w, h, &defaults(mode));
        }
    }
}

fn defaults(mode: Mode) -> Params {
    match mode {
        Mode::LocalLaplacian => Params::default(),
        Mode::Bilateral => Params {
            mode,
            sigma_r: 20.0,
            sigma_s: 50.0,
            ..Default::default()
        },
    }
}

fn borders_and_dispatch_seams(mode: Mode) {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for (w, h) in [
        (1, 9),
        (3, 9),
        (4, 5),
        (33, 32),
        (35, 37),
        (89, 55),
        (501, 601),
        (1441, 1057),
    ] {
        let mut seed = 123456789u32;
        let input: Vec<_> = (0..w * h)
            .flat_map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = (seed >> 16) as f32 / 65535.0;
                let l = if i % w < w / 2 {
                    -7.0 + r * 35.0
                } else {
                    55.0 + r * 55.0
                };
                [l, r * 100.0 - 50.0, 50.0 - r * 100.0, r]
            })
            .collect();
        check(&mut pipe, &input, w, h, &defaults(mode));
        if w < 100 {
            check(
                &mut pipe,
                &input,
                w,
                h,
                &Params {
                    mode,
                    sigma_r: 1.2,
                    sigma_s: 0.61,
                    detail: -0.9,
                    midtone: 0.15,
                    ..Default::default()
                },
            );
        }
    }
}

#[test]
#[ignore = "full Leica Lab capture and dedicated GPU memory required"]
fn local_laplacian_full_leica() {
    full_leica(Mode::LocalLaplacian);
}

#[test]
#[ignore = "full Leica Lab capture and dedicated GPU memory required"]
fn local_bilateral_full_leica() {
    full_leica(Mode::Bilateral);
}

fn full_leica(mode: Mode) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/lx-op-shadhi/target/cref/full/leica.lab.f32");
    let bytes = std::fs::read(path).expect("P4-77 Leica Lab capture");
    let image = bytemuck::cast_slice(&bytes);
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    check(&mut pipe, image, 5976, 3984, &defaults(mode));
}

#[test]
fn native_local_contrast_runs_between_shadhi_and_grade() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (w, h) = (65, 53);
    let mosaic: Vec<_> = (0..w * h)
        .map(|i| 0.01 + (i % 107) as f32 / 200.0)
        .collect();
    pipe.upload_native_bayer(&mosaic, w, h, 0x94949494, 1.0, NativeOptions::default())
        .unwrap();
    pipe.set_native_shadhi(Some(&lx_op_shadhi::Params::default()), 1.0, 1.0)
        .unwrap();
    pipe.run().unwrap();
    let baseline = pipe.read_display().unwrap();
    let mut previous = baseline.clone();
    for mode in [Mode::LocalLaplacian, Mode::Bilateral] {
        let params = defaults(mode);
        pipe.set_native_local_contrast(Some(&params), 1.0, 1.0)
            .unwrap();
        let report = pipe.run().unwrap();
        assert!(
            report
                .stages
                .windows(3)
                .any(|stages| stages
                    == [Stage::ShadowsHighlights, Stage::LocalContrast, Stage::Grade])
        );
        if report.gpu_total.is_some() {
            assert!(
                report
                    .stage_gpu
                    .iter()
                    .any(|&(stage, time)| stage == Stage::LocalContrast && !time.is_zero())
            );
        }
        let rendered = pipe.read_display().unwrap();
        assert_ne!(rendered, previous);
        previous = rendered;
    }
    pipe.set_native_local_contrast(None, 1.0, 1.0).unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), baseline);
    assert_eq!(pipe.uploads(), 1);
}
