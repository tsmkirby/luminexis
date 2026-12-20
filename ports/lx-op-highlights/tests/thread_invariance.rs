//! Thread invariance for `lx-op-highlights`.
//!
//! Every kernel must produce the same bits whether `lx-par` runs the work on the caller
//! (`LX_THREADS=1`) or on the default pool. The invariant is structural rather than
//! incidental:
//!
//! - every CFA or site decision uses the ROI-relative row and column the source would use,
//!   never a band-local one, so a band boundary cannot re-phase the pattern;
//! - every per-lane output is a pure function of the input window and the cached chrominance;
//! - the chrominance reduction is partitioned by geometry alone (`REDUCTION_BANDS`), each band
//!   accumulated in row-major order and the bands folded in ascending order, so the `f32`
//!   summation order does not depend on the pool width.
//!
//! The last point is the one the source itself does not have: darktable's
//! `DT_OMP_FOR(reduction(+ : sums, cnts))` (opposed.c:318) sums in thread order. This test pins
//! that the port does not inherit that dependence.
//!
//! # One test, not four
//!
//! `lx-par` reads `LX_THREADS` on every call, so two tests flipping it concurrently would race
//! each other rather than test anything. Every kernel is therefore exercised inside one
//! sequential test.

use lx_op_highlights::opposed::*;
use lx_op_highlights::*;
mod common;
use common::{cases, f32s};

const RGGB: u32 = 0x94949494;

fn with_threads<T>(threads: Option<&str>, f: impl FnOnce() -> T) -> T {
    match threads {
        Some(t) => std::env::set_var("LX_THREADS", t),
        None => std::env::remove_var("LX_THREADS"),
    }
    f()
}

/// A mosaic with structure at every scale: a dim ramp (unclipped, so it feeds the chrominance
/// reduction and exercises the copy path), a clipped band of alternating high and just-over-
/// threshold sites (so the `max(sample, reference + chrominance)` picks the reference and the
/// lane really changes), and a fine stripe pattern that straddles the CFA phase.
fn synthetic_mosaic(w: usize, h: usize) -> Vec<f32> {
    let mut px = vec![0.0f32; w * h];
    for j in 0..h {
        for i in 0..w {
            let striped = (h / 3..h / 3 + 90).contains(&j);
            px[j * w + i] = if striped {
                // Over the 0.987 threshold either way; the low sites sit next to high ones, so
                // their reference is well above their own sample.
                if i % 7 == 0 {
                    0.99
                } else {
                    1.25
                }
            } else {
                let ramp = 0.10 + 0.0004 * (i % 512) as f32 + 0.0002 * (j % 256) as f32;
                let stripe = if (i / 3) % 2 == 0 { 0.004 } else { -0.004 };
                ramp + stripe
            };
        }
    }
    px
}

