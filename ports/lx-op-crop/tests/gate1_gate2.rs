//! Gate 1 (params and the legacy migrations) and gate 2 (ROI, the point maps and the copy) for
//! `lx-op-crop`, at tolerance 0.
//!
//! `docs/ports/crop.md` calls the geometry a two-truncation integer problem with an f32 boundary, and
//! the capture bears that out: every ROI number, every clamp and every copied lane is exact, so there
//! is no epsilon to spend.
//!
//! # The one thing this file cannot score, and says so
//!
//! The v2 -> v3 repair reads `dev->image_storage.p_width/p_height/orientation` from whatever image the
//! harness happened to have installed. The `none` context installs nothing, so the repair sees the host
//! develop's own image, and `none` repeats once per version pass with a *different* image underneath.
//! The result is that the 12 `none` rows that reach the repair for v1 and the 12 for v2 record
//! **different outputs for the same input box** - see `the_none_context_rows_record_no_geometry`.
//! Those 24 rows are therefore not scored; the 624 that name their geometry are, and they all match.

mod common;

use lx_op_crop::{
    commit_params, crop_offset, distort_backtransform, distort_transform, legacy_params, modify_roi_in,
    modify_roi_out, reduce_aligners, reload_defaults, CommitCtx, Data, Migration, Params, RepairImage, Roi,
    MIN_CROP_SIZE,
};

// ---------------------------------------------------------------- gate 1: params

#[test]
fn params_round_trip_and_the_piece_layout_is_28_bytes() {
    let p = Params { cx: 0.1, cy: 0.2, cw: 0.8, ch: 0.9, ratio_n: 3, ratio_d: -4 };
    assert_eq!(Params::from_bytes(&p.to_bytes()), Some(p));
    let d = Data {
        aspect: -0.75,
        cx: 0.1,
        cy: 0.2,
        cw: 0.8,
        ch: 0.9,
        ratio_n: 3,
        ratio_d: -4,
    };
    let b = d.to_bytes();
    assert_eq!(b.len(), 28, "aspect, four edges, two words");
    assert_eq!(Data::from_bytes(&b), Some(d));
}

#[test]
fn reload_defaults_maps_the_stored_usercrop() {
    let v = common::load(&common::fixtures().join("defaults-focus-and-clamp.json"));
    let mut rows = 0;
    for p in v["probes"].as_array().unwrap() {
        if p.get("probe").and_then(|x| x.as_str()) != Some("reload_defaults") {
            continue;
        }
        // The capture records the image's own `[top, left, bottom, right]` beside the plan's
        // `[left, top, right, bottom]`, so the mapping is checkable in both directions.
        let stored: Vec<f32> = p["usercrop_tlbr_stored"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap() as f32)
            .collect();
        let got = reload_defaults([stored[0], stored[1], stored[2], stored[3]]);
        let want = &p["default_params"];
        assert_eq!(common::bits_of(got.cx), common::bits_of_json(&want["cx"]), "cx");
        assert_eq!(common::bits_of(got.cy), common::bits_of_json(&want["cy"]), "cy");
        assert_eq!(common::bits_of(got.cw), common::bits_of_json(&want["cw"]), "cw");
        assert_eq!(common::bits_of(got.ch), common::bits_of_json(&want["ch"]), "ch");
        assert_eq!(got.ratio_n, want["ratio_n"].as_i64().unwrap() as i32);
        assert_eq!(got.ratio_d, want["ratio_d"].as_i64().unwrap() as i32);
        rows += 1;
    }
    assert_eq!(rows, 2, "the plan's two usercrop boxes");
}

