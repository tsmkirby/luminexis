//! Where the full-frame time goes: PPG's border pass versus RCD's tiles, and how the pool is
//! used.
//!
//! `cargo run --release --example split`

use lx_op_demosaic_rcd::ppg::demosaic_ppg;
use lx_op_demosaic_rcd::rcd::rcd_demosaic;
use std::time::Instant;

const W: usize = 5976;
const H: usize = 3984;
const SCALER: f32 = 2.078125;
const RGGB: u32 = 0x94949494;

fn main() {
    let mut px = vec![0.0f32; W * H];
    for y in 0..H {
        for x in 0..W {
            let site = (RGGB >> ((((y as i64) << 1 & 14) + (x as i64 & 1)) << 1) & 3) as f32;
            px[y * W + x] = 0.04 + (site + 1.0) / 128.0 + x as f32 / 2048.0 + y as f32 / 4096.0;
        }
    }
    let mut out = vec![0f32; W * H * 4];

    for threads in ["1", "0"] {
        std::env::set_var("LX_THREADS", threads);

        // PPG alone, at RCD's margin.
        demosaic_ppg(&mut out, &px, W, H, RGGB, 0.0, 10);
        let mut t = Vec::new();
        for _ in 0..3 {
            let s = Instant::now();
            demosaic_ppg(&mut out, &px, W, H, RGGB, 0.0, 10);
            t.push(s.elapsed().as_secs_f64() * 1e3);
        }
        t.sort_by(|a, b| a.partial_cmp(b).unwrap());

        // RCD including its PPG pre-pass.
        rcd_demosaic(&mut out, &px, W, H, RGGB, SCALER);
        let mut r = Vec::new();
        for _ in 0..3 {
            let s = Instant::now();
            rcd_demosaic(&mut out, &px, W, H, RGGB, SCALER);
            r.push(s.elapsed().as_secs_f64() * 1e3);
        }
        r.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let ppg = t[1];
        let all = r[1];
        println!(
            "LX_THREADS={threads}  PPG(ring) {ppg:6.1} ms   RCD total {all:6.1} ms   \
             RCD tiles {tiles:6.1} ms ({share:.0} % of total)",
            tiles = all - ppg,
            share = 100.0 * (all - ppg) / all
        );
    }
    std::env::remove_var("LX_THREADS");
    println!();
    println!("The band count is 1 + (H - 21) / 92 = {} for this height.", 1 + (H - 21) / 92);
}
