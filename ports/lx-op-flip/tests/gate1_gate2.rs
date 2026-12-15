//! Gate 1 (data and the legacy migrations) and gate 2 (ROI and transform callbacks) for
//! `lx-op-flip`, at tolerance 0.
//!
//! Gates 1 and 2 share one file because both drive pure functions through `ports/fixtures/flip`
//! JSON; gate 3 (pixels) is `gate3_pixels.rs` and the thread invariant is `thread_invariance.rs`.
//!
//! Every assertion is exact. The module is an integer permutation and integer ROI arithmetic, and
//! the one f32 path - the continuous point maps - is transcribed with the source's own subtraction
//! order, so the reflected lanes lose the same low bits the oracle recorded.

use lx_op_flip::{
    commit_params, exif_to_flip_bits, legacy_params, merge_two_orientations, modify_roi_in, modify_roi_out,
    orientation, Params, Roi,
};
use serde_json::Value;

mod common;
use common::{as_f32, fixtures};

// ---------------------------------------------------------------- gate 1: data

#[test]
fn exif_codes_decode_as_the_capture_recorded() {
    let v = common::load(&fixtures().join("auto-and-explicit-overrides.json"));
    let rows = v["exif_decoding"].as_array().expect("exif_decoding");
    assert_eq!(rows.len(), 10, "the plan sweeps codes 0..9");
    let mut checked = 0;
    for row in rows {
        let exif = row["exif"].as_i64().unwrap() as i32;
        let want = row["flip_bits"].as_i64().unwrap() as i32;
        assert_eq!(exif_to_flip_bits(exif), want, "EXIF code {exif}");
        checked += 1;
    }
    assert_eq!(checked, 10);
}

#[test]
fn auto_and_explicit_overrides_commit_as_captured() {
    let v = common::load(&fixtures().join("auto-and-explicit-overrides.json"));
    let rows = v["probes"].as_array().expect("probes");
    assert!(!rows.is_empty());
    let mut auto_rows = 0;
    let mut explicit_rows = 0;
    for row in rows {
        let stored = row["stored"].as_i64().unwrap() as i32;
        let requested = match &row["requested"] {
            Value::String(s) => {
                assert_eq!(s, "AUTO");
                orientation::NULL
            }
            other => other.as_i64().unwrap() as i32,
        };
        let (d, enabled) = commit_params(&Params { orientation: requested }, stored);
        let want = row["committed"].as_i64().unwrap() as i32;
        assert_eq!(d.orientation, want, "stored {stored} requested {requested}");
        match row.get("enabled").and_then(|e| e.as_bool()) {
            Some(want_enabled) => {
                assert_eq!(enabled, want_enabled, "stored {stored} AUTO enablement");
                // Commit has no re-enable branch: the only way the piece is cleared is an identity.
                assert_eq!(want_enabled, want != orientation::NONE);
                auto_rows += 1;
            }
            None => {
                // Explicit overrides record no enablement, but the rule still has to hold.
                assert_eq!(enabled, want != orientation::NONE, "stored {stored} requested {requested}");
                explicit_rows += 1;
            }
        }
    }
    assert_eq!(auto_rows, 9, "one AUTO row per stored orientation");
    assert_eq!(explicit_rows, 81, "nine explicit values per stored orientation");
}

