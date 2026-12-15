//! Gate 2: pixels, bit for bit (tolerance 0).
//!
//! Every captured `.out.f32` is compared lane by lane against what [`process`] produces from
//! the captured `.in.f32`, the captured work matrices, and the piece the module committed.
//!
//! # What this gate is asserting
//!
//! The oracle is darktable 5.6.2 as it ships, and the capture is bit-exact. The gate is
//! therefore tolerance **0**: a lane either matches darktable's bits or it does not, and
//! there is no epsilon to spend. `docs/tasks/P4-29-result.md` records which cases meet it and
//! the residual distribution for the ones that do not.
//!
//! # The two refusals
//!
//! * `DT_ADAPTATION_FULL_BRADFORD` — [`process`] returns [`Error::NotPorted`]. The shipped
//!   plugin compiles `downscale_vector`'s divides into one `rcpps` reciprocal plus a Newton
//!   step on the packed divisor, which the source text does not express.
//! * `DT_ADAPTATION_LAST` — the sentinel; the source leaves the buffer untouched.
//!
//! # Non-finite lanes
//!
//! `cat16-special-pixels` carries NaN, ±Inf and −0.0 payloads in both the colour and the alpha
//! lane. Equality is on the bit pattern, so a NaN has to be emitted with the same sign and
//! payload, and alpha has to be passed through bit-exactly.

mod common;

use common::{cases, ulp_delta, Case};
use lx_op_channelmixerrgb::{process, Adaptation, CommitContext, Error, Piece};

fn run(case: &Case) -> Result<Vec<f32>, Error> {
    let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
    let input = case.input();
    let mut out = vec![0.0f32; input.len()];
    process(&piece, &case.process_context(), &case.profiles(), &input, &mut out)?;
    Ok(out)
}

/// The residual distribution, so a failure says how far off it is and not only that it is.
pub struct Residual {
    pub lanes: usize,
    pub exact: usize,
    pub worst_ulp: i64,
    pub detail: Vec<String>,
}

impl Residual {
    pub fn differ(&self) -> usize {
        self.lanes - self.exact
    }
    pub fn summary(&self) -> String {
        format!(
            "{}/{} lanes bit-exact, worst {} ulp",
            self.exact, self.lanes, self.worst_ulp
        )
    }
}

pub fn residuals(got: &[f32], want: &[f32]) -> Residual {
    let n = got.len().min(want.len());
    let mut exact = 0usize;
    let mut worst_ulp = 0i64;
    let mut detail = Vec::new();
    for i in 0..n {
        if got[i].to_bits() == want[i].to_bits() {
            exact += 1;
            continue;
        }
        let d = ulp_delta(got[i], want[i]);
        worst_ulp = worst_ulp.max(d.abs());
        if detail.len() < 6 {
            detail.push(format!(
                "lane {i} (pixel {}, channel {}): got {:#010x} ({:?}) want {:#010x} ({:?}), {d} ulp",
                i / 4,
                i % 4,
                got[i].to_bits(),
                got[i],
                want[i].to_bits(),
                want[i]
            ));
        }
    }
    Residual { lanes: n, exact, worst_ulp, detail }
}

#[test]
fn every_cpu_capture_is_reproduced_bit_for_bit() {
    let mut exact_cases = 0;
    let mut refused = Vec::new();
    let mut failures = Vec::new();
    let mut lanes = 0usize;
    for case in cases() {
        if !case.is_pixel_case() || case.is_opencl() {
            continue;
        }
        let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
        let want = case.expected();
        match run(&case) {
            Ok(got) => {
                assert_eq!(got.len(), want.len(), "{} buffer size", case.name);
                let r = residuals(&got, &want);
                lanes += r.lanes;
                if r.differ() != 0 {
                    failures.push(format!("{}: {}\n    {}", case.name, r.summary(), r.detail.join("\n    ")));
                } else {
                    exact_cases += 1;
                }
            }
            Err(e) => {
                assert_eq!(
                    piece.adaptation,
                    Adaptation::FullBradford,
                    "{} was refused for an unexpected reason: {e}",
                    case.name
                );
                refused.push(case.name.clone());
            }
        }
    }
    assert!(failures.is_empty(), "{} case(s) differ:\n{}", failures.len(), failures.join("\n"));
    assert!(exact_cases >= 30, "only {exact_cases} cases are bit-exact ({lanes} lanes)");
    assert!(
        refused.iter().all(|n| n.contains("full-bradford") || n.contains("adapt2")),
        "unexpected refusals: {refused:?}"
    );
}

