// SPDX-License-Identifier: GPL-3.0-or-later
use lx_op_denoiseprofile::{Camera, Geometry, Params, Pixel, commit, process};
use rayon::ThreadPoolBuilder;
use std::{env, fs, time::Instant};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if let [mode, expected, actual] = args.as_slice() {
        if mode == "compare" {
            compare_frames(expected, actual);
            return;
        }
    }
    assert!(
        (7..=8).contains(&args.len()),
        "params input output width height workers repeats [history version]"
    );
    let parse = |index: usize| args[index].parse::<usize>().unwrap();
    let (width, height, workers, repeats) = (parse(3), parse(4), parse(5), parse(6));
    let bytes = fs::read(&args[0]).unwrap();
    if args[1] == "legacy" {
        let (version, size) = (width, height);
        let params = Params::from_history(version as u32, &bytes[..size], None).unwrap();
        let upgraded = params.to_history();
        let size = if version >= 11 { 416 } else { 412 };
        fs::write(&args[2], &upgraded[..size]).unwrap();
        return;
    }
    let version = args.get(7).map_or(12, |arg| arg.parse().unwrap());
    let params = Params::from_history(version, &bytes, None).unwrap();
    let input: Vec<Pixel> = fs::read(&args[1])
        .unwrap()
        .chunks_exact(16)
        .map(|pixel| {
            std::array::from_fn(|c| {
                f32::from_le_bytes(pixel[c * 4..(c + 1) * 4].try_into().unwrap())
            })
        })
        .collect();
    let mut geometry = Geometry::full_frame(width, height);
    if let Ok(roi) = env::var("P494_ROI") {
        let values: Vec<_> = roi.split(',').collect();
        assert_eq!(
            values.len(),
            4,
            "full width,full height,ROI scale,input scale"
        );
        geometry.full_width = values[0].parse().unwrap();
        geometry.full_height = values[1].parse().unwrap();
        geometry.roi_scale = values[2].parse().unwrap();
        geometry.input_scale = values[3].parse().unwrap();
    }
    geometry.temperature = [2.0, 1.0, 1.5];
    geometry.processed_maximum = [1.5, 1.0, 2.25, 0.0];
    let committed = commit(&params, None, Camera::default());
    let mut output = vec![[0.0; 4]; input.len()];
    let pool = ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()
        .unwrap();
    pool.install(|| process(&committed, geometry, &input, &mut output));
    let start = Instant::now();
    for _ in 0..repeats {
        pool.install(|| process(&committed, geometry, &input, &mut output));
    }
    println!(
        "{:.6} ms",
        if repeats == 0 {
            0.0
        } else {
            start.elapsed().as_secs_f64() * 1000.0 / repeats as f64
        }
    );
    let bytes: Vec<_> = output
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect();
    fs::write(&args[2], bytes).unwrap();
}

fn compare_frames(expected: &str, actual: &str) {
    use std::io::{BufReader, Read};
    let expected = fs::File::open(expected).unwrap();
    let actual = fs::File::open(actual).unwrap();
    let bytes = expected.metadata().unwrap().len();
    assert_eq!(actual.metadata().unwrap().len(), bytes);
    assert_eq!(bytes % 16, 0);
    let (mut expected, mut actual) = (BufReader::new(expected), BufReader::new(actual));
    let (mut a, mut b) = (vec![0_u8; 1 << 20], vec![0_u8; 1 << 20]);
    let mut exact = 0_u64;
    let mut failed = 0_u64;
    let mut largest = 0.0_f64;
    let mut remaining = bytes;
    while remaining > 0 {
        let size = remaining.min(a.len() as u64) as usize;
        expected.read_exact(&mut a[..size]).unwrap();
        actual.read_exact(&mut b[..size]).unwrap();
        for (x, y) in a[..size].chunks_exact(4).zip(b[..size].chunks_exact(4)) {
            if x == y {
                exact += 1;
                continue;
            }
            let x = f32::from_le_bytes(x.try_into().unwrap());
            let y = f32::from_le_bytes(y.try_into().unwrap());
            if x.is_finite() && y.is_finite() {
                let error = (f64::from(x) - f64::from(y)).abs();
                largest = largest.max(error);
                failed += u64::from(error > 1e-5);
            } else {
                failed += 1;
            }
        }
        remaining -= size as u64;
    }
    println!(
        "exact={exact}/{} max_finite={largest:.9e} failed={failed}",
        bytes / 4
    );
    if failed != 0 {
        std::process::exit(1);
    }
}
