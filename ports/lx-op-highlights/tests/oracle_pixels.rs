//! Gate 2 for `lx-op-highlights`: pixels inside the captured window.
//!
//! # What a window capture can and cannot say
//!
//! Three limits are structural. The first two are flagged by `docs/ports/highlights.md`; the
//! third was found while building this gate. All three are measured here and written up in
//! `docs/tasks/P4-25-result.md` §5.
//!
//! **1. The chrominance is a whole-image reduction.** Opposed reduces one chrominance per colour
//! over coarse `roi_in->width / 3` planes (opposed.c:265-336) before reconstructing anything, and
//! `modify_roi_in` hands it the full scale-1 mosaic (HL:355-388). The captures store a 640x480
//! window plus a 16-pixel skirt (P4-15), so the window cannot supply the reduction's input. The
//! port's window-only chrominance is therefore a different number, and is printed for the record
//! rather than used to score pixels.
//!
//! **2. `dev->chroma` is not recorded.** With late correction set, opposed multiplies each colour
//! sum by `D65coeffs / as_shot` (opposed.c:239-243). `highlights` fixtures carry the input
//! descriptor, the WB coefficients and the CFA, but not `dev->chroma`. The value is read from the
//! matching temperature probe where that exists, never invented.
//!
//! **3. The ratios are not identifiable from one colour's lanes.** Only the *other* two colours
//! enter a colour's reference, and their 3x3 means are nearly collinear across one colour's lanes,
//! so the two ratios cannot be separated by fitting. Fitted ratios on the images whose chroma
//! state is unknown are physically meaningless and differ per colour, which is the symptom. The
//! fit residual is printed to make that checkable.
//!
//! Gate 2 therefore scores, at tolerance 0 and for every image fixture:
//!
//! - **copied lanes** - every unclipped lane, in the port's own cold-cache run, no seeding
//!   involved, because a copied lane never consults the chrominance;
//! - **the dispatch class** - which lanes the module replaced - once the pipeline's chrominance is
//!   seeded from the oracle, with lanes on the `max` boundary counted separately;
//! - **the reconstructed values, for the Leica M10 only**, whose chroma state the fixture set
//!   does record. There the implied chrominance is constant to 9.5e-7 on a value of 7.0e-2, which
//!   is what proves the reference arithmetic: the 3x3 sum, the ratio-before-divide order, three
//!   cube roots, the opposing average and the cube.
//!
//! The synthetic captures need none of this: their mosaics never reach the threshold, so the
//! module is a copy and gate 2 is a whole-window bit-exact comparison.

mod common;

use common::*;
use lx_op_highlights::opposed::{opposed_hash, OpposedCache};
use lx_op_highlights::*;

/// Pixels this far inside the stored window are scored. Two is the reference's own reach; the
/// captured `valid_interior` is 4.
const WINDOW_BORDER: i64 = 2;

/// The largest accepted residual on a reconstructed lane, in `f32` steps, for the one fixture
/// whose chroma state is recorded. The captured build lowered the reconstruction with
/// `-O3 -ffast-math -fopenmp`, so the last two bits of three cube roots, an average and a cube are
/// not recoverable; the measured residual is 4 and printed.
const RECONSTRUCTION_ULPS: i64 = 8;

fn clip_threshold(d: &Data, ctx: &Ctx, colour: usize) -> f32 {
    d.clipper() * ctx.icoeffs()[colour]
}

/// The 3x3 sums and counts `_calc_refavg` accumulates, in its own order and with its own bounds
/// (`max(0, row-1) .. min(size-1, row+2)`).
fn neighbour_sums(plane: &[f32], in_w: i64, in_h: i64, ctx: &Ctx, j: i64, i: i64) -> ([f32; 4], [f32; 4]) {
    let mut sums = [0.0f32; 4];
    let mut cnts = [0.0f32; 4];
    let dymax = (in_h - 1).min(j + 2);
    let dxmax = (in_w - 1).min(i + 2);
    for dy in (j - 1).max(0)..dymax {
        for dx in (i - 1).max(0)..dxmax {
            let v = plane[(dy * in_w + dx) as usize].max(0.0);
            let c = fcol(ctx.filters, &ctx.xtrans, dy, dx);
            sums[c] += v;
            cnts[c] += 1.0;
        }
    }
    (sums, cnts)
}

