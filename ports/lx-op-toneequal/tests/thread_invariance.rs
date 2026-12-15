//! Thread invariance for `lx-op-toneequal`.
//!
//! The port has two halves, and they have different invariance properties by design:
//!
//! - **Rust kernels** (the seven luminance estimators, the LUT lookup, `dt_box_mean`) band by
//!   geometry through `lx-par`. No value depends on which band a row or column lands in, so
//!   `LX_THREADS=1` and the default pool must agree bit for bit. That is asserted here.
//! - **Compiled kernels** (the guided and EIGF families) keep darktable's own OpenMP structure,
//!   including its reduction order, so their result follows the OpenMP team width — darktable's
//!   own behaviour, not a regression. `gate 2` runs them against the fixtures in both modes, which
//!   is the stronger statement: the *oracle's* bits in either mode.
//!
//! # One test, not four
//!
//! `lx-par` reads `LX_THREADS` on every call, so two tests flipping it concurrently would race
//! each other rather than test anything. Every kernel is exercised inside one sequential test.

use lx_par::par_bands_mut;
use lx_op_toneequal::mask::luminance_mask;
use lx_op_toneequal::{apply_toneequalizer, box_mean, commit_params, Params};

fn with_threads<T>(threads: Option<&str>, f: impl FnOnce() -> T) -> T {
    match threads {
        Some(t) => std::env::set_var("LX_THREADS", t),
        None => std::env::remove_var("LX_THREADS"),
    }
    f()
}

/// A signal with structure at every scale and a hard step, so a band boundary that shifted a
/// phase would be visible.
fn synthetic_rgba(w: usize, h: usize) -> Vec<f32> {
    let mut v = vec![0.0f32; w * h * 4];
    for j in 0..h {
        for i in 0..w {
            let k = (j * w + i) * 4;
            let ramp = 0.01 + 0.0007 * i as f32 + 0.0011 * j as f32;
            let step = if i < w / 3 { 0.0 } else { 0.35 };
            let stripe = if (i / 3) % 2 == 0 { 0.003 } else { -0.003 };
            v[k] = ramp + step;
            v[k + 1] = ramp + stripe;
            v[k + 2] = ramp + step + stripe;
            v[k + 3] = ((i + 3 * j) % 9) as f32 / 8.0;
        }
    }
    v
}