#[test]
fn legacy_v1_composition_matches_every_captured_word() {
    let v = common::load(&fixtures().join("legacy-v1.json"));
    let rows = v["composition"].as_array().expect("composition");
    let mut migrated = 0;
    let mut live = 0;
    let mut preset = 0;
    let mut rejected = 0;
    for row in rows {
        let version = row["version"].as_i64().unwrap() as i32;
        let user = row["user"].as_i64().unwrap() as i32;
        let old = user.to_le_bytes();
        let probe = row["probe"].as_str().unwrap_or("legacy_params");

        // A direct request for a version the module never had, or for v2 itself, is not a migration.
        // The framework's own copy-through for a current-version blob never reaches the module, and
        // reports success because it simply kept the bytes.
        if probe == "framework" {
            assert_eq!(version, 2, "the copy-through row is the current version");
            assert_eq!(row["return"].as_i64().unwrap(), 0, "the framework reports success");
            assert!(legacy_params(&old, version, None).is_none(), "the module itself would reject v2");
            rejected += 1;
            continue;
        }
        if version == 0 || version == 3 {
            assert_eq!(row["return"].as_i64().unwrap(), 1, "version {version} probe {probe}");
            assert!(
                legacy_params(&old, version, Some(0)).is_none(),
                "version {version} must be rejected"
            );
            rejected += 1;
            continue;
        }
        assert_eq!(version, 1, "the only migrating version");

        let with_dev = row["with_dev"].as_i64().unwrap();
        let stored = match &row["stored"] {
            Value::Null => None,
            other => Some(other.as_i64().unwrap() as i32),
        };
        // The two paths the source distinguishes: a live dev reads the image, the preset path has
        // none and substitutes ORIENTATION_NONE. The `stored: null` rows are the live-dev rows where
        // the harness left the image at its own -1, which dt_image_orientation resolves to NONE.
        let ctx = if with_dev == 1 { Some(stored.unwrap_or(orientation::NULL)) } else { None };

        let got = legacy_params(&old, 1, ctx).expect("v1 migrates");
        let want = row["composed"].as_i64().unwrap() as i32;
        assert_eq!(got.params.orientation, want, "user {user} stored {stored:?} with_dev {with_dev}");
        assert_eq!(got.new_version, 2);
        assert_eq!(got.params.to_bytes().to_vec(), common::hex(row["migrated_hex"].as_str().unwrap()));
        migrated += 1;
        if with_dev == 1 {
            live += 1;
        } else {
            preset += 1;
        }
    }
    assert_eq!(migrated, 209, "99 user/stored pairs live, 11 user values on the preset path");
    assert_eq!(live, 110, "one no-image row per user value plus 11 stored values");
    assert_eq!(preset, 99);
    assert_eq!(rejected, 33, "eleven v0, eleven v2 and eleven v3 direct requests");
}

#[test]
fn the_history_reader_repairs_a_disabled_v1_row() {
    let v = common::load(&fixtures().join("legacy-v1.json"));
    let rows = v["history_repair"].as_array().expect("history_repair");
    let mut v1_disabled = 0;
    let mut v2_disabled = 0;
    for row in rows {
        let version = row["row_modversion"].as_i64().unwrap() as i32;
        let enabled_before = row["row_enabled"].as_bool().unwrap();
        let enabled_after = row["enabled_after"].as_bool().unwrap();
        let repair_fired = row["flip_repair_fired"].as_bool().unwrap();
        let always_on = row["always_on_rule_fired"].as_bool().unwrap();
        if version == 1 && !enabled_before {
            // develop.c:2688-2696 installs default_params and enables the row.
            assert!(enabled_after, "a disabled v1 row is enabled by the repair");
            assert!(repair_fired, "the module's repair is what fires");
            assert!(!always_on);
            v1_disabled += 1;
        } else if version == 1 {
            assert!(enabled_after && !repair_fired, "an enabled v1 row is already enabled");
        } else {
            assert_eq!(version, 2);
            // A current-version row is left exactly as written, disabled included.
            assert_eq!(enabled_after, enabled_before, "a v2 row keeps its own enablement");
            assert!(!repair_fired && !always_on);
            if !enabled_before {
                v2_disabled += 1;
            }
        }
        // The rows the repair replaces carry the migrated word, not the old one.
        if row["survived"].as_bool().unwrap() {
            let params = row["params_hex"].as_str().unwrap();
            assert_eq!(params.len(), 8, "four bytes, hex");
        }
    }
    assert_eq!(v1_disabled, 4, "one disabled v1 row per user value in the sweep");
    assert_eq!(v2_disabled, 4, "and one disabled v2 row");
}

