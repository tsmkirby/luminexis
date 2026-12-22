//! A separate process is required because the Slint platform and the engine
//! singleton are initialized once per offscreen process.
use lx_app::headless::Headless;
use lx_chroma::colour::{linear_srgb_to_xyz, srgb_decode};
use lx_chroma::harmony::{ORDER, analyze_harmony};
use lx_semantic::sharpening::Control;
use std::time::Duration;

mod common;
const WAIT: Duration = test_support::COMPLETION;

fn wheel(h: &Headless) -> lx_chroma::Analysis {
    let display = h.ui.get_canvas_image().to_rgba8().unwrap();
    let stride = (display.as_slice().len() / 8192).max(1);
    let xyz = display.as_slice().iter().step_by(stride).map(|p| {
        linear_srgb_to_xyz([p.r, p.g, p.b].map(|c| srgb_decode(f32::from(c) / 255.0)))
    });
    lx_chroma::analysis::analyse_xyz(xyz).unwrap()
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn initial_advice_respects_selection_changes_during_load() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let mut h = Headless::new().unwrap();
    h.ui.invoke_harmony_select(6); // D750 Square has a verified tint.
    h.ctrl.load(fixture.path());
    h.ui.invoke_harmony_select(0); // Auto is already close to perfect.
    h.wait(WAIT, |h| h.ctrl.live_instruments_current() &&
        h.ui.get_harmony_advice() == "No further grading recommended").unwrap();
    assert_eq!(h.ui.get_harmony_selected(), 0);
    assert!(!h.ui.get_harmony_can_apply());
    // The 2026-12-21 owner decision (P6-16) changes the rendered input.
    // The measured D750 Square gain below was calibrated on stock pixels.
    h.ui.invoke_sharpening_commit(Control::Amount as i32, 0.0);
    h.wait(WAIT, |h| h.ctrl.settled() && h.ctrl.live_instruments_current())
        .unwrap();
    h.ui.invoke_harmony_select(6);
    h.wait(WAIT, |h| {
        h.ui.get_harmony_can_apply()
            || matches!(
                h.ui.get_harmony_advice().as_str(),
                "No further grading recommended" | "Advice verification unavailable"
            )
    }).unwrap();
    assert!(
        h.ui.get_harmony_can_apply(),
        "{}: {}",
        h.ui.get_harmony_advice(),
        h.ui.get_harmony_summary()
    );
    let baseline = analyze_harmony(&wheel(&h), None).fit(ORDER[5]).unwrap().score;
    h.ui.invoke_harmony_hover(true);
    let verified = analyze_harmony(&wheel(&h), None).fit(ORDER[5]).unwrap().score;
    assert!(verified - baseline >= lx_app::worker::MIN_HARMONY_GAIN);
}

