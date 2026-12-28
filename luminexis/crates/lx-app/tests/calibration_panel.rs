//! Calibration through Slint's real event dispatch, with isolated settings.
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;
use lx_app::{MainWindow, controller::Controller, headless::Headless};
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{PointerEventButton, WindowEvent},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn pointer(ui: &MainWindow, k: u8, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(match k {
        0 => WindowEvent::PointerPressed { position, button },
        1 => WindowEvent::PointerMoved { position },
        _ => WindowEvent::PointerReleased { position, button },
    });
}
fn click(ui: &MainWindow, x: f32, y: f32) {
    pointer(ui, 1, x, y);
    pointer(ui, 0, x, y);
    pointer(ui, 2, x, y);
}
fn wait(ctrl: &Controller, done: impl Fn() -> bool) {
    let t = Instant::now();
    loop {
        ctrl.pump();
        if done() {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "{}",
            ctrl.settle_debug()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn shot(h: &mut Headless, name: &str) {
    let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for scale in [1., 1.5] {
        h.ui.window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        h.ui.set_device_scale(scale);
        let w = (1920. * scale) as u32;
        let height = (1080. * scale) as u32;
        h.resize(w, height);
        h.repaint();

        h.scroll(1820., 950., -1200.);
        h.repaint();
        let rgb = h.render();
        let frame = image::RgbImage::from_raw(w, height, rgb).unwrap();
        let left = 1540. * scale;
        let top = ((h.ui.get_panel_handle_ys().row_data(9).unwrap()-34.)*scale) as u32;
        let crop = image::imageops::crop_imm(&frame, left as u32, top, w - left as u32, height-top);
        crop.to_image()
            .save(Path::new(&dir).join(format!("{name}-{}.png", (scale * 100.) as u32)))
            .unwrap();
    }
    h.ui.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1. });
    h.ui.set_device_scale(1.);
    h.resize(1920, 1080);
    h.repaint();
}

#[test]
fn calibration_panel_pixels() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let tmp = test_support::scratch("calibration-");
    let path = tmp.path().join("chart.jpg");
    image::RgbImage::from_fn(640, 480, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
    })
    .save(&path)
    .unwrap();
    let raw = common::CopiedRaw::new(path);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION)
        .unwrap();
    let ui = h.ui.clone_strong();
    let ctrl = h.ctrl.clone();
    ui.set_reduce_motion(true);
    ui.set_profile_open(false);
    ui.set_light_open(false);
    h.repaint();
    assert_eq!(ui.get_panel_ranks().row_data(9), Some(4));
    assert!(!ui.get_calibration_open() && !ui.get_channel_open());
    click(
        &ui,
        ui.get_panel_handle_xs().row_data(9).unwrap() - 140.,
        ui.get_panel_handle_ys().row_data(9).unwrap(),
    );
    h.repaint();
    assert!(ui.get_calibration_open());
    let pixels = || {
        wait(&ctrl, || ctrl.settled());
        ctrl.last_hash()
    };
    let original = pixels();
    shot(&mut h, "neutral");
    for i in 0..15 {
        if i >= 6 {
            ui.set_channel_open(true);
            ui.set_channel_output((i - 6) / 3);
        }
        ui.invoke_calibration_adjust(i, 25., false);
        ui.invoke_calibration_adjust(i, 47., false);
        ui.invoke_calibration_adjust(i, 47., true);
        assert_ne!(pixels(), original, "slider {i}");
        assert_eq!(ui.get_calibration_count(), 1);
        ctrl.undo();
        assert_eq!(pixels(), original, "undo {i}");
    }
    ui.set_channel_open(false);
    ui.invoke_calibration_typed(0, "-43".into());
    ui.invoke_calibration_typed(3, "52".into());
    let changed = pixels();
    assert_ne!(changed, original);
    shot(&mut h, "changed");
    ui.set_channel_output(0);
    ui.set_channel_open(true);
    ui.invoke_calibration_typed(7, "25%".into());
    assert_ne!(pixels(), changed);
    shot(&mut h, "fold");
    ui.invoke_calibration_balance(0);
    assert_eq!(ctrl.state().calibration().0[6..9], [80, 20, 0]);
    ui.invoke_calibration_reset();
    assert_eq!(pixels(), original);
    assert_eq!(ui.get_calibration_count(), 0);
}

#[test]
#[ignore = "offscreen Vulkan with LX_CALIBRATION_PHOTO"]
fn calibration_gpu_loupe() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
    }) {
        return;
    }
    let raw = common::CopiedRaw::new(std::env::var_os("LX_CALIBRATION_PHOTO").unwrap());
    let other = raw.path().with_extension("jpg");
    image::RgbImage::new(512, 384).save(&other).unwrap();
    let h = lx_app::headless::GpuHeadless::new().unwrap();
    let ui = &h.ui;
    let timeout = test_support::COMPLETION;
    let show = || {
        h.load_and_wait(raw.path(), timeout).unwrap();
        ui.set_reduce_motion(true);
        h.repaint().unwrap();
        pointer(
            ui,
            1,
            ui.get_photo_x() + ui.get_photo_w() * 0.45,
            ui.get_photo_y() + ui.get_photo_h() * 0.45,
        );
        if !ui.get_loupe_active() {
            ui.invoke_menu_loupe();
        }
        assert!(ui.get_loupe_active());
    };
    let sample = || {
        h.wait(timeout, |h| !h.ui.get_ai_running() && h.ctrl.settled() && h.ui.get_loupe_ready())
            .unwrap();
        let pixels = h.capture_rgb().unwrap();
        let scale = ui.get_device_scale();
        let extent = ui.get_loupe_extent();
        let x = ((ui.get_stage_left() + ui.get_loupe_x() + extent * 0.32) * scale) as usize;
        let y = ((ui.get_stage_top() + ui.get_loupe_y() + extent * 0.32) * scale) as usize;
        let side = (extent * 0.36 * scale) as usize;
        assert!(side > 32);
        let width = ui.window().size().width as usize;
        let mut patch = Vec::new();
        for row in y..y + side {
            let start = (row * width + x) * 3;
            patch.extend_from_slice(&pixels[start..start + side * 3]);
        }
        patch
    };
    show();
    let original = sample();
    let mut prev = original.clone();
    for step in 0..3 {
        match step {
            0 => ui.invoke_calibration_adjust(0, 80., true),
            1 => ui.invoke_calibration_adjust(7, 40., true),
            _ => ui.invoke_calibration_reset(),
        }
        let live = sample();
        assert!(live != prev, "Loupe unchanged {step}");
        if step == 2 {
            assert!(live == original);
        }
        h.ctrl.set_before(true);
        h.ctrl.pump();
        assert!(sample() == original, "Before {step}");
        h.ctrl.set_before(false);
        h.ctrl.pump();
        assert!(sample() == live, "After {step}");
        h.ctrl.flush_history().unwrap();
        ui.invoke_menu_loupe();
        h.load_and_wait(&other, timeout).unwrap();
        show();
        assert!(sample() == live, "Fresh Loupe {step}");
        prev = live;
    }
}

