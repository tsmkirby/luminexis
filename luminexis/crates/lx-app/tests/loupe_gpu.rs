use lx_app::headless::{GpuHeadless, EXPO};
use slint::{ComponentHandle, LogicalPosition};
use slint::platform::WindowEvent;
mod common;

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn full_resolution_loupe_updates_and_reuses_before() {
    if test_support::run_isolated() {
        return;
    }
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    let timeout = test_support::COMPLETION;
    h.load_and_wait(raw.path(), timeout).unwrap();
    h.ui.set_reduce_motion(true);
    h.repaint().unwrap();
    h.wait(timeout, |h| h.ui.get_detail_width() > 0).unwrap();
    assert!(!h.ui.get_loupe_active());
    let x = h.ui.get_photo_x() + h.ui.get_photo_w() * 0.45;
    let y = h.ui.get_photo_y() + h.ui.get_photo_h() * 0.45;
    h.ui.window().dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
    h.ui.window().dispatch_event(WindowEvent::KeyPressed { text: "z".into() });
    assert!(h.ui.get_loupe_ready(), "first Z should use the prefetched texture");
    h.wait(timeout, |h| h.ui.get_loupe_ready()).unwrap();
    h.repaint().unwrap();
    let before = h.ui.get_loupe_image();

    // An edit invalidates the full-resolution source independently of the fit frame.
    h.ctrl.control_live(EXPO, 1.0);
    h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_loupe_ready()).unwrap();
    h.repaint().unwrap();
    let edited = h.ui.get_loupe_image();
    assert_ne!(before, edited);

    // The baseline stays resident. Both before and current toggle promptly,
    // with no additional full-resolution request.
    h.ctrl.set_before(true);
    h.ctrl.pump();
    assert!(h.ui.get_loupe_ready());
    h.repaint().unwrap();
    h.ctrl.set_before(false);
    h.ctrl.pump();
    assert!(h.ui.get_loupe_ready());
    h.repaint().unwrap();
    h.ui.window().dispatch_event(WindowEvent::KeyReleased { text: "z".into() });
    assert!(!h.ui.get_loupe_active());
}
