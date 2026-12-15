//! Timing for `docs/tasks/P4-30-result.md`, against the `demosaic` row of
//! `docs/bench/BASELINE.md` (M10 5976x3984; darktable OpenCL 51/51 ms, CPU 43/42 ms).
//!
//! `cargo run --release --example bench`
//!
//! The input is a synthetic mosaic of that size, because the corpus originals are not opened
//! by automated work; the pixel count, the tiling and the arithmetic are the same as on the
//! real frame. One warmup then five timed runs, reporting p50 and min.

use lx_op_demosaic_rcd::rcd::rcd_demosaic;
use std::time::Instant;

const W: usize = 5976;
const H: usize = 3984;
/// The M10's committed descriptor: `processed_maximum` 2.078125 / 1 / 1.2070313.
const SCALER: f32 = 2.078125;
const RGGB: u32 = 0x94949494;

fn mosaic() -> Vec<f32> {
    let mut px = vec![0.0f32; W * H];
    for y in 0..H {
        for x in 0..W {
            let site = (RGGB >> ((((y as i64) << 1 & 14) + (x as i64 & 1)) << 1) & 3) as f32;
            let mut v = 0.04 + (site + 1.0) / 128.0 + x as f32 / 2048.0 + y as f32 / 4096.0;
            if 2 * x as i64 - y as i64 > 4000 {
                v += 0.3;
            }
            px[y * W + x] = v;
        }
    }
    px
}

fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[0])
}

fn main() {
    let px = mosaic();
    let mut out = vec![0f32; W * H * 4];
    let px_count = (W * H) as f64;

    for threads in ["1", "0"] {
        std::env::set_var("LX_THREADS", threads);
        // One warmup, then five timed runs.
        rcd_demosaic(&mut out, &px, W, H, RGGB, SCALER);
        let mut times = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            rcd_demosaic(&mut out, &px, W, H, RGGB, SCALER);
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let (p50, min) = stats(times);
        println!(
            "LX_THREADS={threads}  RCD {W}x{H} ({:.2} Mpx): p50 {p50:.1} ms, min {min:.1} ms  \
             ({:.1} Mpx/s at p50)",
            px_count / 1e6,
            px_count / 1e3 / p50
        );
    }
    std::env::remove_var("LX_THREADS");
    println!("darktable 5.6.2 on this image (docs/bench/BASELINE.md): OpenCL 51/51 ms, CPU 43/42 ms, best 43 ms");
}
