//! Synthetic Bayer demosaic benchmark. Run with LX_THREADS=8 and --release.
use lx_op_demosaic_rcd::{Roi, basics, ppg, preview};
use lx_pipe::gpu::{BayerDualOptions, BayerMode, GpuPipe, Stage};
use std::hint::black_box;
use std::time::{Duration, Instant};

fn ms(mut times: Vec<Duration>) -> f64 {
    times.sort_unstable();
    times[times.len() / 2].as_secs_f64() * 1000.0
}

fn elapsed(task: impl FnOnce()) -> Duration {
    let start = Instant::now();
    task();
    start.elapsed()
}

fn main() {
    let (w, h) = (2048, 1536);
    let filters = 0x94949494;
    let input: Vec<f32> = (0..h)
        .flat_map(|y| {
            (0..w).map(move |x| (((17 * x + 31 * y + 7 * x * y) % 173) as f32 - 42.0) / 128.0)
        })
        .collect();
    let ri = Roi::new(0, 0, w as i64, h as i64);
    let ro = Roi {
        scale: 0.375,
        ..Roi::new(0, 0, 768, 576)
    };
    let mut out = vec![0.0; ri.samples() * 4];
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    pipe.upload_native_bayer(&input, w, h, filters, 1.0, Default::default())
        .unwrap();

    for (name, mode, is_preview) in [
        ("PPG", BayerMode::Ppg, false),
        ("VNG4", BayerMode::Vng4, false),
        ("RCD dual", BayerMode::RcdDual, false),
        ("Monochrome", BayerMode::Monochrome, false),
        ("Photosite color", BayerMode::PhotositeColor, false),
        ("Half-size", BayerMode::Rcd, true),
        ("Preview mono", BayerMode::Monochrome, true),
    ] {
        let mut cpu_times = Vec::new();
        let mut gpu_times = Vec::new();
        for i in 0..14 {
            let cpu = elapsed(|| {
                if is_preview {
                    preview::clip_and_zoom(
                        &mut out,
                        &input,
                        &ri,
                        &ro,
                        filters,
                        mode == BayerMode::Monochrome,
                    )
                    .unwrap();
                } else {
                    match mode {
                        BayerMode::Ppg => ppg::demosaic_ppg(
                            &mut out, &input, w as usize, h as usize, filters, 0.0, 100000,
                        ),
                        BayerMode::Vng4 => lx_op_demosaic_xtrans::vng_bayer(
                            &mut out, &input, w as usize, h as usize, filters, false,
                        ),
                        BayerMode::RcdDual => {
                            lx_op_demosaic_rcd::rcd::rcd_demosaic(
                                &mut out, &input, w as usize, h as usize, filters, 1.0,
                            );
                            lx_op_demosaic_xtrans::blend_bayer_dual(
                                &mut out,
                                &input,
                                w as usize,
                                h as usize,
                                filters,
                                BayerDualOptions::DEFAULT,
                            );
                        }
                        BayerMode::Monochrome => {
                            basics::passthrough_monochrome(&mut out, &input, w as usize, h as usize)
                        }
                        BayerMode::PhotositeColor => basics::passthrough_color(
                            &mut out,
                            &input,
                            w as usize,
                            h as usize,
                            filters,
                            &[[0; 6]; 6],
                        ),
                        BayerMode::Rcd => unreachable!(),
                    }
                }
                black_box(&out);
            });
            if !is_preview {
                pipe.set_native_bayer_mode(if mode == BayerMode::Monochrome {
                    BayerMode::PhotositeColor
                } else {
                    BayerMode::Monochrome
                })
                .unwrap();
                pipe.set_native_bayer_mode(mode).unwrap();
                let gpu = pipe
                    .run()
                    .unwrap()
                    .stage_gpu
                    .into_iter()
                    .find_map(|(stage, time)| (stage == Stage::Demosaic).then_some(time))
                    .expect("GPU demosaic timestamp");
                if i >= 3 {
                    gpu_times.push(gpu);
                }
            }
            if i >= 3 {
                cpu_times.push(cpu);
            }
        }
        if is_preview {
            gpu_times = pipe
                .bench_bayer_preview(&input, [w, h], [768, 576], filters, ro.scale, mode, 14)
                .unwrap()
                .split_off(3);
        }
        println!(
            "{name}: Rust {:.3} ms, GPU {:.3} ms (device timestamp)",
            ms(cpu_times),
            ms(gpu_times)
        );
    }
}
