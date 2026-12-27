use lx_app::headless::{EXPO, GpuHeadless};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};
mod common;

fn point(h: &GpuHeadless, u: f32, v: f32) -> LogicalPosition {
    LogicalPosition::new(
        h.ui.get_photo_x() + h.ui.get_photo_w() * u,
        h.ui.get_photo_y() + h.ui.get_photo_h() * v,
    )
}
fn coordinates(h: &GpuHeadless, p: LogicalPosition) -> [f32; 2] {
    [
        (p.x - h.ui.get_photo_x()) / h.ui.get_photo_w(),
        (p.y - h.ui.get_photo_y()) / h.ui.get_photo_h(),
    ]
}
fn navigator_point(h: &GpuHeadless, u: f32, v: f32) -> LogicalPosition {
    LogicalPosition::new(
        h.ui.get_navigator_x() + h.ui.get_navigator_width() * u,
        h.ui.get_navigator_y() + h.ui.get_navigator_height() * v,
    )
}
fn move_to(h: &GpuHeadless, p: LogicalPosition) {
    h.ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: p });
}
fn press(h: &GpuHeadless, p: LogicalPosition, down: bool) {
    h.ui.window().dispatch_event(if down {
        WindowEvent::PointerPressed {
            position: p,
            button: PointerEventButton::Left,
        }
    } else {
        WindowEvent::PointerReleased {
            position: p,
            button: PointerEventButton::Left,
        }
    });
}
fn key(h: &GpuHeadless, key: &str, down: bool) {
    h.ui.window().dispatch_event(if down {
        WindowEvent::KeyPressed { text: key.into() }
    } else {
        WindowEvent::KeyReleased { text: key.into() }
    });
}
fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.002, "{a} != {b}");
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn zoom_drag_refreshes_fit_and_instruments() {
    if test_support::run_isolated() { return; }
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    let timeout = test_support::COMPLETION;
    h.ui.set_reduce_motion(true);
    h.load_and_wait(raw.path(), timeout).unwrap();
    h.ctrl.mixer_commit(0, -20.);
    let current = |h: &GpuHeadless| h.ctrl.settled() && h.ctrl.live_instruments_current();
    h.wait(timeout, current).unwrap();
    let fit = h.ctrl.last_frame_px();
    let before = h.ctrl.last_float().unwrap();
    let center = [h.ui.get_loupe_stage_w() / 2., h.ui.get_loupe_stage_h() / 2.];
    h.ui.invoke_zoom_to(h.ui.get_fit_scale() * 1.2, center[0], center[1]);
    h.wait(timeout, |h| h.ui.get_zoom_ready()).unwrap();
    for ev in [0.15, 0.35, 0.55] { h.ctrl.control_live(EXPO, ev); }
    h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_zoom_ready()).unwrap();
    assert!(!h.ctrl.live_instruments_current());
    h.ctrl.control_commit(EXPO, 0.55);
    h.wait(timeout, |h| current(h) && h.ui.get_zoom_ready()).unwrap();
    let committed = h.ctrl.last_float().unwrap();
    assert_eq!(fit, h.ctrl.last_frame_px());
    assert!(committed.data != before.data);
    h.ctrl.control_live(EXPO, 0.25);
    h.ui.invoke_zoom_to(0., center[0], center[1]);
    h.wait(timeout, current).unwrap();
    assert_eq!(fit, h.ctrl.last_frame_px());
    assert!(h.ctrl.last_float().unwrap().data != committed.data);
    h.ctrl.control_commit(EXPO, 0.55);
    h.wait(timeout, current).unwrap();
    assert!(h.ctrl.last_float().unwrap().data == committed.data);
}

/// A long drag keeps the zoomed picture, Fit and the instruments moving, also
/// when it starts while the Fit of the edit before is still rendering.
#[test]
fn long_zoom_drag_keeps_picture_and_instruments_live() {
    if test_support::run_isolated() { return; }
    long_zoom_drag();
}

#[test]
fn long_zoom_drag_keeps_instruments_live_on_the_cpu() {
    if test_support::run_isolated_with(|c| { c.env("LX_GPU", "off").env("LX_PIPELINE", "native-cpu"); }) { return; }
    long_zoom_drag();
}

