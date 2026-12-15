//! Device time for the raw-side twins at the Fit 1600 and full-resolution
//! taps of the four corpus cameras.
//!
//! The tap is `pre:exposure` (exposure disabled), the same size the other
//! benches use. rawprepare, temperature and highlights run on a synthetic
//! one-float mosaic of that size: the demosaiced frame has one pixel per
//! CFA site. Colorin runs on RGBA of the same dimensions, which is where it
//! sits in the pipe. Headless. Originals are not opened.

use lx_dtbridge::{Engine, ImageId, RenderSize};
use lx_pipe::gpu::{GpuPipe, RawBench};
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Duration;

const CORPUS: &[(&str, &str)] = &[
    ("d750", r"C:\Dev\LUMINEXIS\bench\work\corpus\d750.nef"),
    ("z6_2", r"C:\Dev\LUMINEXIS\bench\work\corpus\z62.nef"),
    ("leica_m10", r"C:\Dev\LUMINEXIS\bench\work\corpus\leica.dng"),
    ("canon_r6", r"C:\Dev\LUMINEXIS\bench\work\corpus\canon.cr3"),
];

const KERNELS: &[RawBench] = &[
    RawBench::RawPrepare,
    RawBench::Temperature,
    RawBench::HighlightsClip,
    RawBench::HighlightsOpposed,
    RawBench::ColorIn,
];

fn main() {
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
    let scratch = std::env::temp_dir().join("lx-pipe-p435-bench");
    let config = scratch.join("config");
    let cache = scratch.join("cache");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&cache).unwrap();
    let engine = Engine::start(&runtime, &config, &cache).unwrap();
    let mut pipe = GpuPipe::new().unwrap();
    pipe.set_memory_budget(8_000_000_000);
    println!("adapter {}", pipe.adapter_line());

    let mut frames: Vec<(String, ImageId)> = Vec::new();
    for (name, path) in CORPUS {
        let id = engine.load(path).unwrap();
        engine.set_enabled(id, "exposure", false).unwrap();
        frames.push(((*name).to_string(), id));
    }
    for (label, size) in [("fit1600", RenderSize::Fit(1600, 1600)), ("full", RenderSize::Full)] {
        for (name, id) in &frames {
            let image = engine.render_until(*id, "pre:exposure", size).unwrap();
            let (w, h) = (image.w, image.h);
            drop(image);
            println!("{name} {label} {w}x{h}");
            let _ = io::stdout().flush();
            for kernel in KERNELS {
                match pipe.bench_raw(*kernel, w, h, 6) {
                    Ok(mut samples) => {
                        if samples.len() > 1 {
                            samples.remove(0);
                        }
                        samples.sort();
                        let min = samples[0];
                        let p50 = samples[samples.len() / 2];
                        println!(
                            "  {:<20} p50 {:8.3} ms  min {:8.3} ms  n={}",
                            kernel.label(),
                            ms(p50),
                            ms(min),
                            samples.len()
                        );
                    }
                    Err(err) => println!("  {:<20} ERROR {err}", kernel.label()),
                }
                let _ = io::stdout().flush();
            }
        }
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
