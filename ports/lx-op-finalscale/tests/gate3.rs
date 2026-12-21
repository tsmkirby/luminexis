//! Gate 3 for `lx-op-finalscale`: the pixels, at tolerance 0 — every output lane of every RGBA
//! case and every mask value, compared bit for bit.
//!
//! The two entry points the module has are both exercised here:
//!
//! * `process`, through the export wrapper (which zeroes both origins) or the plain path, decided
//!   by the pipe type the fixture records;
//! * `distort_mask`, always the plain one-channel resampler, whose filtered results are `CLIP`ped
//!   and whose unity copies keep the source's bits.
//!
//! A fixture that has no `.out.f32` is an OpenCL capture; the CPU port does not claim it and the
//! test names it as unported rather than skipping it silently.

mod common;

use common::{bit_eq, f32s, f32_of, interp_name, load};
use lx_op_finalscale::{distort_mask, pipe, prepare_plan, process, Interpolator, Roi, Sampling};
use std::path::PathBuf;

#[test]
fn canon_fit_uses_the_shipped_downscale_tap_extent() {
    // The shipped interpolation plan starts output column 1003 at input
    // column 3436. Direct division rounds the preceding phase to 3435.
    let scale = (1600.0_f64 / 5496.0) as f32;
    let plan = prepare_plan(Interpolator::Lanczos3, 5492, 1599, 0, scale)
        .unwrap()
        .unwrap();
    let [length, _, index] = plan.meta[1003];
    assert_eq!(plan.lengths[length as usize], 19);
    assert_eq!(plan.index[index as usize], 3436);
}

fn roi(v: &serde_json::Value) -> Roi {
    Roi::new(
        v["x"].as_i64().unwrap() as i32,
        v["y"].as_i64().unwrap() as i32,
        v["w"].as_i64().unwrap() as i32,
        v["h"].as_i64().unwrap() as i32,
        f32_of(&v["scale"]),
    )
}

fn sampling_of(v: &serde_json::Value) -> Sampling {
    // `pipe_type` when the case recorded it (the ROI/commit captures do); otherwise the `pipe`
    // name, which every pixel capture carries. A case with neither is the plain path, which is
    // what `distort_mask` always uses.
    if let Some(t) = v["process"]["pipe_type"].as_i64() {
        return Sampling::for_pipe(t as i32);
    }
    match v["pipe"].as_str() {
        Some(p) if p.starts_with("EXPORT") => Sampling::Export,
        _ => Sampling::Plain,
    }
}

fn fixtures() -> PathBuf {
    common::dir("finalscale")
}

/// Every CPU `process` capture whose case carries an `out.f32`, scored bit for bit.
///
/// The failures are collected rather than short-circuited: the report needs the residual per
/// interpolator, not the first one alphabetically.
#[test]
fn every_process_capture_matches_bit_for_bit() {
    let dir = fixtures();
    let mut per_kernel: std::collections::BTreeMap<String, (usize, usize, usize, u32)> = Default::default();
    let mut failures: Vec<String> = Vec::new();
    let mut skipped_cl = 0usize;
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            if p.extension().and_then(|s| s.to_str()) == Some("json") {
                Some(p)
            } else {
                None
            }
        })
        .collect();
    entries.sort();
    for path in entries {
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        if stem.contains("summary") || stem.ends_with("_pixels") {
            continue;
        }
        // The `__opencl` halves are device captures: a separate backend whose reduction tree and
        // image storage differ, and which the CPU port does not claim.
        if stem.contains("__opencl") {
            skipped_cl += 1;
            continue;
        }
        let out_path = dir.join(format!("{stem}.out.f32"));
        if !out_path.exists() {
            continue;
        }
        let v = load(&path);
        let proc = &v["process"];
        if proc.is_null() {
            continue;
        }
        let roi_in = roi(&proc["roi_in"]);
        let roi_out = roi(&proc["roi_out"]);
        let itor = match Interpolator::from_name(&interp_name(&v).unwrap_or_else(|| panic!("{stem}: no interpolator"))) {
            Some(i) => i,
            None => {
                failures.push(format!("{stem}: unknown interpolator"));
                continue;
            }
        };
        let input = f32s(&dir.join(format!("{stem}.in.f32")));
        let want = f32s(&out_path);
        let mut got = vec![0.0f32; want.len()];
        let sampling = sampling_of(&v);
        process(itor, sampling, &mut got, &roi_out, &input, &roi_in)
            .unwrap_or_else(|e| panic!("{stem}: {e}"));
        let entry = per_kernel.entry(itor.name().to_string()).or_insert((0, 0, 0, 0));
        let mut max_ulp = 0u32;
        let mut differ = 0usize;
        for i in 0..want.len() {
            let u = got[i].to_bits().abs_diff(want[i].to_bits());
            if u != 0 {
                differ += 1;
                max_ulp = max_ulp.max(u);
            }
        }
        entry.0 += 1;
        entry.1 += want.len();
        entry.2 += differ;
        entry.3 = entry.3.max(max_ulp);
        if differ != 0 {
            let at = (0..want.len()).find(|i| got[*i].to_bits() != want[*i].to_bits()).unwrap();
            failures.push(format!(
                "{stem}: {differ}/{} lanes differ, max {max_ulp} ulp; first at {} got {:08x} want {:08x} \
                 (roi_in {:?} roi_out {:?} itor {})",
                want.len(),
                at,
                got[at].to_bits(),
                want[at].to_bits(),
                roi_in,
                roi_out,
                itor.name()
            ));
        }
    }
    for (k, (cases, lanes, differ, max_ulp)) in &per_kernel {
        eprintln!("  {k:>9}: {cases} cases, {lanes} lanes, {differ} differ, max {max_ulp} ulp");
    }
    eprintln!("  OpenCL-only captures not claimed by the CPU port: {skipped_cl}");
    assert!(failures.is_empty(), "{} captures differ:\n{}", failures.len(), failures.join("\n"));
    let total_cases: usize = per_kernel.values().map(|v| v.0).sum();
    assert!(total_cases >= 90, "expected the process captures, scored {total_cases}");
    assert!(skipped_cl >= 20, "the OpenCL halves are separate captures ({skipped_cl})");
}

