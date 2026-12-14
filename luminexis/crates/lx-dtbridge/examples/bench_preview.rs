//! P2-05: exposure-only slider cost through the persistent preview pipe vs the
//! per-call export path. 20 exposure changes per size, p50/p95 (nearest rank).
//! Prints pipe-cache counters and, for one change, darktable's pipe trace
//! (stderr; redirect it to a file).
//!
//! cargo run -p lx-dtbridge --release --example bench_preview -- <raw>

use lx_dtbridge::{Engine, RenderSize};
use std::path::PathBuf;
use std::time::Instant;

fn pct(v: &[f64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[(p * (s.len() - 1) as f64).round() as usize]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw = std::env::args().nth(1).expect("raw path");
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/bench-preview");
    let engine = Engine::start(&runtime, base.join("config"), base.join("cache"))?;
    let id = engine.load(&raw)?;
    for px in [800u32, 1600] {
        let size = RenderSize::Fit(px, px);
        engine.preview_open(id, px, px)?;
        engine.set_param(id, "exposure", "exposure", 0.0)?;
        let t = Instant::now();
        let first = engine.preview_render(id, size)?;
        let first_s = t.elapsed().as_secs_f64();
        let mut prev = Vec::new();
        let mut set = Vec::new();
        let mut exp = Vec::new();
        for i in 0..20 {
            let ev = -1.0 + 0.1 * (i + 1) as f64;
            let t = Instant::now();
            engine.set_param(id, "exposure", "exposure", ev)?;
            set.push(t.elapsed().as_secs_f64());
            if i == 10 {
                engine.preview_trace(true)?;
                eprintln!("=== TRACE {px}px exposure change (ev {ev:.2}) ===");
            }
            let t = Instant::now();
            let _ = engine.preview_render(id, size)?;
            prev.push(t.elapsed().as_secs_f64());
            if i == 10 {
                engine.preview_trace(false)?;
                eprintln!("=== END TRACE ===");
            }
        }
        for i in 0..20 {
            let ev = -1.0 + 0.1 * (i + 1) as f64;
            engine.set_param(id, "exposure", "exposure", ev)?;
            let t = Instant::now();
            let _ = engine.render(id, size)?;
            exp.push(t.elapsed().as_secs_f64());
        }
        let st = engine.preview_stats(id)?;
        println!(
            "{px}px {}x{}: first preview {:.1} ms | preview_render p50 {:.1} p95 {:.1} ms | set_param p50 {:.1} ms | render() p50 {:.1} p95 {:.1} ms | cache hits {} / tests {} over {} runs",
            first.w, first.h, first_s * 1e3,
            pct(&prev, 0.5) * 1e3, pct(&prev, 0.95) * 1e3, pct(&set, 0.5) * 1e3,
            pct(&exp, 0.5) * 1e3, pct(&exp, 0.95) * 1e3, st.hits, st.tests, st.runs
        );
    }
    engine.preview_close(id)?;
    Ok(())
}
