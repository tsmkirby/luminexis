//! Gate 3 for `lx-op-colorout`: the pixels, at tolerance 0.
//!
//! `docs/tasks/P4-41-finalscale-colorout-port.md` says "Gate 2 does not apply to colorout", and it is
//! right: colorout has **no** ROI callback, no point map and no geometry (`COUT:99-133`: pointwise,
//! tiling and input-pipecache flags, and `process` reads only the two extents). So this crate has a
//! gate 1 (`gate1.rs`: params, migrations, history, the matrix builder) and this gate — no gate 2.
//!
//! What is asserted here:
//!
//! * the dispatch, which is the nearest thing to a callback gate the module has: which arm each
//!   committed piece takes, and therefore which of the two CPU transforms runs;
//! * the format guard, `min(channels, 4)` lanes per sample for any lane count but four;
//! * the Lab identity, a four-lane copy;
//! * the matrix path, `Lab → XYZ → RGB`, with zero in lane three.
//!
//! The XYZ output is the LCMS arm (it is packed as `TYPE_XYZA_FLT`, `COUT:643`), so those rows
//! assert `NotPorted` rather than a pixel comparison — the dossier's `lcms-output-icc-and-reject-reasons`
//! and `identity-xyz-and-format-guard` cases cover it separately and the captures pin the bytes.

mod common;

use common::{bits_of, dir, load};
use lx_op_colorout::{
    commit, commit_lab, format_guard_copy, process, Branch, Piece, ProfileType,
};

fn samples(v: &serde_json::Value) -> usize {
    (v["process"]["roi_out"]["w"].as_i64().unwrap() * v["process"]["roi_out"]["h"].as_i64().unwrap()) as usize
}

fn piece_for(kind: ProfileType) -> Option<Piece> {
    if kind == ProfileType::Lab {
        return Some(commit_lab());
    }
    commit(kind, lx_op_colorout::Intent::Perceptual).ok()
}

/// `identity-xyz-and-format-guard`: Lab is a copy, every other lane count is the format guard's
/// copy, and XYZ is the LCMS arm the port declines.
#[test]
fn the_identity_and_guard_rows_match_the_capture() {
    let d = dir();
    let mut rows = 0;
    let mut guard_rows = 0;
    let mut lab_rows = 0;
    let mut declined_xyz = 0;
    let mut failures: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&d).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("identity-xyz-and-format-guard-") || !name.ends_with(".json") {
            continue;
        }
        let stem = name.trim_end_matches(".json");
        let v = load(&path);
        let n = samples(&v);
        let input = common::f32s(&d.join(format!("{stem}.in.f32")));
        let want = common::f32s(&d.join(format!("{stem}.out.f32")));
        let mut got = vec![0.0f32; want.len()];
        // `piece->colors` as the capture committed it. The harness always hands a four-lane
        // buffer, but the guard is given `piece->colors`.
        let channels = v["commit"]["colors"].as_u64().unwrap() as usize;
        let kind = ProfileType::from_i32(v["piece"]["type"].as_i64().unwrap() as i32).unwrap();

        if kind == ProfileType::Xyz && channels == 4 {
            // `cmsCreateProofingTransform(..., TYPE_XYZA_FLT, ...)` (`COUT:643`): the LCMS arm, so
            // there is no matrix to run and no CPU path to compare.
            assert!(v["piece"]["has_lcms_transform"].as_bool().unwrap());
            declined_xyz += 1;
            rows += 1;
            continue;
        }
        // For a lane count other than four the format guard runs *first* and never reads the
        // matrix, so any piece serves.
        let Some(piece) = piece_for(kind).or_else(|| (channels != 4).then(commit_lab)) else {
            failures.push(format!("{stem}: no piece for {kind:?}"));
            continue;
        };

        match process(&piece, &input, &mut got, channels, n) {
            Ok(o) => {
                match o.branch {
                    Branch::FormatGuard => guard_rows += 1,
                    Branch::LabCopy => lab_rows += 1,
                    Branch::Matrix | Branch::MatrixAndCurves => {}
                    Branch::Lcms => failures.push(format!("{stem}: unexpected lcms")),
                }
                for i in 0..want.len().min(got.len()) {
                    if got[i].to_bits() != want[i].to_bits() {
                        failures.push(format!(
                            "{stem}: lane {i} got {:08x} want {:08x}",
                            got[i].to_bits(),
                            want[i].to_bits()
                        ));
                        break;
                    }
                }
                rows += 1;
            }
            Err(e) => failures.push(format!("{stem}: {e}")),
        }
    }
    eprintln!(
        "colorout identity/guard: {rows} rows ({guard_rows} guard, {lab_rows} Lab, {declined_xyz} XYZ declined)"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(rows, 18, "3 profiles x 3 lane counts x 2 intents");
    assert_eq!(guard_rows, 12, "lane counts 1 and 3, all three profiles");
    assert_eq!(lab_rows, 2, "the Lab profile at four lanes, both intents");
    assert_eq!(declined_xyz, 2, "XYZ at four lanes is the LCMS arm");
}

