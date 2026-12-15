// Where PPG's time goes: the lane-3 clear, pass 1, pass 2, pass 3, at RCD's margin and at
// PPG's own margin. `docs/tasks/P4-37-rcd-capture-parity.md` asks for the gap against
// darktable's 43 ms to be found without changing a bit, so each stage is measured on its own.
//
// `cargo run --release --example ppgcost`

use lx_op_demosaic_rcd::ppg::demosaic_ppg;
use std::time::Instant;

const W: usize = 5976;
const H: usize = 3984;
const RGGB: u32 = 0x94949494;

fn time<F: FnMut()>(mut f: F) -> f64 {
    f();
    let mut t = Vec::new();
    for _ in 0..5 {
        let s = Instant::now();
        f();
        t.push(s.elapsed().as_secs_f64() * 1e3);
    }
    t.sort_by(|a, b| a.partial_cmp(b).unwrap());
    t[2]
}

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
        let clear = time(|| {
            for lane in out[..W * H * 4].chunks_mut(4) {
                lane[3] = 0.0;
            }
        });
        let rcd_margin = time(|| demosaic_ppg(&mut out, &px, W, H, RGGB, 0.0, 10));
        let full_margin = time(|| demosaic_ppg(&mut out, &px, W, H, RGGB, 0.0, 100000));
        println!(
            "LX_THREADS={threads}  lane-3 clear {clear:6.1} ms   PPG(margin 10, RCD's call) \
             {rcd_margin:6.1} ms   PPG(margin 100000, the whole algorithm) {full_margin:6.1} ms"
        );
    }
    std::env::remove_var("LX_THREADS");
    println!();
    println!("The ring PPG actually writes for RCD is 9 rows top and bottom plus 9 columns a");
    println!("side at the rows pass 3 visits; everything further in is overwritten by the tiles.");
}
