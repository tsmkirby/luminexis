//! Where do the reconstructed lanes actually differ?
//!
//! `reconstructed_lanes_match_the_capture` reports a count; this says which writer produced the
//! lanes that count is made of, so the next statement to transcribe is chosen by measurement.
//! Each differing lane is classified by
//!
//! - the CFA colour of its site (`R`/`G`/`B`), because that decides which step wrote it:
//!   green at a red or blue site is step 3, red and blue at a red or blue site is step 4.2,
//!   red and blue at a green site is step 4.3;
//! - whether the site is inside an RCD tile's written interior or in PPG's surviving ring;
//! - how far from the written edge it is, which separates a per-statement rounding difference
//!   from an estimate that reads a lane the step had not filled.
//!
//! `cargo run --release --example where -- <fixture>...`

use lx_op_demosaic_rcd::rcd::{self, BORDER, MARGIN, TILEVALID, TILESIZE};
use lx_op_demosaic_rcd::fc;

fn f32s(path: &str) -> Vec<f32> {
    let b = std::fs::read(path).unwrap();
    b.chunks(4).filter(|c| c.len() == 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn ulp(a: f32, b: f32) -> i64 {
    (a.to_bits() as i64 - b.to_bits() as i64).abs()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 6 {
        eprintln!("usage: where in.f32 w h filters scaler want.f32 ox oy margin win_w win_h");
        std::process::exit(2);
    }
    let input = f32s(&a[1]);
    let w: usize = a[2].parse().unwrap();
    let h: usize = a[3].parse().unwrap();
    let filters = u32::from_str_radix(a[4].trim_start_matches("0x"), 16).unwrap();
    let scaler: f32 = a[5].parse().unwrap();
    let want = f32s(&a[6]);
    let ox: i64 = a[7].parse().unwrap();
    let oy: i64 = a[8].parse().unwrap();

    let mut got = vec![0f32; w * h * 4];
    rcd::rcd_demosaic_at(&mut got, &input, w, h, filters, scaler, ox, oy);

    let (nv, nh) = rcd::tile_grid(w, h);
    // A capture stores its window with `margin` pixels of real neighbourhood around it, so the
    // window's first pixel is at (margin, margin) and the stored lane `k` maps there.
    let margin: usize = a.get(9).map(|s| s.parse().unwrap()).unwrap_or(16);
    let win_w: usize = a.get(10).map(|s| s.parse().unwrap()).unwrap_or(640);
    let win_h: usize = a.get(11).map(|s| s.parse().unwrap()).unwrap_or(480);

    // Differing reconstructed lanes, by writer and by distance from the written edge.
    let mut by_colour = [[0usize; 4]; 4]; // [site colour][lane]
    let mut inner = 0usize;
    let mut ring = 0usize;
    let mut edge_hist = std::collections::BTreeMap::<usize, usize>::new();
    let mut maxulp_inner = 0i64;
    let mut total = 0usize;
    let mut differ = 0usize;

    for py in 0..win_h {
        for px in 0..win_w {
            let row = py + margin;
            let col = px + margin;
            if row >= h || col >= w {
                continue;
            }
            let site = fc(filters, row as i64, col as i64);
            let tv = (row / TILEVALID).min(nv - 1);
            let th = (col / TILEVALID).min(nh - 1);
            let rs = tv * TILEVALID;
            let cs = th * TILEVALID;
            let re_ = (rs + TILESIZE).min(h);
            let ce = (cs + TILESIZE).min(w);
            let fv = rs + if tv == 0 { MARGIN } else { BORDER };
            let lv = re_ - if tv + 1 == nv { MARGIN } else { BORDER };
            let fh = cs + if th == 0 { MARGIN } else { BORDER };
            let lh = ce - if th + 1 == nh { MARGIN } else { BORDER };
            let is_inner = fv <= row && row < lv && fh <= col && col < lh;
            let dist = (row.saturating_sub(fv)).min(lv.saturating_sub(row + 1))
                .min(col.saturating_sub(fh)).min(lh.saturating_sub(col + 1));

            for lane in 0..4usize {
                if lane == site {
                    continue;
                }
                total += 1;
                let g = (row * w + col) * 4 + lane;
                let k = (py * win_w + px) * 4 + lane;
                if k >= want.len() {
                    continue;
                }
                if got[g].to_bits() == want[k].to_bits() {
                    continue;
                }
                differ += 1;
                by_colour[site][lane] += 1;
                if is_inner {
                    inner += 1;
                    maxulp_inner = maxulp_inner.max(ulp(got[g], want[k]));
                    *edge_hist.entry(dist.min(12)).or_insert(0) += 1;
                } else {
                    ring += 1;
                }
            }
        }
    }
    println!(
        "{:44} {}/{} differ  inner {} (max {} ulp)  ring {}",
        &a[1].rsplit('\\').next().unwrap_or("").replace(".in.f32", "")
            .chars().take(44).collect::<String>(),
        differ,
        total,
        inner,
        maxulp_inner,
        ring
    );
    let names = ["R", "G", "B"];
    for site in 0..3usize {
        let cells: Vec<String> = (0..4)
            .filter(|&l| l != site && by_colour[site][l] > 0)
            .map(|l| format!("{}@{}={}", names[l], names[site], by_colour[site][l]))
            .collect();
        if !cells.is_empty() {
            println!("    site {}: {}", names[site], cells.join("  "));
        }
    }
    if !edge_hist.is_empty() {
        let h: Vec<String> = edge_hist.iter().map(|(d, n)| format!("{d}:{n}")).collect();
        println!("    distance to written edge: {}", h.join(" "));
    }
}
