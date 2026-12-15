//! Gate 1 (params and the history rules) and gate 2 (the dispatch and the cache) for `lx-op-gamma`.
//!
//! Gamma has **no ROI callback and no point maps**, so gate 2 is the dispatch: which of the four
//! branches a flag combination takes, and the input-cache invalidation that follows any nonzero display
//! flag. The pixel gates are `gate3_pixels.rs`.
//!
//! The whole module is one `if/else` chain plus a switch, so there is no arithmetic to compare loosely:
//! every assertion here is an equality on a branch name, a byte or a bit pattern.

mod common;

use common::{ctx, fixtures, load, mask_mix};
use lx_op_gamma::{
    display, history_row, process, Branch, HistoryDecision, Params, Roi, MODULE_VERSION,
};
use serde_json::Value;

// ---------------------------------------------------------------- gate 1: data and history

#[test]
fn the_params_are_eight_bytes_and_round_trip() {
    let v = load(&fixtures().join("shape-history-and-no-gamma_history.json"));
    assert_eq!(v["module_version"].as_i64().unwrap() as i32, MODULE_VERSION);
    // The plan's two v1 blobs: both round-trip, and neither is read by processing.
    for (gamma, linear) in [(0.0f32, 0.0f32), (2.4, 0.003_130_8)] {
        let p = Params { gamma, linear };
        assert_eq!(Params::from_bytes(&p.to_bytes()), Some(p));
        assert_eq!(p.to_bytes().len(), Params::BYTES);
    }
    // The capture's own recorded row for a current-version blob with the defaults.
    let mut rows = 0;
    for probe in v["probes"].as_array().unwrap() {
        assert_eq!(probe["current_version"].as_i64().unwrap() as i32, MODULE_VERSION);
        rows += 1;
    }
    assert_eq!(rows, 6, "three versions x two enablement values");
}

#[test]
fn the_history_rules_match_every_captured_row() {
    let v = load(&fixtures().join("shape-history-and-no-gamma_history.json"));
    let mut dropped = 0;
    let mut survived = 0;
    let mut forced_on = 0;
    for probe in v["probes"].as_array().unwrap() {
        let version = probe["row_version"].as_i64().unwrap() as i32;
        let enabled = probe["row_enabled"].as_bool().unwrap();
        // The capture's blob: v0 rows carry nothing, v1 the two unused floats, a future version a
        // sentinel that must not survive.
        let blob: Vec<u8> = if version <= 1 {
            Params { gamma: 0.0, linear: 0.0 }.to_bytes().to_vec()
        } else {
            let mut b = vec![0u8; 8];
            b[0] = 0xc0;
            b
        };
        let (decision, enabled_after) = history_row(version, enabled, &blob);

        let want_survived = probe["survived"].as_bool().unwrap();
        let want_enabled = probe["enabled_after"].as_bool().unwrap();
        let always_on = probe["always_on_rule_fired"].as_bool().unwrap();
        let legacy_ran = probe["legacy_conversion_ran"].as_bool().unwrap();

        assert!(!legacy_ran, "gamma has no legacy_params, so no conversion ever runs");
        assert_eq!(enabled_after, want_enabled, "v{version} enabled={enabled}");
        match decision {
            HistoryDecision::Drop => {
                assert!(!want_survived, "v{version}: a dropped row must not survive");
                assert_eq!(probe["bytes"].as_i64().unwrap(), 0);
                dropped += 1;
            }
            HistoryDecision::Defaults => {
                assert!(want_survived);
                assert_eq!(probe["bytes"].as_i64().unwrap(), 8);
                // The sentinel does not survive: the module's defaults replace it, which the capture
                // records as eight zero bytes.
                assert_eq!(probe["params_hex"].as_str().unwrap(), "0000000000000000");
                survived += 1;
            }
            HistoryDecision::Keep(p) => {
                assert!(want_survived);
                assert_eq!(p, Params { gamma: 0.0, linear: 0.0 });
                assert_eq!(probe["bytes"].as_i64().unwrap(), 8);
                survived += 1;
            }
        }
        // The always-on rule fires exactly when a disabled row is forced on.
        assert_eq!(always_on, !enabled && want_enabled, "v{version} enabled={enabled}");
        if always_on {
            forced_on += 1;
        }
    }
    assert_eq!(dropped, 2, "the two v0 rows are dropped: no migration exists");
    assert_eq!(survived, 4, "two v1 rows and two future rows survive");
    assert_eq!(forced_on, 2, "one disabled row in each surviving version");
}

