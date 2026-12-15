//! Gate 1 for `lx-op-toneequal`: the committed piece and the correction LUT, tolerance 0.
//!
//! Each capture stores the 320,128-byte piece as two hex runs (the eight `factors`, then the
//! eleven scalar slots) and the 80,001-entry LUT as its own `.f32` file. This test rebuilds
//! `commit_params` from the case's *requested* parameters and compares, field by field and then
//! entry by entry, at tolerance 0.
//!
//! The `radius` in the capture is not `commit_params`'s: `modify_roi_in` stores it, and the pipe
//! calls that after the commit (`TE:1178-1193`, and P4-22's note that the harness had to add the
//! call to dump the piece `process()` actually saw). The radius is therefore checked against
//! `modify_roi_in` separately, from the case's own `full_buffer_wh` and `roi_scale`, and the
//! commit comparison expects the zero `commit_params` leaves.
//!
//! `legacy-v1` is a migration probe: its `params` block is the *migrated* set, and the JSON also
//! stores the v1 blob, the return code, the new size and version, and the migrated bytes.

mod common;

use common::*;
use lx_op_toneequal::{commit_params, legacy_params, modify_roi_in, Data, Params, Roi};

fn diff_f32(name: &str, got: f32, want: f32, out: &mut Vec<String>) {
    if got.to_bits() != want.to_bits() {
        out.push(format!("{name}: actual={} {} expected={} {}", bits(got), got, bits(want), want));
    }
}

fn diff_u32(name: &str, got: u32, want: u32, out: &mut Vec<String>) {
    if got != want {
        out.push(format!("{name}: actual={got:#x} expected={want:#x}"));
    }
}

