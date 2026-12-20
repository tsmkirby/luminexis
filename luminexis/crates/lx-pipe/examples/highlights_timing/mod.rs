//! Shared darktable-free highlights timing harness. Explicit opt-in only.
#[path = "../../../../../ports/lx-op-highlights/tests/common/mod.rs"]
mod common;

use lx_op_highlights::{mode, process, Data, Roi, opposed::OpposedCache};
use lx_pipe::gpu::GpuPipe;

pub fn run() {
    let mut pipe = GpuPipe::new().expect("headless GPU");
    let case = common::cases().into_iter().find(|c| c.image() == "leica_m10").unwrap();
    let ctx = case.ctx();
    let source: Vec<f32> = common::f32s(&case.path.with_extension("in.f32"))
        .into_iter().map(|v| v * 65535.0).collect();
    let data_for = |m| Data { params: lx_op_highlights::Params {
        mode: m, clip: 0.5, strength: if m == mode::SEGMENTS { 0.5 } else { 0.0 },
        recovery: if m == mode::SEGMENTS { 1 } else { 0 },
        iterations: 30, scales: 6, ..Default::default()
    }};
    let small_roi = Roi::new(0, 0, 672, 512);
    assert_eq!(source.len(), small_roi.samples());
    // All modes must pass the active small gate before timing any full frame.
    let mut supported = true;
    for m in 0..=5 {
        let data = data_for(m);
        let mut cpu = vec![0.0; source.len()];
        process(&data, &ctx, &mut OpposedCache::cold(), &small_roi, &source, &small_roi, &mut cpu).unwrap();
        let gpu = match pipe.eval_highlights(&source, &data, &ctx, &small_roi, &small_roi) {
            Ok(gpu) => gpu,
            Err(err) if err.to_string().contains("not ported") || err.to_string().contains("not yet ported") => {
                eprintln!("mode {m}: unavailable ({err})");
                supported = false;
                continue;
            }
            Err(err) => panic!("mode {m}: GPU error, stopping timing: {err}"),
        };
        assert_eq!(gpu.len(), cpu.len());
        for (&a, &b) in gpu.iter().zip(&cpu) {
            assert!(a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-6, "small mode {m}");
        }
        eprintln!("mode {m}: small timing-input parity passed");
    }
    assert!(supported, "all six modes must be implemented and pass the small gates before full timing");
    let roi = Roi::new(0, 0, 5976, 3984);
    let input: Vec<f32> = (0..roi.samples()).map(|i| {
        let x = i % 5976;
        let y = i / 5976;
        source[(y % 512) * 672 + x % 672]
    }).collect();
    for (m, target) in [(0, 3), (1, 3), (2, 40), (3, 1085), (4, 426), (5, 15)] {
        let data = data_for(m);
        let mut times = Vec::new();
        for n in 0..6 {
            let start = std::time::Instant::now();
            let output = pipe.eval_highlights(&input, &data, &ctx, &roi, &roi).unwrap();
            assert_eq!(output.len(), input.len());
            if n != 0 { times.push(start.elapsed().as_secs_f64() * 1000.0); }
        }
        times.sort_by(f64::total_cmp);
        eprintln!("mode {m}: end-to-end p50 {:.3} ms min {:.3} ms; darktable module target {target} ms", times[2], times[0]);
    }
}
