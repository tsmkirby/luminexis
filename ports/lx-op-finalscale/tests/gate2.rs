//! Gate 2 for `lx-op-finalscale`: `modify_roi_in` and the tiling callback, at tolerance 0.
//!
//! `modify_roi_out` does not exist on this module, so the framework copies the rectangle through
//! and gate 2 is the *inverse* negotiation only. The capture records both halves of each probe:
//! `forward` is mode 1 (where the derived rectangle is the bridge's `-12345` placeholder, because
//! `modify_roi_in` never ran) and `inverse` is mode 2 (the requested output rectangle *is* the
//! piece's `roi_out` and only `modify_roi_in` runs).

mod common;

use common::{f32_of, load};
use lx_op_finalscale::{modify_roi_in_for_pipe, pipe, Roi, RoiContext};

fn roi_of(v: &serde_json::Value) -> Roi {
    Roi::new(
        v["x"].as_i64().unwrap() as i32,
        v["y"].as_i64().unwrap() as i32,
        v["w"].as_i64().unwrap() as i32,
        v["h"].as_i64().unwrap() as i32,
        f32_of(&v["scale"]),
    )
}

/// `scale-and-roi-boundaries`: 1200 inverse probes over seven scales (including the two f32
/// neighbours of one), five source sizes, five output sizes, three origins and two pipe kinds.
#[test]
fn every_inverse_roi_row_matches_the_capture() {
    let dir = common::dir("finalscale");
    let v = load(&dir.join("scale-and-roi-boundaries.json"));
    let mut rows = 0;
    let mut upscale_rows = 0;
    for p in v["probes"].as_array().unwrap() {
        let inv = &p["inverse"];
        let roi_out = roi_of(&inv["roi_out"]);
        let ctx = RoiContext {
            buf_in_w: inv["buf_in_wh"][0].as_i64().unwrap() as i32,
            buf_in_h: inv["buf_in_wh"][1].as_i64().unwrap() as i32,
            process_cl_ready: true,
        };
        let bits = inv["pipe_type"].as_i64().unwrap() as i32;

        // No late scaling on these rows: the capture's pipe types are EXPORT and PREVIEW, and
        // neither can satisfy `gui_fullpipe` without `IMAGE`, so the override cannot fire.
        let got = modify_roi_in_for_pipe(&roi_out, &ctx, bits, false);
        let want = roi_of(&inv["derived_roi_in"]);
        assert_eq!(
            got.roi, want,
            "{} s={} in={:?} out={:?} o={:?}",
            p["pipe"],
            f32_of(&p["scale"]),
            p["input_wh"],
            p["output_wh"],
            p["origin"]
        );
        assert_eq!(got.roi.scale.to_bits(), 1.0f32.to_bits(), "the requested scale becomes 1");
        assert_eq!(
            got.process_cl_ready,
            inv["process_cl_ready"].as_bool().unwrap(),
            "{} s={}",
            p["pipe"],
            f32_of(&p["scale"])
        );
        if f32_of(&p["scale"]) > 1.0 {
            upscale_rows += 1;
        }
        rows += 1;
    }
    assert_eq!(rows, 1200);
    assert_eq!(
        upscale_rows, 450,
        "three of the eight scales upscale - f32 next(1), 1.5 and 2 - and each has 150 rows"
    );
}

/// The same rows with the late-scaling override switched on for the pipes that admit it. The
/// capture's two pipe kinds (EXPORT, PREVIEW) do not, which this asserts as a property of the
/// predicate rather than as a missing case.
#[test]
fn the_captured_pipe_kinds_cannot_reach_the_late_scaling_override() {
    assert!(!lx_op_finalscale::gui_fullpipe(pipe::EXPORT, true));
    assert!(!lx_op_finalscale::gui_fullpipe(pipe::PREVIEW, true));
    assert!(lx_op_finalscale::gui_fullpipe(pipe::CANVAS, true));
    assert!(lx_op_finalscale::gui_fullpipe(pipe::IMAGE, true));
}

/// `pipe-enable-policy`'s ROI block: the derived rectangle for each of 48 probes, which covers the
/// late-scaling override for the pipes that admit it.
#[test]
fn the_enable_policy_derived_rectangles_match_the_capture() {
    let dir = common::dir("finalscale");
    let v = load(&dir.join("pipe-enable-policy.json"));
    let mut override_rows = 0;
    let mut rows = 0;
    for p in v["probes"].as_array().unwrap() {
        let r = &p["roi"];
        let roi_out = roi_of(&r["roi_out"]);
        let ctx = RoiContext {
            buf_in_w: r["buf_in_wh"][0].as_i64().unwrap() as i32,
            buf_in_h: r["buf_in_wh"][1].as_i64().unwrap() as i32,
            process_cl_ready: true,
        };
        let bits = r["pipe_type"].as_i64().unwrap() as i32;
        let late = p["late_scaling"].as_bool().unwrap();
        let got = modify_roi_in_for_pipe(&roi_out, &ctx, bits, late);
        let want = roi_of(&r["derived_roi_in"]);
        assert_eq!(got.roi, want, "{} late={late} s={}", p["pipe"], f32_of(&p["scale"]));
        assert_eq!(got.process_cl_ready, r["process_cl_ready"].as_bool().unwrap());
        if late && lx_op_finalscale::gui_fullpipe(bits, true) {
            assert_eq!(want.x, 0);
            assert_eq!(want.y, 0);
            assert_eq!(want.width, ctx.buf_in_w);
            assert_eq!(want.height, ctx.buf_in_h);
            override_rows += 1;
        }
        rows += 1;
    }
    assert_eq!(rows, 48);
    assert_eq!(
        override_rows, 15,
        "five of the eight pipe kinds satisfy the late-scaling predicate: the CANVAS bit test is \
         true for a FULL-only or PREVIEW2-only pipe, and IMAGE is the other arm"
    );
}