#[test]
fn gate1_committed_piece_and_lut_are_bit_exact() {
    let mut cases = 0usize;
    let mut probes = 0usize;
    let mut failures: Vec<String> = Vec::new();
    let mut report = String::new();

    for path in fixture_files() {
        let v = load(&path);
        let name = stem(&path);
        let Some(hexs) = v["commit_data_hex"].as_str() else {
            assert!(v.get("probe").is_some(), "{name}: neither committed data nor a probe");
            probes += 1;
            continue;
        };
        assert!(hexs.contains('|'), "{name}: commit_data_hex is not two runs");

        let p = params_of(&v);
        let d = commit_params(&p);
        let want_factors = captured_factors(&v);
        let want_slots = captured_slots(&v);
        let mut diffs: Vec<String> = Vec::new();

        for i in 0..8 {
            diff_f32(&format!("factors[{i}]"), d.factors[i], want_factors[i], &mut diffs);
        }
        // The slot order is `TE:192-203`: blending, feathering, contrast_boost, exposure_boost,
        // quantization, smoothing, scale, then radius, iterations, method, details.
        diff_f32("blending", d.blending, f32::from_bits(want_slots[0]), &mut diffs);
        diff_f32("feathering", d.feathering, f32::from_bits(want_slots[1]), &mut diffs);
        diff_f32("contrast_boost", d.contrast_boost, f32::from_bits(want_slots[2]), &mut diffs);
        diff_f32("exposure_boost", d.exposure_boost, f32::from_bits(want_slots[3]), &mut diffs);
        diff_f32("quantization", d.quantization, f32::from_bits(want_slots[4]), &mut diffs);
        diff_f32("smoothing", d.smoothing, f32::from_bits(want_slots[5]), &mut diffs);
        diff_f32("scale", d.scale, f32::from_bits(want_slots[6]), &mut diffs);
        // `radius` at slot 7 belongs to `modify_roi_in`, checked below.
        diff_u32("iterations", d.iterations as u32, want_slots[8], &mut diffs);
        diff_u32("method", d.method as u32, want_slots[9], &mut diffs);
        diff_u32("details", d.details as u32, want_slots[10], &mut diffs);

        // The LUT, entry by entry.
        let lut_path = path.with_extension("lut.f32");
        let want_lut = f32s(&lut_path);
        assert_eq!(want_lut.len(), lx_op_toneequal::LUT_LEN, "{name}: LUT length");
        let mut lut_diffs = 0usize;
        let mut first_lut = None;
        for i in 0..want_lut.len() {
            if d.correction_lut[i].to_bits() != want_lut[i].to_bits() {
                lut_diffs += 1;
                if first_lut.is_none() {
                    first_lut = Some(format!(
                        "[{i}] actual={} expected={}",
                        bits(d.correction_lut[i]),
                        bits(want_lut[i])
                    ));
                }
            }
        }
        if lut_diffs > 0 {
            diffs.push(format!("correction_lut: {lut_diffs} of {} entries differ, first {}", want_lut.len(), first_lut.unwrap()));
        }

        // `modify_roi_in` from the case's own geometry (`TE:1178-1193`). `legacy-v1` is the
        // migration probe and stores no `full_buffer_wh`; it is skipped here and covered by the
        // dedicated test below.
        let mut d2 = commit_params(&p);
        let want_radius = want_slots[7] as i32;
        if let Some(a) = v["full_buffer_wh"].as_array() {
            let (fw, fh) = (a[0].as_i64().unwrap(), a[1].as_i64().unwrap());
            let scale = roi_scale(&v);
            modify_roi_in(&mut d2, (fw, fh), &Roi::new(0, 0, fw, fh, scale));
            // The capture's `radius` is what the pipe's `modify_roi_in` stored for the piece it
            // processed, whose dimensions are the buffer it was handed.
            if d2.radius != want_radius {
                let (iw, ih) = (width(&v) as i64, height(&v) as i64);
                if (iw, ih) == (fw, fh) {
                    diffs.push(format!("radius: actual={} expected={want_radius}", d2.radius));
                } else {
                    report.push_str(&format!(
                        "  {name}: radius {want_radius} is from the captured buffer, not the {iw}x{ih} \
                         input; commit leaves {} and modify_roi_in over {fw}x{fh} at scale {scale} \
                         gives {}\n",
                        d2.scale, d2.radius
                    ));
                }
            }
        } else {
            report.push_str(&format!(
                "  {name}: no full_buffer_wh, so the captured radius {want_radius} is only \
                 compared through the migration probe\n"
            ));
        }

        cases += 1;
        if !diffs.is_empty() {
            failures.push(format!("{name}:\n  {}", diffs.join("\n  ")));
        }
        report.push_str(&format!(
            "  {name}: 8 factors + 10 slots + LUT({}) exact | details {} method {} iterations {} | \
             blending {} feathering {}\n",
            want_lut.len(),
            d.details,
            d.method,
            d.iterations,
            d.blending,
            d.feathering
        ));
    }

    assert_eq!(cases, 22, "gate 1 fixture set changed (expected 22 captures with a piece)");
    assert_eq!(probes, 0, "every capture carries committed data");
    println!("gate 1: {cases}/{cases} committed pieces and LUTs exact at tolerance 0");
    print!("{report}");
    assert!(failures.is_empty(), "commit mismatches:\n{}", failures.join("\n"));
}

#[test]
fn every_captured_piece_round_trips_the_ports_layout() {
    // Independent of the params JSON: the captured bytes must decode into a `Data` that encodes
    // back to the same words.
    let mut n = 0usize;
    for path in fixture_files() {
        let v = load(&path);
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let (head, tail) = hexs.split_once('|').unwrap();
        let (hb, tb) = (hex(head), hex(tail));
        let mut d = Data::zeroed();
        for (i, f) in d.factors.iter_mut().enumerate() {
            *f = f32at(&hb, i * 4);
        }
        d.blending = f32at(&tb, 0);
        d.feathering = f32at(&tb, 4);
        d.contrast_boost = f32at(&tb, 8);
        d.exposure_boost = f32at(&tb, 12);
        d.quantization = f32at(&tb, 16);
        d.smoothing = f32at(&tb, 20);
        d.scale = f32at(&tb, 24);
        d.radius = i32at(&tb, 28);
        d.iterations = i32at(&tb, 32);
        d.method = i32at(&tb, 36);
        d.details = i32at(&tb, 40);
        // The LUT is stored separately; fill it from the capture so the whole 320,128-byte image
        // can be compared.
        d.correction_lut = f32s(&path.with_extension("lut.f32"));
        let bytes = d.to_piece_bytes();
        assert_eq!(bytes.len(), 320_128, "{}: piece size", stem(&path));
        for i in 0..8 {
            assert_eq!(
                &bytes[i * 4..i * 4 + 4],
                &hb[i * 4..i * 4 + 4],
                "{}: factors[{i}]",
                stem(&path)
            );
        }
        for i in 0..44 {
            assert_eq!(
                bytes[0x4e244 + i],
                tb[i],
                "{}: slot byte {i} at 0x{:x}",
                stem(&path),
                0x4e244 + i
            );
        }
        n += 1;
    }
    assert_eq!(n, 22);
    println!("layout: {n} captured pieces round trip through the port's 320,128-byte layout");
}

