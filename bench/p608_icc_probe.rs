//! Dump the export profiles at a fixed creation time and time the Rust serializer.
#[path = "../luminexis/crates/lx-app/src/export/icc.rs"]
mod icc;

use lx_op_colorout::ProfileType;
use std::{hint::black_box, path::Path, time::Instant};

fn main() {
    let directory = std::env::args_os().nth(1).expect("output directory");
    let directory = Path::new(&directory);
    let created = "2026-12-20T23:55:20Z".parse().unwrap();
    for (name, kind) in [
        ("srgb", ProfileType::Srgb),
        ("adobe", ProfileType::AdobeRgb),
        ("rec2020", ProfileType::LinRec2020),
        ("p3", ProfileType::DisplayP3),
        ("prophoto", ProfileType::ProphotoRgb),
    ] {
        let profile = icc::builtin(kind, created).unwrap();
        std::fs::write(directory.join(format!("{name}.icc")), profile).unwrap();
        let mut times = [0; 101];
        for time in &mut times {
            let start = Instant::now();
            black_box(icc::builtin(black_box(kind), black_box(created)).unwrap());
            *time = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        println!("{name}: Rust median {:.1} us", times[50] as f64 / 1000.0);
    }
}
