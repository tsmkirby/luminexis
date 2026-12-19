//! Prints the clipped-pixel count filmic's reconstruction gate sees for a fixture.
use lx_op_filmicrgb::{commit_params, pixels::mask_clipped_pixels};
#[path = "../tests/oracle.rs"]
#[allow(dead_code)]
mod oracle;
fn main() {
    let stem = std::env::args().nth(1).unwrap_or("leica_m10__enable_highlight_reconstruction-1_full".into());
    let meta = oracle::meta_paths().into_iter().find(|p| p.file_stem().unwrap().to_string_lossy() == stem).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta).unwrap()).unwrap();
    let d = commit_params(&oracle::params(&v["params"]));
    let input = oracle::read_f32(&meta.with_extension("in.f32"));
    let (w, h) = (v["w"].as_u64().unwrap() as usize, v["h"].as_u64().unwrap() as usize);
    let (_, clipped) = mask_clipped_pixels(&input, d.normalize, d.reconstruct_feather, w, h);
    println!("{stem}: clipped={clipped} (recon runs if > 9) threshold={} normalize={}", d.reconstruct_threshold, d.normalize);
}
