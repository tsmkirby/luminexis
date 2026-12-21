//! Same signed 2048 × 1536 mosaic and sampling as cref/bayer_preview.py --bench.

use lx_op_demosaic_rcd::{method, process, Ctx, Data, ImgFacts, Roi};
use std::{hint::black_box, time::Instant};

fn main() {
    let (width, height) = (2048, 1536);
    let input: Vec<f32> = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| ((17 * x + 31 * y + 7 * x * y) % 173 - 42) as f32 / 128.0)
        })
        .collect();
    let roi = Roi::new(0, 0, width, height);
    let ctx = Ctx::full(0x94949494);
    let image = ImgFacts::default();
    let mut output = vec![0.0; input.len() * 4];

    for mode in 0..5 {
        let data = Data {
            demosaicing_method: method::LMMSE,
            lmmse_refine: mode,
            ..Data::default()
        };
        let mut times = Vec::with_capacity(11);
        for run in 0..14 {
            let start = Instant::now();
            process(&data, &ctx, &image, &roi, &input, &roi, &mut output).unwrap();
            black_box(&output);
            if run >= 3 {
                times.push(start.elapsed());
            }
        }
        times.sort_unstable();
        let digest = output.iter().fold(0xcbf29ce484222325u64, |hash, value| {
            (hash ^ u64::from(value.to_bits())).wrapping_mul(0x100000001b3)
        });
        println!(
            "LMMSE {mode}: {:.3} ms, FNV {digest:016x}",
            times[5].as_secs_f64() * 1000.0
        );
    }
}
