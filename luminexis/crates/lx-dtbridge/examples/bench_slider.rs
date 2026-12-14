//! Init time, the first Fit(1600, 1600) render, and p50/p95 of 50 exposure
//! re-renders. Percentiles are nearest rank: index round(p * (n - 1)), over
//! all 50 samples, including the cold one.
//!
//! Run from the workspace: cargo run -p lx-dtbridge --release --example bench_slider

use lx_dtbridge::{Engine, RenderSize};
use std::path::PathBuf;
use std::time::Instant;

const LEICA: &str = r"C:\Users\tsmki\AppData\Local\Temp\claude\ff880137324c2f54\b3604184-b6e5-4642-8a0b-9a7b4f1e0e71\scratchpad\raw_dl\leica_m10.dng";

fn main() {
    if let Err(err) = run() {
        eprintln!("bench_slider: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/bench-slider");
    let t = Instant::now();
    let engine = Engine::start(&runtime, base.join("config"), base.join("cache"))?;
    let init_s = t.elapsed().as_secs_f64();

    let id = engine.load(LEICA)?;
    let mut render_s = Vec::with_capacity(50);
    let mut set_s = Vec::with_capacity(50);
    let mut width = 0u32;
    let mut height = 0u32;
    for i in 0..50 {
        let ev = -2.0 + i as f64 * (4.0 / 49.0);
        let t_set = Instant::now();
        engine.set_param(id, "exposure", "exposure", ev)?;
        set_s.push(t_set.elapsed().as_secs_f64());
        let t_render = Instant::now();
        let img = engine.render(id, RenderSize::Fit(1600, 1600))?;
        render_s.push(t_render.elapsed().as_secs_f64());
        width = img.w;
        height = img.h;
        if i == 0 || i % 10 == 9 {
            println!(
                "sample {i} ev {ev:.3} set {:.4}s render {:.4}s {}x{}",
                set_s[i], render_s[i], width, height
            );
        }
    }

    let report = format!(
        "init_s={init_s:.6}\nfirst_render_s={:.6}\nfirst_w={width}\nfirst_h={height}\nn=50\nrender_p50_s={:.6}\nrender_p95_s={:.6}\nrender_min_s={:.6}\nrender_max_s={:.6}\nset_p50_s={:.6}\nset_p95_s={:.6}\n",
        render_s[0],
        pct(&render_s, 0.50),
        pct(&render_s, 0.95),
        render_s.iter().copied().fold(f64::INFINITY, f64::min),
        render_s.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        pct(&set_s, 0.50),
        pct(&set_s, 0.95),
    );
    print!("{report}");
    let out = base.join("bench_slider.txt");
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out, &report)?;
    eprintln!("wrote {}", out.display());
    Ok(())
}

fn pct(xs: &[f64], p: f64) -> f64 {
    let mut v = xs.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let rank = (p * (v.len() as f64 - 1.0)).round() as usize;
    v[rank.min(v.len() - 1)]
}
