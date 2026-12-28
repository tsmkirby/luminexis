//! Real pointer events on a software-only Slint window.
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;
use lx_app::{
    DEFAULT_RAW,
    headless::{Headless, write_png},
};

fn ready(h: &mut Headless) {
    h.wait(test_support::COMPLETION, |app| {
        app.ctrl.settled() || app.ui.get_render_state() == "Error"
    })
    .unwrap();
    assert_ne!(h.ui.get_render_state(), "Error", "{}", h.ui.get_message());
    h.repaint();
}

fn shot(h: &mut Headless, name: &str) {
    if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_png(&dir.join(format!("{name}.png")), &h.render()).unwrap();
    }
}

#[test]
fn straighten_pointer_and_undo() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let raw = common::CopiedRaw::new(DEFAULT_RAW);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION)
        .unwrap();
    h.ui.invoke_geometry_toggle();
    ready(&mut h);
    if h.ui.get_loupe_stage_w() >= 700. {
        assert!(
            h.ui.get_photo_x() + h.ui.get_photo_w() + 8.
                <= h.ui.get_stage_left() + h.ui.get_loupe_stage_w() - 304.
        );
        assert!(h.ui.get_photo_y() >= h.ui.get_stage_top() + 70.);
    }
    shot(&mut h, "neutral");
    let button = h.ui.get_stage_left() + h.ui.get_loupe_stage_w() - 232.;
    let row = h.ui.get_stage_top() + 282.;
    h.pointer_down(button, row);
    h.pointer_up(button, row);
    assert!(h.ui.get_straightening());
    h.key(
        &slint::SharedString::from(slint::platform::Key::Escape),
        true,
    );
    h.key(
        &slint::SharedString::from(slint::platform::Key::Escape),
        false,
    );
    assert!(!h.ui.get_straightening() && h.ui.get_geometry_open());
    let button = h.ui.get_stage_left() + h.ui.get_loupe_stage_w() - 232.;
    let row = h.ui.get_stage_top() + 282.;
    h.pointer_down(button, row);
    h.pointer_up(button, row);
    assert!(h.ui.get_straightening());
    h.repaint();
    let x = h.ui.get_photo_x() + h.ui.get_photo_w() * 0.15;
    let y = h.ui.get_photo_y() + h.ui.get_photo_h() * 0.45;
    h.pointer_down(x, y);
    h.pointer_move(x + 240., y + 30.);
    shot(&mut h, "line");
    h.pointer_up(x + 240., y + 30.);
    assert!(!h.ui.get_straightening());
    assert!((h.ctrl.state().geometry().angle - 7.1).abs() < 0.06);
    ready(&mut h);
    shot(&mut h, "angle");
    h.pointer_down(button + 140., row);
    h.pointer_up(button + 140., row);
    assert!(h.ui.get_perspective_open());
    h.ui.invoke_geometry_adjust(1, 20., false);
    h.ui.invoke_geometry_adjust(1, 35., false);
    h.ui.invoke_geometry_adjust(1, 40., true);
    ready(&mut h);
    shot(&mut h, "perspective");
    h.ctrl.undo();
    assert_eq!(h.ctrl.state().geometry().vertical, 0.);
    assert_eq!(h.ctrl.state().geometry().angle, 7.1);
    h.ctrl.redo();
    h.ui.invoke_geometry_toggle();
    ready(&mut h);
    let edited = h.ctrl.state().geometry();
    let pixels = h.ctrl.last_frame_px();
    let before = h.ctrl.last_float().unwrap();
    h.ctrl.flush_history().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION)
        .unwrap();
    ready(&mut h);
    assert_eq!(h.ctrl.state().geometry(), edited);
    assert_eq!(h.ctrl.last_frame_px(), pixels);
    let after = h.ctrl.last_float().unwrap();
    assert_eq!(before.data.len(), after.data.len());
    assert!(
        before
            .data
            .iter()
            .zip(&after.data)
            .all(|(a, b)| (a - b).abs() <= 1e-5)
    );
    h.ui.invoke_geometry_toggle();
    h.ui.invoke_geometry_reset();
    ready(&mut h);
    assert_eq!(h.ctrl.state().geometry(), Default::default());
}

