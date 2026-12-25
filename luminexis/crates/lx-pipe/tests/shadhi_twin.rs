use lx_op_shadhi::{BILATERAL, GAUSSIAN, Params, commit, process};
use lx_pipe::gpu::{GpuPipe, NativeOptions, Stage};

const GATE: f32 = 1e-5;

fn check(cpu: &[f32], gpu: &[f32], case: &str) {
    assert_eq!(cpu.len(), gpu.len());
    let mut different = 0;
    let mut worst = (0, 0.0f32);
    for (i, (&a, &b)) in cpu.iter().zip(gpu).enumerate() {
        if a.to_bits() != b.to_bits() {
            different += 1;
            let error = (a - b).abs();
            assert!(
                error.is_finite(),
                "{case}: nonfinite difference at {i}: {a} vs {b}"
            );
            if error > worst.1 {
                worst = (i, error);
            }
        }
    }
    let (i, error) = worst;
    eprintln!("{case}: {different} differing lanes, worst {error:.9} at {i}");
    assert!(
        error <= GATE,
        "{case}: {} vs {} at {i}, difference {error}",
        cpu[i],
        gpu[i]
    );
}

#[test]
fn gaussian_borders_and_dispatch_seams() {
    borders_and_dispatch_seams(GAUSSIAN);
}

#[test]
fn bilateral_borders_and_dispatch_seams() {
    borders_and_dispatch_seams(BILATERAL);
}

/// Medium format sides are longer than 8,192 px. The recurrence and the grid
/// must run over the whole side, in both directions.
#[test]
fn long_sides_match_the_cpu() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for algorithm in [GAUSSIAN, BILATERAL] {
        for (width, height) in [(11_648_u32, 67_u32), (67, 11_648), (8_193, 531)] {
            let input: Vec<f32> = (0..width * height)
                .flat_map(|i| {
                    let (x, y) = (i % width, i / width);
                    let noise = (i.wrapping_mul(2_654_435_761) >> 16) as f32 / 65_535.0;
                    // Edges past the old limit, so a short line would show.
                    let bright = (x > 8_500 || y > 8_500) != ((x + y) % 1_024 < 300);
                    let l = if bright { 75.0 } else { 12.0 } + 10.0 * noise;
                    [l, 60.0 * noise - 30.0, 30.0 - 60.0 * noise, noise]
                })
                .collect();
            let data = commit(&Params { shadhi_algo: algorithm, ..Default::default() });
            let mut cpu = vec![0.0; input.len()];
            process(&data, &input, width as usize, height as usize, 1.0, 1.0, &mut cpu);
            let gpu = pipe.eval_shadhi(&input, width, height, &data, 1.0, 1.0).unwrap();
            check(&cpu, &gpu, &format!("{width}x{height}, algorithm {algorithm}"));
        }
    }
}

fn borders_and_dispatch_seams(algorithm: i32) {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for (width, height) in [(1, 1), (9, 1), (1, 9), (65, 37), (517, 53), (2501, 1649)] {
        let mut seed = 123456789u32;
        let input: Vec<f32> = (0..width * height)
            .flat_map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = (seed >> 16) as f32 / 65535.0;
                // A hard edge crossing workgroups and Gaussian dispatch bands.
                let base = if i % width < width / 2 { -10.0 } else { 90.0 };
                [base + 20.0 * r, 160.0 * r - 80.0, 80.0 - 160.0 * r, r]
            })
            .collect();
        let cases = [
            (0, 100.0, 127, 1.0),
            (1, 8.0, 0, 0.5),
            (2, 1.2, 255, 0.75),
            (0, 500.0, 0, 1.0),
        ];
        for (order, radius, flags, scale) in
            cases.into_iter().take(if width > 1000 { 1 } else { 4 })
        {
            let data = commit(&Params {
                order,
                radius,
                flags,
                shadhi_algo: algorithm,
                ..Default::default()
            });
            let mut cpu = vec![0.0; input.len()];
            process(
                &data,
                &input,
                width as usize,
                height as usize,
                scale,
                1.0,
                &mut cpu,
            );
            let gpu = pipe
                .eval_shadhi(&input, width, height, &data, scale, 1.0)
                .unwrap();
            check(
                &cpu,
                &gpu,
                &format!("{width}x{height}, order {order}, radius {radius}, flags {flags}"),
            );
        }
    }
}

#[test]
#[ignore = "full Leica Lab capture and dedicated GPU memory required"]
fn gaussian_full_leica() {
    full_leica(GAUSSIAN);
}

#[test]
#[ignore = "full Leica Lab capture and dedicated GPU memory required"]
fn bilateral_full_leica() {
    full_leica(BILATERAL);
}

fn full_leica(algorithm: i32) {
    let image = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/lx-op-shadhi/target/cref/full/leica.lab.f32");
    let input = std::fs::read(image).expect("P4-77 Leica Lab capture");
    let input: Vec<f32> = input
        .chunks_exact(4)
        .map(|p| f32::from_le_bytes(p.try_into().unwrap()))
        .collect();
    let (width, height) = (5976, 3984);
    assert_eq!(input.len(), width * height * 4);
    let data = commit(&Params {
        shadhi_algo: algorithm,
        ..Default::default()
    });
    let mut cpu = vec![0.0; input.len()];
    process(&data, &input, width, height, 1.0, 1.0, &mut cpu);
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let gpu = pipe
        .eval_shadhi(&input, width as u32, height as u32, &data, 1.0, 1.0)
        .unwrap();
    check(&cpu, &gpu, "full Leica M10");
}

#[test]
fn native_shadhi_edits_replay_the_display_referred_stage() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (width, height) = (65, 53);
    let mosaic: Vec<f32> = (0..width * height)
        .map(|i| 0.01 + (i % 107) as f32 / 200.0)
        .collect();
    pipe.upload_native_bayer(
        &mosaic,
        width,
        height,
        0x94949494,
        1.0,
        NativeOptions::default(),
    )
    .unwrap();
    pipe.run().unwrap();
    let baseline = pipe.read_display().unwrap();
    let uploads = pipe.uploads();
    let mut previous = baseline.clone();
    for shadhi_algo in [GAUSSIAN, BILATERAL] {
        let params = Params {
            shadhi_algo,
            ..Default::default()
        };
        pipe.set_native_shadhi(Some(&params), 1.0, 1.0).unwrap();
        let report = pipe.run().unwrap();
        let at = report
            .stages
            .iter()
            .position(|&stage| stage == Stage::ShadowsHighlights)
            .unwrap();
        assert_eq!(report.stages[at - 1], Stage::Filmic);
        assert_eq!(report.stages[at + 1], Stage::LocalContrast);
        assert_eq!(report.stages[at + 2], Stage::Grade);
        if report.gpu_total.is_some() {
            assert!(
                report.stage_gpu.iter().any(
                    |&(stage, elapsed)| stage == Stage::ShadowsHighlights && !elapsed.is_zero()
                )
            );
        }
        let display = pipe.read_display().unwrap();
        assert_ne!(display, previous);
        previous = display;
        pipe.set_native_shadhi(Some(&params), 1.0, 1.0).unwrap();
        assert!(pipe.run().unwrap().stages.is_empty());
    }
    pipe.set_native_shadhi(None, 1.0, 1.0).unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), baseline);
    assert_eq!(pipe.uploads(), uploads);
}
