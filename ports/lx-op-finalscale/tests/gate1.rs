//! Gate 1 for `lx-op-finalscale`: the params, the history decisions, the enablement bits, the
//! tiling factors and the preference resolution, at tolerance 0.
//!
//! Finalscale owns no `legacy_params` and owns no geometry of its own beyond the ROI callback, so
//! this gate is params + `commit_params` + `tiling_callback` + the interpolator factory.

mod common;

use common::{bits_of, f32_of, load};
use lx_op_finalscale::{
    commit_enabled, history_row, tiling_callback, HistoryDecision, Interpolator, Params, Roi,
    MODULE_VERSION,
};

#[test]
fn the_dummy_parameter_round_trips() {
    for dummy in [0, 37, -1] {
        let p = Params { dummy };
        assert_eq!(Params::from_bytes(&p.to_bytes()), Some(p));
    }
    assert_eq!(Params::from_bytes(&[]), None);
}

/// `pipe-enable-policy`: every pipe kind × late scaling × scale, compared on enablement and on the
/// `process_cl_ready` the ROI callback leaves behind.
#[test]
fn the_enablement_and_tiling_rows_match_the_capture() {
    let dir = common::dir("finalscale");
    let v = load(&dir.join("pipe-enable-policy.json"));
    let mut rows = 0;
    for p in v["probes"].as_array().unwrap() {
        let bits = p["roi"]["pipe_type"].as_i64().unwrap() as i32;
        let late = p["late_scaling"].as_bool().unwrap();
        assert_eq!(commit_enabled(bits, late), p["enabled"].as_bool().unwrap(), "{} late={late}", p["pipe"]);
        // The ROI row's process_cl_ready is the post-callback flag, which the scale decides.
        let cl_want = p["roi"]["process_cl_ready"].as_bool().unwrap();
        let scale = f32_of(&p["scale"]);
        assert_eq!(scale > 1.0, !cl_want, "{} s={scale}", p["pipe"]);

        let roi_in = Roi::new(
            p["roi"]["derived_roi_in"]["x"].as_i64().unwrap() as i32,
            p["roi"]["derived_roi_in"]["y"].as_i64().unwrap() as i32,
            p["roi"]["derived_roi_in"]["w"].as_i64().unwrap() as i32,
            p["roi"]["derived_roi_in"]["h"].as_i64().unwrap() as i32,
            f32_of(&p["roi"]["derived_roi_in"]["scale"]),
        );
        let roi_out = Roi::new(
            p["roi"]["roi_out"]["x"].as_i64().unwrap() as i32,
            p["roi"]["roi_out"]["y"].as_i64().unwrap() as i32,
            p["roi"]["roi_out"]["w"].as_i64().unwrap() as i32,
            p["roi"]["roi_out"]["h"].as_i64().unwrap() as i32,
            f32_of(&p["roi"]["roi_out"]["scale"]),
        );
        let t = tiling_callback(&roi_in, &roi_out);
        let want = &p["tiling"];
        assert_eq!(bits_of(&want["factor"]), t.factor.to_bits(), "{} factor", p["pipe"]);
        assert_eq!(bits_of(&want["factor_cl"]), t.factor_cl.to_bits(), "{} factor_cl", p["pipe"]);
        assert_eq!(bits_of(&want["maxbuf"]), t.maxbuf.to_bits());
        assert_eq!(bits_of(&want["maxbuf_cl"]), t.maxbuf_cl.to_bits());
        assert_eq!(bits_of(&want["overhead"]), t.overhead.to_bits());
        assert_eq!(bits_of(&want["overlap"]), t.overlap.to_bits());
        assert_eq!(bits_of(&want["align"]), t.align.to_bits());
        // The capture's own `area_ratio` is the tiling ratio, recomputed here from the same
        // rectangles: it is 1 for every row, which is why every factor is exactly 2.
        assert_eq!(f32_of(&p["area_ratio"]).to_bits(), 1.0f32.to_bits(), "{} area ratio", p["pipe"]);
        rows += 1;
    }
    assert_eq!(rows, 48, "8 pipe kinds x 2 late values x 3 scales");
}

