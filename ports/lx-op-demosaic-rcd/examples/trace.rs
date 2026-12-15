//! `trace <in.f32> <w> <h> <filters> <scaler> <outdir> [tv] [th]`: dump one tile's stage planes.
//!
//! The counterpart of `cref/trace_ship.exe`, so `cref/stages.py` can diff the port against the
//! shipped build one step at a time and name the statement a residual starts at.

use lx_op_demosaic_rcd::rcd;

fn f32s(path: &str) -> Vec<f32> {
    let b = std::fs::read(path).unwrap();
    b.chunks(4).filter(|c| c.len() == 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn write(path: &str, v: &[f32]) {
    let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    std::fs::write(path, b).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 7 {
        eprintln!("usage: trace in.f32 w h filters scaler outdir [tv] [th]");
        std::process::exit(2);
    }
    let input = f32s(&a[1]);
    let w: usize = a[2].parse().unwrap();
    let h: usize = a[3].parse().unwrap();
    let filters = u32::from_str_radix(a[4].trim_start_matches("0x"), 16).unwrap();
    let scaler: f32 = a[5].parse().unwrap();
    let dir = &a[6];
    let tv: usize = a.get(7).map(|s| s.parse().unwrap()).unwrap_or(0);
    let th: usize = a.get(8).map(|s| s.parse().unwrap()).unwrap_or(0);

    let t = rcd::trace_one_tile(&input, w, h, filters, scaler, tv, th);
    // The same names `cref/tracepatch.py` inserts into the shipped copy.
    write(&format!("{dir}/cfa.f32"), &t.cfa);
    write(&format!("{dir}/vh.f32"), &t.vh);
    write(&format!("{dir}/lpf.f32"), &t.lpf);
    write(&format!("{dir}/g.f32"), &t.g);
    write(&format!("{dir}/pcd.f32"), &t.pcd);
    write(&format!("{dir}/qcd.f32"), &t.qcd);
    write(&format!("{dir}/pq.f32"), &t.pq);
    write(&format!("{dir}/r0a.f32"), &t.r0a);
    write(&format!("{dir}/r2a.f32"), &t.r2a);
    write(&format!("{dir}/r0.f32"), &t.r0);
    write(&format!("{dir}/r1.f32"), &t.r1);
    write(&format!("{dir}/r2.f32"), &t.r2);
}
