//! P4-01: standalone timing of the Rust colorbalancergb port at full
//! resolution, with the same params the darktable per-module rows use
//! (`saturation_global` 0.25, everything else at its default).
//!
//!     cargo run --release --example bench -- 5976 3984
//!
//! `process` is the port's whole CPU `process`: it re-runs `commit_params`
//! (including the gamut LUT) and then the per-pixel loop, single-threaded —
//! exactly the shape the port ships today. One warm-up, then five timed runs.

use lx_op_colorbalancergb::{commit_params, process, Params, WorkProfile};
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

fn main() {
    let mut a = std::env::args().skip(1).filter_map(|s| s.parse::<usize>().ok());
    let (w, h) = (a.next().unwrap_or(5976), a.next().unwrap_or(3984));
    let input = synth(w, h);
    let params = Params { saturation_global: 0.25, ..Params::default() };
    let profile = WorkProfile::linear_rec2020();

    let _ = process(&input, w, h, &params, &profile); // warm-up
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        let out = process(&input, w, h, &params, &profile);
        runs.push(t.elapsed().as_secs_f64() * 1e3);
        std::hint::black_box(&out);
    }
    let (p50, min) = p50_and_min(runs);
    // Share of the above that is `commit_params` (the gamut LUT build).
    let mut commits = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        let c = commit_params(&params, &profile);
        commits.push(t.elapsed().as_secs_f64() * 1e3);
        std::hint::black_box(&c);
    }
    let (commit_p50, commit_min) = p50_and_min(commits);
    let mp = (w * h) as f64 / 1e6;
    println!(
        "colorbalancergb {w}x{h} ({mp:.1} MP, saturation_global 0.25, re-commits each call) \
         p50 {p50:.1} ms min {min:.1} ms  p50 {:.1} MP/s  min {:.1} MP/s  \
         [of which commit_params p50 {commit_p50:.1} ms min {commit_min:.1} ms]",
        mp / (p50 / 1e3),
        mp / (min / 1e3)
    );
}
