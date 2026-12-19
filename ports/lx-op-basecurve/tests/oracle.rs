use lx_op_basecurve::{
    commit_params, process, Node, Params, MAXNODES, MONOTONE_HERMITE, TABLE_LEN,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\basecurve";

/// Fixtures the capture contract itself classes as undefined output: the LUT is
/// left unwritten by a failed `CurveDataSample`, so `commit_params` reads a heap
/// buffer's leftovers (`synthetic__duplicate-node-diagnostic`). Only the fields
/// the source still writes are asserted for it; see the result file.
const UNDEFINED_LUT: &[&str] = &["synthetic__duplicate-node-diagnostic"];

fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    // JSON carries the value as a double; narrow it to f32 as the harness did.
    v.as_f64().unwrap() as f32
}

fn bits(x: f32) -> String {
    format!("0x{:08x}", x.to_bits())
}

fn params(v: &Value) -> Params {
    let mut p = Params::default();
    for ch in 0..3 {
        let n = v[format!("basecurve_nodes[{ch}]")].as_i64().unwrap_or(0);
        p.basecurve_nodes[ch] = n as i32;
        p.basecurve_type[ch] = v[format!("basecurve_type[{ch}]")].as_i64().unwrap_or(0) as i32;
        for k in 0..MAXNODES {
            let x = v.get(format!("basecurve[{ch}][{k}].x")).map(fnum).unwrap_or(0.0);
            let y = v.get(format!("basecurve[{ch}][{k}].y")).map(fnum).unwrap_or(0.0);
            p.basecurve[ch][k] = Node { x, y };
        }
    }
    p.exposure_fusion = v["exposure_fusion"].as_i64().unwrap() as i32;
    p.exposure_stops = fnum(&v["exposure_stops"]);
    p.exposure_bias = fnum(&v["exposure_bias"]);
    p.preserve_colors = v["preserve_colors"].as_i64().unwrap() as i32;
    p
}

fn read_f32(p: &Path) -> Vec<f32> {
    let b = fs::read(p).unwrap();
    assert_eq!(b.len() % 4, 0, "{}", p.display());
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn ordered(x: f32) -> u32 {
    let b = x.to_bits();
    if b & 0x8000_0000 != 0 {
        !b
    } else {
        b | 0x8000_0000
    }
}

fn fixtures() -> Vec<(String, PathBuf)> {
    let dir = PathBuf::from(FIXTURES);
    let mut out = dir
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .map(|p| {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            (stem, p)
        })
        .collect::<Vec<_>>();
    out.sort();
    out
}

/// Gate 1: `commit_params` against every fixture's `commit_data`, including the
/// 65536-entry LUT.
#[test]
fn commit_data_is_bit_exact() {
    let dir = PathBuf::from(FIXTURES);
    let mut checked = 0usize;
    let mut mismatches = Vec::new();
    for (stem, meta) in fixtures() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let actual = commit_params(&params(&v["params"]));
        let cd = &v["commit_data"];

        let mut n = 0usize;
        let ty = cd["basecurve_type"].as_i64().unwrap() as i32;
        let nodes = cd["basecurve_nodes"].as_i64().unwrap() as i32;
        if actual.basecurve_type != ty {
            mismatches.push(format!("{stem}.basecurve_type: {} vs {}", actual.basecurve_type, ty));
            n += 1;
        }
        if actual.basecurve_nodes != nodes {
            mismatches.push(format!("{stem}.basecurve_nodes: {} vs {}", actual.basecurve_nodes, nodes));
            n += 1;
        }

        for (i, c) in cd["unbounded_coeffs"].as_array().unwrap().iter().enumerate() {
            // The fit is derived from the LUT, so for a case whose LUT was never
            // written the expectation carries the s4 heap's leftovers.
            if UNDEFINED_LUT.contains(&stem.as_str()) {
                continue;
            }
            let want = fnum(c);
            if actual.unbounded_coeffs[i].to_bits() != want.to_bits() {
                mismatches.push(format!(
                    "{stem}.unbounded_coeffs[{i}]: actual={} {} expected={} {}",
                    bits(actual.unbounded_coeffs[i]),
                    actual.unbounded_coeffs[i],
                    bits(want),
                    want
                ));
                n += 1;
            }
        }

        if !UNDEFINED_LUT.contains(&stem.as_str()) {
            let want = read_f32(&dir.join(format!("{stem}.lut.f32")));
            assert_eq!(want.len(), TABLE_LEN, "{stem} lut length");
            let mut lut_diffs = 0usize;
            let mut first = None;
            for (i, &w) in want.iter().enumerate() {
                if actual.table[i].to_bits() != w.to_bits() {
                    lut_diffs += 1;
                    if first.is_none() {
                        first = Some((i, actual.table[i], w));
                    }
                }
            }
            if lut_diffs != 0 {
                let (i, a, w) = first.unwrap();
                mismatches.push(format!(
                    "{stem}.table: {lut_diffs} entries differ, first at {i}: actual={} {} expected={} {}",
                    bits(a),
                    a,
                    bits(w),
                    w
                ));
                n += 1;
            }
        }

        if UNDEFINED_LUT.contains(&stem.as_str()) {
            eprintln!("{stem}: {n} field diffs (coeffs and table skipped: not written by the source)");
        } else {
            eprintln!("{stem}: {n} field diffs");
        }
        checked += 1;
    }
    assert!(mismatches.is_empty(), "commit data mismatches:\n{}", mismatches.join("\n"));
    assert_eq!(checked, fixtures().len());
}