/// The reference for `colour`, evaluated as `_calc_refavg` does: the ratio multiplies the *sum*
/// before the division by the count.
fn reference_from(sums: &[f32; 4], cnts: &[f32; 4], ratio: &[f32; 4], colour: usize) -> f32 {
    let m: [f32; 4] = core::array::from_fn(|c| {
        if cnts[c] > 0.0 {
            cbrtf(ratio[c] * sums[c] / cnts[c])
        } else {
            0.0
        }
    });
    let croot = [0.5 * (m[1] + m[2]), 0.5 * (m[0] + m[2]), 0.5 * (m[0] + m[1]), 0.0];
    fcube(croot[colour])
}

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// One reconstructed lane of a captured window, reduced to what the law needs.
struct Lane {
    sums: [f32; 4],
    cnts: [f32; 4],
    out: f32,
}

/// The best single `(chroma, ratio_a, ratio_b)` for one colour, and the residual it leaves.
///
/// For a fixed chrominance the law is linear in `cbrt(ratio_a)` and `cbrt(ratio_b)`, so the inner
/// solve is exact and only the chrominance is searched. This is therefore the *best possible* fit,
/// which is what makes a large residual evidence that the capture does not determine the ratios
/// rather than evidence of a weak fit.
fn best_fit(lanes: &[&Lane], colour: usize) -> Option<(f64, f32, f32, f32)> {
    if lanes.len() < 12 {
        return None;
    }
    let (a, b) = match colour {
        0 => (1usize, 2usize),
        1 => (0, 2),
        _ => (0, 1),
    };
    let floor = lanes.iter().map(|l| l.out).fold(f32::INFINITY, f32::min);
    const STEPS: usize = 3000;
    let mut best: Option<(f64, f32, f32, f32)> = None;
    for step in 0..=STEPS {
        let chroma = floor - 0.6 + step as f32 / STEPS as f32;
        let mut rows: Vec<(f64, f64, f64)> = Vec::with_capacity(lanes.len());
        let mut ok = true;
        for l in lanes {
            let dy = l.out - chroma;
            let ma = l.sums[a] / l.cnts[a];
            let mb = l.sums[b] / l.cnts[b];
            if dy <= 0.0 || ma <= 0.0 || mb <= 0.0 {
                ok = false;
                break;
            }
            rows.push((2.0 * (dy as f64).cbrt(), (ma as f64).cbrt(), (mb as f64).cbrt()));
        }
        if !ok {
            continue;
        }
        let (mut suu, mut suv, mut svv, mut suy, mut svy) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
        for (y, x1, x2) in &rows {
            suu += x1 * x1;
            suv += x1 * x2;
            svv += x2 * x2;
            suy += x1 * y;
            svy += x2 * y;
        }
        let det = suu * svv - suv * suv;
        if det.abs() < 1e-20 {
            continue;
        }
        let p = (suy * svv - svy * suv) / det;
        let q = (svy * suu - suy * suv) / det;
        if p <= 0.0 || q <= 0.0 {
            continue;
        }
        let mut rms = 0.0f64;
        for (y, x1, x2) in &rows {
            let e = y - (p * x1 + q * x2);
            rms += e * e;
        }
        rms = (rms / rows.len() as f64).sqrt();
        if best.is_none_or(|b0| rms < b0.0) {
            best = Some((rms, chroma, p.powi(3) as f32, q.powi(3) as f32));
        }
    }
    best
}