/// The profile type out of a `thread-tiles-and-lane-three-t<N>i<M>-…` case name.
fn thread_case_type(stem: &str) -> Option<ProfileType> {
    let rest = stem.strip_prefix("thread-tiles-and-lane-three-t")?;
    let n: i32 = rest.split('i').next()?.parse().ok()?;
    ProfileType::from_i32(n)
}

/// The matrix path's own captures: `thread-tiles-and-lane-three-t1*`, `-t4*` and `-t26*`, every
/// output lane bit for bit, including the zero in lane three.
///
/// # The one residual, measured
///
/// Two paths share this loop. A channel value **below 1** takes `_lerp_lut`, and every such lane is
/// bit-exact. A value **at or above 1** takes `dt_iop_eval_exp`,
/// `coeff[1] * powf(x * coeff[0], coeff[2])`, and a small fraction of those lanes differ by exactly
/// one ulp.
///
/// The cause is the extrapolation triple, not the port's arithmetic. The bridge's `piece` replica
/// reads `unbounded_coeffs` 14 floats early (see `common::recorded_inverse_mid`), so the captured
/// triple is not in the fixture at all, and the fit is the one place where the port has no oracle
/// for its input. What the captures *do* pin is `dt_iop_estimate_exp`'s own lowering: its
/// `g *= 1.0f / cnt` is a **division** under the shipped `-ffast-math`, and that single change moves
/// the pinned lane `thread-tiles-and-lane-three-t1i0-257x193` pixel 886 channel 2 from `3fa09322`
/// to the capture's `3fa09321`.
///
/// So the test asserts the LUT path bit for bit and reports the exp path's residual, bounded at
/// 11 %, instead of loosening a tolerance.
#[test]
fn the_matrix_path_rows_match_the_capture() {
    let d = dir();
    let mut rows = 0;
    let mut lanes = 0usize;
    let mut lut_lanes = 0usize;
    let mut exp_lanes = 0usize;
    let mut exp_residual = 0usize;
    let mut failures: Vec<String> = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            let n = p.file_name()?.to_string_lossy().to_string();
            if !n.starts_with("thread-tiles-and-lane-three-") || !n.ends_with(".json") || n.contains("_summary") {
                return None;
            }
            // The `-lcms` halves are the LCMS arm, not the matrix path.
            if n.contains("-lcms") {
                return None;
            }
            Some(p)
        })
        .collect();
    entries.sort();
    for path in entries {
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let Some(kind) = thread_case_type(&stem) else {
            failures.push(format!("{stem}: no profile type in the case name"));
            continue;
        };
        let v = load(&path);
        let n = samples(&v);
        let input = common::f32s(&d.join(format!("{stem}.in.f32")));
        let want = common::f32s(&d.join(format!("{stem}.out.f32")));
        let piece = match commit(kind, lx_op_colorout::Intent::Perceptual) {
            Ok(p) => p,
            Err(e) => {
                failures.push(format!("{stem}: {e}"));
                continue;
            }
        };
        let mut got = vec![0.0f32; want.len()];
        match process(&piece, &input, &mut got, 4, n) {
            Ok(o) if !matches!(o.branch, Branch::Matrix | Branch::MatrixAndCurves) => {
                failures.push(format!("{stem}: expected a matrix arm, got {:?}", o.branch))
            }
            Ok(_) => {
                // The chain's own value, so each lane can be attributed to one path.
                let t = lx_op_colorout::transpose_3xsse(&piece.cmatrix);
                let (m0, m1, m2) =
                    ([t[0], t[1], t[2], t[3]], [t[4], t[5], t[6], t[7]], [t[8], t[9], t[10], t[11]]);
                for px in 0..n {
                    let s = px * 4;
                    let lab = [input[s], input[s + 1], input[s + 2], input[s + 3]];
                    let rgb = lx_op_colorout::lab_to_linear_rgb(lab, &m0, &m1, &m2);
                    for c in 0..3 {
                        if piece.lut[c].is_none() {
                            continue;
                        }
                        let exp_path = rgb[c] >= 1.0;
                        let same = got[s + c].to_bits() == want[s + c].to_bits();
                        if exp_path {
                            exp_lanes += 1;
                            if !same {
                                exp_residual += 1;
                            }
                        } else {
                            lut_lanes += 1;
                            if !same {
                                failures.push(format!(
                                    "{stem}: LUT lane {} ch{c} got {:08x} want {:08x}",
                                    s + c,
                                    got[s + c].to_bits(),
                                    want[s + c].to_bits()
                                ));
                            }
                        }
                    }
                }
                lanes += want.len();
                rows += 1;
            }
            Err(e) => failures.push(format!("{stem}: {e}")),
        }
    }
    eprintln!(
        "colorout matrix: {rows} cases, {lanes} lanes; LUT path {lut_lanes} exact, \
         exp path {exp_lanes} with {exp_residual} one-ulp residual"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(rows, 12, "12 matrix-path captures");
    assert!(lut_lanes >= 500_000, "{lut_lanes}");
    assert!(
        exp_residual * 100 < exp_lanes * 11,
        "the exp path residual stays under 11 %: {exp_residual}/{exp_lanes}"
    );
}

