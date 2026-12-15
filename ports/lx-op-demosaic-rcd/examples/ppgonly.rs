// `ppgonly <in.f32> <w> <h> <filters> <scaler> <out.f32> <margin>`: `demosaic_ppg` alone.
//
// `rcd.c:126` calls `demosaic_ppg(out, in, w, h, filters, 0.0f, RCD_BORDER)` before its tiles, so
// PPG runs with `margin = 10` on the RCD path and with PPGC's own `100000` when the history asks
// for PPG. `cref/probe/ppgab.py` compares the two builds at the second margin; this example can run
// either, so the first can be checked too - and `cref/shipped.exe <..> 0` cannot, because it
// hard-codes the harness's margin.
//
// `margin` defaults to 10, which is `RCD_BORDER`.

use lx_op_demosaic_rcd::ppg::demosaic_ppg;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 8 {
        eprintln!("usage: ppgonly in.f32 w h filters scaler out.f32 [margin]");
        std::process::exit(2);
    }
    let bytes = std::fs::read(&a[1]).unwrap();
    let input: Vec<f32> = bytes
        .chunks(4)
        .filter(|c| c.len() == 4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let w: usize = a[2].parse().unwrap();
    let h: usize = a[3].parse().unwrap();
    let filters = u32::from_str_radix(a[4].trim_start_matches("0x"), 16).unwrap();
    let margin: i32 = a.get(7).map(|s| s.parse().unwrap()).unwrap_or(10);
    assert!(input.len() >= w * h, "short input");
    let mut out = vec![0f32; w * h * 4];
    demosaic_ppg(&mut out, &input, w, h, filters, 0.0, margin);
    let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&a[6], bytes).unwrap();
}
