use lx_app::headless::Headless;
use std::rc::Rc;

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn offscreen_window_releases_its_worker() {
    if test_support::run_isolated() {
        return;
    }
    let h = Headless::new().unwrap();
    let controller = Rc::downgrade(&h.ctrl);
    drop(h);
    assert!(
        controller.upgrade().is_none(),
        "window retained the controller and render worker"
    );
}