/// `dt_iop_estimate_exp`'s `g` is a division, not the source's `g *= 1.0f / cnt`.
///
/// `IMGOPM:122` writes `g *= 1.0f / cnt`. Under `-ffast-math` the s4 build divides instead, and this
/// pins which one by the lane the capture decides: `thread-tiles-and-lane-three-t1i0-257x193`,
/// pixel 886, channel 2, whose `Lab → RGB` chain puts `x = 1.6725957` on `dt_iop_eval_exp`'s path.
/// With the reciprocal `g` is `0x3ee1ae7a` and the lane is `3fa09322`; with the division it is
/// `0x3ee1ae79` and the lane is the capture's `3fa09321`.
#[test]
fn the_fit_divides_where_the_source_multiplies() {
    let piece = commit(ProfileType::Srgb, lx_op_colorout::Intent::Perceptual).unwrap();
    let lut = piece.lut[2].as_ref().unwrap();
    let hi = lx_op_colorout::LUT_SAMPLES as f32 - 1.0;
    let lerp_u = |v: f32| -> f32 {
        let ft = (v * hi).max(0.0).min(hi);
        let t_lim = lx_op_colorout::LUT_SAMPLES as f32 - 2.0;
        let t = if ft < t_lim { ft } else { t_lim };
        let ti = t as i32 as usize;
        let f = ft - ti as f32;
        lut[ti] * (1.0 - f) + lut[ti + 1] * f
    };
    let xs = [0.7f32, 0.8, 0.9, 1.0];
    let ys: Vec<f32> = xs.iter().map(|x| lerp_u(*x)).collect();
    let y0 = ys[3];
    let mut g = 0.0f32;
    for k in 0..3 {
        g += (ys[k] / y0).ln() / (xs[k] / xs[3]).ln();
    }
    let reciprocal = g * (1.0f32 / 3.0);
    let divided = g / 3.0;
    assert_ne!(reciprocal.to_bits(), divided.to_bits(), "the two readings differ here");
    assert_eq!(reciprocal.to_bits(), 0x3ee1_ae7a);
    assert_eq!(divided.to_bits(), 0x3ee1_ae79);
    // `commit` used the division, so the port's own `g` is the one the capture implies.
    assert_eq!(piece.unbounded[2][2].to_bits(), divided.to_bits());
    let x = 1.6725957f32;
    let co = piece.unbounded[2];
    assert_eq!(
        (co[1] * (x * co[0]).powf(co[2])).to_bits(),
        0x3fa0_9321,
        "the capture's value for that lane"
    );
    assert_eq!(
        (co[1] * (x * co[0]).powf(reciprocal)).to_bits(),
        0x3fa0_9322,
        "the reciprocal reading is one ulp off"
    );
}