#[test]
fn mask_pointer_on_cropped_turn_survives_reset_and_undo() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let dir = test_support::scratch("geometry-masks");
    let path = dir.path().join("subject.png");
    image::RgbImage::from_pixel(501, 341, image::Rgb([80, 80, 80]))
        .save(&path)
        .unwrap();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&path, test_support::COMPLETION).unwrap();
    h.ui.invoke_geometry_toggle();
    ready(&mut h);
    h.ui.invoke_geometry_pointer(0, 0, 0., 0.);
    h.ui.invoke_geometry_pointer(2, 0, 0.2, 0.1);
    ready(&mut h);
    h.ui.invoke_geometry_orientation(1);
    h.ui.invoke_geometry_toggle();
    ready(&mut h);
    let [l, t, r, b] = h.ctrl.state().geometry().crop;
    assert!(t > 0.15);
    let (x, y) = ((1. - 0.55 - l) / (r - l), (0.4 - t) / (b - t));
    h.ui.invoke_mask_action("new".into(), 0);
    h.ui.invoke_mask_action("add".into(), 4);
    h.ui.invoke_mask_pointer(0, x - 0.065, y);
    h.ui.invoke_mask_pointer(2, x + 0.065, y);
    h.ui.invoke_mask_value("basic.exposure".into(), 1., true);
    ready(&mut h);
    let check = |h: &Headless, x: f32, y: f32| {
        let image = h.ctrl.last_float().unwrap();
        let sample = |u: f32, v: f32| {
            image.data[4
                * ((v * image.h as f32) as usize * image.w as usize
                    + (u * image.w as f32) as usize)]
        };
        assert!(
            sample(x, y) > 1.2 * sample(0.75, 0.75),
            "expected mask at {x} {y}"
        );
    };
    check(&h, x, y);
    h.ui.invoke_geometry_reset();
    ready(&mut h);
    check(&h, 0.4, 0.55);
    h.ctrl.undo();
    ready(&mut h);
    check(&h, x, y);
    h.ctrl.redo();
    ready(&mut h);
    check(&h, 0.4, 0.55);
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn gpu_mask_pointer_tracks_coloured_subject() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan")
            .env_remove("LX_GPU");
    }) {
        return;
    }
    let dir = test_support::scratch("geometry-pointer-gpu");
    let h = lx_app::headless::GpuHeadless::new().unwrap();
    let settle = || {
        h.wait(test_support::COMPLETION, |app| {
            app.ctrl.settled() || app.ui.get_render_state() == "Error"
        })
        .unwrap();
        assert_ne!(h.ui.get_render_state(), "Error", "{}", h.ui.get_message());
        h.repaint().unwrap();
    };
    for tool in [4, 0, 1] {
        let path = dir.path().join(format!("subject-{tool}.png"));
        image::RgbImage::from_fn(501, 341, |x, y| {
            image::Rgb(if x.abs_diff(165) < 4 && y.abs_diff(143) < 4 {
                [126, 47, 45]
            } else {
                [72, 72, 72]
            })
        })
        .save(&path)
        .unwrap();
        let hash = lx_library::hash_file(&path).unwrap();
        h.load_and_wait(&path, test_support::COMPLETION).unwrap();
        h.ui.invoke_mask_action("new".into(), 0);
        h.ui.invoke_mask_action("add".into(), tool);
        let (a, b) = match tool {
            4 => (0.26, 0.40),
            0 => (0.30, 0.36),
            _ => (0.38, 0.48),
        };
        h.ui.invoke_mask_pointer(0, a, 0.42);
        h.ui.invoke_mask_pointer(1, 0.33, 0.42);
        h.ui.invoke_mask_pointer(2, b, 0.42);
        let check = || {
            h.ui.invoke_mask_value("basic.exposure".into(), 0., true);
            settle();
            let base = h.ctrl.last_float().unwrap();
            h.ui.invoke_mask_value("basic.exposure".into(), 1., true);
            settle();
            assert!(h.ctrl.last_frame_info().gpu);
            let edited = h.ctrl.last_float().unwrap();
            assert_eq!((base.w, base.h), (edited.w, edited.h));
            let mut n = 0;
            for (p, q) in base.data.chunks_exact(4).zip(edited.data.chunks_exact(4)) {
                if p[0] > 2. * p[1] && p[0] > 0.04 {
                    assert!(
                        q[0] > 1.2 * p[0],
                        "tool {tool}, geometry {:?}",
                        h.ctrl.state().geometry()
                    );
                    n += 1;
                }
            }
            assert!(n > 5);
        };
        check();
        h.ui.invoke_geometry_toggle();
        settle();
        h.ui.invoke_geometry_pointer(0, 0, 0., 0.);
        h.ui.invoke_geometry_pointer(2, 0, 0.15, 0.09);
        settle();
        h.ui.invoke_geometry_toggle();
        settle();
        check();
        for action in [1, 2] {
            h.ui.invoke_geometry_orientation(action);
            settle();
            check();
        }
        h.ui.invoke_geometry_adjust(0, 8., true);
        settle();
        check();
        h.ui.invoke_geometry_adjust(1, 19., true);
        settle();
        check();
        assert_eq!(hash, lx_library::hash_file(&path).unwrap());
    }
}

#[path = "common/perspective.rs"]
mod perspective;
