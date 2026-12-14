//! P4-01: standalone timing of the Rust exposure kernel on a full-resolution
//! RGBA float buffer. Single-threaded `process`, exactly as the port runs it.
//!
//!     cargo run --release --example bench -- 6032 4032
//!
//! Prints one warmup then five timed runs; p50 and min are the reported
//! statistics (a 5-sample nearest-rank p50 is the middle sample).

use lx_op_exposure::{black_scale, process, Data};
use std::time::Instant;

const RUNS: usize = 5;

/// Deterministic scene-like input: a lateral ramp with a little structure, in a
/// plausible linear scene range (a few stops either side of 0.18).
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
    // The P3-01/P3-10 default commit: EV +0.7, black -2^-12, both compensations
    // already folded into the committed values by the bridge.
    let d = Data::from_committed(-0.000244140625, 0.7, 50.0, -4.0, false);
    let (black, scale) = black_scale(&d);
    process(&d, &input, px, 4, &mut out); // warm-up
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        process(&d, &input, px, 4, &mut out);
        runs.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let (p50, min) = p50_and_min(runs);
    let mp = px as f64 / 1e6;
    println!(
        "exposure {w}x{h} ({mp:.1} MP, black={black:e} scale={scale:.9}) \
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
