//! Gate 1 for `lx-op-colorout`: the params, both legacy migrations, the framework's history
//! decisions, the built-in colourants, the matrix inverse, the extrapolation fit and every shaper
//! table, at tolerance 0.
//!
//! # The `-ffast-math` lowerings this gate pins
//!
//! The shipped build is the oracle (`docs/PORTING.md`). Four facts came out of evidence rather than
//! from the source text, and all four are reproduced:
//!
//! * the builder's colourants are the **f64** RGB→XYZ matrix lcms computes, cast to f32
//!   (`cmsReadTag` of a profile darktable has just built in memory does not present the s15.16
//!   values a round-trip through a file would);
//! * the shaper's input is `k * (1/(lutsize-1))`, because `-ffast-math` folds the division. The
//!   two readings differ on 284 of 65536 rows for the sRGB curve, and `builtins-*i0.lut.f32` is
//!   the file that decides it;
//! * `dt_iop_estimate_exp`'s per-term `logf(y/y0) / logf(x/x0)` is a **reciprocal multiply**, which
//!   is `0x3ee1ae78` for sRGB against `0x3ee1ae79` divided (P4-45, from the recorded triples);
//! * the PQ and HLG sampling grid is `(float)i * (1.0f/4095.0f)`, and `_HLG_fct`'s `(e - C)` is
//!   reassociated — together these close the 12-row and 11-row TRC residuals P4-41 measured
//!   (P4-45, from the `-fdump-tree-optimized` of the shipped `common/colorspaces.c`).

mod common;

use common::{bits_of, dir, f32s, load, recorded_fit, recorded_inverse};
use lx_op_colorout::{
    builtin_colorants, builtin_curve, builtin_spec, estimate_unbounded, history_row, legacy_params,
    mat3sseinv_pad, profile_types_with_fixtures, reversed_shaper, CurveSpec, HistoryDecision, Intent,
    Migration, Params, ParamsV3, ParamsV4, ProfileType, LUT_SAMPLES, MODULE_VERSION,
};
use std::collections::BTreeMap;

#[test]
fn params_are_520_bytes_with_the_intent_at_516() {
    let mut p = Params { profile_type: 1, filename: [0; 512], intent: 3 };
    p.set_filename("x.icc");
    assert_eq!(p.to_bytes().len(), 520);
    assert_eq!(Params::from_bytes(&p.to_bytes()), Some(p));
}

/// Every `builtins-*i0` case: the padded inverse and the fit triple, compared bit for bit.
///
/// P4-45 re-captured these with the bridge's layout fixed, so this is now the module's own
/// `d->cmatrix` (sixteen entries, the padding included) and its own `d->unbounded_coeffs` (nine
/// entries) rather than the mis-read window P4-41 had to work around.
#[test]
fn every_builtin_matrix_and_fit_matches_the_capture() {
    let d = dir();
    let mut rows = 0;
    let mut fitted = 0;
    let mut names: BTreeMap<i32, usize> = BTreeMap::new();
    for entry in std::fs::read_dir(&d).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("builtins-t") || !name.ends_with("i0.json") {
            continue;
        }
        let v = load(&path);
        let t = v["piece"]["type"].as_i64().unwrap() as i32;
        let Some(kind) = ProfileType::from_i32(t) else { continue };
        let Some(colorants) = builtin_colorants(kind) else {
            // A profile with no built-in model must not appear as a `tNi0` case.
            panic!("{name}: no built-in for type {t}");
        };
        let inverse = mat3sseinv_pad(&colorants.padded()).unwrap();
        let recorded = recorded_inverse(&v);
        for k in 0..16 {
            assert_eq!(
                inverse[k].to_bits(),
                recorded[k],
                "{name}: cmatrix[{}][{}]",
                k / 4,
                k % 4
            );
        }
        // The fit: `dt_iop_estimate_exp` over the shaper, or the `-1` sentinel in slot 0 for a
        // linear channel.
        let fit = recorded_fit(&v);
        let curve = builtin_curve(kind).unwrap();
        if matches!(curve, CurveSpec::Linear) {
            for k in 0..3 {
                assert_eq!(fit[k * 3], (-1.0f32).to_bits(), "{name}: linear channel {k} sentinel");
                assert_eq!(fit[k * 3 + 1], 0, "{name}: linear channel {k} past the sentinel");
                assert_eq!(fit[k * 3 + 2], 0, "{name}: linear channel {k} past the sentinel");
            }
        } else {
            let lut = expect_shaper(kind, curve);
            let want = estimate_unbounded(&lut);
            for k in 0..3 {
                for j in 0..3 {
                    assert_eq!(
                        want[j].to_bits(),
                        fit[k * 3 + j],
                        "{name}: unbounded_coeffs[{k}][{j}]"
                    );
                }
            }
            fitted += 1;
        }
        // The sentinels say which channels are linear.
        let lut_first = &v["piece"]["lut_first"];
        for k in 0..3 {
            let recorded = bits_of(&lut_first[k]);
            let linear = matches!(curve, CurveSpec::Linear);
            if linear {
                assert_eq!(recorded, (-1.0f32).to_bits(), "{name}: channel {k} should be linear");
            } else {
                assert_ne!(recorded, (-1.0f32).to_bits(), "{name}: channel {k} should be nonlinear");
            }
        }
        *names.entry(t).or_default() += 1;
        rows += 1;
    }
    eprintln!("colorout matrix/fit: {rows} built-ins, {fitted} with a fit triple");
    assert_eq!(rows, 12, "one case per registered output built-in: {names:?}");
    assert_eq!(fitted, 9, "the three linear profiles carry the -1 sentinel instead");
}

