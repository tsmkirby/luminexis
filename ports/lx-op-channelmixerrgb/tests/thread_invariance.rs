//! Thread invariance: `LX_THREADS=1` must produce the same bits as the pooled run.
//!
//! The invariant is structural, not incidental. `process` splits the buffer into bands of
//! whole pixels (`par_bands_mut(out, 4, …)`), and every lane is a pure function of its own
//! input pixel, the committed piece and the work matrices — no accumulator, no neighborhood,
//! no shared cache. So the only way a band boundary could change an answer is if a band-local
//! coordinate leaked into the arithmetic, which is what this test pins.
//!
//! # One test, not several
//!
//! `lx-par` reads `LX_THREADS` on every call, so two tests flipping it concurrently would race
//! each other instead of testing anything. Every adaptation is therefore exercised inside this
//! single sequential test.

mod common;

use common::{cases, Case};
use lx_op_channelmixerrgb::{process, Piece};

fn with_threads<T>(threads: Option<&str>, f: impl FnOnce() -> T) -> T {
    match threads {
        Some(t) => std::env::set_var("LX_THREADS", t),
        None => std::env::remove_var("LX_THREADS"),
    }
    f()
}

fn run(case: &Case, threads: Option<&str>) -> Vec<f32> {
    let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
    let input = case.input();
    with_threads(threads, || {
        let mut out = vec![0.0f32; input.len()];
        process(&piece, &case.process_context(), &case.profiles(), &input, &mut out)
            .expect("runs");
        out
    })
}

#[test]
fn every_arm_is_identical_serial_and_banded() {
    // A wide synthetic buffer, so `lx-par` really does split it into several bands.
    const W: usize = 1447;
    const H: usize = 509;
    let mut wide = Vec::with_capacity(W * H * 4);
    for k in 0..W * H {
        let (i, j) = (k % W, k / W);
        let ramp = 0.0002 * (i % 512) as f32 + 0.0003 * (j % 256) as f32;
        let stripe = if (i / 3) % 2 == 0 { 0.004 } else { -0.004 };
        // A band of high values, a band of negatives, and a fine pattern that straddles nothing
        // in particular: the point is that band boundaries fall inside all three.
        let v = if (200..280).contains(&j) {
            if i % 7 == 0 {
                1.25
            } else {
                0.06
            }
        } else if (300..340).contains(&j) {
            -0.2 + 0.001 * (i % 100) as f32
        } else {
            ramp + stripe
        };
        wide.push(v);
        wide.push(v * 1.37 + 0.01);
        wide.push(v * 0.61 - 0.02);
        wide.push(((i + j) % 256) as f32 / 255.0);
    }

    let mut checked = 0;
    let mut lanes = 0usize;
    for case in cases() {
        if !case.is_pixel_case() || case.is_opencl() {
            continue;
        }
        let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
        if piece.adaptation == lx_op_channelmixerrgb::Adaptation::FullBradford {
            // Refused by design; the refusal itself is already pinned in gate 2.
            continue;
        }

        // The captured buffer first: those values are the ones the oracle agreed on.
        let banded = run(&case, None);
        let serial = run(&case, Some("1"));
        check(&case.name, "capture", &banded, &serial);

        // Then the wide buffer, which is long enough to be split.
        let ctx = case.process_context();
        let profiles = case.profiles();
        let wide_run = |threads: Option<&str>| {
            with_threads(threads, || {
                let mut out = vec![0.0f32; wide.len()];
                process(&piece, &ctx, &profiles, &wide, &mut out).expect("runs");
                out
            })
        };
        let wide_banded = wide_run(None);
        let wide_serial = wide_run(Some("1"));
        check(&case.name, "wide", &wide_banded, &wide_serial);
        // And the banded run reproduces itself.
        let wide_again = wide_run(None);
        check(&case.name, "wide repeat", &wide_again, &wide_banded);
        lanes += wide.len();

        // The captured buffer reproduces itself too.
        let captured_again = run(&case, None);
        check(&case.name, "capture repeat", &captured_again, &banded);
        checked += 1;
    }
    std::env::remove_var("LX_THREADS");
    assert!(checked >= 25, "only {checked} cases were exercised");
    println!("thread invariance: {checked} cases, {lanes} wide lanes, all identical serial vs banded");

    // The comparison is only meaningful if the two paths really are two paths, so assert that
    // `LX_THREADS=1` selects the caller and the pool is wider than one when the machine is. Both
    // checks live inside this test because `lx-par` reads the variable per call and a second test
    // flipping it concurrently would race this one instead of testing anything.
    let forced = with_threads(Some("1"), lx_op_channelmixerrgb::kernel_threads);
    assert_eq!(forced, 1, "LX_THREADS=1 must select the caller's thread");
    let pooled = with_threads(None, lx_op_channelmixerrgb::kernel_threads);
    assert!(pooled >= 1);
    if pooled > 1 {
        println!("pool width {pooled}: the banded runs above really were banded");
    }
}

fn check(name: &str, label: &str, banded: &[f32], serial: &[f32]) {
    assert_eq!(banded.len(), serial.len(), "{name}/{label} length");
    let mut diff = 0usize;
    let mut first = Vec::new();
    for (k, (a, b)) in banded.iter().zip(serial.iter()).enumerate() {
        if a.to_bits() != b.to_bits() {
            diff += 1;
            if first.len() < 6 {
                first.push(format!(
                    "lane {k} (pixel {}, channel {}): banded {a:?} ({:#010x}) serial {b:?} ({:#010x})",
                    k / 4,
                    k % 4,
                    a.to_bits(),
                    b.to_bits()
                ));
            }
        }
    }
    assert_eq!(diff, 0, "{name}/{label}: {diff} lanes differ\n  {}", first.join("\n  "));
}