fn long_zoom_drag() {
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    let timeout = test_support::COMPLETION;
    h.ui.set_reduce_motion(true);
    h.load_and_wait(raw.path(), timeout).unwrap();
    h.ctrl.mixer_commit(0, -20.);
    h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current()).unwrap();
    let center = [h.ui.get_loupe_stage_w() / 2., h.ui.get_loupe_stage_h() / 2.];
    h.ui.invoke_zoom_to(h.ui.get_fit_scale() * 1.2, center[0], center[1]);
    h.wait(timeout, |h| h.ui.get_zoom_ready()).unwrap();
    h.ctrl.control_commit(EXPO, 0.1);
    let mut image = h.ui.get_zoom_image();
    let mut fit = h.ctrl.last_float().unwrap();
    let (mut images, mut fits, mut ev) = (0, 0, 0.1);
    let start = std::time::Instant::now();
    // Never pause: a new value every few milliseconds until both have moved.
    while images < 6 || fits < 3 {
        assert!(start.elapsed().as_secs() < 30, "stalled drag: {images} pictures, {fits} Fit renders");
        ev = if ev > 1. { 0.1 } else { ev + 0.003 };
        h.ctrl.control_live(EXPO, ev);
        h.ctrl.pump();
        if h.ui.get_zoom_image() != image { image = h.ui.get_zoom_image(); images += 1; }
        let last = h.ctrl.last_float().unwrap();
        if last.data != fit.data { fit = last; fits += 1; }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    h.ctrl.control_commit(EXPO, 0.55);
    h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current() && h.ui.get_zoom_ready()).unwrap();
}

