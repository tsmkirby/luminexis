//! `dump <in.f32> <w> <h> <filters> <scaler> <out.f32> [method]`: run one demosaic method
//! over a raw mosaic and write the four-lane result.
//!
//! The dispatch mirrors `cref/harness.c` so the two can be compared byte for byte; `method`
//! is the committed method (`demosaicing_method & ~DT_DEMOSAIC_DUAL`) and defaults to RCD.

use lx_op_demosaic_rcd::rcd::rcd_demosaic;
use lx_op_demosaic_rcd::{basics, method, ppg};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 7 {
        eprintln!("usage: dump in w h filters scaler out [method]");
        std::process::exit(2);
    }
    let bytes = std::fs::read(&a[1]).unwrap();
    let input: Vec<f32> =
        bytes.chunks(4).filter(|c| c.len() == 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let w: usize = a[2].parse().unwrap();
    let h: usize = a[3].parse().unwrap();
    let filters = u32::from_str_radix(a[4].trim_start_matches("0x"), 16).unwrap();
    let scaler: f32 = a[5].parse().unwrap();
    let meth: i32 = a.get(7).map(|s| s.parse().unwrap()).unwrap_or(method::RCD);
    assert!(input.len() >= w * h, "short input");
    let mut out = vec![0f32; w * h * 4];
    match meth {
        method::PASSTHROUGH_MONOCHROME => basics::passthrough_monochrome(&mut out, &input, w, h),
        method::PASSTHROUGH_COLOR => basics::passthrough_color(&mut out, &input, w, h, filters, &[[0; 6]; 6]),
        method::PPG => ppg::demosaic_ppg(&mut out, &input, w, h, filters, 0.0, 100000),
        _ => rcd_demosaic(&mut out, &input, w, h, filters, scaler),
    }
    let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&a[6], bytes).unwrap();
}
