//! P4-01: standalone timing of the Rust sharpen kernel at full resolution.
//!
//!     cargo run --release --example bench -- 6032 4032
//!
//! `process` is called with the committed defaults (radius 2.5 sigma, amount
//! 0.5, threshold 0.5) and `roi_scale = iscale = 1.0`, i.e. a full-resolution
//! export, single-threaded. One warm-up, then five timed runs.

use lx_op_sharpen::{commit, process, Params};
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
    let mut out = vec![0.0f32; w * h * 4];
    let d = commit(&Params::default());
    process(&d, &input, w, h, 1.0, 1.0, &mut out); // warm-up
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        process(&d, &input, w, h, 1.0, 1.0, &mut out);
        runs.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let (p50, min) = p50_and_min(runs);
    let mp = (w * h) as f64 / 1e6;
    println!(
        "sharpen {w}x{h} ({mp:.1} MP, radius 2.0 amount 0.5 threshold 0.5, roi_scale 1) \
         p50 {p50:.2} ms min {min:.2} ms  p50 {:.1} MP/s  min {:.1} MP/s",
        mp / (p50 / 1e3),
        mp / (min / 1e3)
    );
}

fn main() {
    let mut a = std::env::args().skip(1).filter_map(|s| s.parse::<usize>().ok());
    let (w, h) = (a.next().unwrap_or(6032), a.next().unwrap_or(4032));
    time_size(w, h);
}