/// The shaper of a nonlinear built-in, which its fit is computed from.
fn expect_shaper(kind: ProfileType, curve: CurveSpec) -> Vec<f32> {
    reversed_shaper(kind, curve, LUT_SAMPLES).unwrap().unwrap()
}

/// Every `builtins-*i0.lut.f32`: all 65536 entries of every shaper, bit for bit.
///
/// This is now all twelve, PQ and HLG included. P4-41 declined those four because a faithful f64
/// transcription of `_PQ_fct`/`_HLG_fct` missed 12 of the captured PQ TRC rows and 11 of HLG's, one
/// code each, and read that as the shipped lcms build's own `pow` lowering. It was not: the port's
/// model of `cmsBuildTabulatedToneCurveFloat` + `cmsBuildSegmentedToneCurve` reproduces the shipped
/// build's own 16-bit table exactly from *either* grid, so the residual was darktable's
/// `-ffast-math` lowering of the sampling grid and of HLG's arithmetic. Both are transcribed now
/// (`colorspaces::transfer_table`), and `the_pq_and_hlg_source_text_residual_is_still_measured`
/// keeps the old measurement visible.
#[test]
fn every_builtin_shaper_lut_matches_the_capture() {
    let d = dir();
    let mut checked = 0usize;
    let mut lanes = 0usize;
    for entry in std::fs::read_dir(&d).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("builtins-t") || !name.ends_with("i0.json") {
            continue;
        }
        let stem = name.trim_end_matches(".json");
        let lut_path = d.join(format!("{stem}.lut.f32"));
        if !lut_path.exists() {
            continue;
        }
        let v = load(&path);
        let t = v["piece"]["type"].as_i64().unwrap() as i32;
        let kind = ProfileType::from_i32(t).unwrap();
        let curve = builtin_curve(kind).unwrap();
        let want = f32s(&lut_path);
        assert_eq!(want.len(), 3 * LUT_SAMPLES, "{stem}: three full tables");
        match reversed_shaper(kind, curve, LUT_SAMPLES) {
            Err(other) => panic!("{stem}: {other}"),
            Ok(None) => {
                // A linear profile stores `-1` in `lut[k][0]` and nothing else: the piece data is
                // calloc'd, so the harness still saves 3*65536 floats, all zero but those three.
                for c in 0..3 {
                    assert_eq!(
                        want[c * LUT_SAMPLES].to_bits(),
                        (-1.0f32).to_bits(),
                        "{stem} channel {c} sentinel"
                    );
                    assert!(
                        want[c * LUT_SAMPLES + 1..(c + 1) * LUT_SAMPLES].iter().all(|x| x.to_bits() == 0),
                        "{stem}: channel {c} past the sentinel is zero"
                    );
                }
            }
            Ok(Some(lut)) => {
                assert_eq!(lut.len(), LUT_SAMPLES);
                for c in 0..3 {
                    for k in 0..LUT_SAMPLES {
                        assert_eq!(
                            lut[k].to_bits(),
                            want[c * LUT_SAMPLES + k].to_bits(),
                            "{stem}: channel {c} entry {k}"
                        );
                    }
                    lanes += LUT_SAMPLES;
                }
            }
        }
        checked += 1;
    }
    eprintln!("colorout shaper LUTs: {checked} profiles, {lanes} entries identical");
    assert_eq!(checked, 12, "every output built-in, PQ and HLG included");
    assert_eq!(lanes, 9 * 3 * LUT_SAMPLES, "nine nonlinear profiles, three channels each");
}

