use lx_app::{
    controller::{control_index, same_edit},
    headless::{Headless, write_png},
};
use lx_semantic::ControlId;
use std::{path::PathBuf, time::{Duration, Instant}};

mod common;

#[test]
#[ignore = "explicit offscreen GPU UI verification after tiny GPU gates"]
fn solved_advice_preview_and_wb_release() {
    let path = std::env::var_os("LX_SOLVED_ADVICE_RAW")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(lx_app::DEFAULT_RAW));
    let raw = common::CopiedRaw::new(&path);
    let mut h = Headless::new().unwrap();
    let timeout = Duration::from_secs(60);
    h.ui.invoke_harmony_select(6);
    h.load_and_wait(raw.path(), timeout).unwrap();
    let fit = Instant::now();
    h.wait(timeout, |h| h.ui.get_amount_ready() && h.ui.get_best_amount() >= 0).unwrap();
    h.repaint();
    eprintln!("P526 offscreen Fit to advice and marker {:?}", fit.elapsed());
    let text = h.ui.get_harmony_detail();
    assert!(text.contains("Ideal") && text.contains("Reachable") && text.contains("Current"));
    assert_eq!(h.ui.get_amount(), 100);
    let base = h.ctrl.state();
    let output = std::env::var_os("LX_SOLVED_ADVICE_SHOTS").map(PathBuf::from);
    if let Some(dir) = &output {
        write_png(&dir.join("advice-solved.png"), &h.render()).unwrap();
    }
    h.ui.invoke_amount_change(200);
    h.wait(timeout, |h| h.ui.get_amount_ready() && h.ui.get_harmony_previewing()).unwrap();
    assert_eq!(h.ui.get_amount(), 200);
    assert!(same_edit(&h.ctrl.state(), &base));
    if let Some(dir) = &output {
        write_png(&dir.join("advice-solved-200.png"), &h.render()).unwrap();
    }
    let idx = control_index(ControlId::Tint);
    let tint = base.get(ControlId::Tint) + 3.;
    h.ctrl.control_live(idx, tint);
    assert!(h.ui.get_harmony_stale());
    let stale = h.ui.get_harmony_detail();
    assert!(stale.contains("Ideal") && stale.contains("Reachable"));
    h.wait(timeout, |h| h.ctrl.settled()).unwrap();
    assert!(h.ui.get_harmony_stale());
    let released = Instant::now();
    h.ctrl.control_commit(idx, tint);
    h.wait(timeout, |h| !h.ui.get_harmony_stale() && h.ui.get_amount_ready() && h.ui.get_best_amount() >= 0).unwrap();
    h.repaint();
    eprintln!("P526 offscreen WB release to advice and marker {:?}", released.elapsed());
    assert_ne!(stale, h.ui.get_harmony_detail());

    for (control, delta) in [(ControlId::Exposure, 0.25), (ControlId::Shadows, 10.)] {
        let idx = control_index(control);
        let value = h.ctrl.state().get(control) + delta;
        h.ctrl.control_live(idx, value);
        assert!(h.ui.get_harmony_stale());
        h.ctrl.control_commit(idx, value);
        h.wait(timeout, |h| !h.ui.get_harmony_stale() && h.ui.get_amount_ready()).unwrap();
    }
    h.ctrl.mixer_live(0, 12.);
    assert!(h.ui.get_harmony_stale());
    h.ctrl.mixer_commit(0, 12.);
    h.wait(timeout, |h| !h.ui.get_harmony_stale() && h.ui.get_amount_ready()).unwrap();
    h.ui.invoke_ribbon_press(1, 3, 0, 32.);
    h.ui.invoke_ribbon_move(18., false);
    assert!(h.ui.get_harmony_stale());
    h.ui.invoke_ribbon_release(true);
    h.wait(timeout, |h| !h.ui.get_harmony_stale() && h.ui.get_amount_ready()).unwrap();
    h.ctrl.set_character(lx_semantic::RenderingCharacter::AgX);
    h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_amount_ready()).unwrap();
}

