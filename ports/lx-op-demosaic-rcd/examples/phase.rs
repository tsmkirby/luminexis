//! Check the frame-phase path directly: `rcd_demosaic_at` with a window origin must reproduce
//! the capture where `rcd_demosaic` (origin 0,0) does not.
//!
//! `cargo run --release --example phase -- <in.f32> <w> <h> <filters> <scaler> <out.f32> <ox> <oy>`

use lx_op_demosaic_rcd::rcd::rcd_demosaic_at;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 8 {
        eprintln!("usage: phase in w h filters scaler out ox oy");
        std::process::exit(2);
    }
    let bytes = std::fs::read(&a[1]).unwrap();
    let input: Vec<f32> =
        bytes.chunks(4).filter(|c| c.len() == 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let w: usize = a[2].parse().unwrap();
    let h: usize = a[3].parse().unwrap();
    let filters = u32::from_str_radix(a[4].trim_start_matches("0x"), 16).unwrap();
    let scaler: f32 = a[5].parse().unwrap();
    let ox: i64 = a.get(7).map(|s| s.parse().unwrap()).unwrap_or(0);
    let oy: i64 = a.get(8).map(|s| s.parse().unwrap()).unwrap_or(0);
    let mut out = vec![0f32; w * h * 4];
    rcd_demosaic_at(&mut out, &input, w, h, filters, scaler, ox, oy);
    let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&a[6], bytes).unwrap();
}
