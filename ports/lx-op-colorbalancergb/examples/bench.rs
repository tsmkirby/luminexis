//! Multi-thread timing of colorbalancergb, plus a one-thread stage profile.
//! Fit 1600 is 1600×1066. Full resolution is the M10 frame, 5976×3984.
//! Params match the darktable per-module row: `saturation_global` 0.25,
//! everything else at its default (darktable UCS).
//!
//!     cargo run --release --example bench
//!
//! The stage profile is a separate serial pass (it does not use the pool).
//! The timed `process` calls are the shipped path, which commits the gamut
//! LUT once and then the pixels. `LX_THREADS=1` is forced for one extra
//! full-frame series after the parallel numbers.

use lx_op_colorbalancergb::{kernel_threads, process, profile_stages, Params, WorkProfile};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const RUNS: usize = 5;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

struct CountAlloc;
unsafe impl GlobalAlloc for CountAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static GLOBAL: CountAlloc = CountAlloc;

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

fn time_size(w: usize, h: usize, input: &[f32], params: &Params, profile: &WorkProfile) -> (f64, f64) {
    let _ = process(input, w, h, params, profile);
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        let out = process(input, w, h, params, profile);
        runs.push(t.elapsed().as_secs_f64() * 1e3);
        std::hint::black_box(&out);
    }
    let (p50, min) = p50_and_min(runs);
    println!(
        "colorbalancergb {w}x{h} threads={} saturation_global 0.25 p50 {p50:.2} ms min {min:.2} ms",
        kernel_threads()
    );
    (p50, min)
}

fn main() {
    let params = Params { saturation_global: 0.25, ..Params::default() };
    let profile = WorkProfile::linear_rec2020();
    let mut a = std::env::args().skip(1).filter_map(|s| s.parse::<usize>().ok());
    let sizes: Vec<(usize, usize)> = if let (Some(w), Some(h)) = (a.next(), a.next()) {
        vec![(w, h)]
    } else {
        vec![(1600, 1066), (5976, 3984)]
    };

    let full = synth(5976, 3984);
    let stages = profile_stages(&full, 5976, 3984, &params, &profile);
    let pixel = stages.yrg_grade_ms + stages.perceptual_ms + stages.project_ms;
    println!(
        "colorbalancergb stages serial 5976x3984 commit {commit:.2} ms  yrg+grade {yrg:.1} ms  \
         perceptual {per:.1} ms  project {proj:.2} ms  pixel-sum {pixel:.1} ms",
        commit = stages.commit_ms,
        yrg = stages.yrg_grade_ms,
        per = stages.perceptual_ms,
        proj = stages.project_ms,
    );

    for (w, h) in &sizes {
        let input = if *w == 5976 && *h == 3984 { full.clone() } else { synth(*w, *h) };
        time_size(*w, *h, &input, &params, &profile);
        if *w == 5976 && *h == 3984 {
            let _ = process(&input, *w, *h, &params, &profile);
            ALLOCS.store(0, Ordering::Relaxed);
            let out = process(&input, *w, *h, &params, &profile);
            std::hint::black_box(&out);
            println!(
                "colorbalancergb allocs during one full process: {} (heap allocations, not bytes)",
                ALLOCS.load(Ordering::Relaxed)
            );
        }
    }

    std::env::set_var("LX_THREADS", "1");
    let (w, h) = (5976usize, 3984usize);
    time_size(w, h, &full, &params, &profile);
}
