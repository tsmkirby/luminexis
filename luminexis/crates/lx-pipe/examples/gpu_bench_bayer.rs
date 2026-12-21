//! Synthetic Bayer demosaic benchmark. Run with LX_THREADS=8 and --release.
use lx_op_demosaic_rcd::{Ctx, Data, ImgFacts, Roi, basics, ppg, preview, process};
use lx_pipe::gpu::{BayerDualOptions, BayerMode, GpuPipe};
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

fn compare_cfa(path: &std::ffi::OsStr) {
    let bytes = std::fs::read(path).expect("CFA dump");
    let mut words = bytes.chunks_exact(4).map(|word| u32::from_le_bytes(word.try_into().unwrap()));
    let w = words.next().unwrap();
    let h = words.next().unwrap();
    let filters = words.next().unwrap();
    let filters = filters & !(filters & (filters << 1) & 0xaaaaaaaa);
    let input: Vec<_> = words.map(f32::from_bits).collect();
    assert_eq!(bytes.len(), 12 + input.len() * 4);
    drop(bytes);
    let roi = Roi::new(0, 0, w.into(), h.into());
    assert_eq!(input.len(), roi.samples());
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let mut cpu = vec![0.0; input.len() * 4];
    let modes = [(BayerMode::Amaze, 0, false), (BayerMode::AmazeDual, 0, false), (BayerMode::AmazeDual, 0, true)]
        .into_iter().chain((0..5).map(|r| (BayerMode::Lmmse, r, false)));
    for (mode, refine, show_mask) in modes {
        let dual = BayerDualOptions {
            threshold: if show_mask { 0.0 } else { 0.2 },
            white_balance: (mode == BayerMode::AmazeDual).then_some([2.2, 1.0, 1.6]),
            show_mask,
        };
        let ctx = Ctx { white_balance: dual.white_balance, show_dual_mask: show_mask, ..Ctx::full(filters) };
        let data = Data { demosaicing_method: mode as i32, dual_thrs: dual.threshold, lmmse_refine: refine as i32, ..Data::default() };
        cpu.fill(0.0);
        process(&data, &ctx, &ImgFacts::default(), &roi, &input, &roi, &mut cpu).unwrap();
        let gpu = if mode == BayerMode::Lmmse {
            pipe.eval_lmmse(&input, [w, h], filters, 1.0, refine)
        } else {
            pipe.eval_bayer_with_dual(&input, w, h, filters, 1.0, mode, dual)
        }.unwrap();
        assert_eq!(cpu.len(), gpu.len());
        let mut max = 0.0f32;
        for (lane, (&a, b)) in cpu.iter().zip(gpu).enumerate() {
            let error = (a - b).abs();
            assert!(error <= 1e-5, "{mode:?} refinement {refine} mask {show_mask} lane {lane}: CPU {a}, GPU {b}");
            max = max.max(error);
        }
        println!("{mode:?} refinement {refine} mask {show_mask}: {w}x{h}, {} lanes, max error {max:e}", cpu.len());
    }
}

fn main() {
    if let [flag, path] = std::env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        if flag == "--compare-cfa" {
            compare_cfa(path);
            return;
        }
    }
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
    if std::env::args().any(|arg| arg == "--lmmse") {
        for refine in 0..=4 {
            let mut times = pipe.bench_bayer_with_refinement(&input, [w, h], filters, BayerMode::Lmmse, refine, 14).unwrap();
            println!("LMMSE {refine}: GPU {:.3} ms", ms(times.split_off(3)));
        }
        return;
    }
    if std::env::args().any(|arg| arg == "--amaze") {
        for (name, mode, threshold, show_mask) in [
            ("AMaZE", BayerMode::Amaze, 0.0, false),
            ("AMaZE dual", BayerMode::AmazeDual, 0.2, false),
            ("AMaZE mask", BayerMode::AmazeDual, 0.0, true),
        ] {
            let options = BayerDualOptions {
                threshold, show_mask,
                white_balance: (mode == BayerMode::AmazeDual).then_some([2.2, 1.0, 1.6]),
            };
            let mut times = pipe.bench_bayer_with_dual(&input, [w, h], filters, mode, options, 14).unwrap();
            println!("{name}: GPU {:.3} ms", ms(times.split_off(3)));
        }
        return;
    }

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
                        _ => unreachable!(),
                    }
                }
                black_box(&out);
            });
            if i >= 3 {
                cpu_times.push(cpu);
            }
        }
        let gpu_times = if is_preview {
            pipe.bench_bayer_preview(&input, [w, h], [768, 576], filters, ro.scale, mode, 14)
        } else {
            pipe.bench_bayer(&input, [w, h], filters, mode, 14)
        }
        .unwrap()
        .split_off(3);
        let fastest = gpu_times.iter().min().unwrap().as_secs_f64() * 1000.0;
        let slowest = gpu_times.iter().max().unwrap().as_secs_f64() * 1000.0;
        println!(
            "{name}: Rust {:.3} ms, GPU {:.3} ms (range {fastest:.3}–{slowest:.3} ms)",
            ms(cpu_times),
            ms(gpu_times),
        );
    }
}
