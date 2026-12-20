use lx_op_shadhi::{commit, process, Params, BILATERAL, GAUSSIAN};
use std::{fs, path::PathBuf, time::Instant};

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/cref/full");
    let dims = fs::read_to_string(dir.join("dims.txt")).expect("run cref/capture_full.py");
    let mut dims = dims.split_whitespace().map(|n| n.parse::<usize>().unwrap());
    let (w, h) = (dims.next().unwrap(), dims.next().unwrap());
    let bytes = fs::read(dir.join("leica.lab.f32")).unwrap();
    let input: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
        .collect();
    drop(bytes);
    assert_eq!(input.len(), w * h * 4);
    let mut out = vec![0.0; input.len()];
    for mode in [GAUSSIAN, BILATERAL] {
        let d = commit(&Params {
            shadhi_algo: mode,
            ..Params::default()
        });
        process(&d, &input, w, h, 1.0, 1.0, &mut out);
        let mut times = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            process(&d, &input, w, h, 1.0, 1.0, &mut out);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            std::hint::black_box(&out);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{w}x{h} mode={mode} threads={} p50={:.2} ms min={:.2} ms runs={times:?}",
            lx_par::threads(),
            times[2],
            times[0]
        );
    }
}