#[test]
fn synthetic_windows_are_bit_identical() {
    // Every synthetic window must match the original capture bit for bit.
    let mut n = 0usize;
    for c in cases().into_iter().filter(|c| c.synthetic()) {
        let d = Data { params: c.params() };
        let ctx = c.ctx();
        let in_path = c.path.with_extension("in.f32");
        let out_path = c.path.with_extension("out.f32");
        if !in_path.exists() || !out_path.exists() {
            continue;
        }
        let (w, h) = (c.width(), c.height());
        let n_px = (w * h) as usize;
        let input = f32s(&in_path);
        let want = f32s(&out_path);
        // The harness hands `process` a `w * h * 4` float buffer, and a mosaic branch reads and
        // writes `w * h` consecutive floats, so the module's plane is the first `w * h` floats of
        // the stored file - for the filterless capture too.
        let plane: Vec<f32> = input[..n_px].to_vec();
        let roi = Roi { x: 0, y: 0, width: w, height: h, scale: 1.0 };
        let mut cache = OpposedCache::cold();
        let mut got = vec![0.0f32; n_px];
        process(&d, &ctx, &mut cache, &roi, &plane, &roi, &mut got)
            .unwrap_or_else(|e| panic!("{}: {e}", c.name));
        let mut bad = Vec::new();
        for k in 0..n_px {
            if got[k].to_bits() != want[k].to_bits() && bad.len() < 6 {
                bad.push(format!("lane {k}: expected {:?} got {:?}", want[k], got[k]));
            }
        }
        assert!(bad.is_empty(), "{}: {:#?}", c.name, bad);
        n += 1;
    }
    assert_eq!(n, 68, "synthetic fixture set changed");
    println!(
        "synthetic: {n} fixtures bit identical over the whole window, tolerance 0"
    );
}