/// Gate 2: compare every defined pixel lane by raw bit pattern.
/// The duplicate-node probe has undefined RGB due to a failed LUT sample;
/// its alpha and the defined commit fields are still checked at tolerance zero.
#[test]
fn pixel_oracle_is_bit_exact() {
    let dir = PathBuf::from(FIXTURES);
    let profile = lx_op_basecurve::rec2020_profile();
    let mut failures = Vec::new();
    for (stem, meta) in fixtures() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let par = params(&v["params"]);
        let d = commit_params(&par);

        let w = v["w"].as_u64().unwrap() as usize;
        let h = v["h"].as_u64().unwrap() as usize;
        let scale = fnum(&v["roi_scale"]);
        let iscale = fnum(&v["iscale"]);
        let input = read_f32(&dir.join(format!("{stem}.in.f32")));
        let expected = read_f32(&dir.join(format!("{stem}.out.f32")));
        let npixels = w * h;
        assert_eq!(input.len(), npixels * 4, "{stem} input length");
        assert_eq!(expected.len(), input.len(), "{stem} output length");

        let mut actual = vec![0.0f32; input.len()];
        process(&d, &input, w, h, scale, iscale, Some(&profile), &mut actual);

        let (mut max_abs, mut max_ulp, mut worst) = (0.0f32, 0u32, 0usize);
        let mut alpha_ulp = 0u32;
        let mut bad_lanes = 0usize;
        for (i, (&a, &b)) in actual.iter().zip(&expected).enumerate() {
            if a.to_bits() == b.to_bits() { continue; }
            let u = ordered(a).abs_diff(ordered(b));
            if i % 4 == 3 {
                alpha_ulp = alpha_ulp.max(u);
                continue;
            }
            if UNDEFINED_LUT.contains(&stem.as_str()) {
                continue;
            }
            bad_lanes += 1;
            let e = (a - b).abs();
            if e > max_abs || (e == max_abs && u > max_ulp) {
                max_abs = e;
                worst = i;
            }
            max_ulp = max_ulp.max(u);
        }
        eprintln!(
            "{stem}: max_abs={max_abs:.9e} max_ulp={max_ulp} worst_pixel={} channel={} \
             expected={} actual={} alpha_ulp={alpha_ulp} lanes={bad_lanes}",
            worst / 4,
            worst % 4,
            expected[worst],
            actual[worst]
        );
        if UNDEFINED_LUT.contains(&stem.as_str()) {
            eprintln!("{stem}: RGB undefined (CurveDataSample failed); alpha checked");
        }
        if bad_lanes != 0 || alpha_ulp != 0 {
            failures.push(format!(
                "{stem}: max_abs={max_abs:.9e} max_ulp={max_ulp} worst pixel {} channel {} \
                 expected={} actual={} alpha_ulp={alpha_ulp} lanes={bad_lanes}",
                worst / 4,
                worst % 4,
                expected[worst],
                actual[worst]
            ));
        }
    }
    assert!(failures.is_empty(), "pixel oracle mismatches:\n{}", failures.join("\n"));
}