#[test]
fn commit_matches_every_clamp_and_focus_row() {
    let v = common::load(&common::fixtures().join("defaults-focus-and-clamp.json"));
    let mut rows = 0;
    let mut focus_rows = 0;
    for p in v["probes"].as_array().unwrap() {
        let Some(requested) = p.get("requested").and_then(|x| x.as_array()) else { continue };
        let r: Vec<f32> = requested.iter().map(|x| x.as_f64().unwrap() as f32).collect();
        let want = common::piece(&p["piece"]);
        let params = Params {
            cx: r[0],
            cy: r[1],
            cw: r[2],
            ch: r[3],
            ratio_n: want.ratio_n,
            ratio_d: want.ratio_d,
        };
        let ctx = CommitCtx {
            has_focus: p["focus"].as_bool().unwrap(),
            pipe: common::pipe(p["roi"]["pipe_type"].as_i64().unwrap() as i32),
            // The capture's image has a 1:1 sensor for every case here: the observed aspect for the
            // -1/-1 default is exactly 1.0, which is `-1/-1` and not the sensor ratio.
            sensor_ratio: 1.0,
        };
        let (got, enabled) = commit_params(&params, &ctx);
        assert_eq!(common::bits_of(got.cx), common::bits_of(want.cx), "cx {r:?}");
        assert_eq!(common::bits_of(got.cy), common::bits_of(want.cy), "cy {r:?}");
        assert_eq!(common::bits_of(got.cw), common::bits_of(want.cw), "cw {r:?}");
        assert_eq!(common::bits_of(got.ch), common::bits_of(want.ch), "ch {r:?}");
        assert_eq!(common::bits_of(got.aspect), common::bits_of(want.aspect), "aspect {r:?}");
        // Both ratio words are always copied, in the focus branch too.
        assert_eq!((got.ratio_n, got.ratio_d), (want.ratio_n, want.ratio_d));
        assert!(enabled);
        if ctx.has_focus && ctx.pipe.is_basic() {
            // `[0,0,1,1]` with aspect zero, which is what the plan's 25 focus rows measure.
            assert_eq!((got.cx, got.cy, got.cw, got.ch), (0.0, 0.0, 1.0, 1.0));
            assert_eq!(got.aspect, 0.0);
            focus_rows += 1;
        }
        rows += 1;
    }
    assert_eq!(rows, 150, "five boxes x two focus values x three pipes x five dimensions");
    assert_eq!(focus_rows, 50, "of which the focused BASIC ones take the override");
}

#[test]
fn the_aligner_table_is_the_source_reduction() {
    let v = common::load(&common::fixtures().join("ratio-modes-and-export-alignment.json"));
    let rows = v["aligner_table"].as_array().expect("aligner_table");
    assert_eq!(rows.len(), 18);
    for row in rows {
        let a = row["in"][0].as_i64().unwrap() as i32;
        let b = row["in"][1].as_i64().unwrap() as i32;
        let (aw, ah, exact) = reduce_aligners(a, b);
        assert_eq!(aw, row["reduced"][0].as_i64().unwrap() as i32, "in ({a},{b}) w");
        assert_eq!(ah, row["reduced"][1].as_i64().unwrap() as i32, "in ({a},{b}) h");
        assert_eq!(exact, row["exact"].as_bool().unwrap(), "in ({a},{b}) exact");
    }
}

// ---------------------------------------------------------------- gate 1: the migrations