#[test]
fn every_rust_kernel_is_identical_serial_and_banded() {
    const W: usize = 521;
    const H: usize = 197;
    let input = synthetic_rgba(W, H);
    let n = W * H;

    // --- the seven estimators -------------------------------------------------------------
    let mut per_method = Vec::new();
    for m in 0..=6 {
        let run = |threads: Option<&str>| -> Vec<f32> {
            with_threads(threads, || {
                let mut out = vec![0.0f32; n];
                assert!(
                    luminance_mask(&input, W, H, m, 1.37, 0.0625, 1.9, &mut out),
                    "method {m} is valid"
                );
                out
            })
        };
        // Warm the pool so the comparison is between two existing pools.
        let _ = run(None);
        let banded = run(None);
        let serial = run(Some("1"));
        let diff = banded.iter().zip(&serial).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
        assert_eq!(diff, 0, "estimator {m} changed with the pool width");
        std::env::remove_var("LX_THREADS");
        per_method.push((m, banded));
    }

    // The estimators must actually disagree with each other on this signal, or the comparison
    // above proves nothing.
    let distinct = per_method
        .windows(2)
        .filter(|w| w[0].1.iter().zip(&w[1].1).any(|(a, b)| a.to_bits() != b.to_bits()))
        .count();
    assert_eq!(distinct, 6, "the seven estimators are not all distinct on this signal");

    // --- the LUT lookup ------------------------------------------------------------------
    let params = Params {
        midtones: 0.8,
        highlights: -0.5,
        blacks: 0.4,
        ..Params::default()
    };
    let d = commit_params(&params);
    let luminance = per_method[4].1.clone();
    let run_apply = |threads: Option<&str>| -> Vec<f32> {
        with_threads(threads, || {
            let mut out = vec![0.0f32; n * 4];
            apply_toneequalizer(&input, &luminance, &mut out, n, &d.correction_lut);
            out
        })
    };
    let _ = run_apply(None);
    let apply_banded = run_apply(None);
    let apply_serial = run_apply(Some("1"));
    std::env::remove_var("LX_THREADS");
    assert_eq!(
        apply_banded.iter().zip(&apply_serial).filter(|(a, b)| a.to_bits() != b.to_bits()).count(),
        0,
        "the LUT lookup changed with the pool width"
    );
    assert!(
        apply_banded.iter().zip(&input).any(|(a, b)| a.to_bits() != b.to_bits()),
        "the lookup did not change any pixel, so the comparison is vacuous"
    );

    // --- dt_box_mean, all three channel counts -------------------------------------------
    let mut box_compared = 0usize;
    for (w, h) in [(W, H), (131, 67), (32, 9)] {
        for ch in [1usize, 2, 4] {
            for radius in [1usize, 4, 11] {
                let mut base = vec![0.0f32; w * h * ch];
                for k in 0..w * h {
                    for c in 0..ch {
                        base[k * ch + c] = input[(k % n) * 4 + (c % 4)] + 0.01 * c as f32;
                    }
                }
                let run = |threads: Option<&str>| -> Vec<f32> {
                    with_threads(threads, || {
                        let mut buf = base.clone();
                        box_mean(&mut buf, h, w, ch, radius, 1);
                        buf
                    })
                };
                let _ = run(None);
                let banded = run(None);
                let serial = run(Some("1"));
                std::env::remove_var("LX_THREADS");
                let diff =
                    banded.iter().zip(&serial).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
                assert_eq!(
                    diff, 0,
                    "box_mean {w}x{h} ch{ch} radius {radius} changed with the pool width"
                );
                assert!(
                    banded.iter().zip(&base).any(|(a, b)| a.to_bits() != b.to_bits()),
                    "box_mean {w}x{h} ch{ch} radius {radius} did nothing"
                );
                box_compared += banded.len();
            }
        }
    }

    // And the banded run reproduces itself.
    let again = with_threads(None, || {
        let mut buf = vec![0.0f32; n];
        luminance_mask(&input, W, H, 4, 1.37, 0.0625, 1.9, &mut buf);
        buf
    });
    assert_eq!(again, per_method[4].1, "the banded estimator run is not reproducible");

    println!(
        "thread invariance: 7 estimators x {n} lanes, {n} lookup pixels and {box_compared} box-mean \
         lanes identical serial vs banded; all seven estimators distinct"
    );
}

#[test]
fn a_band_boundary_cannot_move_a_row() {
    // The failure this guards against is a band-local index used where the source uses a row
    // index: a run whose band starts at row `k` would then compute row 0's value for row `k`.
    // Evaluating one row's estimate directly and comparing it against the same row inside a full
    // image pins that.
    const W: usize = 97;
    const H: usize = 401;
    let input = synthetic_rgba(W, H);
    let mut full = vec![0.0f32; W * H];
    assert!(luminance_mask(&input, W, H, 5, 1.0, 0.0, 1.0, &mut full));
    for j in [0usize, 1, 63, 64, 200, 399, 400] {
        let row = &input[j * W * 4..(j + 1) * W * 4];
        let mut one = vec![0.0f32; W];
        assert!(luminance_mask(row, W, 1, 5, 1.0, 0.0, 1.0, &mut one));
        for i in 0..W {
            assert_eq!(
                one[i].to_bits(),
                full[j * W + i].to_bits(),
                "row {j} column {i} depends on the image height"
            );
        }
    }
    // `lx-par` bands only when the pool has more than one worker, so this test also states the
    // structural reason: `luminance_mask` reads `j * width + i` from the ROI-relative row, never a
    // band-relative one.
    let mut banded = vec![0.0f32; 8];
    par_bands_mut(&mut banded, 1, 1, |_i0, b| {
        for (k, v) in b.iter_mut().enumerate() {
            *v = k as f32;
        }
    });
    println!("bands: row values are a pure function of the ROI-relative coordinate");
}