#[test]
fn image_windows_copy_exactly_and_dispatch_the_same_class() {
    let mut report = String::new();
    let mut scored = 0usize;
    let mut with_pixels = 0usize;

    for c in cases().into_iter().filter(|c| !c.synthetic()) {
        let d = Data { params: c.params() };
        let mut ctx = c.ctx();
        let Some((win_x, win_y, win_w, win_h)) = c.window() else { continue };
        let margin = c.margin();
        let in_path = c.path.with_extension("in.f32");
        let out_path = c.path.with_extension("out.f32");
        if !in_path.exists() || !out_path.exists() {
            continue;
        }
        // The stored file is the window plus the skirt; `input.width/height` in the JSON is the
        // *full frame*, which the file cannot supply.
        let (in_w, in_h) = (win_w + 2 * margin, win_h + 2 * margin);
        let n_in = (in_w * in_h) as usize;
        let n_out = (win_w * win_h) as usize;
        let input = f32s(&in_path);
        let want = f32s(&out_path);
        assert!(input.len() >= n_in, "{}: short input", c.name);
        assert!(want.len() >= n_out, "{}: short output", c.name);
        let plane: Vec<f32> = input[..n_in].to_vec();

        // `dt_dev_prepare_piece_cfa` shifts the CFA word by the ROI origin before the module runs
        // (develop/pixelpipe_hb.c:1318-1333); the capture's `piece->filters` is that shifted word,
        // and the stored skirt starts at `window - margin`.
        let origin = (win_x - margin, win_y - margin);
        ctx.filters = shift_dcraw_filters(ctx.filters, origin.0 as usize, origin.1 as usize);
        ctx.xtrans = shift_xtrans(&ctx.xtrans, origin.0 as usize, origin.1 as usize);

        let roi_in = Roi { x: 0, y: 0, width: in_w, height: in_h, scale: 1.0 };
        let roi_out = Roi { x: margin, y: margin, width: win_w, height: win_h, scale: 1.0 };
        let oidx = |j: i64, i: i64| -> usize { ((j - margin) * win_w + (i - margin)) as usize };
        let iidx = |j: i64, i: i64| -> usize { (j * in_w + i) as usize };

        // The port's cold-cache run: window-only chrominance, which is not the pipeline's.
        let mut cold = OpposedCache::cold();
        let mut got_cold = vec![0.0f32; n_out];
        process(&d, &ctx, &mut cold, &roi_in, &plane, &roi_out, &mut got_cold)
            .unwrap_or_else(|e| panic!("{}: {e}", c.name));

        // (1) copied lanes, tolerance 0 - independent of both unknowns, so no seeding.
        let mut copy_bad = 0usize;
        let mut clipped = 0usize;
        let mut first: Vec<String> = Vec::new();
        for j in margin + WINDOW_BORDER..margin + win_h - WINDOW_BORDER {
            for i in margin + WINDOW_BORDER..margin + win_w - WINDOW_BORDER {
                let inval = plane[iidx(j, i)];
                let colour = fcol(ctx.filters, &ctx.xtrans, j, i);
                if inval >= clip_threshold(&d, &ctx, colour) {
                    clipped += 1;
                    continue;
                }
                let out = want[oidx(j, i)];
                if got_cold[oidx(j, i)].to_bits() != out.to_bits() {
                    copy_bad += 1;
                    if first.len() < 6 {
                        first.push(format!("(row {j}, col {i}) copy {out:?} vs {:?}", got_cold[oidx(j, i)]));
                    }
                }
            }
        }
        assert_eq!(copy_bad, 0, "{}: {copy_bad} copied lanes differ {:#?}", c.name, first);

        // (2) the law. The corpus captures run the scene-referred workflow, where temperature
        // commits `DT_IOP_TEMP_D65_LATE` (temperature.c:1518, 1627) and so enables late
        // correction. That flag is not in the highlights fixture, so it is stated from the
        // workflow - and the Leica M10 confirms it: with the ratio applied the implied
        // chrominance collapses to a 1e-6 spread, with unit ratios it spreads by 3.5e-3.
        ctx.late_correction = true;
        let correction = ctx.correction();

        let mut implied: [Vec<f32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut lanes: [Vec<Lane>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut saturated = 0usize;
        for j in margin + WINDOW_BORDER..margin + win_h - WINDOW_BORDER {
            for i in margin + WINDOW_BORDER..margin + win_w - WINDOW_BORDER {
                let inval = plane[iidx(j, i)];
                let colour = fcol(ctx.filters, &ctx.xtrans, j, i);
                let out = want[oidx(j, i)];
                if inval < clip_threshold(&d, &ctx, colour) || out.to_bits() == inval.to_bits() {
                    continue;
                }
                let (sums, cnts) = neighbour_sums(&plane, in_w, in_h, &ctx, j, i);
                // `_calc_refavg` averages the raw neighbours, clipped ones included, so inside a
                // region where a reference colour is itself clipped the reference is pinned by
                // the clipping rather than by the scene. Those lanes are counted and kept out of
                // `lanes`, which feeds the ratio fit: a saturated reference carries no information
                // about the ratio.
                let saturated_reference = (0..4).any(|k| {
                    k != colour && cnts[k] > 0.0 && sums[k] / cnts[k] >= clip_threshold(&d, &ctx, k)
                });
                if saturated_reference {
                    saturated += 1;
                } else {
                    lanes[colour].push(Lane { sums, cnts, out });
                }
                implied[colour].push(out - reference_from(&sums, &cnts, &correction, colour));
            }
        }

        let mut spread = [f32::NAN; 3];
        for k in 0..3 {
            if implied[k].len() < 2 {
                continue;
            }
            let lo = implied[k].iter().cloned().fold(f32::INFINITY, f32::min);
            let hi = implied[k].iter().cloned().fold(f32::NEG_INFINITY, f32::max);
            spread[k] = hi - lo;
        }
        // The same spread with the saturated-reference lanes dropped, which is the direct test of
        // whether saturation alone explains a large spread. Reported, not asserted.
        let mut clean_spread = [f32::NAN; 3];
        for k in 0..3 {
            if lanes[k].len() < 2 {
                continue;
            }
            let v: Vec<f32> = lanes[k]
                .iter()
                .map(|l| l.out - reference_from(&l.sums, &l.cnts, &correction, k))
                .collect();
            let lo = v.iter().cloned().fold(f32::INFINITY, f32::min);
            let hi = v.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
            clean_spread[k] = hi - lo;
        }
        // Whether the capture determines the two channel ratios at all, as the best possible fit's
        // residual. Reported, never asserted: a large value is a property of the capture.
        let mut fit_rms = [f64::NAN; 3];
        for k in 0..3 {
            let sample: Vec<&Lane> = lanes[k].iter().collect();
            if let Some((rms, _chroma, _ra, _rb)) = best_fit(&sample, k) {
                fit_rms[k] = rms;
            }
        }

        // The Leica M10 is the one image whose chroma state the fixture set records, so it is the
        // one image where the law can be *asserted*: if the reference arithmetic were wrong, the
        // implied chrominance would not be a constant.
        if c.name.starts_with("leica_m10") {
            assert!(
                implied[1].len() >= 400,
                "leica: only {} green lanes, expected the full clipped set",
                implied[1].len()
            );
            assert!(
                spread[1] <= 1.0e-5,
                "leica: implied chrominance spreads {:.3e} over {} lanes, so the reference \
                 arithmetic does not match darktable's",
                spread[1],
                implied[1].len()
            );
        }

        // (3) with the pipeline's chrominance seeded, the port must agree on which lanes it
        // replaces, and - for the Leica - on their values. A lane whose `reference + chroma` lands
        // within the measured chroma spread of its own input may legitimately fall either side of
        // the `max`, so those are counted rather than scored.
        let mut seeded = cold.chroma;
        for k in 0..3 {
            if !implied[k].is_empty() {
                seeded[k] = median(&mut implied[k].clone());
            }
        }
        let mut warm = OpposedCache {
            chroma: seeded,
            clipped: true,
            hash: opposed_hash(ctx.piece_hash, d.clipper(), ctx.late_correction),
        };
        let mut got = vec![0.0f32; n_out];
        process(&d, &ctx, &mut warm, &roi_in, &plane, &roi_out, &mut got)
            .unwrap_or_else(|e| panic!("{}: {e}", c.name));

        let boundary = spread.iter().cloned().fold(0.0f32, |a, b| if b.is_nan() { a } else { a.max(b) });
        let mut class_bad = 0usize;
        let mut class_boundary = 0usize;
        let mut replaced = 0usize;
        let mut recon_exact = 0usize;
        let mut recon_bad = 0usize;
        let mut recon_max = 0i64;
        for j in margin + WINDOW_BORDER..margin + win_h - WINDOW_BORDER {
            for i in margin + WINDOW_BORDER..margin + win_w - WINDOW_BORDER {
                let inval = plane[iidx(j, i)];
                let (w, g) = (want[oidx(j, i)], got[oidx(j, i)]);
                if g.to_bits() != inval.to_bits() {
                    replaced += 1;
                }
                if (g.to_bits() != inval.to_bits()) != (w.to_bits() != inval.to_bits()) {
                    if (w - inval).abs() <= boundary {
                        class_boundary += 1;
                    } else {
                        class_bad += 1;
                        if first.len() < 6 {
                            first.push(format!("(row {j}, col {i}) in {inval:?} port {g:?} oracle {w:?}"));
                        }
                    }
                } else if c.name.starts_with("leica_m10") && w.to_bits() != inval.to_bits() {
                    if g.to_bits() == w.to_bits() {
                        recon_exact += 1;
                    } else {
                        recon_bad += 1;
                        recon_max = recon_max.max(ulp_delta(w, g).abs());
                    }
                }
            }
        }
        assert_eq!(
            class_bad, 0,
            "{}: {class_bad} lanes changed class {:#?}",
            c.name, first
        );
        if c.name.starts_with("leica_m10") {
            assert!(
                recon_max <= RECONSTRUCTION_ULPS,
                "leica: reconstructed residual {recon_max} ULP over {recon_bad} lanes \
                 ({recon_exact} exact)"
            );
        }

        if clipped > 0 {
            with_pixels += 1;
        }
        scored += 1;
        let b = |x: f32| if x.is_nan() { "n/a".to_string() } else { format!("{x:.1e}") };
        let f = |x: f64| if x.is_nan() { "n/a".to_string() } else { format!("{x:.1e}") };
        report.push_str(&format!(
            "  {name}: {clipped} clipped of {n_out}, {replaced} replaced | copy {copy_bad} bad | \
             class {class_bad} bad, {class_boundary} on the max boundary | \
             law spread ({}, {}, {}) | clean-lane spread ({}, {}, {}) over ({}, {}, {}) lanes \
             after dropping {saturated} saturated-reference lanes | fit rms ({}, {}, {})",
            b(spread[0]), b(spread[1]), b(spread[2]),
            b(clean_spread[0]), b(clean_spread[1]), b(clean_spread[2]),
            lanes[0].len(), lanes[1].len(), lanes[2].len(),
            f(fit_rms[0]), f(fit_rms[1]), f(fit_rms[2]),
            saturated = saturated,
            name = c.name,
        ));
        if recon_bad + recon_exact > 0 {
            report.push_str(&format!(
                " | rebuilt {recon_exact} exact, {recon_bad} differ, max {recon_max} ULP"
            ));
        }
        report.push_str(&format!(
            "\n      window-only chroma {:?}, seeded {:?}, recorded ratio {:?}\n",
            cold.chroma,
            [seeded[0], seeded[1], seeded[2]],
            [correction[0], correction[1], correction[2]],
        ));
    }
    assert_eq!(scored, 9, "image fixture set changed");
    assert_eq!(with_pixels, 3, "image fixtures with clipped pixels changed");
    println!(
        "gate 2: {scored} image windows; copied lanes and dispatch class exact at tolerance 0;\n\
         {with_pixels} have clipped pixels; the reconstruction is asserted only for the Leica M10 \
         (the one fixture whose chroma state is recorded)"
    );
    print!("{report}");
}

#[test]
fn active_lch_and_inpaint_replay_is_bit_identical() {
    // The upstream captures normalize the synthetic values a second time.
    // cref/replay.py MODE --active restores the sensor range and captures the
    // actual shipped TU output, with no changes to the original fixtures.
    let cref = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cref");
    let mut count = 0;
    for c in cases().into_iter().filter(|c| c.synthetic() && matches!(c.params().mode, mode::LCH | mode::INPAINT)) {
        let d = Data { params: c.params() };
        let ctx = c.ctx();
        let roi = Roi::new(0, 0, c.width(), c.height());
        let input = f32s(&cref.join(format!("{}.active.in.f32", c.name)));
        let want = f32s(&cref.join(format!("{}.active.out.f32", c.name)));
        let mut got = vec![0.0; roi.samples()];
        assert_eq!(input.len(), got.len());
        assert_eq!(want.len(), got.len());
        assert!(input.iter().zip(&want).any(|(a, b)| a.to_bits() != b.to_bits()));
        process(&d, &ctx, &mut OpposedCache::cold(), &roi, &input, &roi, &mut got).unwrap();
        let differing: Vec<_> = got.iter().zip(&want).enumerate()
            .filter(|(_, (a, b))| a.to_bits() != b.to_bits()).take(6).collect();
        assert!(differing.is_empty(), "{}: {:?}", c.name, differing);
        count += 1;
    }
    assert_eq!(count, 4);
}

#[test]
fn active_segmentation_candidate_replay() {
    let cref = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cref");
    let mut failures = Vec::new();
    let mut count=0;
    for c in cases().into_iter().filter(|c| c.params().mode == mode::SEGMENTS) {
    let d = Data { params: c.params() };
    let ctx = c.ctx();
    let roi = Roi::new(0, 0, c.width(), c.height());
    let input = f32s(&cref.join(format!("{}.active.in.f32", c.name)));
    let want = f32s(&cref.join(format!("{}.active{}.out.f32", c.name,
        if d.params.recovery != 0 && d.params.strength > 0.0 { ".1" } else { "" })));
    let mut got = vec![0.0; roi.samples()];
    assert_eq!(input.len(), got.len());
    assert_eq!(want.len(), got.len());

    process(&d, &ctx, &mut OpposedCache::cold(), &roi, &input, &roi, &mut got).unwrap();
    let differing: Vec<_> = got.iter().zip(&want).enumerate()
        .filter(|(_, (a,b))| a.to_bits()!=b.to_bits()).collect();
    if !differing.is_empty() { failures.push(format!("{}: {} differences: {:?}", c.name, differing.len(), &differing[..differing.len().min(6)])); }
    count+=1;
    }
    assert_eq!(count,38);
    assert!(failures.is_empty(), "{:#?}", failures);
}

#[test]
fn active_laplacian_replay() {
    let cref = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cref");
    let mut failures = Vec::new();
    let mut count=0;
    for c in cases().into_iter().filter(|c| c.params().mode == mode::LAPLACIAN) {
        let d = Data { params: c.params() };
        let ctx = c.ctx();
        let roi = Roi::new(0, 0, c.width(), c.height());
        let input = f32s(&cref.join(format!("{}.active.in.f32", c.name)));
        let want = f32s(&cref.join(format!("{}.active.out.f32", c.name)));
        let mut got = vec![0.0; roi.samples()];
        assert_eq!(input.len(), got.len());
        assert_eq!(want.len(), got.len());
        process(&d, &ctx, &mut OpposedCache::cold(), &roi, &input, &roi, &mut got).unwrap();
        let differing: Vec<_> = got.iter().zip(&want).enumerate()
            .filter(|(_, (a,b))| a.to_bits()!=b.to_bits()).collect();
        if !differing.is_empty() { failures.push(format!("{}: {} differences: {:?}", c.name, differing.len(), &differing[..differing.len().min(6)])); }
        count+=1;
    }
    assert_eq!(count,11);
    assert!(failures.is_empty(), "{:#?}", failures);
}