#[test]
fn every_kernel_is_identical_serial_and_banded() {
    const W: usize = 1447;
    const H: usize = 509;
    let px = synthetic_mosaic(W, H);
    let roi = Roi { x: 0, y: 0, width: W as i64, height: H as i64, scale: 1.0 };

    let opposed_run = |threads: Option<&str>| -> (Vec<f32>, [f32; 4]) {
        with_threads(threads, || {
            let mut ctx = Ctx::mosaic(RGGB);
            ctx.piece_hash = 0x5EED;
            let mut cache = OpposedCache::cold();
            let mut out = vec![0.0f32; W * H];
            process_opposed(&ctx, &mut cache, &roi, &px, &roi, &mut out, false, true, 0.987).unwrap();
            (out, cache.chroma)
        })
    };

    // Warm the pool so the comparison is between two existing pools rather than between
    // "no pool yet" and "pool".
    let _ = opposed_run(None);
    let (banded, banded_chroma) = opposed_run(None);
    let (serial, serial_chroma) = opposed_run(Some("1"));

    assert_eq!(
        banded_chroma, serial_chroma,
        "the chrominance reduction changed with the pool width, so it is not thread invariant"
    );

    let mut first = Vec::new();
    let mut diff = 0usize;
    for k in 0..W * H {
        if banded[k].to_bits() != serial[k].to_bits() {
            diff += 1;
            if first.len() < 8 {
                first.push(format!(
                    "lane {k} (row {}, col {}): serial {:?} banded {:?}",
                    k / W,
                    k % W,
                    serial[k],
                    banded[k]
                ));
            }
        }
    }
    assert_eq!(diff, 0, "{diff} of {} lanes differ\n{:#?}", W * H, first);

    // And the banded run reproduces itself.
    let (again, again_chroma) = opposed_run(None);
    assert_eq!(again, banded);
    assert_eq!(again_chroma, banded_chroma);

    // The comparison is only meaningful if the run reconstructed something.
    let replaced = banded.iter().zip(&px).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    assert!(replaced > 1000, "only {replaced} lanes were reconstructed");

    // CLIP, over the same window.
    let clip_run = |threads: Option<&str>| -> Vec<f32> {
        with_threads(threads, || {
            let mut ctx = Ctx::mosaic(RGGB);
            ctx.late_correction = true;
            ctx.d65 = [1.1483549, 1.0, 0.8888868, 1.0];
            ctx.as_shot = [1.0; 4];
            let d = Data { params: Params { mode: mode::CLIP, ..Params::default() } };
            let mut out = vec![0.0f32; W * H];
            let mut cache = OpposedCache::cold();
            process(&d, &ctx, &mut cache, &roi, &px, &roi, &mut out).unwrap();
            out
        })
    };
    let clip_banded = clip_run(None);
    let clip_serial = clip_run(Some("1"));
    assert_eq!(
        clip_banded.iter().zip(&clip_serial).filter(|(a, b)| a.to_bits() != b.to_bits()).count(),
        0,
        "CLIP changed with the pool width"
    );

    // The linear-RAW opposed path, four lanes per sample.
    const LW: usize = 601;
    const LH: usize = 401;
    let mut linear = vec![0.0f32; LW * LH * 4];
    for (k, p) in linear.chunks_mut(4).enumerate() {
        let (j, i) = (k / LW, k % LW);
        p[0] = 0.20 + 0.0002 * (i % 128) as f32;
        p[1] = 0.30 + 0.0002 * (j % 96) as f32;
        p[2] = if (100..140).contains(&j) && (60..110).contains(&i) { 1.25 } else { 0.40 };
        p[3] = 0.125;
    }
    let linear_roi = Roi { x: 0, y: 0, width: LW as i64, height: LH as i64, scale: 1.0 };
    let linear_run = |threads: Option<&str>| -> Vec<f32> {
        with_threads(threads, || {
            let mut ctx = Ctx::mosaic(0);
            ctx.piece_hash = 0xD1CE;
            let mut out = vec![0.0f32; LW * LH * 4];
            let mut cache = OpposedCache::cold();
            process_linear_opposed(&ctx, &mut cache, &linear_roi, &linear, &linear_roi, &mut out, true, 0.987)
                .unwrap();
            out
        })
    };
    let lin_banded = linear_run(None);
    let lin_serial = linear_run(Some("1"));
    std::env::remove_var("LX_THREADS");

    assert_eq!(
        lin_banded.iter().zip(&lin_serial).filter(|(a, b)| a.to_bits() != b.to_bits()).count(),
        0,
        "the linear-RAW opposed path changed with the pool width"
    );

    // Exercise every available reconstruction-mode fixture in both thread settings. Keep this
    // in the same test as the synthetic kernels because LX_THREADS is process-global.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut checked = 0usize;
    for c in cases().into_iter().filter(|c| c.synthetic()) {
        let d = Data { params: c.params() };
        let ctx = c.ctx();
        let roi = Roi::new(0, 0, c.width(), c.height());
        let input = f32s(&c.path.with_extension("in.f32"));
        let n = roi.samples();
        let run = |setting: Option<&str>| {
            with_threads(setting, || {
                let mut out = vec![0.0; n];
                process(&d, &ctx, &mut OpposedCache::cold(), &roi, &input[..n], &roi, &mut out).unwrap();
                out
            })
        };
        let pooled = run(None);
        let serial = run(Some("1"));
        assert_eq!(pooled.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                   serial.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                   "synthetic fixture {} changed with LX_THREADS", c.name);
        checked += 1;
    }
    let active = cases().into_iter().filter(|c| {
        c.synthetic() && matches!(c.params().mode, mode::LCH | mode::INPAINT | mode::SEGMENTS | mode::LAPLACIAN)
    }).collect::<Vec<_>>();
    let mut active_checked = 0usize;
    for c in active {
        let path = root.join("cref").join(format!("{}.active.in.f32", c.name));
        if !path.exists() { continue; }
        let d = Data { params: c.params() };
        let ctx = c.ctx();
        let roi = Roi::new(0, 0, c.width(), c.height());
        let input = f32s(&path);
        let n = roi.samples();
        let run = |setting: Option<&str>| {
            with_threads(setting, || {
                let mut out = vec![0.0; n];
                process(&d, &ctx, &mut OpposedCache::cold(), &roi, &input, &roi, &mut out).unwrap();
                out
            })
        };
        let pooled = run(None);
        let serial = run(Some("1"));
        assert_eq!(pooled.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                   serial.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                   "active fixture {} changed with LX_THREADS", c.name);
        active_checked += 1;
    }
    std::env::remove_var("LX_THREADS");
    assert_eq!(checked, 68, "synthetic fixture coverage changed");
    assert_eq!(active_checked, 53, "active fixture coverage changed");

    println!(
        "thread invariance: {} mosaic lanes, {} clip lanes and {} linear lanes identical \
         serial vs banded; {replaced} opposed lanes reconstructed; {checked} synthetic and \
         {active_checked} active fixture inputs identical",
        W * H,
        W * H,
        LW * LH * 4
    );
}

#[test]
fn every_cfa_decision_uses_the_global_coordinate() {
    // The failure this guards against: a band-local coordinate shifts the CFA phase, so the
    // first rows of every band after the first read the wrong colour, leaving a seam every
    // `band` rows. The pattern is a pure function of the ROI-relative coordinate here, so a row
    // and the same row offset by the two-row cycle agree exactly.
    let ctx = Ctx::mosaic(RGGB);
    for j in [0i64, 1, 2, 3, 255, 256, 257, 508] {
        for i in [0i64, 1, 1445, 1446] {
            let expect = fcol(RGGB, &ctx.xtrans, j, i);
            assert!(expect < 3, "colour {expect} at ({j},{i}) on a Bayer word");
            assert_eq!(expect, fcol(RGGB, &ctx.xtrans, j + 2, i));
        }
    }
    assert_eq!(fcol(RGGB, &ctx.xtrans, 0, 0), fcol(RGGB, &ctx.xtrans, 256, 0));
    assert_eq!(fcol(RGGB, &ctx.xtrans, 1, 0), fcol(RGGB, &ctx.xtrans, 257, 0));
    println!("cfa: decisions are a pure function of the ROI-relative coordinate");
}
