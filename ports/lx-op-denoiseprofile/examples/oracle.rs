// SPDX-License-Identifier: GPL-3.0-or-later
use lx_op_denoiseprofile::{Camera, Geometry, Params, Pixel, commit, process};
use rayon::ThreadPoolBuilder;
use std::{env, fs, time::Instant};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    assert_eq!(
        args.len(),
        7,
        "params input output width height workers repeats"
    );
    let parse = |index: usize| args[index].parse::<usize>().unwrap();
    let (width, height, workers, repeats) = (parse(3), parse(4), parse(5), parse(6));
    let bytes = fs::read(&args[0]).unwrap();
    if args[1] == "legacy" {
        let (version, size) = (width, height);
        let params = Params::from_history(version as u32, &bytes[..size], None).unwrap();
        let upgraded = params.to_history();
        let size = if version == 11 { 416 } else { 412 };
        fs::write(&args[2], &upgraded[..size]).unwrap();
        return;
    }
    let params = Params::from_history(12, &bytes, None).unwrap();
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
        start.elapsed().as_secs_f64() * 1000.0 / repeats as f64
    );
    let bytes: Vec<_> = output
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect();
    fs::write(&args[2], bytes).unwrap();
}