#[test]
fn zoom_inputs_mapping_overlays_and_session_restore() {
    if test_support::run_isolated() {
        return;
    }
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let alternate = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    let timeout = test_support::COMPLETION;
    h.ui.set_reduce_motion(true);
    h.load_and_wait(raw.path(), timeout).unwrap();
    h.wait(timeout, |h| h.ctrl.full_size_ready()).unwrap();
    h.repaint().unwrap();
    assert!(!h.ui.get_zoomed());
    assert!(!h.ui.get_navigator_active());
    // Exercise the actual readout menu and Fill geometry.
    let readout = LogicalPosition::new(
        h.ui.get_stage_left() + h.ui.get_loupe_stage_w() - 48.,
        h.ui.get_stage_top() + 61.,
    );
    press(&h, readout, true);
    press(&h, readout, false);
    let fill = LogicalPosition::new(readout.x, readout.y + 58.);
    press(&h, fill, true);
    press(&h, fill, false);
    assert!(h.ui.get_zoomed());
    assert!(h.ui.get_photo_w() >= h.ui.get_loupe_stage_w() - 1.);
    h.ui.invoke_zoom_to(
        0.,
        h.ui.get_loupe_stage_w() / 2.,
        h.ui.get_loupe_stage_h() / 2.,
    );
    let p = point(&h, 0.47, 0.46);
    move_to(&h, p);
    let ctrl: slint::SharedString = Key::Control.into();
    key(&h, &ctrl, true);
    key(&h, "1", true);
    key(&h, "1", false);
    key(&h, &ctrl, false);
    h.wait(timeout, |h| h.ui.get_zoom_ready()).unwrap();
    close(h.ui.get_actual_zoom(), 1.0);
    assert!(h.ui.get_navigator_active());
    assert!(!h.ui.get_navigator_marker());
    key(&h, &ctrl, true);
    key(&h, "=", true);
    key(&h, "=", false);
    key(&h, &ctrl, false);
    assert!(h.ui.get_actual_zoom() > 1.0);
    key(&h, &ctrl, true);
    key(&h, "-", true);
    key(&h, "-", false);
    key(&h, &ctrl, false);
    close(h.ui.get_actual_zoom(), 1.0);
    let a = coordinates(&h, p);
    h.ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: p,
        delta_x: 0.,
        delta_y: 60.,
    });
    assert!(h.ui.get_actual_zoom() > 1.0);
    let b = coordinates(&h, p);
    close(a[0], b[0]);
    close(a[1], b[1]);
    h.ui.invoke_native_pinch(1.9);
    close(h.ui.get_actual_zoom(), 2.0);
    h.ui.invoke_native_pinch(0.4);
    close(h.ui.get_actual_zoom(), 1.0);
    h.ui.invoke_native_pinch(100.0);
    // Crossing a snap first lands at 200%, then a subsequent large step caps.
    h.ui.invoke_native_pinch(100.0);
    close(h.ui.get_actual_zoom(), 16.0);
    h.ui.invoke_zoom_to(2., p.x - h.ui.get_stage_left(), p.y - h.ui.get_stage_top());
    let old = h.ui.get_photo_x();
    h.ui.invoke_native_scroll(20., 0.);
    close(h.ui.get_photo_x(), old + 20.);
    let old = h.ui.get_photo_x();
    key(&h, " ", true);
    press(&h, p, true);
    let moved = LogicalPosition::new(p.x + 25., p.y + 10.);
    move_to(&h, moved);
    press(&h, moved, false);
    key(&h, " ", false);
    close(h.ui.get_photo_x(), old + 25.);
    assert!(!h.ui.get_gesture_live());

    // The Hand tool pans without Space and never edits; H, Escape and a photo mode leave it.
    let tap = |text: &str| {
        key(&h, text, true);
        key(&h, text, false);
    };
    tap("h");
    assert!(h.ui.get_hand_tool());
    let edits = h.ui.get_canvas_image();
    for step in [-25., 25.] {
        let old = (h.ui.get_photo_x(), h.ui.get_photo_y());
        let target = LogicalPosition::new(p.x + step, p.y + step / 5.);
        press(&h, p, true);
        move_to(&h, target);
        assert!(!h.ui.get_gesture_live());
        press(&h, target, false);
        close(h.ui.get_photo_x(), old.0 + step);
        close(h.ui.get_photo_y(), old.1 + step / 5.);
        // The drag has ended, so moving on must not pan.
        move_to(&h, p);
        close(h.ui.get_photo_x(), old.0 + step);
    }
    assert!(h.ui.get_canvas_image() == edits, "the Hand tool edited the photo");
    tap("h");
    assert!(!h.ui.get_hand_tool());
    tap("h");
    tap(&String::from(char::from(slint::platform::Key::Escape)));
    assert!(!h.ui.get_hand_tool());
    tap("h");
    tap("i");
    assert!(!h.ui.get_hand_tool());
    tap("i");
    let nav = navigator_point(&h, 0.82, 0.36);
    press(&h, nav, true);
    press(&h, nav, false);
    assert!(h.ui.get_zoom_center_x() > 0.65);
    close(h.ui.get_zoom_center_x(), 0.82);
    close(h.ui.get_zoom_center_y(), 0.36);
    let nav_drag = LogicalPosition::new(nav.x - 15., nav.y);
    press(&h, nav, true);
    move_to(&h, nav_drag);
    press(&h, nav_drag, false);
    assert!(h.ui.get_zoom_center_x() < 0.8);
    close(h.ui.get_zoom_center_x(), 0.82 - 15. / h.ui.get_navigator_width());

    let stage_width = h.ui.get_loupe_stage_w();
    let stage_height = h.ui.get_loupe_stage_h();
    let content_height = stage_height - 36.;
    let viewport_at_100 = (stage_width * h.ui.get_navigator_width() / h.ui.get_detail_width() as f32)
        .min(content_height * h.ui.get_navigator_height() / h.ui.get_detail_height() as f32);
    for (short_side, marker) in [(14.1, false), (13.9, true), (4., true)] {
        h.ui.invoke_zoom_to(viewport_at_100 / short_side, stage_width / 2., stage_height / 2.);
        assert_eq!(h.ui.get_navigator_marker(), marker, "viewport short side {short_side}px");
    }

    // Grabbing the crosshair just outside the real viewport keeps the drag offset.
    let (u, v) = (h.ui.get_zoom_center_x(), h.ui.get_zoom_center_y());
    let width = h.ui.get_navigator_width();
    let height = h.ui.get_navigator_height();
    let mark = navigator_point(&h, u, v);
    let grip = LogicalPosition::new(mark.x + 7., mark.y);
    press(&h, grip, true);
    close(h.ui.get_zoom_center_x(), u);
    close(h.ui.get_zoom_center_y(), v);
    let dragged = LogicalPosition::new(grip.x - 12., grip.y + 8.);
    move_to(&h, dragged);
    press(&h, dragged, false);
    close(h.ui.get_zoom_center_x(), u - 12. / width);
    close(h.ui.get_zoom_center_y(), v + 8. / height);
    let edge = navigator_point(&h, 0.01, 0.99);
    press(&h, edge, true);
    press(&h, edge, false);
    close(h.ui.get_photo_x(), h.ui.get_stage_left());
    close(h.ui.get_photo_y() + h.ui.get_photo_h(), h.ui.get_stage_top() + stage_height);

    let attached = LogicalPosition::new(navigator_point(&h, 0.5, 0.).x,
        h.ui.get_stage_top() + stage_height - 26.);
    press(&h, attached, true);
    press(&h, attached, false);
    let twice = LogicalPosition::new(attached.x, attached.y - 31.);
    press(&h, twice, true);
    press(&h, twice, false);
    close(h.ui.get_actual_zoom(), 2.);

    // Plain pointer press samples source texels at every scale. Fit retains
    // the established viewport-sized sampling; zoom uses the full export.
    for z in [0.0, (1.0 + h.ui.get_fit_scale()) / 2., 1., 4.] {
        h.ui.set_zoom_center_x(0.5);
        h.ui.set_zoom_center_y(0.5);
        h.ui.set_zoom_level(z);
        h.ui.invoke_zoom_update();
        h.repaint().unwrap();
        let p = point(&h, 0.5, 0.5);
        move_to(&h, p);
        press(&h, p, true);
        let (w, height) = if z == 0. {
            h.ctrl.last_frame_px()
        } else {
            (
                h.ui.get_detail_width() as u32,
                h.ui.get_detail_height() as u32,
            )
        };
        assert!(h.ui.get_gesture_live());
        let (x, y) = h.ctrl.probe_position().unwrap();
        assert!((x as i64 - w as i64 / 2).abs() <= 1 && (y as i64 - height as i64 / 2).abs() <= 1);
        close(h.ui.get_loupe_photo_x(), 0.5);
        close(h.ui.get_loupe_photo_y(), 0.5);
        press(&h, p, false);
    }
    h.ui.set_range_on(true);
    h.repaint().unwrap();
    h.ui.invoke_ribbon_hover(0, 2);
    h.wait(timeout, |h| {
        h.ui.get_range_mask().size().width == h.ui.get_detail_width() as u32
    })
    .unwrap();
    assert_eq!(
        h.ui.get_range_mask().size().height,
        h.ui.get_detail_height() as u32
    );
    h.repaint().unwrap();
    h.ui.set_range_on(false);
    h.ui.invoke_clear_range();
    key(&h, "z", true);
    h.wait(timeout, |h| h.ui.get_loupe_ready()).unwrap();
    key(&h, "z", false);
    h.ui.set_photo_mode(2);
    let q = point(&h, 0.5, 0.5);
    move_to(&h, q);
    press(&h, q, true);
    let control = h.ctrl.probe_readout().unwrap().control;
    let value = h.ctrl.value(control);
    let moved = LogicalPosition::new(q.x, q.y - 25.);
    move_to(&h, moved);
    press(&h, moved, false);
    h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_zoom_ready())
        .unwrap();
    assert_ne!(h.ctrl.value(control), value);
    let old = h.ui.get_zoom_image();
    h.ui.set_clipping_on(true);
    h.ctrl.pump();
    h.repaint().unwrap();
    assert_ne!(old, h.ui.get_zoom_image());
    h.ui.set_clipping_on(false);
    h.ctrl.control_commit(EXPO, 1.0);
    h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_zoom_ready())
        .unwrap();
    h.ctrl.set_before(true);
    h.ctrl.pump();
    h.repaint().unwrap();
    assert!(h.ui.get_zoom_ready());
    h.ctrl.set_before(false);
    h.ctrl.pump();
    h.repaint().unwrap();
    assert!(h.ui.get_zoom_ready());
    key(&h, "y", true);
    key(&h, "y", false);
    assert!(h.ui.get_split_active());
    h.wait(timeout, |h| h.ui.get_zoom_before_ready()).unwrap();
    let before_crop = h.ui.get_zoom_before_image();
    let current_crop = h.ui.get_zoom_image();
    h.ui.invoke_native_scroll(20., 15.);
    h.repaint().unwrap();
    assert_ne!(before_crop, h.ui.get_zoom_before_image());
    assert_ne!(current_crop, h.ui.get_zoom_image());
    key(&h, "y", true);
    key(&h, "y", false);
    let view = (
        h.ui.get_zoom_level(),
        h.ui.get_zoom_center_x(),
        h.ui.get_zoom_center_y(),
    );
    h.load_and_wait(alternate.path(), timeout).unwrap();
    assert!(!h.ui.get_zoomed());
    h.load_and_wait(raw.path(), timeout).unwrap();
    h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_zoom_ready())
        .unwrap();
    assert_eq!(
        view,
        (
            h.ui.get_zoom_level(),
            h.ui.get_zoom_center_x(),
            h.ui.get_zoom_center_y()
        )
    );
    key(&h, &ctrl, true);
    key(&h, "0", true);
    key(&h, "0", false);
    key(&h, &ctrl, false);
    assert!(!h.ui.get_zoomed());
}
