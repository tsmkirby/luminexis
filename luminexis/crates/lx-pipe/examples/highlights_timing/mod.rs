//! Darktable-free end-to-end timing on a tiled captured mosaic.
#[path = "../../../../../ports/lx-op-highlights/tests/common/mod.rs"]
mod common;
use lx_op_highlights::{mode, process, opposed::OpposedCache, Data, Params, Roi};
use lx_pipe::gpu::GpuPipe;
use std::time::Instant;

pub fn run() {
    let case = common::cases().into_iter().find(|c| c.image() == "leica_m10").unwrap();
    // The corpus window already contains normalized RAW floats, unlike the
    // synthetic probes. Preserve it and its two-dimensional CFA phase.
    let samples = common::f32s(&case.path.with_extension("in.f32"));
    assert_eq!(samples.len(), 672*512);
    let ctx = case.ctx();
    let modes = [("clip",mode::CLIP,3.0),("opposed",mode::OPPOSED,15.0),("LCh",mode::LCH,3.0),("inpaint colour",mode::INPAINT,40.0),("guided Laplacian",mode::LAPLACIAN,1085.0),("segmentation",mode::SEGMENTS,426.0)];
    let noise = std::env::var("LX_HIGHLIGHTS_TIMING_NOISE").ok().map(|v| v.parse::<f32>().unwrap()).unwrap_or(0.0);
    let data = |m| Data { params: Params { mode:m, clip:0.5, iterations:30, scales:6,
        noise_level:if m==mode::LAPLACIAN {noise} else {0.0},
        recovery:if m==mode::SEGMENTS {1} else {0},
        strength:if m==mode::SEGMENTS {0.5} else {0.0}, ..Params::default() } };
    let small_only = std::env::var_os("LX_HIGHLIGHTS_TIMING_SMALL").is_some();
    let selected = std::env::var("LX_HIGHLIGHTS_TIMING_MODE").ok();
    let tile = |roi: &Roi| (0..roi.samples()).map(|i| {
        let x = i%roi.width as usize;
        let y = i/roi.width as usize;
        samples[(y%512)*672+x%672]
    }).collect::<Vec<f32>>();
    let mut pipe = GpuPipe::new().unwrap();
    println!("adapter {}",pipe.adapter_line());
    let roi = Roi::new(0,0,136,118);
    let small = tile(&roi);
    for (name,m,_) in modes {
        let mut cpu = vec![0.0;small.len()];
        process(&data(m),&ctx,&mut OpposedCache::cold(),&roi,&small,&roi,&mut cpu).unwrap();
        let gpu = pipe.eval_highlights(&small,&data(m),&ctx,&roi,&roi).unwrap();
        assert_eq!(gpu.len(),cpu.len());
        for (&a,&b) in gpu.iter().zip(&cpu) {
            assert!(a.is_finite() && b.is_finite() && (a-b).abs() <= 1e-6,"small {name}: {a} vs {b}");
        }
    }
    let medium = std::env::var_os("LX_HIGHLIGHTS_TIMING_MEDIUM").is_some();
    let roi = if small_only {roi} else if medium {Roi::new(0,0,1344,1024)} else {Roi::new(0,0,5976,3984)};
    let full = tile(&roi);
    println!("timing {}x{} tiled M10 mosaic; end-to-end including transfers",roi.width,roi.height);
    for (name,m,target) in modes {
        if selected.as_ref().is_some_and(|s| s != &m.to_string()) { continue; }
        let d = data(m);
        pipe.reset_highlights_submission_peak();
        std::hint::black_box(pipe.eval_highlights(&full,&d,&ctx,&roi,&roi).unwrap());
        assert!(pipe.highlights_submission_peak().as_millis() < 100, "{name}: warmup exceeded submission limit");
        pipe.reset_highlights_submission_peak();
        let mut times = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let result = pipe.eval_highlights(&full,&d,&ctx,&roi,&roi).unwrap();
            times.push(start.elapsed().as_secs_f64()*1000.0);
            std::hint::black_box(result);
            assert!(pipe.highlights_submission_peak().as_millis() < 100, "{name}: exceeded submission limit");
        }
        pipe.set_highlights_profiling(true);
        std::hint::black_box(pipe.eval_highlights(&full,&d,&ctx,&roi,&roi).unwrap());
        if let Some(gpu) = pipe.highlights_gpu_time() {
            println!("  GPU compute timestamps sum {:.3} ms", gpu.as_secs_f64()*1000.0);
        }
        let (upload, download) = pipe.highlights_transfer_times();
        println!("  image upload {:.3} ms readback {:.3} ms", upload.as_secs_f64()*1000.0, download.as_secs_f64()*1000.0);
        pipe.set_highlights_profiling(false);
        times.sort_by(f64::total_cmp);
        println!("highlights {name:17} p50={:.3} ms min={:.3} ms darktable full-frame best p50={target:.3} ms",times[2],times[0]);
        println!("  peak compute submission + wait {:.3} ms",pipe.highlights_submission_peak().as_secs_f64()*1000.0);
        if !small_only && !medium {
            println!("  comparison to darktable module-only p50: {:.3}x",target/times[2]);
        }
    }
}
