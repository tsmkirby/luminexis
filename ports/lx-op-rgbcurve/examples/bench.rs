//! Multi-thread timing of rgbcurve at Fit 1600 (1600×1066) and M10 full
//! resolution (5976×3984). Default curve and the linear Rec.2020 work profile.
//! One warm-up, then five runs.

use lx_op_rgbcurve::{kernel_threads, process, Params, WorkProfile};
use std::time::Instant;

const RUNS: usize = 5;

fn synth(w: usize, h: usize) -> Vec<f32> {
    let mut v = vec![0.0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let base = 0.02 + 4.0 * fx * fy;
            v[i] = base;
            v[i + 1] = base * (0.6 + 0.4 * fx);
            v[i + 2] = base * (0.3 + 0.7 * fy);
            v[i + 3] = 1.0;
        }
    }
    v
}

fn p50_and_min(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[0])
}

fn time_size(w: usize, h: usize) {
    let input = synth(w, h);
    let params = Params::default();
    let profile = WorkProfile::default();
    let _ = process(&input, w, h, &params, &profile);
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        let out = process(&input, w, h, &params, &profile);
        runs.push(t.elapsed().as_secs_f64() * 1e3);
        std::hint::black_box(&out);
    }
    let (p50, min) = p50_and_min(runs);
    println!(
        "rgbcurve {w}x{h} threads={} defaults p50 {p50:.2} ms min {min:.2} ms",
        kernel_threads()
    );
}

fn main() {
    let mut a = std::env::args().skip(1).filter_map(|s| s.parse::<usize>().ok());
    if let (Some(w), Some(h)) = (a.next(), a.next()) {
        time_size(w, h);
    } else {
        time_size(1600, 1066);
        time_size(5976, 3984);
    }
}
