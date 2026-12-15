//! Pool scaling for the RCD tile loop alone, at a pool width given on the command line.
//!
//! `examples/bench` sets `LX_THREADS` itself, so it can only report the two committed
//! configurations. This one takes the width from its own environment and times the tile loop
//! without the PPG pre-pass, so the pool's efficiency can be read on its own. It is a
//! measurement of the code as it stands, not a gate.
//!
//! `LX_THREADS=N cargo run --release --example poolbench`

use lx_op_demosaic_rcd::ppg::demosaic_ppg;
use lx_op_demosaic_rcd::rcd::rcd_demosaic;
use std::time::Instant;

const W: usize = 5976;
const H: usize = 3984;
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

fn p50(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let px = mosaic();
    let mut out = vec![0f32; W * H * 4];
    let width = std::env::var("LX_THREADS").unwrap_or_else(|_| "0".into());

    demosaic_ppg(&mut out, &px, W, H, RGGB, 0.0, 10);
    let mut ppg = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        demosaic_ppg(&mut out, &px, W, H, RGGB, 0.0, 10);
        ppg.push(t.elapsed().as_secs_f64() * 1e3);
    }

    rcd_demosaic(&mut out, &px, W, H, RGGB, SCALER);
    let mut all = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        rcd_demosaic(&mut out, &px, W, H, RGGB, SCALER);
        all.push(t.elapsed().as_secs_f64() * 1e3);
    }

    let (p, a) = (p50(ppg), p50(all));
    println!(
        "LX_THREADS={width:<3} PPG(ring) {p:6.1} ms   RCD total {a:6.1} ms   tiles {:6.1} ms",
        a - p
    );
}
