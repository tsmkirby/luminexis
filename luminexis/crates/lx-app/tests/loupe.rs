use lx_app::headless::{Headless, EXPO};
use slint::platform::Key;
mod common;

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn loupe_keys_hold_latch_and_undo() {
    if test_support::run_isolated() {
        return;
    }
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION).unwrap();
    h.repaint();
    let x = h.ui.get_photo_x() + h.ui.get_photo_w() / 2.;
    let y = h.ui.get_photo_y() + h.ui.get_photo_h() / 2.;
    h.pointer_move(x, y);
    h.key("z", true);
    assert!(h.ui.get_loupe_active());
    assert!(h.ui.get_loupe_extent() > 0.);
    assert!(h.ui.get_loupe_x() >= 0.);
    assert!(h.ui.get_loupe_y() >= 44.);
    assert!(h.ui.get_loupe_x() + h.ui.get_loupe_extent() <= h.ui.get_loupe_stage_w());
    assert!(h.ui.get_loupe_y() + h.ui.get_loupe_extent() <= h.ui.get_loupe_stage_h());
    h.pointer_down(x, y);
    h.pointer_move(x + 10., y + 10.);
    assert!(h.ui.get_loupe_active());
    h.pointer_up(x + 10., y + 10.);
    h.key("z", false);
    assert!(!h.ui.get_loupe_active());

    h.key_special(Key::Shift, true);
    h.key("Z", true);
    h.key("Z", true);
    h.key("Z", false);
    h.key_special(Key::Shift, false);
    assert!(h.ui.get_loupe_active());
    h.pointer_move(1., 1.);
    assert!(!h.ui.get_loupe_active());
    h.pointer_move(x, y);
    assert!(h.ui.get_loupe_active());
    h.key_special(Key::Shift, true);
    h.key("Z", true);
    h.key("Z", false);
    h.key_special(Key::Shift, false);
    assert!(!h.ui.get_loupe_active());

    let prior = h.ctrl.current_exposure();
    h.ctrl.control_commit(EXPO, 1.);
    h.wait(test_support::COMPLETION, |h| h.ctrl.settled()).unwrap();
    h.key_special(Key::Control, true);
    h.key("z", true);
    h.key("z", false);
    h.key_special(Key::Control, false);
    assert!(!h.ui.get_loupe_active());
    assert_eq!(h.ctrl.current_exposure(), prior);
}