#[test]
fn legacy_v1_and_v2_chain_through_the_framework_loop() {
    let v = common::load(&common::fixtures().join("legacy-version-chain.json"));
    let rows = v["composition"].as_array().expect("composition");
    assert_eq!(rows.len(), 1080);

    let mut scored = 0;
    let mut unscored_none = 0;
    let mut rejected = 0;
    let mut steps_one = 0;
    let mut steps_two = 0;
    let mut current = 0;
    for row in rows {
        let version = row["version"].as_i64().unwrap() as i32;
        let probe = row["probe"].as_str().unwrap();
        let rn = row["ratio"][0].as_i64().unwrap() as i32;
        let rd = row["ratio"][1].as_i64().unwrap() as i32;
        let old = common::params_bytes(row["box"].as_str().unwrap(), rn, rd, version);

        if probe == "direct" {
            // A version the module never had: `return 1`.
            assert_eq!(row["return"].as_i64().unwrap(), 1, "version {version}");
            assert_eq!(legacy_params(&old, version, None), Migration::Rejected);
            rejected += 1;
            continue;
        }
        assert_eq!(probe, "framework chain");

        // The geometry a row is scored against: the named contexts carry theirs, and `none` does not.
        let geom = common::stated_geometry(row["context"].as_str().unwrap());
        let image = geom.map(|(w, h, o)| RepairImage { p_width: w, p_height: h, orientation: o });

        // The framework loops until the current version: a v1 blob takes both steps, a v2 blob one,
        // and a v3 blob none - which the capture records as `steps: -1`.
        let mut cur = old.clone();
        let mut ver = version;
        let mut steps = 0;
        while ver < 3 {
            match legacy_params(&cur, ver, image.as_ref()) {
                Migration::Done { params, new_version } => {
                    cur = params.to_bytes().to_vec();
                    ver = new_version;
                    steps += 1;
                    if ver == 2 {
                        // The v2 shape appends the aligned flag, which the next step drops.
                        cur.extend_from_slice(&0i32.to_le_bytes());
                    }
                }
                Migration::Rejected => panic!("version {ver} rejected mid-chain"),
            }
        }
        let want_steps = row["steps"].as_i64().unwrap() as i32;
        match version {
            1 => {
                assert_eq!(want_steps, 2, "a v1 blob takes both steps");
                assert_eq!(steps, 2);
                steps_two += 1;
            }
            2 => {
                assert_eq!(want_steps, 1, "a v2 blob takes one step");
                assert_eq!(steps, 1);
                steps_one += 1;
            }
            _ => {
                assert_eq!(want_steps, -1, "a current-version blob takes no step");
                assert_eq!(steps, 0);
                current += 1;
            }
        }
        // The capture's buffer still holds the v2 intermediate's trailing flag for a v1 blob, so only
        // the first 24 bytes are the v3 params.
        cur.truncate(24);
        assert_eq!(row["return"].as_i64().unwrap(), 0);
        assert_eq!(row["new_version"].as_i64().unwrap(), 3);

        if image.is_none() && (version == 1 || version == 2) && rn == 0 && rd.abs() == 1 {
            // The repair ran against an image the capture does not name; see the next test.
            unscored_none += 1;
            continue;
        }
        let got = Params::from_bytes(&cur).expect("24 bytes");
        let want = &row["migrated_params"];
        assert_eq!(common::bits_of(got.cx), common::bits_of_json(&want["cx"]), "{} cx", row["box_name"]);
        assert_eq!(common::bits_of(got.cy), common::bits_of_json(&want["cy"]), "{} cy", row["box_name"]);
        assert_eq!(common::bits_of(got.cw), common::bits_of_json(&want["cw"]), "{} cw", row["box_name"]);
        assert_eq!(common::bits_of(got.ch), common::bits_of_json(&want["ch"]), "{} ch", row["box_name"]);
        assert_eq!(got.ratio_n, want["ratio_n"].as_i64().unwrap() as i32);
        assert_eq!(got.ratio_d, want["ratio_d"].as_i64().unwrap() as i32);
        scored += 1;
    }
    assert_eq!(rejected, 432, "v0 and v4 requests: 2 versions x 216 rows");
    assert_eq!(steps_two, 216, "every v1 blob takes both steps");
    assert_eq!(steps_one, 216, "every v2 blob takes one");
    assert_eq!(current, 216, "and every v3 blob takes none");
    assert_eq!(unscored_none, 24, "the `none` repairing rows, which record no geometry");
    assert_eq!(scored, 624, "the framework rows whose geometry the capture states");
}

#[test]
fn the_none_context_rows_record_no_geometry() {
    // The plan's `image_contexts` includes "none", which installs no geometry; the repair then reads
    // whatever image the harness holds. `none` repeats once per version pass with a *different* image
    // underneath, so the same input box records two different outputs. That is a property of the
    // capture, not of the port, and it is why those rows are not scored above. This test states it so
    // the exclusion is a measurement rather than a convenience.
    let v = common::load(&common::fixtures().join("legacy-version-chain.json"));
    let mut by_version: std::collections::BTreeMap<(String, i64), std::collections::BTreeSet<String>> =
        Default::default();
    for row in v["composition"].as_array().unwrap() {
        if row["context"].as_str() != Some("none") || row["probe"].as_str() != Some("framework chain") {
            continue;
        }
        // Only the rows that take the repair: a v3 blob is copied through and would just add a third,
        // identical bucket.
        let version = row["version"].as_i64().unwrap();
        if version != 1 && version != 2 {
            continue;
        }
        let rn = row["ratio"][0].as_i64().unwrap();
        if rn != 0 {
            continue;
        }
        // Kept as i64 so the map key matches the tuple type above.
        let rd = row["ratio"][1].as_i64().unwrap();
        if rd.abs() != 1 {
            continue;
        }
        let key = (row["box"].as_str().unwrap().to_string(), rd);
        let out = format!(
            "{}/{}/{}/{}",
            row["migrated_params"]["cx"]["bits"].as_str().unwrap(),
            row["migrated_params"]["cy"]["bits"].as_str().unwrap(),
            row["migrated_params"]["cw"]["bits"].as_str().unwrap(),
            row["migrated_params"]["ch"]["bits"].as_str().unwrap()
        );
        by_version.entry(key).or_default().insert(format!("v{}-{out}", row["version"]));
    }
    assert_eq!(by_version.len(), 12, "twelve (box, sign) pairs reach the repair");

    // Within one version the answer is stable; across the two passes it is not, because the image
    // underneath changed.
    let mut per_version_conflict = 0;
    let mut cross_version_conflict = 0;
    for v in by_version.values() {
        let mut v1 = std::collections::BTreeSet::new();
        let mut v2 = std::collections::BTreeSet::new();
        for entry in v {
            let (ver, out) = entry.split_once('-').unwrap();
            if ver == "v1" {
                v1.insert(out.to_string());
            } else {
                v2.insert(out.to_string());
            }
        }
        if v1.len() > 1 || v2.len() > 1 {
            per_version_conflict += 1;
        }
        if !v1.is_disjoint(&v2) {
            // Some boxes happen to agree; the ones that matter are where they do not.
        } else {
            cross_version_conflict += 1;
        }
    }
    assert_eq!(per_version_conflict, 0, "each pass is internally consistent");
    assert_eq!(cross_version_conflict, 6, "and six of the twelve disagree across the two passes");
}