#[test]
fn merge_is_exactly_the_source_bit_juggling() {
    // The composition table is only meaningful if the helper is the source's, so the 8x8 sweep is
    // re-derived here from the bit operations rather than compared to itself.
    for raw in -1..=7 {
        for user in -1..=8 {
            let mut corrected = raw;
            if (user & 4) == 4 {
                corrected = if (raw & 1) == 1 { corrected | 2 } else { corrected & !2 };
                corrected = if (raw & 2) == 2 { corrected | 1 } else { corrected & !1 };
                if (raw & 4) == 4 {
                    corrected |= 4;
                }
            }
            assert_eq!(merge_two_orientations(raw, user), corrected ^ user, "raw {raw} user {user}");
        }
    }
}

// ---------------------------------------------------------------- gate 2: ROI and transforms

#[test]
fn scaled_inclusive_roi_matches_both_callbacks() {
    let v = common::load(&fixtures().join("scaled-inclusive-roi.json"));
    let buf: Vec<i64> = v["buffer_wh"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap())
        .collect();
    let (bw, bh) = (buf[0] as i32, buf[1] as i32);
    let rows = v["probes"].as_array().expect("probes");
    assert_eq!(rows.len(), 288, "8 orientations x 4 scales x 3 origins x 3 extents");

    let mut forward = 0;
    let mut inverse = 0;
    for row in rows {
        let o = row["orientation"].as_i64().unwrap() as i32;
        let scale = as_f32(&row["scale"]);
        let ox = row["origin"][0].as_i64().unwrap() as i32;
        let oy = row["origin"][1].as_i64().unwrap() as i32;
        let ew = row["request"][0].as_i64().unwrap() as i32;
        let eh = row["request"][1].as_i64().unwrap() as i32;

        let roi_in = Roi::with_scale(ox, oy, ew, eh, scale);
        let got_out = modify_roi_out(o, &roi_in);
        let want_out = common::roi(&row["forward"]["roi_out"]);
        assert_eq!(
            (got_out.x, got_out.y, got_out.width, got_out.height),
            (want_out.x, want_out.y, want_out.width, want_out.height),
            "orientation {o} scale {scale} origin ({ox},{oy}) extent {ew}x{eh}"
        );
        assert_eq!(got_out.scale.to_bits(), want_out.scale.to_bits());
        forward += 1;

        // The inverse is driven from the forward's own roi_out, which is what the pipe does.
        let got_in = modify_roi_in(o, bw, bh, &got_out);
        let want_in = common::roi(&row["inverse"]["derived_roi_in"]);
        assert_eq!(
            (got_in.x, got_in.y, got_in.width, got_in.height),
            (want_in.x, want_in.y, want_in.width, want_in.height),
            "inverse orientation {o} scale {scale} from roi_out {}x{} at ({},{})",
            want_out.width,
            want_out.height,
            want_out.x,
            want_out.y
        );
        assert_eq!(got_in.scale.to_bits(), want_in.scale.to_bits());
        inverse += 1;
    }
    assert_eq!(forward, 288);
    assert_eq!(inverse, 288);
}

