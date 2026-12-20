// SPDX-License-Identifier: GPL-3.0-or-later

use lx_lensfun::Database;
use lx_op_lens::embedded::{extract_embedded, ExifPass};
use lx_op_lens::{
    kernel_threads, Interpolator, LensCorrection, LensParams, Method, Pipe, Roi, VignetteDisplay,
    PARAM_BYTES,
};
use std::{
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    time::Instant,
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    assert!(
        args.len() == 5 || args.len() == 6,
        "usage: full_frame DATABASE PARAMS PPM RAW RUNS [FLAGS]"
    );
    let mut db = Database::default();
    assert!(db.load_directory(&args[0]));
    let params = fs::read(&args[1]).unwrap();
    let mut params = LensParams::from_bytes(&params[..PARAM_BYTES]).unwrap();
    if let Some(flags) = args.get(5) {
        params.modify_flags = flags.parse().unwrap();
    }
    let mut file = BufReader::new(File::open(&args[2]).unwrap());
    let mut line = String::new();
    file.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "P6");
    line.clear();
    file.read_line(&mut line).unwrap();
    let dimensions: Vec<i32> = line
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    let [w, h]: [i32; 2] = dimensions.try_into().unwrap();
    line.clear();
    file.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "65535");
    let roi = Roi::new(0, 0, w, h, 1.0);
    let mut input = Vec::with_capacity(4 * roi.samples());
    let mut scratch = vec![0; w as usize * 6];
    for _ in 0..h {
        file.read_exact(&mut scratch).unwrap();
        for rgb in scratch.as_chunks::<6>().0 {
            for channel in rgb.as_chunks::<2>().0 {
                input.push(f32::from(u16::from_be_bytes(*channel)) / 65535.0);
            }
            input.push(1.0);
        }
    }
    let record = if params.selected_method() == Method::EmbeddedMetadata {
        Some(
            extract_embedded(&args[3], ExifPass::Additional)
                .unwrap()
                .expect("metadata correction record"),
        )
    } else {
        None
    };
    let mut output = vec![0.0; input.len()];
    let mut committed = LensCorrection::default();
    let mut defaults = LensParams::default();
    let pipe = Pipe {
        dimensions: [w, h],
        interpolation: Interpolator::Bicubic,
        monochrome: false,
        mask_display: 1,
    };
    committed.commit(
        &db,
        &params,
        &mut defaults,
        record.as_ref(),
        pipe.dimensions,
        false,
    );
    if args.len() == 6 {
        let start = Instant::now();
        for _ in 0..100 {
            std::hint::black_box(committed.modify_roi_in(pipe, roi));
        }
        println!(
            "ROI planning: {:.3} ms",
            start.elapsed().as_secs_f64() * 10.0
        );
    }
    println!(
        "Rust corrections: {}",
        committed
            .available_corrections(pipe.dimensions, false)
            .bits()
    );
    let runs: usize = args[4].parse().unwrap();
    for run in 0..runs {
        let start = Instant::now();
        committed
            .process(
                pipe,
                VignetteDisplay::default(),
                4,
                &input,
                roi,
                &mut output,
                roi,
            )
            .unwrap();
        println!(
            "Rust {w}x{h} {} threads sample {}: {:.3} ms",
            kernel_threads(),
            run + 1,
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
    let sum: u64 = output.iter().map(|x| u64::from(x.to_bits())).sum();
    println!("output sum {sum}");
}
