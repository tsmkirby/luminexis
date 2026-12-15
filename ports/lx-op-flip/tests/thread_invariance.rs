//! Thread invariance for `lx-op-flip`.
//!
//! `LX_THREADS=1` runs every band on the caller; the default runs them on the pool. The invariant is
//! structural:
//!
//! - the permutation writes **output** rows, and each output row is a function of the input buffer and
//!   one row index only, so a band boundary cannot re-phase anything;
//! - the two point maps band pairs, and each pair is a function of that pair's own two lanes.
//!
//! Both are exercised in one sequential test, because `lx-par` reads `LX_THREADS` on every call and two
//! tests flipping it at once would race rather than test anything.

use lx_op_flip::{distort_backtransform, distort_transform, process, Rect, POINTS_PARALLEL_THRESHOLD};

fn with_threads<T>(threads: Option<&str>, f: impl FnOnce() -> T) -> T {
    match threads {
        Some(t) => std::env::set_var("LX_THREADS", t),
        None => std::env::remove_var("LX_THREADS"),
    }
    f()
}

/// A plane whose every lane carries a distinct bit pattern, so a misplaced lane cannot hide.
fn coded_plane(w: usize, h: usize, channels: usize) -> Vec<f32> {
    let mut px = vec![0.0f32; w * h * channels];
    for j in 0..h {
        for i in 0..w {
            let base = (j * w + i) * channels;
            for c in 0..channels {
                // A small exact value per lane: the index packed into the mantissa.
                px[base + c] = ((j * w + i) * channels + c) as f32;
            }
            // A signed zero and a NaN payload in the trailing lanes where they fit, so a byte-wise
            // copy is distinguishable from an arithmetic one.
            if channels == 4 {
                px[base + 2] = -0.0;
                px[base + 3] = f32::from_bits(0x7fc0_0000 | (i as u32 & 0x3f));
            }
        }
    }
    px
}

#[test]
fn every_kernel_is_identical_serial_and_banded() {
    const W: usize = 517;
    const H: usize = 233;
    let plane = coded_plane(W, H, 4);
    let mask = coded_plane(W, H, 1);

    let run = |o: i32, threads: Option<&str>| -> (Vec<f32>, Vec<f32>) {
        with_threads(threads, || {
            let rect = Rect::new(W as i32, H as i32);
            let out = rect.swapped(o);
            let (ow, oh) = (out.width as usize, out.height as usize);
            let mut planes = vec![0.0f32; ow * oh * 4];
            let mut masks = vec![0.0f32; ow * oh];
            process(o, rect, 4, &plane, &mut planes).unwrap();
            lx_op_flip::distort_mask(o, rect, &mask, &mut masks).unwrap();
            (planes, masks)
        })
    };

    // Warm the pool, so the comparison is between two existing pools.
    let _ = run(5, None);

    let mut orientations = 0;
    let mut lanes = 0usize;
    for o in 0..8i32 {
        let (banded, banded_mask) = run(o, None);
        let (serial, serial_mask) = run(o, Some("1"));
        assert_eq!(
            banded.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            serial.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "orientation {o}: the RGBA permutation changed with the pool width"
        );
        assert_eq!(
            banded_mask.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            serial_mask.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "orientation {o}: the mask permutation changed with the pool width"
        );
        // And the banded run reproduces itself, compared by bits so a NaN payload is meaningful.
        let (again, again_mask) = run(o, None);
        assert_eq!(
            again.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            banded.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "orientation {o}: the banded run is not reproducible"
        );
        assert_eq!(
            again_mask.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            banded_mask.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        lanes += banded.len() + banded_mask.len();
        orientations += 1;
    }
    assert_eq!(orientations, 8);
    assert_eq!(lanes, 8 * (W * H * 4 + W * H));

    // The point maps, on a count that crosses the source's 500-point threshold.
    let count = POINTS_PARALLEL_THRESHOLD + 37;
    let mut pts = Vec::with_capacity(count * 2);
    for i in 0..count {
        pts.push((i % W) as f32 + 0.25);
        pts.push((i % H) as f32 + 0.5);
    }
    let maps = |o: i32, threads: Option<&str>| -> (Vec<u32>, Vec<u32>) {
        with_threads(threads, || {
            let mut fwd = pts.clone();
            distort_transform(o, W as i32, H as i32, &mut fwd);
            let mut back = pts.clone();
            distort_backtransform(o, W as i32, H as i32, &mut back);
            (
                fwd.iter().map(|v| v.to_bits()).collect(),
                back.iter().map(|v| v.to_bits()).collect(),
            )
        })
    };
    for o in 0..8i32 {
        let (bf, bb) = maps(o, None);
        let (sf, sb) = maps(o, Some("1"));
        assert_eq!(bf, sf, "orientation {o}: forward map changed with the pool width");
        assert_eq!(bb, sb, "orientation {o}: backward map changed with the pool width");
    }

    // A single pair must take the sequential path and still agree with the banded one.
    let one = |o: i32, threads: Option<&str>| -> Vec<u32> {
        with_threads(threads, || {
            let mut p = vec![1.25f32, 0.5];
            distort_transform(o, W as i32, H as i32, &mut p);
            p.iter().map(|v| v.to_bits()).collect()
        })
    };
    for o in 0..8i32 {
        assert_eq!(one(o, None), one(o, Some("1")), "orientation {o} below the threshold");
    }

    std::env::remove_var("LX_THREADS");
    println!(
        "thread invariance: {lanes} lanes across 8 orientations identical serial vs banded; \
         {count}-point maps identical below and above the threshold"
    );
}