/// The measured residual distribution, printed for the result file.
///
/// This test does not assert parity — [`every_cpu_capture_is_reproduced_bit_for_bit`] does. It
/// exists so the numbers in the result file are reproducible from a plain `cargo test`, and so a
/// change in the residual shows up as a diff here rather than as a silently looser gate.
#[test]
fn residual_distribution_is_recorded() {
    let mut rows = Vec::new();
    for case in cases() {
        if !case.is_pixel_case() || case.is_opencl() {
            continue;
        }
        let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
        if piece.adaptation == Adaptation::FullBradford {
            continue;
        }
        let got = run(&case).expect("runs");
        let r = residuals(&got, &case.expected());
        rows.push((case.name.clone(), r));
    }
    let lanes: usize = rows.iter().map(|(_, r)| r.lanes).sum();
    let exact: usize = rows.iter().map(|(_, r)| r.exact).sum();
    println!("== pixel parity, CPU captures, tolerance 0 ==");
    for (name, r) in &rows {
        println!("{name:40} {}", r.summary());
    }
    println!("TOTAL {exact}/{lanes} lanes bit-exact");
    assert!(rows.len() >= 34, "only {} pixel cases were measured", rows.len());
}

/// The non-linear Bradford arm is refused, and the refusal says why.
#[test]
fn full_bradford_is_refused_rather_than_approximated() {
    let case = cases().into_iter().find(|c| c.name == "adaptation-full-bradford").expect("fixture");
    let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
    assert_eq!(piece.adaptation, Adaptation::FullBradford);
    let input = case.input();
    let mut out = vec![0.0f32; input.len()];
    let e = process(&piece, &CommitContext::synthetic(), &case.profiles(), &input, &mut out)
        .expect_err("full Bradford must be refused");
    assert!(matches!(e, Error::NotPorted(_)), "got {e:?}");
    assert!(out.iter().all(|v| *v == 0.0), "the refused arm wrote into the output buffer");
}

/// The identity `DT_ADAPTATION_LAST` value is refused as well.
#[test]
fn the_last_adaptation_sentinel_is_refused() {
    let case = cases().into_iter().find(|c| c.name == "adaptation-cat16").expect("fixture");
    let mut piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
    piece.adaptation = Adaptation::Last;
    let input = case.input();
    let mut out = vec![0.0f32; input.len()];
    assert!(process(&piece, &CommitContext::synthetic(), &case.profiles(), &input, &mut out).is_err());
}

/// The ten OpenCL captures bracket the CPU parity rather than replacing it.
///
/// The port has no GPU path, so these are not parity targets: each `__opencl` case is checked
/// against its CPU twin, and the recorded `delta_vs_cpu` is checked against the buffers. That
/// keeps the GPU gap on the record without letting it soften the CPU gate.
#[test]
fn opencl_captures_bound_the_gpu_gap_without_weakening_cpu_parity() {
    let mut pairs = 0;
    let all = cases();
    for case in &all {
        if !case.is_opencl() {
            continue;
        }
        let cpu_name = case.name.trim_end_matches("__opencl").to_string();
        let cpu = all.iter().find(|c| c.name == cpu_name).expect("cpu twin");
        if Piece::from_bytes(&cpu.commit_bytes()).unwrap().adaptation == Adaptation::FullBradford {
            continue;
        }
        // The CPU twin must be the one that carries the parity claim, so only require that the
        // GPU sample's own delta is recorded and non-zero.
        let delta = case.v["delta_vs_cpu"]["max_abs"]["v"].as_f64().unwrap_or(0.0) as f32;
        assert!(!case.v["delta_vs_cpu"]["bit_identical"].as_bool().unwrap_or(true),
            "{} claims bit-identical OpenCL", case.name);
        assert!(delta > 0.0, "{} records no delta", case.name);
        // Independently measure the two buffers, so the recorded number cannot drift.
        let cpu_out = cpu.expected();
        let gpu_out = case.expected();
        assert_eq!(cpu_out.len(), gpu_out.len(), "{} buffer size", case.name);
        let mut observed = 0.0f32;
        for (a, b) in gpu_out.iter().zip(cpu_out.iter()) {
            if a.is_finite() && b.is_finite() {
                observed = observed.max((a - b).abs());
            }
        }
        assert!(observed > 0.0, "{} OpenCL sample equals its CPU twin", case.name);
        assert!(
            (observed - delta).abs() <= 1e-6 + delta * 0.05,
            "{}: recorded delta {delta} but the buffers differ by {observed}",
            case.name
        );
        pairs += 1;
    }
    assert!(pairs >= 8, "only {pairs} CPU/OpenCL pairs were checked");
}

