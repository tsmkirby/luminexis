//! Thread invariance for `lx-op-crop`.
//!
//! `LX_THREADS=1` runs every band on the caller; the default runs them on the pool. The invariant is
//! structural:
//!
//! - the copy bands **output rows**, and each output row is a function of the input buffer and one row
//!   index only, so a band boundary cannot shift a lane;
//! - the two point maps band pairs, and each pair is a function of that pair's own two lanes.
//!
//! Both are exercised in one sequential test, because `lx-par` reads `LX_THREADS` on every call and two
//! tests flipping it at once would race rather than test anything.

use lx_op_crop::{
    copy_image_roi, distort_backtransform, distort_transform, CopyBranch, Data, Roi,
    POINTS_PARALLEL_THRESHOLD,
};

fn with_threads<T>(threads: Option<&str>, f: impl FnOnce() -> T) -> T {
    match threads {
        Some(t) => std::env::set_var("LX_THREADS", t),
        None => std::env::remove_var("LX_THREADS"),
    }
    f()
}

#[test]
fn every_kernel_is_identical_serial_and_banded() {
    const W: usize = 641;
    const H: usize = 479;
    let plane: Vec<f32> = (0..W * H * 4).map(|i| (i as f32) * 0.5).collect();
    let mask: Vec<f32> = (0..W * H).map(|i| i as f32).collect();

    // Three geometries, one per copy branch, so every code path is banded at full size.
    let geometries = [
        // Contiguous: equal extents, differing origins.
        (Roi::new(0, 0, 600, 400), Roi::new(37, 19, 600, 400)),
        // Rows: a contained crop with a non-negative offset.
        (Roi::new(0, 0, W as i32, H as i32), Roi::new(13, 7, 600, 400)),
        // Per pixel with zero-fill: the output reaches past the input.
        (Roi::new(0, 0, 500, 300), Roi::new(40, 30, 600, 400)),
    ];

    let run = |i: usize, threads: Option<&str>| -> (CopyBranch, Vec<u32>, Vec<u32>) {
        with_threads(threads, || {
            let (ri, ro) = geometries[i];
            let mut out = vec![0.0f32; (ro.width * ro.height * 4) as usize];
            let branch = copy_image_roi(4, &plane, &ri, &mut out, &ro).unwrap();
            let mut mout = vec![0.0f32; (ro.width * ro.height) as usize];
            let mbranch = copy_image_roi(1, &mask, &ri, &mut mout, &ro).unwrap();
            assert_eq!(branch, mbranch);
            (
                branch,
                out.iter().map(|v| v.to_bits()).collect(),
                mout.iter().map(|v| v.to_bits()).collect(),
            )
        })
    };

    // Warm the pool first, so the comparison is between two existing pools.
    let _ = run(0, None);

    let mut branches = Vec::new();
    let mut lanes = 0usize;
    for i in 0..geometries.len() {
        let (b1, banded, banded_mask) = run(i, None);
        let (b2, serial, serial_mask) = run(i, Some("1"));
        assert_eq!(b1, b2, "geometry {i}: the branch changed with the pool width");
        assert_eq!(banded, serial, "geometry {i}: the RGBA copy changed with the pool width");
        assert_eq!(banded_mask, serial_mask, "geometry {i}: the mask copy changed");
        let (_, again, _) = run(i, None);
        assert_eq!(again, banded, "geometry {i}: the banded run is not reproducible");
        lanes += banded.len() + banded_mask.len();
        branches.push(b1);
    }
    assert_eq!(branches, vec![CopyBranch::Contiguous, CopyBranch::Rows, CopyBranch::PerPixel]);

    // The point maps, on a count that crosses the source's 100-point threshold.
    let piece = Data { aspect: 0.0, cx: 0.13, cy: 0.27, cw: 0.81, ch: 0.92, ratio_n: 0, ratio_d: 0 };
    let buf_in = Roi::with_scale(0, 0, W as i32, H as i32, 1.0);
    let count = POINTS_PARALLEL_THRESHOLD + 37;
    let pts: Vec<f32> = (0..count)
        .flat_map(|i| [(i % W) as f32 + 0.25, (i % H) as f32 + 0.5])
        .collect();
    let maps = |threads: Option<&str>| -> (Vec<u32>, Vec<u32>) {
        with_threads(threads, || {
            let mut fwd = pts.clone();
            distort_transform(&piece, &buf_in, lx_op_crop::Pipe::from_bits(1), &mut fwd);
            let mut back = pts.clone();
            distort_backtransform(&piece, &buf_in, lx_op_crop::Pipe::from_bits(1), &mut back);
            (
                fwd.iter().map(|v| v.to_bits()).collect(),
                back.iter().map(|v| v.to_bits()).collect(),
            )
        })
    };
    let (bf, bb) = maps(None);
    let (sf, sb) = maps(Some("1"));
    assert_eq!(bf, sf, "the forward map changed with the pool width");
    assert_eq!(bb, sb, "the backward map changed with the pool width");

    // A single pair takes the sequential path and still agrees.
    let one = |threads: Option<&str>| -> Vec<u32> {
        with_threads(threads, || {
            let mut p = vec![1.25f32, 0.5];
            distort_transform(&piece, &buf_in, lx_op_crop::Pipe::from_bits(1), &mut p);
            p.iter().map(|v| v.to_bits()).collect()
        })
    };
    assert_eq!(one(None), one(Some("1")), "below the threshold");

    std::env::remove_var("LX_THREADS");
    println!("thread invariance: {lanes} lanes across three copy branches identical serial vs banded");
}
