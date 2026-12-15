//! Multi-thread timing of the exposure kernel. Fit 1600 is 1600×1066
//! (M10 aspect, the same shape as darktable `--hq false`). Full resolution
//! is the M10 frame, 5976×3984.
//!
//!     cargo run --release --example bench
//!     cargo run --release --example bench -- 5976 3984
//!
//! One warm-up, then five timed runs. p50 of five is the middle sample.
//! `LX_THREADS=1` forces the sequential loop.

use lx_op_exposure::{black_scale, kernel_threads, process, Data};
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
    let px = w * h;
    let mut out = vec![0.0f32; px * 4];
    let d = Data::from_committed(-0.000244140625, 0.7, 50.0, -4.0, false);
    let (black, scale) = black_scale(&d);
    process(&d, &input, px, 4, &mut out);
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        process(&d, &input, px, 4, &mut out);
        runs.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let (p50, min) = p50_and_min(runs);
    println!(
        "exposure {w}x{h} threads={} black={black:e} scale={scale:.9} p50 {p50:.2} ms min {min:.2} ms",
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
