//! Full-resolution timing for `lx-op-flip`, printed for `docs/tasks/P4-40-result.md`.
//!
//! `docs/bench/BASELINE.md` has no per-module row for flip: table B covers exposure, sharpen,
//! colorbalancergb, colorequal, sigmoid, colorin, demosaic, highlights and channelmixerrgb. There is
//! therefore no darktable "best" figure for this module to compare against, and this test prints the
//! two thread modes so the number is reproducible rather than quoted.
//!
//! The geometry is the full-res Leica M10 frame table B uses (5976x3984, four lanes) through each of
//! the eight orientations, because a flip's cost is orientation dependent: the transposing cases jump
//! a whole row per pixel.

use lx_op_flip::{distort_backtransform, distort_transform, process, Rect};

const W: usize = 5976;
const H: usize = 3984;

fn time_with<T>(threads: &str, mut f: impl FnMut() -> T) -> (f64, T) {
    std::env::set_var("LX_THREADS", threads);
    let t0 = std::time::Instant::now();
    let out = f();
    (t0.elapsed().as_secs_f64() * 1000.0, out)
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
fn full_resolution_timing() {
    let rect = Rect::new(W as i32, H as i32);
    let input = vec![0.25f32; W * H * 4];
    let mut output = vec![0.0f32; W * H * 4];

    println!("flip, full resolution {W}x{H} RGBA (ms; median of 5 per mode)");
    println!("{:>4} {:>12} {:>12} {:>8}", "o", "1 thread", "pool", "ratio");
    let mut worst = (0.0f64, 0i32);
    let mut worst_pool = (0.0f64, 0i32);
    for o in 0..8i32 {
        let mut ones = Vec::with_capacity(5);
        let mut manys = Vec::with_capacity(5);
        for _ in 0..5 {
            let (t, _) = time_with("1", || process(o, rect, 4, &input, &mut output).unwrap());
            ones.push(t);
            let (t, _) = time_with("0", || process(o, rect, 4, &input, &mut output).unwrap());
            manys.push(t);
        }
        let one = median(ones);
        let many = median(manys);
        if one > worst.0 {
            worst = (one, o);
        }
        if many > worst_pool.0 {
            worst_pool = (many, o);
        }
        println!("{o:>4} {one:>12.1} {many:>12.1} {:>8.2}", one / many);
    }
    // Identity is the memcpy arm and is bandwidth-bound; the transposes are the dearest.
    println!(
        "worst: orientation {} at {:.1} ms single-threaded and orientation {} at {:.1} ms pooled",
        worst.1, worst.0, worst_pool.1, worst_pool.0
    );

    // The point maps, at the count a corner-drag overlay presents.
    let mut pts = vec![1.5f32; 4096 * 2];
    let mut fs = Vec::new();
    let mut bs = Vec::new();
    for _ in 0..5 {
        let (t, _) = time_with("1", || distort_transform(5, W as i32, H as i32, &mut pts));
        fs.push(t);
        let (t, _) = time_with("1", || distort_backtransform(5, W as i32, H as i32, &mut pts));
        bs.push(t);
    }
    println!(
        "point maps, 4096 pairs: forward {:.3} ms, backward {:.3} ms (single thread, median)",
        median(fs),
        median(bs)
    );

    std::env::remove_var("LX_THREADS");
}
