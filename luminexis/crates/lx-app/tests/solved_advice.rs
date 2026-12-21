use lx_app::{
    controller::{control_index, same_edit},
    headless::Headless,
};
use lx_semantic::ControlId;
use std::{path::PathBuf, time::{Instant}};

mod common;

fn assert_fit_card(h: &Headless, amount: i32) -> (String, String) {
    let summary = h.ui.get_harmony_summary();
    let (before, after) = summary.split_once(" → ").unwrap();
    let before = before.rsplit_once(' ').unwrap().1;
    let (after, amount_label) = after.split_once(" at ").unwrap();
    assert_eq!(amount_label, format!("{amount}%"));
    assert!(before.ends_with('%'));
    if h.ui.get_amount_ready() {
        assert!(after.ends_with('%'), "{summary}");
    }
    let detail = h.ui.get_harmony_detail();
    assert_eq!(detail.split_once(" · Current ").unwrap().1, before);
    (before.into(), after.into())
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
#[ignore = "explicit offscreen GPU UI verification after tiny GPU gates"]
fn solved_advice_preview_and_wb_release() {
    if test_support::run_isolated() {
        return;
    }
    let path = std::env::var_os("LX_SOLVED_ADVICE_RAW")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(lx_app::DEFAULT_RAW));
    let raw = common::CopiedRaw::new(&path);
    let mut h = Headless::new().unwrap();
    let timeout = test_support::COMPLETION;
    h.ui.invoke_harmony_select(6);
    h.load_and_wait(raw.path(), timeout).unwrap();
    let fit = Instant::now();
    h.wait(timeout, |h| h.ui.get_amount_ready() && h.ui.get_best_amount() >= 0).unwrap();
    h.repaint();
    eprintln!("P526 offscreen Fit to advice and marker {:?}", fit.elapsed());
    let text = h.ui.get_harmony_detail();
    assert!(text.contains("Ideal") && text.contains("Reachable") && text.contains("Current"));
    assert_eq!(h.ui.get_amount(), 100);
    let (current, _) = assert_fit_card(&h, 100);
    let base = h.ctrl.state();
    let output = std::env::var_os("LX_SOLVED_ADVICE_SHOTS").map(PathBuf::from);
    if let Some(dir) = &output {
        write_png(&dir.join("advice-solved.png"), &h.render()).unwrap();
    }
    h.ui.invoke_amount_change(200);
    h.wait(timeout, |h| h.ui.get_amount_ready() && h.ui.get_harmony_previewing()).unwrap();
    assert_eq!(h.ui.get_amount(), 200);
    assert!(same_edit(&h.ctrl.state(), &base));
    let (before, after) = assert_fit_card(&h, 200);
    assert_eq!(current, before);
    assert_ne!(before, after);
    eprintln!("P527 {} | {} | {}", h.ui.get_harmony_summary(), h.ui.get_harmony_detail(), h.ui.get_harmony_advice());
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

    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus");
    let mut descriptions = std::collections::BTreeSet::new();
    for (file, relationship) in [
        ("canon.cr3", 1), // Complementary
        ("d750.nef", 6),  // Square
        ("z62.nef", 4),   // Triadic
        ("z62.nef", 6),   // Square
    ] {
        let raw = common::CopiedRaw::new(corpus.join(file));
        h.ui.invoke_harmony_select(relationship);
        h.load_and_wait(raw.path(), timeout).unwrap();
        h.wait(timeout, |h| h.ui.get_amount_ready()).unwrap();
        let (before, _) = assert_fit_card(&h, 100);

        h.ui.invoke_amount_change(0);
        assert!(h.ui.get_amount_ready());
        assert_eq!(assert_fit_card(&h, 0), (before.clone(), before.clone()));
        assert_eq!(h.ui.get_harmony_advice().as_str(), "No grading change at this Amount.");

        h.ui.invoke_amount_change(200);
        assert!(h.ui.get_amount_ready());
        let (current, after) = assert_fit_card(&h, 200);
        assert_eq!(before, current);
        let action = h.ui.get_harmony_advice();
        assert!(action.starts_with("Tint ") || action.starts_with("Shift ") || action.starts_with("Blend "), "{file}: {action}");
        assert!((1..=2).contains(&action.matches('.').count()), "{action}");
        descriptions.insert(action.to_string());
        eprintln!("P527 {file} {} | {action}", h.ui.get_harmony_summary());

        h.ui.invoke_amount_change(199);
        assert!(!h.ui.get_amount_ready());
        assert_eq!(h.ui.get_harmony_advice(), action);
        assert_eq!(assert_fit_card(&h, 199), (before.clone(), "…".into()));
        h.wait(timeout, |h| h.ui.get_amount_ready()).unwrap();
        assert_eq!(assert_fit_card(&h, 199).0, before);
        let confirmed_action = h.ui.get_harmony_advice();
        h.ui.invoke_amount_change(199);
        assert_eq!(h.ui.get_harmony_advice(), confirmed_action);

        h.ui.invoke_harmony_hover(false);
        assert!(!h.ui.get_harmony_previewing());
        h.ui.invoke_amount_change(200);
        assert_eq!(assert_fit_card(&h, 200), (before, after));
        assert_eq!(h.ui.get_harmony_advice(), action);
    }
    assert!(descriptions.len() >= 3, "{descriptions:?}");
}

