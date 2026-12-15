//! Timing at full resolution, pooled and single-threaded, for the report in
//! `docs/tasks/P4-41-result.md`.
//!
//! `docs/bench/BASELINE.md` table B covers exposure, sharpen, colorbalancergb, colorequal, sigmoid,
//! colorin, demosaic, highlights and channelmixerrgb. It has **no** darktable figure for finalscale
//! or colorout, so the ratios this test prints are `n/m` and the numbers stand on their own.
//!
//! The shape is the M10 frame the baseline uses (5976x3984) scaled to half, which is what an
//! export at the baseline's 1600-pixel target does through this module: the pipe runs at full size
//! and `finalscale` produces the smaller rectangle. Each kernel is timed twice, best of three.

use lx_op_finalscale::{distort_mask, process, Interpolator, Roi, Sampling};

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
    let (w, h) = (5976i32, 3984i32);
    let mut input = vec![0.0f32; w as usize * h as usize * 4];
    for (i, v) in input.iter_mut().enumerate() {
        // A deterministic pseudo-random field; the values only have to be finite and varied, since
        // this measures time rather than parity.
        let hashed = i.wrapping_mul(2654435761) >> 8;
        *v = (hashed % 10007) as f32 / 10007.0;
    }
    let roi_in = Roi::new(0, 0, w, h, 1.0);
    let roi_out = Roi::new(0, 0, 2988, 1992, 0.5);
    let n = roi_out.width as usize * roi_out.height as usize * 4;
    eprintln!(
        "finalscale: {w}x{h} RGBA -> {}x{} (0.5), pooled and single-threaded, best of 3",
        roi_out.width, roi_out.height
    );
    for itor in Interpolator::ALL {
        let mut out = vec![0.0f32; n];
        std::env::set_var("LX_THREADS", "1");
        let one = time(|| {
            process(itor, Sampling::Export, &mut out, &roi_out, &input, &roi_in).unwrap();
        });
        std::env::set_var("LX_THREADS", "0");
        let many = time(|| {
            process(itor, Sampling::Export, &mut out, &roi_out, &input, &roi_in).unwrap();
        });
        eprintln!(
            "  {:>9}: 1 thread {one:8.1} ms, pool {many:8.1} ms, ratio {:5.2}",
            itor.name(),
            one / many
        );
    }
    // The 1:1 copy branch, which is what a same-size export takes.
    {
        let roi_same = Roi::new(0, 0, w, h, 1.0);
        let mut out = vec![0.0f32; w as usize * h as usize * 4];
        std::env::set_var("LX_THREADS", "1");
        let one = time(|| {
            process(Interpolator::Lanczos3, Sampling::Export, &mut out, &roi_same, &input, &roi_in).unwrap();
        });
        std::env::set_var("LX_THREADS", "0");
        let many = time(|| {
            process(Interpolator::Lanczos3, Sampling::Export, &mut out, &roi_same, &input, &roi_in).unwrap();
        });
        eprintln!("       1:1 copy: 1 thread {one:8.1} ms, pool {many:8.1} ms, ratio {:5.2}", one / many);
    }
    // The mask loop at the same geometry.
    {
        let mask_in: Vec<f32> = (0..w as usize * h as usize).map(|i| (i % 251) as f32 / 251.0).collect();
        let mut out = vec![0.0f32; roi_out.width as usize * roi_out.height as usize];
        std::env::set_var("LX_THREADS", "1");
        let one = time(|| {
            distort_mask(Interpolator::Lanczos3, &mut out, &roi_out, &mask_in, &roi_in).unwrap();
        });
        std::env::set_var("LX_THREADS", "0");
        let many = time(|| {
            distort_mask(Interpolator::Lanczos3, &mut out, &roi_out, &mask_in, &roi_in).unwrap();
        });
        eprintln!("       mask: 1 thread {one:8.1} ms, pool {many:8.1} ms, ratio {:5.2}", one / many);
    }
    std::env::set_var("LX_THREADS", "1");
}
