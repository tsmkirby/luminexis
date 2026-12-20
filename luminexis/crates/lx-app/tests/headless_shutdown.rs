use lx_app::headless::Headless;
use std::rc::Rc;

#[test]
fn offscreen_window_releases_its_worker() {
    let h = Headless::new().unwrap();
    let controller = Rc::downgrade(&h.ctrl);
    drop(h);
    assert!(
        controller.upgrade().is_none(),
        "window retained the controller and render worker"
    );
}