/// The P4-41 residual, kept measurable: the *source text's* grid and arithmetic against the same
/// captured TRCs.
///
/// It is the measurement that placed the gap (12 rows for PQ, 11 for HLG, one code each, always at a
/// value within an ulp of a `.5` boundary), and it is what the port used to build. The shaper path
/// no longer takes it, so it cannot hide a future regression, but it must not be lost either.
#[test]
fn the_pq_and_hlg_source_text_residual_is_still_measured() {
    let d = dir();
    let mut total = 0usize;
    for (stem, name) in [
        ("builtins-t22i0", "PQ Rec2020"),
        ("builtins-t23i0", "HLG Rec2020"),
        ("builtins-t24i0", "PQ P3"),
        ("builtins-t25i0", "HLG P3"),
    ] {
        let icc = std::fs::read(d.join(format!("{stem}.profile.icc"))).unwrap();
        let stored = trc_table16(&icc);
        assert_eq!(stored.len(), 4096, "{name}");
        let kind = if stem.starts_with("builtins-t22") || stem.starts_with("builtins-t24") {
            lx_op_colorout::SampledTransfer::Pq
        } else {
            lx_op_colorout::SampledTransfer::Hlg
        };
        // The shipped lowering: exact.
        let ours = lx_op_colorout::curve_table16_for_residual(kind);
        assert_eq!(ours.len(), 4096, "{name}");
        let bad: Vec<usize> = (0..4096).filter(|i| ours[*i] != stored[*i]).collect();
        assert!(bad.is_empty(), "{name}: the shipped lowering is exact, residual {bad:?}");

        // The source text's own arithmetic: the P4-41 residual, unchanged.
        let old = lx_op_colorout::source_text_table16(kind);
        let off: Vec<usize> = (0..4096).filter(|i| old[*i] != stored[*i]).collect();
        let expected = match kind {
            lx_op_colorout::SampledTransfer::Pq => 12,
            lx_op_colorout::SampledTransfer::Hlg => 11,
        };
        eprintln!(
            "  {name}: shipped 0 of 4096 rows differ; source text {}: {:?}",
            off.len(),
            &off[..off.len().min(6)]
        );
        assert_eq!(off.len(), expected, "{name}: the source-text residual");
        // Every difference is exactly one code, and the captured value is the higher one.
        for i in &off {
            assert_eq!(stored[*i] as i32 - old[*i] as i32, 1, "{name} row {i}");
        }
        total += off.len();
    }
    assert_eq!(total, 46, "12 + 11 twice, once per gamut pair");
}

/// The `curv` tag's 16-bit table out of an ICC file.
fn trc_table16(icc: &[u8]) -> Vec<u16> {
    let n = u32::from_be_bytes([icc[128], icc[129], icc[130], icc[131]]) as usize;
    for k in 0..n {
        let i = 132 + 12 * k;
        if &icc[i..i + 4] == b"rTRC" {
            let off = u32::from_be_bytes([icc[i + 4], icc[i + 5], icc[i + 6], icc[i + 7]]) as usize;
            let cnt = u32::from_be_bytes([icc[off + 8], icc[off + 9], icc[off + 10], icc[off + 11]]) as usize;
            let mut out = Vec::with_capacity(cnt);
            for j in 0..cnt {
                let b = off + 12 + 2 * j;
                out.push(u16::from_be_bytes([icc[b], icc[b + 1]]));
            }
            return out;
        }
    }
    Vec::new()
}