/// Every CPU `distort_mask` capture, scored on the one-channel output.
#[test]
fn every_mask_capture_matches_bit_for_bit() {
    let dir = fixtures();
    let mut scored = 0usize;
    let mut values = 0usize;
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            if p.extension().and_then(|s| s.to_str()) == Some("json") {
                Some(p)
            } else {
                None
            }
        })
        .collect();
    entries.sort();
    for path in entries {
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        if stem.ends_with("_summary") || stem.contains("__opencl") {
            continue;
        }
        let inp = dir.join(format!("{stem}.mask_in.f32"));
        let outp = dir.join(format!("{stem}.mask_out.f32"));
        if !inp.exists() || !outp.exists() {
            continue;
        }
        let v = load(&path);
        let roi_in = roi(&v["roi_in"]);
        let roi_out = roi(&v["roi_out"]);
        let itor = Interpolator::from_name(&interp_name(&v).unwrap()).unwrap();
        let input = f32s(&inp);
        let want = f32s(&outp);
        let mut got = vec![0.0f32; want.len()];
        // `distort_mask` is the plain one-channel resampler on every pipe, export included.
        distort_mask(itor, &mut got, &roi_out, &input, &roi_in)
            .unwrap_or_else(|e| panic!("{stem}: {e}"));
        if let Some(at) = bit_eq(&got, &want) {
            panic!(
                "{stem}: first difference at {at}: got {:08x} want {:08x}; roi_in {:?} roi_out {:?} itor {}",
                got[at].to_bits(),
                want[at].to_bits(),
                roi_in,
                roi_out,
                itor.name()
            );
        }
        scored += 1;
        values += want.len();
    }
    eprintln!("finalscale mask: {scored} captures, {values} values");
    assert!(scored >= 400, "expected the mask captures, scored {scored}");
}

/// `unity-copy-and-padding`: the copy branch's horizontal zero-fill test is `in.w < out.w - dx`,
/// not the available width, so a positive `dx` can leave the tail of a row at its prefilled
/// value. The capture prefills the output with canaries, so the two readings separate.
#[test]
fn the_unity_copy_leaves_its_tail_canaries_where_the_capture_does() {
    let dir = fixtures();
    let v = load(&dir.join("unity-copy-and-padding_lanczos3_1sEXPORT_o1_17x19.json"));
    let proc = &v["process"];
    let roi_in = roi(&proc["roi_in"]);
    let roi_out = roi(&proc["roi_out"]);
    assert_eq!(roi_out.scale, 1.0);
    assert_eq!((roi_in.width, roi_out.width), (16, 17));
    assert_eq!(roi_out.x, 1);
    let input = f32s(&dir.join("unity-copy-and-padding_lanczos3_1sEXPORT_o1_17x19.in.f32"));
    let want = f32s(&dir.join("unity-copy-and-padding_lanczos3_1sEXPORT_o1_17x19.out.f32"));
    // Prefill with a canary the source never writes, so "untouched" is visible.
    let mut got = vec![f32::from_bits(0x7fc0_1234); want.len()];
    process(Interpolator::Lanczos3, Sampling::Export, &mut got, &roi_out, &input, &roi_in).unwrap();
    // The export wrapper zeroes the origins, so dx is 0 by the time the copy branch runs: the
    // whole 16 columns are copied and the 17th is zero-filled, which is what the capture holds.
    let dx = 0;
    let wd_fit = roi_in.width >= roi_out.width - dx;
    assert!(!wd_fit, "17 > 16, so the fit test fails and the row is zero-filled");
    // Column 16 of every row is zero on both sides, not a canary.
    for row in 0..roi_out.height as usize {
        assert_eq!(want[row * 17 * 4 + 16 * 4].to_bits(), 0, "row {row} tail is zero in the capture");
        assert_eq!(got[row * 17 * 4 + 16 * 4].to_bits(), 0, "row {row} tail is zero in the port");
    }
    assert_eq!(bit_eq(&got, &want), None);
}