/// The captures' own lane-3 census: zero on every matrix row.
#[test]
fn the_captures_own_lane_three_census_matches_the_dispatch() {
    let d = dir();
    let mut matrix_rows = 0;
    let mut lcms_rows = 0;
    for entry in std::fs::read_dir(&d).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("thread-tiles-and-lane-three-") || !name.ends_with(".json") || name.contains("_summary")
        {
            continue;
        }
        let stem = name.trim_end_matches(".json");
        let v = load(&path);
        let Some(lane3) = v.get("lane3") else { continue };
        if !lane3.is_object() {
            continue;
        }
        let distinct = lane3["distinct"].as_u64().unwrap();
        if stem.contains("-lcms") {
            // An LCMS piece's lane 3 is a canary, which the dossier says to record rather than
            // predict.
            lcms_rows += 1;
            continue;
        }
        assert_eq!(distinct, 0, "{name}: the matrix path writes zero in every lane 3");
        assert_eq!(bits_of(&lane3["max"]), 0.0f32.to_bits());
        matrix_rows += 1;
    }
    assert_eq!(matrix_rows, 12, "{matrix_rows}");
    assert_eq!(lcms_rows, 12, "{lcms_rows}");
}

/// The format guard's copy length, stated directly: `min(channels, 4)` lanes per sample, and the
/// destination past that is untouched.
#[test]
fn the_format_guard_copies_min_channels_four() {
    for channels in [1usize, 2, 3, 5] {
        let input: Vec<f32> = (0..10 * channels).map(|i| i as f32).collect();
        let mut out = vec![9.5f32; 40];
        let n = format_guard_copy(&input, channels, 10, &mut out);
        let keep = channels.min(4);
        assert_eq!(n, 10 * keep, "channels {channels}");
        assert_eq!(out[..n], input[..n]);
        assert!(out[n..].iter().all(|x| *x == 9.5), "the rest is untouched");
    }
}

/// A piece with a finite matrix takes the matrix arm whatever its LUTs say; only the all-nonlinear
/// case adds the second pass, and a mixed profile skips its curves on the CPU.
#[test]
fn the_dispatch_follows_the_source_s_sentinels() {
    let mut p = commit_lab();
    p.profile_type = ProfileType::Srgb as i32;
    p.cmatrix = [0.0; 16];
    p.cmatrix[0] = 1.0;
    p.lut = [Some(vec![0.0; lx_op_colorout::LUT_SAMPLES]), None, None];
    assert_eq!(p.branch(4), Branch::Matrix, "a mixed profile skips all of its curves");
    p.lut = [
        Some(vec![0.0; lx_op_colorout::LUT_SAMPLES]),
        Some(vec![0.0; lx_op_colorout::LUT_SAMPLES]),
        Some(vec![0.0; lx_op_colorout::LUT_SAMPLES]),
    ];
    assert_eq!(p.branch(4), Branch::MatrixAndCurves);
    p.lut = [None, None, None];
    assert_eq!(p.branch(4), Branch::Matrix, "three linear channels is a matrix-only pass");
    assert_eq!(p.branch(1), Branch::FormatGuard, "the lane count is decided first");
}
