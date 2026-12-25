//! Benchmark the full decoded X-T5 mosaic. Run in a fresh process per LX_THREADS value.
use lx_op_demosaic_xtrans::{demosaic, DemosaicMode, DualOptions};
use std::{fs, hint::black_box, path::PathBuf, time::Instant};

fn main() {
    use DemosaicMode::*;
    let methods = [
        ("1", Markesteijn1Pass),
        ("3", Markesteijn3Pass),
        ("vng", Vng),
        ("fdc-hybrid", FdcHybrid),
        ("fdc-pure", FdcPure),
        ("monochrome", Monochrome),
        ("photosite", PhotositeColor),
        ("box3", MaskPreviewBox3),
        ("dual", Markesteijn3PassDual(DualOptions::DEFAULT)),
        (
            "dual-mask",
            Markesteijn3PassDual(DualOptions {
                show_mask: true,
                white_balance: Some([2.2, 1.0, 1.6]),
                ..DualOptions::DEFAULT
            }),
        ),
    ];
    let mode = std::env::args().nth(1).expect("pass a method name or all");
    assert!(mode == "all" || methods.iter().any(|(name, _)| *name == mode));
    let dir = std::env::var_os("LX_XTRANS_FIXTURE_ROOT").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"))
        .join("bench");
    let metadata = fs::read_to_string(dir.join("xt5.txt")).expect("run cref/full_frame.py first");
    let mut fields = metadata.split_whitespace();
    let width: usize = fields.next().unwrap().parse().unwrap();
    let height: usize = fields.next().unwrap().parse().unwrap();
    let phase = fields.next().unwrap().as_bytes();
    let cfa = std::array::from_fn(|y| std::array::from_fn(|x| phase[6 * y + x] - b'0'));
    let bytes = fs::read(dir.join("xt5.f32")).unwrap();
    assert_eq!(bytes.len(), width * height * 4);
    let input: Vec<_> = bytes
        .chunks_exact(4)
        .map(|f| f32::from_le_bytes(f.try_into().unwrap()))
        .collect();
    drop(bytes);
    let threads = lx_par::threads();
    let mut out = vec![0.0; width * height * 4];
    for (name, method) in methods {
        if mode != "all" && name != mode {
            continue;
        }
        let mut times = [0.0; 5];
        for time in &mut times {
            out.fill(0.0);
            let start = Instant::now();
            demosaic(&mut out, &input, width, height, &cfa, method);
            *time = start.elapsed().as_secs_f64() * 1000.0;
            black_box(&out);
        }
        times.sort_by(f64::total_cmp);
        println!("{name} rust {threads} {:.3} ms {times:?}", times[2]);
    }
}
