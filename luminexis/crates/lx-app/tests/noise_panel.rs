//! Noise through Slint's real event dispatch, with isolated settings.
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
        h.scroll(1820., 950., -900.);
        let rgb = h.render();
        let frame = image::RgbImage::from_raw(w, height, rgb).unwrap();
        let left = 1540. * scale;
        let crop =
            image::imageops::crop_imm(&frame, left as u32, height / 2, w - left as u32, height / 2);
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
fn noise_panel_pixels() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu");
    }) {
        return;
    }
    let path = std::env::var_os("LX_NOISE_PHOTO")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus/rawspeed/sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW")
        });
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
    assert_eq!(ui.get_panel_ranks().row_data(8), Some(6));
    assert!(!ui.get_noise_open());
    assert!(ui.get_noise_raw());
    eprintln!("profile {}", ui.get_noise_profile());
    let pixels = || {
        wait(&ctrl, || ctrl.settled());
        ctrl.last_hash()
    };
    let original = pixels();
    h.scroll(1820., 950., -900.);
    h.repaint();
    shot(&mut h, "closed");
    click(
        &ui,
        ui.get_panel_handle_xs().row_data(8).unwrap() - 140.,
        ui.get_panel_handle_ys().row_data(8).unwrap(),
    );
    h.repaint();
    assert!(ui.get_noise_open());
    shot(&mut h, "off");
    ui.invoke_noise_select(1);
    let default = pixels();
    assert_ne!(default, original);
    assert_eq!((ui.get_noise_luminance(), ui.get_noise_color()), (50, 50));
    shot(&mut h, "on");
    let description = ui.get_noise_profile();
    let mut unknown = lx_history::ImageMetadata::default();
    unknown.raw = true;
    unknown.camera_model = "Unlisted camera".into();
    unknown.iso = 6400.;
    assert!(unknown.noise_description().contains("generic"));
    ui.set_noise_profile(unknown.noise_description().into());
    shot(&mut h, "generic");
    ui.set_noise_profile(description);
    ui.invoke_noise_adjust(0, 70., false);
    ui.invoke_noise_adjust(0, 90., false);
    ui.invoke_noise_adjust(0, 90., true);
    let light = pixels();
    assert_ne!(light, default);
    ctrl.undo();
    assert_eq!(pixels(), default);
    ui.invoke_noise_adjust(0, 0., false);
    ui.invoke_noise_cancel();
    assert_eq!(pixels(), default);
    ui.invoke_noise_typed(1, "100".into());
    let color = pixels();
    assert_ne!(color, default);
    ui.invoke_noise_select(0);
    assert_eq!(pixels(), original);
    ui.invoke_noise_select(1);
    assert_eq!(pixels(), color);
    ui.invoke_noise_select(-1);
    assert_eq!(pixels(), original);
    assert_eq!(ui.get_noise_count(), 0);
    let jpg = raw.path().with_extension("jpg");
    image::RgbImage::new(512, 384).save(&jpg).unwrap();
    h.load_and_wait(&jpg, test_support::COMPLETION).unwrap();
    assert!(!ui.get_noise_raw());
    assert!(ui.get_noise_profile().contains("RAW"));
    ui.invoke_noise_select(1);
    assert_eq!(ui.get_noise_mode(), 0);
}

fn sony() -> common::CopiedRaw {
    common::CopiedRaw::new(Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../../bench/work/fullcorpus/rawspeed/sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW"))
}

#[test]
fn noise_panel_reopen() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu");
    }) {
        return;
    }
    let raw = sony();
    let other = raw.path().with_extension("jpg");
    image::RgbImage::new(512, 384).save(&other).unwrap();
    let mut h = Headless::new().unwrap();
    let timeout = test_support::COMPLETION;
    h.load_and_wait(raw.path(), timeout).unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    let ctrl = h.ctrl.clone();
    let settle = || wait(&ctrl, || !ctrl.light_auto_pending() && ctrl.settled());
    settle();
    for stage in ["Auto", "Clarity", "Mixer", "Curve", "Mask"] {
        match stage {
            "Auto" => ui.invoke_light_auto(),
            "Clarity" => ui.invoke_control_committed(
                lx_app::controller::control_index(lx_semantic::ControlId::Clarity) as i32,
                21.,
            ),
            "Mixer" => ui.invoke_mixer_commit(2, 25.),
            "Curve" => ui
                .global::<lx_app::CurveState>()
                .invoke_adjust(1, 24., true),
            _ => {
                ui.invoke_mask_action("new".into(), 0);
                ui.invoke_mask_action("add".into(), 4);
                ui.invoke_mask_pointer(0, 0.5, 0.5);
                ui.invoke_mask_pointer(2, 0.73, 0.6);
                ui.invoke_mask_value("basic.exposure".into(), 0.7, true);
            }
        }
        settle();
        let mut prev = ctrl.last_float().unwrap();
        for step in 0..3 {
            match step {
                0 => ui.invoke_noise_select(1),
                1 => ui.invoke_noise_adjust(
                    0,
                    if ui.get_noise_luminance() == 5 {
                        75.
                    } else {
                        5.
                    },
                    true,
                ),
                _ => ui.invoke_noise_select(0),
            }
            settle();
            let live = ctrl.last_float().unwrap();
            assert_ne!(live.data, prev.data, "{stage} step {step}");
            let state = ctrl.state();
            ctrl.flush_history().unwrap();
            h.load_and_wait(&other, timeout).unwrap();
            h.load_and_wait(raw.path(), timeout).unwrap();
            settle();
            assert!(
                lx_app::controller::same_edit(&state, &ctrl.state()),
                "{stage} step {step}"
            );
            let fresh = ctrl.last_float().unwrap();
            assert_eq!((live.w, live.h), (fresh.w, fresh.h));
            let error = live
                .data
                .iter()
                .zip(&fresh.data)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            eprintln!("{stage} step {step} fresh max {error:e}");
            assert!(error <= 1e-5);
            prev = fresh;
        }
    }
}

#[test]
fn noise_gpu_loupe_reopen() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
    }) {
        return;
    }
    let raw = sony();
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
        h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_loupe_ready())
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
            0 => ui.invoke_noise_select(1),
            1 => ui.invoke_noise_adjust(0, 0., true),
            _ => ui.invoke_noise_select(0),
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