/// The v2/v3 migration's whole name table, compared against the `type`/`filename`/`intent_out` the
/// capture recorded for each probe.
///
/// The capture states the *outcome* of each migration rather than its bytes, so the port builds
/// the v3 blob from the recorded name and intent and checks the same three fields back. The
/// `display_and_proof_fields_dropped` flag is the property under test: a blob whose display and
/// proof fields differ from the output's must still migrate to the output's values.
#[test]
fn the_legacy_migrations_match_the_capture() {
    let d = dir();
    let v = load(&d.join("history-versions-and-fixed-names.json"));
    let mut v3_rows = 0;
    let mut v4_rows = 0;
    let mut rejects = 0;
    let mut future = 0;
    let mut current = 0;
    let mut fixed_buffer = 0;
    for p in v["probes"].as_array().unwrap() {
        let Some(version) = p["version"].as_i64().map(|x| x as i32) else {
            // The three `fixed buffer` probes are the `dt_strlcpy_to_fixed` termination check, not
            // a migration.
            assert_eq!(p["probe"].as_str(), Some("fixed buffer"));
            fixed_buffer += 1;
            continue;
        };
        if version > MODULE_VERSION {
            // A future version never reaches `legacy_params`; the framework installs the defaults
            // (`path == -2` in the capture).
            assert_eq!(p["path"].as_i64().unwrap(), -2);
            future += 1;
            continue;
        }
        if version == MODULE_VERSION {
            // The current version is the framework's matching size copy (`path == -1`).
            assert_eq!(p["path"].as_i64().unwrap(), -1);
            assert_eq!(p["copied"].as_i64().unwrap(), Params::BYTES as i64);
            current += 1;
            continue;
        }
        if !(2..=4).contains(&version) {
            assert_eq!(p["return"].as_i64().unwrap(), 1, "v{version} must reject");
            rejects += 1;
            continue;
        }
        let name = p["name"].as_str().unwrap_or("");
        let intent = p["intent"].as_i64().unwrap() as i32;
        let blob: Vec<u8> = if version == 4 {
            let mut b = [0u8; ParamsV4::BYTES];
            // A v4 probe names a *type*, not a profile name; the capture's `type_in` is the input.
            b[0..4].copy_from_slice(&(p["type_in"].as_i64().unwrap() as i32).to_le_bytes());
            let n = name.len().min(99);
            b[4..4 + n].copy_from_slice(&name.as_bytes()[..n]);
            b[104..108].copy_from_slice(&intent.to_le_bytes());
            b.to_vec()
        } else {
            let mut b = [0u8; ParamsV3::BYTES];
            let n = name.len().min(99);
            b[..n].copy_from_slice(&name.as_bytes()[..n]);
            // Distinct sentinels in every field the migration must discard.
            b[100..109].copy_from_slice(b"display.x");
            b[200..204].copy_from_slice(&intent.to_le_bytes());
            b[204..208].copy_from_slice(&3i32.to_le_bytes());
            b[208] = 1;
            b[209..218].copy_from_slice(b"proof.icc");
            b[312..316].copy_from_slice(&2i32.to_le_bytes());
            b.to_vec()
        };
        match legacy_params(version, &blob) {
            Migration::Rejected => panic!("v{version} {name:?} must migrate"),
            Migration::Migrated(got, got_version) => {
                assert_eq!(got_version, p["new_version"].as_i64().unwrap() as i32);
                assert_eq!(got.to_bytes().len(), p["new_size"].as_i64().unwrap() as usize);
                if version == 4 {
                    assert_eq!(got.profile_type, p["type_out"].as_i64().unwrap() as i32, "v4 {name:?} type");
                    assert_eq!(got.filename_str(), p["filename"].as_str().unwrap(), "v4 {name:?} filename");
                    assert_eq!(got.intent, intent, "v4 carries the intent through");
                    v4_rows += 1;
                } else {
                    assert_eq!(got.profile_type, p["type"].as_i64().unwrap() as i32, "v{version} {name:?} type");
                    assert_eq!(got.filename_str(), p["filename"].as_str().unwrap(), "v{version} {name:?} filename");
                    assert_eq!(got.intent, p["intent_out"].as_i64().unwrap() as i32, "v{version} {name:?} intent");
                    // The display and proof fields must have been dropped, not carried over: the
                    // blob's display intent was 3 and its proof intent 2, neither of which is the
                    // output intent for these rows unless the row said so.
                    assert_eq!(p["display_and_proof_fields_dropped"].as_bool(), Some(true));
                    v3_rows += 1;
                }
            }
        }
    }
    eprintln!(
        "colorout migrations: {v3_rows} v2/v3, {v4_rows} v4, {rejects} rejected, {current} current, \
         {future} future, {fixed_buffer} fixed-buffer probes"
    );
    assert_eq!(v3_rows, 64, "8 names x 2 versions x 4 intents");
    assert_eq!(v4_rows, 16, "4 types x 4 intents");
    assert_eq!(rejects, 2, "v0 and v1");
    assert_eq!(current, 1);
    assert_eq!(future, 1);
    assert_eq!(fixed_buffer, 3);
    assert_eq!(
        v3_rows + v4_rows + rejects + current + future + fixed_buffer,
        v["probes"].as_array().unwrap().len()
    );
}