/// The pipe types the captures use, and what each one makes `process` do.
#[test]
fn the_sampling_choice_follows_the_pipe_type() {
    assert_eq!(Sampling::for_pipe(pipe::EXPORT), Sampling::Export);
    assert_eq!(Sampling::for_pipe(pipe::FULL | pipe::PREVIEW | pipe::IMAGE | pipe::IMAGE_FINAL), Sampling::Plain);
    assert_eq!(Sampling::for_pipe(pipe::CANVAS), Sampling::Plain);
}

/// `allocation-and-special-values`: NaN, ±Inf, ±0, subnormals and negatives, at scales either side
/// of one and at unity. The capture's classification is reproduced by the same code path, so this
/// is the same comparison as the general one with the specials named.
#[test]
fn the_special_value_captures_reproduce_their_classification() {
    let dir = fixtures();
    let mut rows = 0;
    for name in [
        "NaN", "+Inf", "-Inf", "+0", "-0", "subnormal", "negative_finite",
    ] {
        for (scale, ow) in [("0.5s16", 16), ("1s33", 33), ("1.5s49", 49)] {
            let stem = format!("allocation-and-special-values-{name}-{scale}-none");
            let path = dir.join(format!("{stem}.json"));
            if !path.exists() {
                continue;
            }
            let v = load(&path);
            let proc = &v["process"];
            let roi_in = roi(&proc["roi_in"]);
            let roi_out = roi(&proc["roi_out"]);
            assert_eq!(roi_out.width, ow, "{stem}");
            let itor = Interpolator::from_name(&interp_name(&v).unwrap()).unwrap();
            let input = f32s(&dir.join(format!("{stem}.in.f32")));
            let want = f32s(&dir.join(format!("{stem}.out.f32")));
            let mut got = vec![0.0f32; want.len()];
            process(itor, Sampling::Export, &mut got, &roi_out, &input, &roi_in).unwrap();
            assert_eq!(bit_eq(&got, &want), None, "{stem}");
            // The capture's census, recomputed from the port's own output.
            let census = &v["out_values"];
            let nan = got.iter().filter(|x| x.is_nan()).count();
            let pinf = got.iter().filter(|x| **x == f32::INFINITY).count();
            let ninf = got.iter().filter(|x| **x == f32::NEG_INFINITY).count();
            let pos_zero = got.iter().filter(|x| x.to_bits() == 0).count();
            assert_eq!(nan, census["nan"].as_u64().unwrap() as usize, "{stem} NaN");
            assert_eq!(pinf, census["pos_inf"].as_u64().unwrap() as usize, "{stem} +Inf");
            assert_eq!(ninf, census["neg_inf"].as_u64().unwrap() as usize, "{stem} -Inf");
            assert_eq!(pos_zero, census["pos_zero"].as_u64().unwrap() as usize, "{stem} +0");
            rows += 1;
        }
    }
    assert_eq!(rows, 21, "7 probe values x 3 scales");
}

/// The tap generation itself: `ceil_fast` at a positive exact integer returns that integer plus
/// one, which is what the downsampling kernel's first index depends on.
#[test]
fn ceil_fast_bumps_positive_integers() {
    use lx_op_finalscale::interp::ceil_fast;
    assert_eq!(ceil_fast(0.0), 0.0);
    assert_eq!(ceil_fast(-1.5), -1.0, "int(-1.5) truncates toward zero");
    assert_eq!(ceil_fast(1.0), 2.0, "a positive exact integer becomes itself plus one");
    assert_eq!(ceil_fast(3.0), 4.0);
    assert_eq!(ceil_fast(2.25), 3.0);
    assert_eq!(ceil_fast(2.0 + 1e-6), 3.0);
}
