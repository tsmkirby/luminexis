//! P4-01 table A / C: LUMINEXIS bridge timings.
//!
//!   bridge-bench init  <raw>          engine start + load, then exit
//!   bridge-bench render <raw>         Engine::render at Full and Fit 1600
//!   bridge-bench preview <raw>        preview_render (cached) after an exposure change
//!
//! One warm-up render per size, then five timed renders (nearest-rank p50 = the
//! middle sample). Prints one line per measurement; the raw samples follow.

use lx_dtbridge::{Engine, RenderSize};
use std::path::PathBuf;
use std::time::Instant;

const RUNS: usize = 5;

fn p50_min(v: &[f64]) -> (f64, f64) {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (s[s.len() / 2], s[0])
}

fn engine() -> Result<Engine, Box<dyn std::error::Error>> {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../work/target-bridge/app");
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../luminexis/runtime/darktable");
    Ok(Engine::start(&runtime, base.join("config"), base.join("cache"))?)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("render");
    if mode == "history" {
        if args.len() < 2 {
            return Err("history requires one or more input paths".into());
        }
        let engine = engine()?;
        let inputs = if args.len() == 2 && args[1].starts_with('@') {
            std::fs::read_to_string(&args[1][1..])?
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        } else {
            args[1..].to_vec()
        };
        for raw in &inputs {
            match engine.load(raw) {
                Ok(id) => {
                    println!("FILE\t{raw}\tOK");
                    for line in engine.history(id)?.lines() {
                        println!("HISTORY\t{line}");
                    }
                }
                Err(error) => println!("FILE\t{raw}\tERROR\t{error}"),
            }
        }
        return Ok(());
    }
    let raw = args.get(1).cloned().unwrap_or_else(|| {
        r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF".into()
    });

    let t = Instant::now();
    let engine = engine()?;
    let init_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let id = engine.load(&raw)?;
    let load_s = t.elapsed().as_secs_f64();

    match mode {
        "init" => {
            println!("engine_start p50 {:.0} ms min {:.0} ms", init_s * 1e3, init_s * 1e3);
            println!("load+first_decode p50 {:.0} ms", load_s * 1e3);
        }
        "render" => {
            println!("engine_start_ms {:.0} load_ms {:.0}", init_s * 1e3, load_s * 1e3);
            for (label, size) in [("full", RenderSize::Full), ("fit1600", RenderSize::Fit(1600, 1600))] {
                let first = engine.render(id, size)?;
                let mut v = Vec::with_capacity(RUNS);
                for _ in 0..RUNS {
                    let t = Instant::now();
                    let img = engine.render(id, size)?;
                    v.push(t.elapsed().as_secs_f64() * 1e3);
                    if img.w != first.w || img.h != first.h {
                        return Err("render size changed between runs".into());
                    }
                }
                let (p50, min) = p50_min(&v);
                println!(
                    "render {label} {}x{}: p50 {p50:.1} ms min {min:.1} ms | {}",
                    first.w,
                    first.h,
                    v.iter().map(|x| format!("{x:.1}")).collect::<Vec<_>>().join(" ")
                );
            }
        }
        "preview" => {
            let px = 1600u32;
            let size = RenderSize::Fit(px, px);
            engine.preview_open(id, px, px)?;
            engine.set_param(id, "exposure", "exposure", 0.0)?;
            let t = Instant::now();
            let first = engine.preview_render(id, size)?;
            let first_s = t.elapsed().as_secs_f64();
            engine.set_param(id, "exposure", "exposure", 0.05)?; // warm-up change
            let _ = engine.preview_render(id, size)?;
            let mut v = Vec::with_capacity(RUNS);
            for i in 0..RUNS {
                let ev = 0.1 * (i + 1) as f64;
                engine.set_param(id, "exposure", "exposure", ev)?;
                let t = Instant::now();
                let _ = engine.preview_render(id, size)?;
                v.push(t.elapsed().as_secs_f64() * 1e3);
            }
            let st = engine.preview_stats(id)?;
            let (p50, min) = p50_min(&v);
            println!(
                "preview_render {}x{} after an exposure change: first {:.0} ms, p50 {p50:.1} ms min {min:.1} ms | hits {} tests {} runs {} | {}",
                first.w,
                first.h,
                first_s * 1e3,
                st.hits,
                st.tests,
                st.runs,
                v.iter().map(|x| format!("{x:.1}")).collect::<Vec<_>>().join(" ")
            );
            engine.preview_close(id)?;
        }
        other => return Err(format!("unknown mode {other}").into()),
    }
    Ok(())
}