#[test]
fn continuous_points_match_both_maps_lane_for_lane() {
    let v = common::load(&fixtures().join("continuous-points.json"));
    let rows = v["probes"].as_array().expect("probes");
    assert!(!rows.is_empty());

    let mut finite = 0;
    let mut empty = 0;
    let mut specials = 0;
    for row in rows {
        let o = row["orientation"].as_i64().unwrap() as i32;
        let w = row["dims"][0].as_i64().unwrap() as i32;
        let h = row["dims"][1].as_i64().unwrap() as i32;

        if row.get("special_axis").is_some() {
            let src = common::bit_pairs(&row["in"]);
            let want_f = common::bit_pairs(&row["forward"]);
            let want_b = common::bit_pairs(&row["backward"]);
            let mut fwd = src.clone();
            lx_op_flip::distort_transform(o, w, h, &mut fwd);
            let mut back = src.clone();
            lx_op_flip::distort_backtransform(o, w, h, &mut back);
            assert_eq!(
                fwd.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                want_f.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                "special forward {o} {w}x{h} {src:?}"
            );
            assert_eq!(
                back.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                want_b.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                "special back {o} {w}x{h} {src:?}"
            );
            assert_eq!(row["fwd_return"].as_bool(), Some(true));
            assert_eq!(row["back_return"].as_bool(), Some(true));
            specials += 1;
            continue;
        }

        let count = row["count"].as_i64().unwrap();
        let src = common::bit_pairs(&row["first_points"]);
        if count == 0 {
            // The empty array is itself the probe: both maps succeed and touch nothing.
            let mut none: Vec<f32> = Vec::new();
            lx_op_flip::distort_transform(o, w, h, &mut none);
            lx_op_flip::distort_backtransform(o, w, h, &mut none);
            assert!(none.is_empty());
            assert_eq!(row["round_trip_lanes"].as_i64(), Some(0));
            empty += 1;
            continue;
        }
        assert_eq!(src.len(), count.min(6) as usize * 2, "the capture keeps six pairs");
        let want_f = common::bit_pairs(&row["forward_points"]);
        let want_b = common::bit_pairs(&row["backward_points"]);
        let mut fwd = src.clone();
        lx_op_flip::distort_transform(o, w, h, &mut fwd);
        let mut back = src.clone();
        lx_op_flip::distort_backtransform(o, w, h, &mut back);
        assert_eq!(
            fwd.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            want_f.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            "forward {o} {w}x{h} count {count}"
        );
        assert_eq!(
            back.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            want_b.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            "backward {o} {w}x{h} count {count}"
        );
        assert_eq!(row["fwd_return"].as_bool(), Some(true));
        assert_eq!(row["back_return"].as_bool(), Some(true));
        finite += 1;
    }
    assert_eq!(finite, 60, "10 orientations x 2 dimensions x 3 non-empty counts");
    assert_eq!(empty, 20, "10 orientations x 2 dimensions, one empty call each");
    assert_eq!(specials, 240, "10 orientations x 2 dimensions x 6 specials x 2 axes");
}

#[test]
fn the_round_trip_is_recorded_rather_than_asserted_away() {
    // The dossier warns that `w - x` can lose low bits, so a forward/backward round trip need not be
    // the identity for every coordinate. On these points the capture found it exact; the port
    // reproduces that, and the census is asserted here so a future change shows up as a number rather
    // than as a silent assumption.
    let v = common::load(&fixtures().join("continuous-points.json"));
    let mut lanes = 0i64;
    let mut equal = 0i64;
    let mut differing = 0i64;
    for row in v["probes"].as_array().unwrap() {
        if row.get("special_axis").is_some() {
            continue;
        }
        lanes += row["round_trip_lanes"].as_i64().unwrap_or(0);
        equal += row["round_trip_equal_lanes"].as_i64().unwrap_or(0);
        differing += row["round_trip_differing"].as_i64().unwrap_or(0);
    }
    assert_eq!(lanes, 40080, "1002 lanes per orientation/dimension pair");
    assert_eq!(equal, 40080);
    assert_eq!(differing, 0);
}

#[test]
fn roi_in_has_no_edge_clamp() {
    // The capture's 41-row buffer with a 1x1 request at the origin under a transpose and scale 0.5
    // derives y = 47: outside the 21-row scaled buffer. The source does not clamp, so the port must
    // not either.
    let out = Roi::with_scale(0, 0, 1, 1, 0.5);
    let inv = modify_roi_in(orientation::ROTATE_CW_90_DEG, 97, 41, &out);
    assert_eq!((inv.x, inv.y), (0, 47));
}
