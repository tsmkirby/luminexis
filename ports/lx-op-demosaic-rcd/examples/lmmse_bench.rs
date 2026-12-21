//! Same signed 2048 × 1536 mosaic and sampling as cref/bayer_preview.py --bench.
//! Pass `--amaze` to time the three AMaZE outputs instead of the LMMSE modes.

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

    let cases: Vec<_> = if std::env::args().any(|arg| arg == "--amaze") {
        [
            ("AMaZE", method::AMAZE, 0.0, false),
            ("AMaZE dual", method::AMAZE_DUAL, 0.2, false),
            ("AMaZE mask", method::AMAZE_DUAL, 0.0, true),
        ]
        .into_iter()
        .map(|(name, selected, dual_thrs, mask)| {
            (
                name.to_owned(),
                Data {
                    demosaicing_method: selected,
                    dual_thrs,
                    ..Data::default()
                },
                Ctx {
                    show_dual_mask: mask,
                    white_balance: (selected == method::AMAZE_DUAL).then_some([2.2, 1.0, 1.6]),
                    ..ctx
                },
            )
        })
        .collect()
    } else {
        (0..5)
            .map(|mode| {
                (
                    format!("LMMSE {mode}"),
                    Data {
                        demosaicing_method: method::LMMSE,
                        lmmse_refine: mode,
                        ..Data::default()
                    },
                    ctx,
                )
            })
            .collect()
    };
    for (name, data, ctx) in cases {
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
            "{name}: {:.3} ms, FNV {digest:016x}",
            times[5].as_secs_f64() * 1000.0
        );
    }
}