/// Alpha is a copy of the input in every arm (channelmixerrgb.c:980).
#[test]
fn alpha_is_the_input_bit_for_bit() {
    for case in cases() {
        if !case.is_pixel_case() || case.is_opencl() {
            continue;
        }
        let input = case.input();
        let Ok(got) = run(&case) else { continue };
        for (i, px) in input.chunks_exact(4).enumerate() {
            assert_eq!(got[i * 4 + 3].to_bits(), px[3].to_bits(), "{} pixel {i} alpha", case.name);
        }
    }
}

/// `cat16-special-pixels` keeps the exceptional classes darktable keeps.
#[test]
fn exceptional_lanes_keep_their_bits() {
    let case = cases().into_iter().find(|c| c.name == "cat16-special-pixels").expect("fixture");
    let got = run(&case).expect("runs");
    let want = case.expected();
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "lane {i}");
    }
    let v = &case.v["out_values"];
    assert_eq!(v["nan"].as_u64().unwrap(), 7);
    assert_eq!(v["pos_inf"].as_u64().unwrap(), 1);
    assert_eq!(v["neg_inf"].as_u64().unwrap(), 1);
    assert_eq!(v["neg_zero"].as_u64().unwrap(), 1);
}

/// A zero-sum MIX row has no guard in `commit_params`, so the committed row is NaN and the
/// lanes it touches are NaN too; the 28 remaining zero lanes stay finite.
#[test]
fn a_zero_mix_row_propagates_instead_of_being_sanitised() {
    let case = cases().into_iter().find(|c| c.name == "zero-row-and-zero-grey").expect("fixture");
    let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
    assert!(piece.mix[0][0].is_nan(), "the zero row is not NaN upstream");
    let got = run(&case).expect("runs");
    let r = residuals(&got, &case.expected());
    assert_eq!(r.differ(), 0, "{}", r.detail.join("\n    "));
    assert_eq!(case.expected().iter().filter(|v| v.to_bits() == 0).count(), 28);
}

/// Grey is active with a zero-sum vector: the denominator falls back to 1 and the output is the
/// clamped dot of the current basis replicated across the three lanes.
#[test]
fn active_zero_sum_grey_uses_the_fallback_denominator() {
    let case = cases().into_iter().find(|c| c.name == "active-zero-sum-grey").expect("fixture");
    let piece = Piece::from_bytes(&case.commit_bytes()).expect("piece");
    assert!(piece.apply_grey, "grey must stay active for a cancelling vector");
    assert_eq!(piece.grey, [1.0, -1.0, 0.0, 0.0]);
    // The fallback denominator is 1, so the committed coefficients are the params verbatim.
    assert_eq!(case.params().grey, [1.0, -1.0, 0.0, 0.0]);

    let got = run(&case).expect("runs");
    // Monochrome: the three colour lanes are one value, clamped at zero.
    for px in got.chunks_exact(4) {
        assert_eq!(px[0].to_bits(), px[1].to_bits(), "grey output must be replicated");
        assert_eq!(px[1].to_bits(), px[2].to_bits(), "grey output must be replicated");
        assert!(px[0] >= 0.0, "the grey dot is clamped at zero");
    }
    // Parity, at tolerance 0, like every other capture.
    let r = residuals(&got, &case.expected());
    assert_eq!(r.differ(), 0, "{}", r.detail.join("\n    "));
}