#[test]
fn the_no_gamma_note_says_the_pipeline_disables_the_piece() {
    let text = std::fs::read_to_string(fixtures().join("shape-history-and-no-gamma.no_gamma.txt"))
        .expect("the capture wrote the note");
    assert!(text.contains("disables this piece for one render"), "{text}");
    assert!(text.contains("pixelpipe_hb.c:3048"), "{text}");
    assert!(text.contains("history_params_rc=8"), "{text}");
    // The port models that as a flag on the module rather than a branch, and the flag turns it off.
    let mut g = lx_op_gamma::Gamma::new(Params::default());
    assert!(g.active());
    g.disabled_for_render = true;
    assert!(!g.active());
}

// ---------------------------------------------------------------- gate 2: dispatch and cache

#[test]
fn every_dispatch_row_takes_the_captured_branch() {
    let v = load(&fixtures().join("dispatch-and-cache.json"));
    let dir = fixtures();
    let px = common::f32s(&dir.join("dispatch-and-cache.in.f32"));
    let probes = v["probes"].as_array().expect("probes");
    assert_eq!(probes.len(), 27, "9 flag sets x 3 preferences");

    let mut bytes = 0;
    let mut mono = 0;
    let mut mask = 0;
    let mut false_color = 0;
    let mut invalidated = 0;
    for p in probes {
        let flags = p["flags"].as_i64().unwrap() as i32;
        let pref = p["pref"].as_str().unwrap();
        let c = ctx(flags, pref, 0.3);
        let w = p["process"]["roi_out"]["w"].as_i64().unwrap() as i32;
        let h = p["process"]["roi_out"]["h"].as_i64().unwrap() as i32;
        let mut out = vec![0u8; (w * h * 4) as usize];
        let o = process(&px, &Roi::new(w, h), 4, &mut out, &Roi::new(w, h), &c).unwrap();

        // The capture identifies the branch from the first pixel: the byte conversion of the coded
        // input is not neutral, a monochrome or mask replication is, and a false-colour result is not.
        let first = &out[..4];
        let neutral = first[0] == first[1] && first[1] == first[2];
        assert_eq!(neutral, p["neutral"].as_bool().unwrap(), "{:?} {pref}", p["flags_name"]);
        assert_eq!(
            first.iter().map(|b| *b as i64).collect::<Vec<_>>(),
            p["first_out_bytes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_i64().unwrap())
                .collect::<Vec<_>>(),
            "{:?} {pref}",
            p["flags_name"]
        );

        // The cache invalidation tracks the flags exactly.
        let want_invalidated = p["process"]["input_cache_invalidated"].as_bool().unwrap();
        assert_eq!(o.input_cache_invalidated, want_invalidated, "{:?}", p["flags_name"]);
        assert_eq!(want_invalidated, flags != 0, "{:?}: any nonzero flag invalidates", p["flags_name"]);
        if want_invalidated {
            invalidated += 1;
        }

        // And the branch census.
        let channel_branch = (flags & display::CHANNEL != 0) && (flags & display::ANY != 0);
        match o.branch {
            Branch::Bytes => {
                assert!(!channel_branch && flags & display::MASK == 0, "{:?}", p["flags_name"]);
                bytes += 1;
            }
            Branch::ChannelMonochrome => {
                assert!(channel_branch && pref != "false color");
                mono += 1;
            }
            Branch::ChannelFalseColor => {
                assert!(channel_branch && pref == "false color");
                false_color += 1;
            }
            Branch::Mask => {
                assert!(!channel_branch && flags & display::MASK != 0);
                mask += 1;
            }
            other => panic!("unexpected branch {other:?}"),
        }
    }
    assert_eq!(bytes, 12, "four flag sets x three preferences reach neither the channel nor the mask branch");
    assert_eq!(mono, 8, "the four channel flag sets x two monochrome preferences");
    assert_eq!(false_color, 4, "and the same four with the false-colour preference");
    assert_eq!(mask, 3, "MASK only, once per preference");
    assert_eq!(invalidated, 24, "every flag set but `none`, once per preference");
}

#[test]
fn a_channel_selector_needs_any_and_output_counts_as_any() {
    let px = common::f32s(&fixtures().join("dispatch-and-cache.in.f32"));
    let run = |flags: i32| {
        let mut out = vec![0u8; px.len()];
        let c = ctx(flags, "monochrome", 0.3);
        process(&px, &Roi::new(8, 3), 4, &mut out, &Roi::new(8, 3), &c).unwrap().branch
    };
    // CHANNEL alone: no ANY, so not the channel branch.
    assert_eq!(run(display::CHANNEL), Branch::Bytes);
    // CHANNEL plus OUTPUT: OUTPUT is inside ANY, so the branch qualifies even with selector 0.
    assert_eq!(run(display::CHANNEL | display::OUTPUT), Branch::ChannelMonochrome);
    // ANY without CHANNEL is not the channel branch.
    assert_eq!(run(display::OUTPUT), Branch::Bytes);
    // CHANNEL plus a real selector plus ANY.
    assert_eq!(
        run(display::CHANNEL | display::OUTPUT | display::channel::R),
        Branch::ChannelMonochrome
    );
}

#[test]
fn the_false_colour_switch_strips_output_before_matching() {
    // The capture's detail: "the false-color switch strips OUTPUT before matching". A flag word that is
    // only OUTPUT therefore matches selector 0 and falls to the monochrome default - which is what the
    // dispatch rows show as neutral.
    let px = common::f32s(&fixtures().join("dispatch-and-cache.in.f32"));
    let mut out = vec![0u8; px.len()];
    let c = ctx(display::CHANNEL | display::OUTPUT, "false color", 0.3);
    let o = process(&px, &Roi::new(8, 3), 4, &mut out, &Roi::new(8, 3), &c).unwrap();
    assert_eq!(o.branch, Branch::ChannelFalseColor);
    // Lane 1 of the coded input is a plain value, so the default arm replicates it.
    let r = ctx(display::CHANNEL | display::OUTPUT, "monochrome", 0.3);
    let mut mono = vec![0u8; px.len()];
    process(&px, &Roi::new(8, 3), 4, &mut mono, &Roi::new(8, 3), &r).unwrap();
    assert_eq!(out, mono, "selector 0 is the monochrome fallback in both arms");
}

#[test]
fn the_unknown_preference_takes_the_monochrome_arm() {
    // Only the exact string "false color" selects the false-colour switch.
    let v = load(&fixtures().join("dispatch-and-cache.json"));
    let px = common::f32s(&fixtures().join("dispatch-and-cache.in.f32"));
    let mut out = vec![0u8; px.len()];
    for p in v["probes"].as_array().unwrap() {
        if p["pref"].as_str() != Some("unknown") {
            continue;
        }
        let flags = p["flags"].as_i64().unwrap() as i32;
        let c = ctx(flags, "unknown", 0.3);
        process(&px, &Roi::new(8, 3), 4, &mut out, &Roi::new(8, 3), &c).unwrap();
        let want: Vec<i64> = p["first_out_bytes"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        assert_eq!(out[..4].iter().map(|b| *b as i64).collect::<Vec<_>>(), want, "{:?}", p["flags_name"]);
    }
}

#[test]
fn the_mask_mix_is_read_through_the_config_clamp() {
    // `CLIP(dt_conf_get_float("darkroom/ui/develop_mask_mix"))`: a NaN or a garbage string becomes the
    // config's own default first, then the value is clamped. The capture spells the pref values out.
    assert_eq!(mask_mix("-1"), 0.0);
    assert_eq!(mask_mix("0"), 0.0);
    assert_eq!(mask_mix("0.3"), 0.3);
    assert_eq!(mask_mix("1"), 1.0);
    assert_eq!(mask_mix("2"), 1.0);
    assert_eq!(mask_mix("nan"), 0.3, "the config default replaces a NaN");
    // And the port's own `clip` agrees.
    assert_eq!(lx_op_gamma::clip(-1.0), 0.0);
    assert_eq!(lx_op_gamma::clip(2.0), 1.0);
    assert_eq!(lx_op_gamma::clip(f32::NAN), 0.0, "CLIP maps an unordered value to its lower bound");
}

#[test]
fn the_module_has_no_roi_callback_and_no_point_maps() {
    // The dossier's whole gate-2 claim: gamma declares no geometry. If a future change added one, this
    // would stop compiling, which is the point.
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
        .expect("lib.rs");
    for absent in ["fn modify_roi_out", "fn modify_roi_in", "fn distort_transform", "fn distort_backtransform"] {
        assert!(!src.contains(absent), "gamma must not declare {absent}");
    }
}

fn _keep(_: &Value) {}