/// The alpha lane, in isolation: every fixture, exact, including the fusion cases
/// and the undefined-LUT probe. `process` copies lane 3 verbatim on every path
/// (`basecurve.c:1009,1045,1342`), so this must stay green regardless of the RGB
/// residual reported by `pixel_oracle_is_bit_exact`.
#[test]
fn alpha_lane_is_bit_exact() {
    let dir = PathBuf::from(FIXTURES);
    let profile = lx_op_basecurve::rec2020_profile();
    let mut failures = Vec::new();
    for (stem, meta) in fixtures() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let d = commit_params(&params(&v["params"]));
        let w = v["w"].as_u64().unwrap() as usize;
        let h = v["h"].as_u64().unwrap() as usize;
        let input = read_f32(&dir.join(format!("{stem}.in.f32")));
        let expected = read_f32(&dir.join(format!("{stem}.out.f32")));
        let mut actual = vec![0.0f32; input.len()];
        process(
            &d,
            &input,
            w,
            h,
            fnum(&v["roi_scale"]),
            fnum(&v["iscale"]),
            Some(&profile),
            &mut actual,
        );
        let bad = (0..w * h)
            .filter(|k| actual[k * 4 + 3].to_bits() != expected[k * 4 + 3].to_bits())
            .count();
        if bad != 0 {
            failures.push(format!("{stem}: {bad} alpha lanes differ of {}", w * h));
        }
    }
    assert!(failures.is_empty(), "alpha lane mismatches:\n{}", failures.join("\n"));
}

/// Reproducible residual table for the escalation report: the same numbers the
/// result file quotes, printed rather than asserted. This is the measurement that
/// gate 2's failure is based on, kept separate so the strict gate stays strict.
#[test]
fn fusion_residual_table() {
    let dir = PathBuf::from(FIXTURES);
    let profile = lx_op_basecurve::rec2020_profile();
    let (mut total_cases, mut exact_cases) = (0usize, 0usize);
    for (stem, meta) in fixtures() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let d = commit_params(&params(&v["params"]));
        let w = v["w"].as_u64().unwrap() as usize;
        let h = v["h"].as_u64().unwrap() as usize;
        let input = read_f32(&dir.join(format!("{stem}.in.f32")));
        let expected = read_f32(&dir.join(format!("{stem}.out.f32")));
        let mut actual = vec![0.0f32; input.len()];
        process(
            &d,
            &input,
            w,
            h,
            fnum(&v["roi_scale"]),
            fnum(&v["iscale"]),
            Some(&profile),
            &mut actual,
        );
        let mut max_ulp = 0u32;
        let mut lanes = 0usize;
        for (i, (&a, &b)) in actual.iter().zip(&expected).enumerate() {
            if i % 4 == 3 {
                continue;
            }
            if a.to_bits() == b.to_bits() { continue; }
            let u = ordered(a).abs_diff(ordered(b));
            if u != 0 {
                lanes += 1;
            }
            max_ulp = max_ulp.max(u);
        }
        total_cases += 1;
        if max_ulp == 0 {
            exact_cases += 1;
        }
        eprintln!(
            "RESIDUAL {stem} fusion={} max_ulp={max_ulp} lanes={lanes} of {}",
            v["commit_data"]["exposure_fusion"].as_i64().unwrap(),
            w * h * 3
        );
    }
    eprintln!("RESIDUAL SUMMARY exact {exact_cases} / {total_cases}");
}

/// The duplicate-node fixture fails `CurveDataSample`; what is defined is that
/// the module keeps going (commit returns, no panic) and that alpha is copied.
#[test]
fn undefined_lut_case_still_copies_alpha() {
    let dir = PathBuf::from(FIXTURES);
    let stem = "synthetic__duplicate-node-diagnostic";
    let v: Value = serde_json::from_slice(&fs::read(dir.join(format!("{stem}.json"))).unwrap()).unwrap();
    // The type is monotone Hermite and two nodes share x = 0.5, so
    // `monotone_hermite_set` rejects the knots and `CurveDataSample` returns
    // CT_ERROR before it writes a sample.
    assert_eq!(v["commit_data"]["basecurve_type"].as_i64().unwrap(), MONOTONE_HERMITE as i64);
    let d = commit_params(&params(&v["params"]));
    assert!(d.table.iter().all(|&x| x == 0.0), "a failed sample leaves a zero table here");

    let input = read_f32(&dir.join(format!("{stem}.in.f32")));
    let expected = read_f32(&dir.join(format!("{stem}.out.f32")));
    let mut actual = vec![0.0f32; input.len()];
    process(
        &d,
        &input,
        v["w"].as_u64().unwrap() as usize,
        v["h"].as_u64().unwrap() as usize,
        1.0,
        1.0,
        Some(&lx_op_basecurve::rec2020_profile()),
        &mut actual,
    );
    let alpha_bad = (0..input.len() / 4)
        .filter(|k| actual[k * 4 + 3].to_bits() != expected[k * 4 + 3].to_bits())
        .count();
    assert_eq!(alpha_bad, 0, "alpha lane must be copied verbatim");
}
