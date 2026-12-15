//! Timing for `lx-op-toneequal`.
//!
//!     cargo run --release --example bench
//!     cargo run --release --example bench -- 5976 3984
//!
//! Fit 1600 is 1600x1066 (the M10 aspect, the same shape darktable gets from `--hq false`); full
//! resolution is the M10 frame, 5976x3984, so the figures are directly comparable with
//! `docs/bench/BASELINE.md`'s per-module table.
//!
//! One warm-up, then five timed runs; p50 of five is the middle sample.
//!
//! `LX_THREADS=1` forces the Rust kernels onto the caller. The compiled filter chain keeps
//! darktable's own OpenMP team, so `OMP_NUM_THREADS` is the knob for that half; the default is the
//! logical CPU count (see `native::load_gomp`).
//!
//! The case is the default EIGF parameters with a non-trivial curve (`midtones`/`highlights`/
//! `blacks` moved), which is the expensive path: the estimator, the mask quantiser, the EIGF
//! statistics, three diffusion iterations and the full-resolution blend. `details = NONE` is timed
//! as well, because it is the only branch that skips the filter chain entirely.

use lx_op_toneequal::{commit_params, modify_roi_in, process, Params, Roi};
use std::time::Instant;

const RUNS: usize = 5;

fn synth(w: usize, h: usize) -> Vec<f32> {
    let mut v = vec![0.0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            // A scene-linear ramp spanning roughly -8..0 EV with a hard vertical edge, so the
            // edge-aware filter has something to preserve and the LUT is exercised end to end.
            let base = 0.008 + 1.9 * fx * (0.35 + 0.65 * fy);
            let edge = if x < w / 3 { 0.25 } else { 1.0 };
            v[i] = base * edge;
            v[i + 1] = base * edge * (0.7 + 0.3 * fy);
            v[i + 2] = base * edge * (0.4 + 0.6 * fx);
            v[i + 3] = 1.0;
        }
    }
    v
}

fn p50_and_min(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[0])
}

fn time_case(label: &str, params: &Params, w: usize, h: usize) {
    let input = synth(w, h);
    let n = w * h;
    let mut out = vec![0.0f32; n * 4];

    // The pipe calls `modify_roi_in` after `commit_params`; that is where `radius` comes from.
    let mut d = commit_params(params);
    let roi = Roi::new(0, 0, w as i64, h as i64, 1.0);
    modify_roi_in(&mut d, (w as i64, h as i64), &roi);

    process(&d, &input, &mut out, &roi).expect("warm-up");
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        process(&d, &input, &mut out, &roi).expect("timed run");
        runs.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let (p50, min) = p50_and_min(runs);

    // A run that changed nothing would be a copy, not the module.
    let changed = out.iter().zip(&input).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    assert!(changed > 0, "{label} {w}x{h} did not change any lane");

    println!(
        "{label:9} {w}x{h} details={} method={} iters={} radius={} | p50 {p50:8.2} ms  min {min:8.2} ms",
        d.details, d.method, d.iterations, d.radius
    );
}

fn main() {
    let mut a = std::env::args().skip(1).filter_map(|s| s.parse::<usize>().ok());
    let (w, h) = match (a.next(), a.next()) {
        (Some(w), Some(h)) => (w, h),
        _ => (1600, 1066),
    };

    let eigf = Params {
        midtones: 0.8,
        highlights: -0.5,
        blacks: 0.4,
        shadows: 0.3,
        ..Params::default()
    };
    let none = Params { details: lx_op_toneequal::details::NONE, ..eigf };
    let guided = Params { details: lx_op_toneequal::details::GUIDED, ..eigf };

    println!(
        "lx-par threads={} omp={:?}",
        lx_par::threads(),
        std::env::var("OMP_NUM_THREADS").ok()
    );
    time_case("none", &none, w, h);
    time_case("guided", &guided, w, h);
    time_case("eigf", &eigf, w, h);

    if (w, h) == (1600, 1066) {
        time_case("none", &none, 5976, 3984);
        time_case("guided", &guided, 5976, 3984);
        time_case("eigf", &eigf, 5976, 3984);
    }
}