/// `history-v1-dummy`: v1 has one dummy `int` and the module owns **no** `legacy_params`, so the
/// harness's direct probe fails for every version, and the framework's own row decision is what
/// keeps, defaults or drops a row.
#[test]
fn the_history_rows_match_the_capture() {
    let dir = common::dir("finalscale");
    let v = load(&dir.join("history-v1-dummy.json"));
    assert_eq!(v["module_version"].as_i64().unwrap() as i32, MODULE_VERSION);
    let mut rows = 0;
    for p in v["probes"].as_array().unwrap() {
        let version = p["version"].as_i64().unwrap() as i32;
        let dummy = p["dummy"].as_i64().unwrap() as i32;
        let blob = p["bytes"].as_i64().unwrap() as usize;
        let mut bytes = Params { dummy }.to_bytes().to_vec();
        bytes.resize(blob, 0xEE);
        bytes.truncate(blob);
        // The direct probe of `dt_iop_legacy_params` reports the missing function, at every
        // version including the current one: the module has no migration to offer.
        assert_eq!(p["error"].as_str().unwrap(), "module has no legacy_params", "{version}/{dummy}/{blob}");

        // The framework never asks `legacy_params` about a row at the current version; it copies
        // the blob when the size matches and installs the defaults when the row is empty.
        let framework = |version: i32| -> (HistoryDecision, bool) {
            history_row(version, true, &bytes)
        };
        match version.cmp(&MODULE_VERSION) {
            std::cmp::Ordering::Less => {
                let (decision, enabled) = framework(version);
                assert_eq!(decision, HistoryDecision::Drop, "{version}/{dummy}/{blob}");
                assert!(!enabled);
            }
            std::cmp::Ordering::Greater => {
                let (decision, enabled) = framework(version);
                assert_eq!(decision, HistoryDecision::Defaults);
                assert!(enabled);
            }
            std::cmp::Ordering::Equal => {
                let (decision, enabled) = framework(version);
                let want = if blob >= Params::BYTES {
                    HistoryDecision::Keep(Params::from_bytes(&bytes).unwrap())
                } else {
                    // `param_length == 0` is the auto-init-preset case: the defaults are copied.
                    HistoryDecision::Keep(Params::default())
                };
                assert_eq!(decision, want, "{version}/{dummy}/{blob}");
                assert!(enabled, "the row is default-enabled and hidden");
            }
        }
        rows += 1;
    }
    assert_eq!(rows, 27, "3 versions x 3 dummy values x 3 payload sizes");
    assert!(v["module_enabled"].as_bool().unwrap(), "the module is default-enabled");
}

