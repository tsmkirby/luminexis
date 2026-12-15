//! Timing at full resolution, pooled and single-threaded, for the report in
//! `docs/tasks/P4-41-result.md`.
//!
//! `docs/bench/BASELINE.md` table B has **no** colorout row (it covers exposure, sharpen,
//! colorbalancergb, colorequal, sigmoid, colorin, demosaic, highlights and channelmixerrgb), so every
//! figure here stands on its own and there is no darktable "best" to divide by. The shape is the
//! M10 frame the baseline uses, 5976x3984.

use lx_op_colorout::{commit, commit_lab, process, ProfileType};

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn time<F: FnMut()>(mut f: F) -> f64 {
    let mut runs = Vec::new();
    for _ in 0..3 {
        let t = std::time::Instant::now();
        f();
        runs.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    median(runs)
}

#[test]
fn full_resolution_timings() {
    let (w, h) = (5976usize, 3984usize);
    let n = w * h;
    // Lab values spanning the shaper's range and both of its branches.
    let input: Vec<f32> = (0..n * 4)
        .map(|i| match i % 4 {
            0 => 100.0 * ((i / 4) % 1000) as f32 / 1000.0,
            1 => 120.0 * (((i / 4) % 211) as f32 / 211.0) - 60.0,
            2 => 120.0 * (((i / 4) % 223) as f32 / 223.0) - 60.0,
            _ => ((i / 4) % 251) as f32 / 251.0,
        })
        .collect();
    eprintln!("colorout: {w}x{h} LabA, pooled and single-threaded, median of 3");

    for (label, piece) in [
        ("sRGB matrix + curves", commit(ProfileType::Srgb, lx_op_colorout::Intent::Perceptual).unwrap()),
        ("linear Rec.2020 matrix", commit(ProfileType::LinRec2020, lx_op_colorout::Intent::Perceptual).unwrap()),
        ("Lab identity copy", commit_lab()),
    ] {
        let mut out = vec![0.0f32; n * 4];
        std::env::set_var("LX_THREADS", "1");
        let one = time(|| {
            process(&piece, &input, &mut out, 4, n).unwrap();
        });
        std::env::set_var("LX_THREADS", "0");
        let many = time(|| {
            process(&piece, &input, &mut out, 4, n).unwrap();
        });
        eprintln!("  {label:<26}: 1 thread {one:8.1} ms, pool {many:8.1} ms, ratio {:5.2}", one / many);
    }
    std::env::set_var("LX_THREADS", "1");
}
