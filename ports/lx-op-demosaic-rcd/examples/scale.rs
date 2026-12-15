//! How does the tile loop scale with the pool, as a function of frame size?
//!
//! `LX_THREADS=1` and `LX_THREADS=N` on the same frame: a frame that fits in last-level cache
//! isolates the kernel's compute scaling from the memory system, so a low ratio on the small
//! frames and a high one on the large frame points at bandwidth, and the other way round points
//! at the pool or the band split.
//!
//! `cargo run --release --example scale`

use lx_op_demosaic_rcd::rcd::rcd_demosaic;
use std::time::Instant;

const SCALER: f32 = 2.078125;
const RGGB: u32 = 0x94949494;

fn mosaic(w: usize, h: usize) -> Vec<f32> {
    let mut px = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let site = (RGGB >> ((((y as i64) << 1 & 14) + (x as i64 & 1)) << 1) & 3) as f32;
            px[y * w + x] = 0.04 + (site + 1.0) / 128.0 + x as f32 / 2048.0 + y as f32 / 4096.0;
        }
    }
    px
}

fn p50(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn timed(w: usize, h: usize, threads: &str) -> f64 {
    std::env::set_var("LX_THREADS", threads);
    let px = mosaic(w, h);
    let mut out = vec![0f32; w * h * 4];
    rcd_demosaic(&mut out, &px, w, h, RGGB, SCALER);
    let mut t = Vec::new();
    for _ in 0..5 {
        let s = Instant::now();
        rcd_demosaic(&mut out, &px, w, h, RGGB, SCALER);
        t.push(s.elapsed().as_secs_f64() * 1e3);
    }
    p50(t)
}

fn main() {
    let widths = std::env::var("LX_THREADS").unwrap_or_else(|_| "0".into());
    let pool: usize = widths.parse().unwrap_or(0);
    let probe = if pool == 0 { 24 } else { pool };
    println!("{:>10} {:>9} {:>10} {:>10} {:>7}", "frame", "Mpx", "1 thread", "pool", "ratio");
    for (w, h) in [(1008, 700), (2016, 1008), (4020, 2016), (5976, 3984)] {
        let one = timed(w, h, "1");
        let many = timed(w, h, &probe.to_string());
        println!(
            "{:>10} {:>9.2} {:>9.1}ms {:>9.1}ms {:>6.2}x",
            format!("{w}x{h}"),
            (w * h) as f64 / 1e6,
            one,
            many,
            one / many
        );
    }
}