#[test]
fn the_v2_repair_does_not_touch_a_box_whose_ratio_is_not_the_original() {
    let img = RepairImage { p_width: 6016, p_height: 4016, orientation: 0 };
    for (rn, rd) in [(0, 0), (0, 2), (1, 1), (-1, -1), (9, 16)] {
        let p = Params { cx: 0.2, cy: 0.2, cw: 0.3, ch: 0.65, ratio_n: rn, ratio_d: rd };
        let mut old = p.to_bytes().to_vec();
        old.extend_from_slice(&0i32.to_le_bytes());
        match legacy_params(&old, 2, Some(&img)) {
            Migration::Done { params, new_version } => {
                assert_eq!(new_version, 3);
                assert_eq!(params.to_bytes(), p.to_bytes(), "({rn},{rd}) must pass through");
            }
            other => panic!("({rn},{rd}) rejected: {other:?}"),
        }
    }
}

#[test]
fn the_v2_repair_needs_a_live_image() {
    let p = Params { cx: 0.2, cy: 0.2, cw: 0.3, ch: 0.65, ratio_n: 0, ratio_d: 1 };
    let mut old = p.to_bytes().to_vec();
    old.extend_from_slice(&0i32.to_le_bytes());
    // Without a dev the source's `if(self && self->dev ...)` is false and the box is copied.
    match legacy_params(&old, 2, None) {
        Migration::Done { params, new_version } => {
            assert_eq!(new_version, 3);
            assert_eq!(params.to_bytes(), p.to_bytes());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_v2_repair_is_skipped_when_the_geometry_is_unsafe() {
    // `safe` is `pwd > 4 && pht > 4`; the plan's own "width or height <=4" context is the 4x3 case.
    let img = RepairImage { p_width: 4, p_height: 3, orientation: 0 };
    let p = Params { cx: 0.2, cy: 0.2, cw: 0.3, ch: 0.65, ratio_n: 0, ratio_d: 1 };
    let mut old = p.to_bytes().to_vec();
    old.extend_from_slice(&0i32.to_le_bytes());
    match legacy_params(&old, 2, Some(&img)) {
        Migration::Done { params, .. } => assert_eq!(params.to_bytes(), p.to_bytes()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_zero_width_box_is_repaired_rather_than_divided_by_zero() {
    // `zero width or height`: dx is 0, so `dx/dy` is 0 and `dy/dx` is +Inf; `feqf` is false for both
    // and the repair runs. The landscape/unflipped arm then recomputes the bottom against dx = 0,
    // which lands exactly on cy - a degenerate box, not a crash, and not the value it started with.
    let img = RepairImage { p_width: 6016, p_height: 4016, orientation: 0 };
    let p = Params { cx: 0.2, cy: 0.2, cw: 0.2, ch: 0.6, ratio_n: 0, ratio_d: 1 };
    let mut old = p.to_bytes().to_vec();
    old.extend_from_slice(&0i32.to_le_bytes());
    match legacy_params(&old, 2, Some(&img)) {
        Migration::Done { params, .. } => {
            assert_eq!(params.ch.to_bits(), p.cy.to_bits(), "the recomputed edge lands on cy");
            assert_eq!(params.cw.to_bits(), p.cw.to_bits(), "cw is untouched on this arm");
        }
        other => panic!("{other:?}"),
    }
}

// ---------------------------------------------------------------- gate 2: ROI and the point maps

#[test]
fn roi_negotiation_matches_the_captured_sequence() {
    let v = common::load(&common::fixtures().join("roi-and-point-transform-sequence.json"));
    let rows = v["probes"].as_array().expect("probes");
    let mut probes = 0;
    let mut point_calls = 0;
    for p in rows {
        let Some(rect) = p.get("rect").and_then(|r| r.as_array()) else { continue };
        let r: Vec<f32> = rect.iter().map(|x| x.as_f64().unwrap() as f32).collect();
        let rn = p["ratio"][0].as_i64().unwrap() as i32;
        let rd = p["ratio"][1].as_i64().unwrap() as i32;
        let piece = Data {
            aspect: 0.0,
            cx: clamp(r[0], 0.0, 1.0 - MIN_CROP_SIZE),
            cy: clamp(r[1], 0.0, 1.0 - MIN_CROP_SIZE),
            cw: clamp(r[2], MIN_CROP_SIZE, 1.0),
            ch: clamp(r[3], MIN_CROP_SIZE, 1.0),
            ratio_n: rn,
            ratio_d: rd,
        };
        let pipe = common::pipe(p["roi"]["pipe_type"].as_i64().unwrap() as i32);

        // `modify_roi_in` from the captured roi_out.
        let roi_out = common::roi(&p["roi"]["roi_out"]);
        let buf: Vec<i64> = p["roi"]["buf_in_wh"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        let got_in = modify_roi_in(&piece, buf[0] as i32, buf[1] as i32, &roi_out);
        let want_in = common::roi(&p["roi"]["derived_roi_in"]);
        assert_eq!(
            (got_in.x, got_in.y, got_in.width, got_in.height),
            (want_in.x, want_in.y, want_in.width, want_in.height),
            "roi_in rect {r:?} pipe {:?} scale {}",
            pipe,
            roi_out.scale
        );
        assert_eq!(got_in.scale.to_bits(), want_in.scale.to_bits());

        // The capture ramps across the scaled frame, which is the `buf_in` the harness handed the piece.
        let scaled_w = buf[0] as i32;
        let scaled_h = buf[1] as i32;
        let buf_in = Roi::with_scale(0, 0, scaled_w, scaled_h, roi_out.scale);
        for call in p["points"].as_array().unwrap() {
            let count = call["count"].as_i64().unwrap() as usize;
            let mut fwd: Vec<f32> = (0..count)
                .flat_map(|i| {
                    let t = i as f32 / count as f32;
                    [t * scaled_w as f32, t * scaled_h as f32]
                })
                .collect();
            let mut back = fwd.clone();
            distort_transform(&piece, &buf_in, pipe, &mut fwd);
            distort_backtransform(&piece, &buf_in, pipe, &mut back);
            assert_eq!(call["fwd_return"].as_bool(), Some(true));
            assert_eq!(call["back_return"].as_bool(), Some(true));
            let want_f = common::bit_pairs(&call["fwd_first"]);
            let want_b = common::bit_pairs(&call["back_first"]);
            for (i, w) in want_f.iter().enumerate() {
                assert_eq!(
                    fwd[i * 2].to_bits(),
                    w.0.to_bits(),
                    "forward x, rect {r:?} count {count} pair {i}"
                );
                assert_eq!(fwd[i * 2 + 1].to_bits(), w.1.to_bits(), "forward y, rect {r:?} count {count} pair {i}");
            }
            for (i, w) in want_b.iter().enumerate() {
                assert_eq!(back[i * 2].to_bits(), w.0.to_bits(), "backward x, rect {r:?} count {count} pair {i}");
                assert_eq!(back[i * 2 + 1].to_bits(), w.1.to_bits(), "backward y, pair {i}");
            }
            point_calls += 1;
        }
        probes += 1;
    }
    assert_eq!(probes, 144);
    assert_eq!(point_calls, 576, "four counts per probe");
}

#[test]
fn the_crop_offset_is_the_full_frame_roi_out_origin() {
    let v = common::load(&common::fixtures().join("roi-and-point-transform-sequence.json"));
    let mut checked = 0;
    for p in v["probes"].as_array().unwrap() {
        let Some(rect) = p.get("rect").and_then(|r| r.as_array()) else { continue };
        let r: Vec<f32> = rect.iter().map(|x| x.as_f64().unwrap() as f32).collect();
        let piece = Data {
            aspect: 0.0,
            cx: clamp(r[0], 0.0, 1.0 - MIN_CROP_SIZE),
            cy: clamp(r[1], 0.0, 1.0 - MIN_CROP_SIZE),
            cw: clamp(r[2], MIN_CROP_SIZE, 1.0),
            ch: clamp(r[3], MIN_CROP_SIZE, 1.0),
            ratio_n: p["ratio"][0].as_i64().unwrap() as i32,
            ratio_d: p["ratio"][1].as_i64().unwrap() as i32,
        };
        let pipe = common::pipe(p["roi"]["pipe_type"].as_i64().unwrap() as i32);
        let buf: Vec<i64> = p["roi"]["buf_in_wh"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        let roi_out = common::roi(&p["roi"]["roi_out"]);
        // `piece->buf_in` as the pipe hands it over: the already-scaled rectangle.
        let buf_in = Roi::with_scale(0, 0, buf[0] as i32, buf[1] as i32, roi_out.scale);
        let (ox, oy) = crop_offset(&piece, &buf_in, pipe);
        // The capture's own count-1 probe starts at (0,0), so its forward map is the negated offset.
        let one = p["points"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["count"].as_i64() == Some(1))
            .expect("a count-1 probe");
        let w = common::bit_pairs(&one["fwd_first"])[0];
        if ox > 0.0 || oy > 0.0 {
            // The source subtracts both, so a zero component still goes through `0 - 0 = +0`.
            assert_eq!((0.0f32 - ox).to_bits(), w.0.to_bits(), "offset x for {:?}", roi_out);
            assert_eq!((0.0f32 - oy).to_bits(), w.1.to_bits(), "offset y for {:?}", roi_out);
        } else {
            // The source bypasses entirely, so the lane keeps its +0, not a negated zero.
            assert_eq!(0.0f32.to_bits(), w.0.to_bits(), "no offset x, and no sign flip");
            assert_eq!(0.0f32.to_bits(), w.1.to_bits(), "no offset y, and no sign flip");
        }
        checked += 1;
    }
    assert_eq!(checked, 144);
}

#[test]
fn the_point_maps_bypass_when_both_offsets_are_nonpositive() {
    // A box at the origin has an offset of (0, 0) and the source returns without touching the array.
    let piece = Data { aspect: 0.0, cx: 0.0, cy: 0.0, cw: 1.0, ch: 1.0, ratio_n: 0, ratio_d: 0 };
    let buf_in = Roi::with_scale(0, 0, 320, 240, 1.0);
    let mut pts = vec![-0.0f32, f32::from_bits(0x7fc0_0001), f32::INFINITY, -1.25];
    let copy = pts.clone();
    distort_transform(&piece, &buf_in, common::pipe(2), &mut pts);
    distort_backtransform(&piece, &buf_in, common::pipe(2), &mut pts);
    assert_eq!(common::bit_vec(&pts), common::bit_vec(&copy));
}

#[test]
fn the_roi_out_alignment_matches_every_export_and_thumbnail_row() {
    let v = common::load(&common::fixtures().join("ratio-modes-and-export-alignment.json"));
    let mut rows = 0;
    let mut aligned = 0;
    for p in v["probes"].as_array().unwrap() {
        let piece = common::piece(&p["piece"]);
        let pipe = common::pipe(p["roi"]["pipe_type"].as_i64().unwrap() as i32);
        let dims: Vec<i64> = p["dims"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        let rin = Roi::with_scale(0, 0, dims[0] as i32, dims[1] as i32, 1.0);
        let got = modify_roi_out(&piece, &rin, pipe);
        let want = common::roi(&p["roi"]["roi_out"]);
        assert_eq!(
            (got.x, got.y, got.width, got.height),
            (want.x, want.y, want.width, want.height),
            "ratio ({},{}) pipe {:?} dims {:?}",
            piece.ratio_n,
            piece.ratio_d,
            pipe,
            dims
        );
        if pipe.aligns() && piece.ratio_n != 0 && piece.ratio_d != 0 {
            aligned += 1;
        }
        rows += 1;
    }
    assert_eq!(rows, 153, "17 ratios x 3 pipes x 3 dimensions");
    assert_eq!(aligned, 72, "of which the export and thumbnail rows carry both ratio fields");
}

fn clamp(a: f32, mn: f32, mx: f32) -> f32 {
    lx_op_crop::clampf(a, mn, mx)
}

fn _keep<T>(_: T) {}
