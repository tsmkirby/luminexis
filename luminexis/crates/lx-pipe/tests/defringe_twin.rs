use lx_core::ImageF32;
use lx_pipe::{
    defringe::{DefringeOptions, HueWindow, process},
    gpu::{Core, DefringeGpu},
};
use std::time::Instant;

fn fixture(w: u32, h: u32) -> ImageF32 {
    let data = (0..h)
        .flat_map(|y| {
            (0..w).flat_map(move |x| {
                let side = ((x + y / 8) % 97) as i32 - 48;
                let base = if side < 0 { 0.025 } else { 0.76 };
                let noise = ((x * 19 + y * 31) % 73) as f32 / 1800.0;
                let rgb = match side {
                    -1 => [0.29, 0.07, 0.42],
                    0 => [0.61, 0.88, 0.50],
                    _ => [base + noise, base + noise * 0.4, base - noise],
                };
                [rgb[0], rgb[1], rgb[2], 0.625]
            })
        })
        .collect();
    ImageF32::new(w, h, 4, data).unwrap()
}

#[test]
fn defringe_gpu_matches_cpu_and_reports_warm_throughput() {
    let gpu = DefringeGpu::new(Core::headless().expect("offscreen GPU"));
    let mut worst = 0.0f32;
    for (image, options) in [
        (fixture(129, 93), DefringeOptions::default()),
        (
            fixture(221, 175),
            DefringeOptions {
                radius: 5.0,
                pixels_per_site: 0.9,
                threshold: 9.0,
                purple: HueWindow {
                    center: 350.0,
                    width: 230.0,
                    amount: 0.7,
                },
                green: HueWindow {
                    center: 130.0,
                    width: 190.0,
                    amount: 0.6,
                },
            },
        ),
        (fixture(10, 8), DefringeOptions::default()),
        (fixture(1280, 800), DefringeOptions::default()),
    ] {
        let mut expected = image.clone();
        let mut actual = image;
        let stats = process(&mut expected, &options);
        let start = Instant::now();
        gpu.process(&mut actual, &options).unwrap();
        let max = actual
            .data
            .iter()
            .zip(&expected.data)
            .map(|(&a, &b)| {
                assert!(a.is_finite());
                (a - b).abs()
            })
            .fold(0.0f32, f32::max);
        assert!(max <= 1e-5, "max error {max:e}");
        assert!(
            actual
                .data
                .iter()
                .skip(3)
                .step_by(4)
                .all(|&alpha| alpha.to_bits() == 0.625f32.to_bits())
        );
        worst = worst.max(max);
        eprintln!(
            "{}×{} max error {max:e}, moved {:.2}%, GPU total {:.2} ms",
            actual.w,
            actual.h,
            100.0 * stats.fraction,
            start.elapsed().as_secs_f64() * 1e3
        );
    }
    eprintln!("4 parity cases, worst absolute residual {worst:e}");
    let image = fixture(1600, 1000);
    let mut cpu_ms = Vec::new();
    let mut gpu_ms = Vec::new();
    for _ in 0..5 {
        let mut cpu = image.clone();
        let start = Instant::now();
        process(&mut cpu, &Default::default());
        cpu_ms.push(start.elapsed().as_secs_f64() * 1e3);
        let mut accelerated = image.clone();
        let start = Instant::now();
        gpu.process(&mut accelerated, &Default::default()).unwrap();
        gpu_ms.push(start.elapsed().as_secs_f64() * 1e3);
    }
    cpu_ms.sort_by(f64::total_cmp);
    gpu_ms.sort_by(f64::total_cmp);
    eprintln!(
        "1600×1000, five warm samples: CPU median {:.2} ms, hybrid GPU median {:.2} ms",
        cpu_ms[2], gpu_ms[2]
    );
}