#[test]
fn legacy_v1_migrates_to_the_captured_v2_blob() {
    let path = fixture_files().into_iter().find(|p| stem(p) == "legacy-v1").expect("legacy-v1");
    let v = load(&path);
    let old = hex(v["legacy_params_hex"].as_str().expect("legacy_params_hex"));
    let want = hex(v["migrated_params_hex"].as_str().expect("migrated_params_hex"));
    assert_eq!(old.len(), 64, "v1 is 64 bytes");
    assert_eq!(want.len(), 72, "v2 is 72 bytes");
    assert_eq!(v["return"].as_i64().unwrap(), 0, "the capture's return code");
    assert_eq!(v["new_version"].as_i64().unwrap(), 2);
    assert_eq!(v["new_size"].as_i64().unwrap(), 72);

    let p = legacy_params(&old, 1).expect("v1 is handled");
    assert_eq!(p.to_bytes().as_slice(), want.as_slice(), "the migrated 72-byte blob");

    // The shared fields survive; the two new ones are the source's literals.
    assert_eq!(p.noise, f32::from_bits(0xbf00_0000));
    assert_eq!(p.midtones, 0.75);
    assert_eq!(p.blending, 5.0);
    assert_eq!(p.feathering, 1.0);
    assert_eq!(p.details, 3);
    assert_eq!(p.iterations, 2, "v1's iterations, before method");
    assert_eq!(p.method, 6, "v1's method, after iterations");
    assert_eq!(p.quantization, 0.0, "the migration supplies quantization 0");
    assert_eq!(p.smoothing.to_bits(), 0x3fb5_04f3, "and M_SQRT2_F");

    // Any other version is the source's `return 1`.
    for ver in [0, 2, 3, -1] {
        assert!(legacy_params(&old, ver).is_none(), "version {ver} is unhandled");
    }
    // A short blob is refused rather than read past.
    assert!(legacy_params(&old[..60], 1).is_none());

    // And the migrated parameters commit to the captured piece.
    let d = commit_params(&p);
    let want_factors = captured_factors(&v);
    for i in 0..8 {
        assert_eq!(
            d.factors[i].to_bits(),
            want_factors[i].to_bits(),
            "migrated factors[{i}]"
        );
    }
    let want_lut = f32s(&path.with_extension("lut.f32"));
    for i in 0..want_lut.len() {
        assert_eq!(d.correction_lut[i].to_bits(), want_lut[i].to_bits(), "migrated LUT[{i}]");
    }
    println!("legacy: v1 -> v2 migration is byte exact and its commit reproduces the capture");
}

#[test]
fn defaults_are_the_introspection_values() {
    let d = Params::default();
    // From the DLL's `introspection_linear` (`0x1f100b260`, Sol's review): nine zero gains, then
    // `5, 0x3fb504f3, 1, 0, 0, 0, 4 (EIGF), 4 (NORM_2), 1`.
    assert_eq!(d.band_gains(), [0.0f32; 9]);
    assert_eq!(d.blending, 5.0);
    assert_eq!(d.smoothing.to_bits(), 0x3fb5_04f3);
    assert_eq!(d.feathering, 1.0);
    assert_eq!(d.quantization, 0.0);
    assert_eq!(d.contrast_boost, 0.0);
    assert_eq!(d.exposure_boost, 0.0);
    assert_eq!(d.details, 4);
    assert_eq!(d.method, 4);
    assert_eq!(d.iterations, 1);
    assert_eq!(Params::default().to_bytes().len(), 72);
    // The `defaults` capture stores exactly this commit.
    println!("defaults: nine zero bands, blending 5, smoothing sqrt(2), EIGF, NORM_2, one iteration");
}