/// `preferences-and-wrapper-phase`: the resolved interpolator for each preference name, the phase
/// per axis, and the tiling factors. The warp key never drives this module.
#[test]
fn the_preference_and_phase_rows_match_the_capture() {
    let dir = common::dir("finalscale");
    let v = load(&dir.join("preferences-and-wrapper-phase.json"));
    let mut rows = 0;
    let mut seen_prefs = std::collections::BTreeSet::new();
    for p in v["probes"].as_array().unwrap() {
        let pref = p["pref"].as_str().unwrap();
        seen_prefs.insert(pref.to_string());
        let resolved = &p["resolved"];
        let want = match pref {
            "bilinear" => Interpolator::Bilinear,
            "bicubic" => Interpolator::Bicubic,
            "lanczos2" => Interpolator::Lanczos2,
            "lanczos3" => Interpolator::Lanczos3,
            // The capture set the key to "" for all three, and the factory fell back.
            "fresh config" | "factory null" | "unknown" => Interpolator::Bilinear,
            other => panic!("unexpected preference {other}"),
        };
        let name = resolved["name"].as_str().unwrap();
        assert_eq!(Interpolator::from_name(name), Some(want), "{pref}");
        assert_eq!(resolved["rc"].as_i64().unwrap(), 0);
        assert_eq!(resolved["id"].as_i64().unwrap() as i32, want.id(), "{pref}");
        assert_eq!(resolved["half_width"].as_i64().unwrap() as i32, want.half_width(), "{pref}");
        // The factory call the capture made: it had just written "" into the key.
        let stored = match pref {
            "fresh config" | "factory null" | "unknown" => "",
            other => other,
        };
        if stored.is_empty() {
            assert_eq!(Interpolator::from_preference(Some(stored)), Interpolator::Bilinear, "{pref}");
        } else {
            assert_eq!(Interpolator::from_preference(Some(stored)), want, "{pref}");
        }

        // The phase per axis is max(0, roi_out.origin); the input origin plays no part.
        let ox = p["out_origin"][0].as_i64().unwrap() as i32;
        let oy = p["out_origin"][1].as_i64().unwrap() as i32;
        assert_eq!(ox.max(0), p["phase"][0].as_i64().unwrap() as i32, "{pref}");
        assert_eq!(oy.max(0), p["phase"][1].as_i64().unwrap() as i32, "{pref}");
        rows += 1;
    }
    assert_eq!(rows, 378, "7 preferences x 3 pipes x 3 scales x 6 origin pairs");
    assert_eq!(seen_prefs.len(), 7);
}

/// The capture's own statement that the warp key has no effect on the resolved interpolator: every
/// warp value produced the same resolution for a given preference.
#[test]
fn the_warp_preference_does_not_drive_this_module() {
    let dir = common::dir("finalscale");
    let v = load(&dir.join("preferences-and-wrapper-phase.json"));
    let mut by_pref: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> = Default::default();
    for p in v["probes"].as_array().unwrap() {
        by_pref
            .entry(p["pref"].as_str().unwrap().to_string())
            .or_default()
            .insert(interp_id(&p["resolved"]));
    }
    for (pref, ids) in by_pref {
        assert_eq!(ids.len(), 1, "{pref} resolved to {ids:?}");
    }
}

fn interp_id(v: &serde_json::Value) -> String {
    format!("{}:{}", v["id"].as_i64().unwrap(), v["name"].as_str().unwrap())
}

/// `scale-and-roi-boundaries` forward pass: `modify_roi_out` is the framework's identity copy, so
/// the ROI row's own rectangle is unchanged and only enablement and CL readiness come out of it.
#[test]
fn the_forward_roi_rows_only_report_enablement() {
    let dir = common::dir("finalscale");
    let v = load(&dir.join("scale-and-roi-boundaries.json"));
    let mut rows = 0;
    for p in v["probes"].as_array().unwrap() {
        let f = &p["forward"];
        // `modify_roi_out` does not exist on this module, so the framework copies roi_in to
        // roi_out: the two rectangles in the capture are equal.
        assert_eq!(f["roi_in"], f["roi_out"], "{}", p["scale_name"]);
        let bits = f["pipe_type"].as_i64().unwrap() as i32;
        let enabled = commit_enabled(bits, false);
        assert_eq!(enabled, f["enabled"].as_bool().unwrap(), "{} s={}", p["pipe"], p["scale_name"]);
        // Mode 1 calls `modify_roi_out` only, and finalscale does not implement one, so the
        // callback that clears CL readiness never runs: the forward rows always report it ready,
        // upscales included. The inverse rows are where the clearing shows.
        assert!(f["process_cl_ready"].as_bool().unwrap(), "{} s={}", p["pipe"], p["scale_name"]);
        // The derived rectangle is the bridge's -12345 placeholder in mode 1, i.e. it was never
        // written: `modify_roi_in` is not on this path.
        assert_eq!(f["derived_roi_in"]["x"].as_i64().unwrap(), -12345);
        rows += 1;
    }
    assert_eq!(rows, 1200);
}
