//! Synthetic pointer and keyboard input against the offscreen window:
//! drag, Alt-fine, double-click reset, arrow keys (Shift/Alt), and the
//! scroll-wheel-only-with-focus rule. Needs the corpus RAW and the staged
//! darktable runtime, like the screenshot test. One test fn: Slint's platform
//! can be set once per process.

use lx_app::headless::Headless;
use slint::ComponentHandle;
use std::time::Duration;

const T: Duration = test_support::COMPLETION;

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: got {a}, want {b} (+-{tol})");
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn slider_pointer_and_keyboard() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let raw = fixture.path().to_owned();
    assert!(raw.is_file(), "corpus file missing");
    let mut h = Headless::new().expect("headless");
    h.load_and_wait(&raw, T).expect("load");
    h.render(); // layout, so absolute positions are valid
    let d = 0.0; // semantic Exposure: 0.00 = the loaded state
    let (sx, sy, sw) = h.exposure_slider();
    assert!(sw > 100.0, "slider geometry not laid out: {sw}");
    let (cx, cy) = (sx + sw / 2.0, sy + 12.0);
    let per_px = 10.0 / (sw as f64 - 14.0); // EV per pixel (thumb travel = width - 14px thumb) (registry range -5..5)
    let settle = |h: &mut Headless| h.wait(T, |h| h.ctrl.settled()).expect("settle");

    // 1. drag +20 px (relative to the press point)
    h.pointer_down(cx, cy);
    h.pointer_move(cx + 10.0, cy);
    h.pointer_move(cx + 20.0, cy);
    h.pointer_up(cx + 20.0, cy);
    settle(&mut h);
    let v1 = h.ctrl.current_exposure().unwrap();
    near(v1, d + 20.0 * per_px, 0.01, "drag +20px");

    // 2. Alt-fine: x0.1
    h.key_special(slint::platform::Key::Alt, true);
    h.pointer_down(cx, cy);
    h.pointer_move(cx + 20.0, cy);
    h.pointer_up(cx + 20.0, cy);
    h.key_special(slint::platform::Key::Alt, false);
    h.repaint();
    assert_eq!(h.ui.global::<lx_app::MenuState>().get_open_index(), -1);
    settle(&mut h);
    let v2 = h.ctrl.current_exposure().unwrap();
    near(v2 - v1, 2.0 * per_px, 0.005, "Alt+drag fine step");

    // 3. arrow keys on the focused slider (the press above focused it)
    h.key_special(slint::platform::Key::RightArrow, true);
    h.key_special(slint::platform::Key::RightArrow, false);
    settle(&mut h);
    let v3 = h.ctrl.current_exposure().unwrap();
    near(v3 - v2, 0.05, 0.002, "Right arrow");
    h.key_special(slint::platform::Key::Shift, true);
    h.key_special(slint::platform::Key::LeftArrow, true);
    h.key_special(slint::platform::Key::LeftArrow, false);
    h.key_special(slint::platform::Key::Shift, false);
    settle(&mut h);
    let v4 = h.ctrl.current_exposure().unwrap();
    near(v3 - v4, 0.5, 0.002, "Shift+Left arrow x10");
    h.key_special(slint::platform::Key::Alt, true);
    h.key_special(slint::platform::Key::RightArrow, true);
    h.key_special(slint::platform::Key::RightArrow, false);
    h.key_special(slint::platform::Key::Alt, false);
    settle(&mut h);
    let v5 = h.ctrl.current_exposure().unwrap();
    near(v5 - v4, 0.005, 0.0011, "Alt+Right arrow x0.1");

    // 4. wheel adjusts only with focus: focused now
    h.scroll(cx, cy, 120.0);
    settle(&mut h);
    let v6 = h.ctrl.current_exposure().unwrap();
    near(v6 - v5, 0.05, 0.002, "wheel with focus");
    //    and not after focus moves away
    h.ui.invoke_focus_keys();
    h.scroll(cx, cy, 120.0);
    settle(&mut h);
    near(h.ctrl.current_exposure().unwrap(), v6, 1e-9, "wheel without focus");

    // 5. double-click resets to the loaded value. Slint counts clicks on the
    //    platform clock, which only advances in update_timers_and_animations.
    std::thread::sleep(Duration::from_millis(600));
    slint::platform::update_timers_and_animations();
    for _ in 0..2 {
        h.pointer_down(cx, cy);
        h.pointer_up(cx, cy);
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(30));
    }
    settle(&mut h);
    near(h.ctrl.current_exposure().unwrap(), d, 1e-6, "double-click reset");

    // Starting Alt during an existing drag must also leave the menu closed.
    let start_x = cx + 24.0;
    h.pointer_down(start_x, cy);
    h.key_special(slint::platform::Key::Alt, true);
    h.pointer_move(start_x + 20.0, cy);
    h.pointer_up(start_x + 20.0, cy);
    h.key_special(slint::platform::Key::Alt, false);
    h.repaint();
    assert_eq!(h.ui.global::<lx_app::MenuState>().get_open_index(), -1);
    settle(&mut h);
    near(h.ctrl.current_exposure().unwrap(), d + 2.0 * per_px, 0.005, "Alt pressed during drag");
}

mod common;