/// The migrations in isolation, including the fields the v2/v3 layout discards.
#[test]
fn the_v3_migration_keeps_only_the_output_name_and_intent() {
    let mut blob = [0u8; ParamsV3::BYTES];
    blob[..4].copy_from_slice(b"sRGB");
    blob[100..110].copy_from_slice(b"display.ic");
    blob[200..204].copy_from_slice(&2i32.to_le_bytes());
    blob[204..208].copy_from_slice(&3i32.to_le_bytes());
    blob[208] = 1;
    blob[209..218].copy_from_slice(b"proof.icc");
    blob[312..316].copy_from_slice(&1i32.to_le_bytes());
    let Migration::Migrated(p, ver) = legacy_params(2, &blob) else { panic!() };
    assert_eq!(ver, MODULE_VERSION);
    assert_eq!(p.profile_type, ProfileType::Srgb as i32);
    assert_eq!(p.filename_str(), "", "the display name is not carried over");
    assert_eq!(p.intent, 2, "the display intent is not carried over");
    // Only 520 bytes reach the piece, and there is no field for any of the discarded values.
    assert_eq!(p.to_bytes().len(), 520);
}

#[test]
fn the_v4_migration_widens_and_every_other_version_rejects() {
    let mut blob = [0u8; ParamsV4::BYTES];
    blob[0..4].copy_from_slice(&19i32.to_le_bytes());
    blob[4..b"file.icc".len() + 4].copy_from_slice(b"file.icc");
    blob[104..108].copy_from_slice(&1i32.to_le_bytes());
    let Migration::Migrated(p, _) = legacy_params(4, &blob) else { panic!() };
    assert_eq!(p.profile_type, 19);
    assert_eq!(p.filename_str(), "file.icc");
    assert_eq!(p.intent, 1);
    for v in [0, 1, 6, 7, -1] {
        assert_eq!(legacy_params(v, &blob), Migration::Rejected, "v{v}");
    }
}

#[test]
fn the_history_row_keeps_migrates_or_drops() {
    let b = Params { profile_type: 4, filename: [0; 512], intent: 1 }.to_bytes();
    assert_eq!(history_row(5, true, &b).0, HistoryDecision::Keep(Params::from_bytes(&b).unwrap()));
    assert_eq!(history_row(6, true, &b).0, HistoryDecision::Defaults);
    assert_eq!(history_row(1, true, &b), (HistoryDecision::Drop, false));
}

/// Every registered output built-in has a spec, a curve and colourants, and the four that are
/// linear say so.
#[test]
fn the_registered_builtins_are_all_modelled() {
    let types = profile_types_with_fixtures();
    assert_eq!(types.len(), 12);
    for t in &types {
        assert!(builtin_spec(*t).is_some(), "{t:?} has a spec");
        assert!(builtin_curve(*t).is_some(), "{t:?} has a curve");
        assert!(builtin_colorants(*t).is_some(), "{t:?} has colourants");
    }
    // The linear ones store the -1 sentinel.
    for t in [ProfileType::LinRec709, ProfileType::LinRec2020, ProfileType::ProphotoRgb] {
        assert_eq!(builtin_curve(t), Some(CurveSpec::Linear), "{t:?}");
    }
    // Adobe RGB-compatible is a gamma curve, not a linear one.
    assert_eq!(builtin_curve(ProfileType::AdobeRgb), Some(CurveSpec::Gamma(2.19921875)));
    // The BRG test profile permutes sRGB's primaries.
    let srgb = builtin_colorants(ProfileType::Srgb).unwrap();
    let brg = builtin_colorants(ProfileType::Brg).unwrap();
    assert_eq!(brg.m[0][0], srgb.m[0][2], "BRG's red column is sRGB's blue");
    assert_eq!(brg.m[0][1], srgb.m[0][0]);
    assert_eq!(brg.m[0][2], srgb.m[0][1]);
    // The intent enum's values are lcms's.
    assert_eq!(Intent::Perceptual as i32, 0);
    assert_eq!(Intent::RelativeColorimetric as i32, 1);
    assert_eq!(Intent::Saturation as i32, 2);
    assert_eq!(Intent::AbsoluteColorimetric as i32, 3);
}
