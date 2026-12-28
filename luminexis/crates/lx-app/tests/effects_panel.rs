//! Effects through Slint's real event dispatch, with isolated settings.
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
        let top = ((h.ui.get_panel_handle_ys().row_data(10).unwrap() - 34.) * scale) as u32;
        let crop =
            image::imageops::crop_imm(&frame, left as u32, top, w - left as u32, height - top);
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
fn effects_panel_pixels() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let tmp = test_support::scratch("effects-");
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
    h.resize(1920, 1080);
    h.repaint();
    h.scroll(1820., 950., -1200.);
    h.repaint();
    assert_eq!(ui.get_panel_ranks().row_data(10), Some(8));
    assert!(!ui.get_effects_open() && !ui.get_vignette_more());
    click(
        &ui,
        ui.get_panel_handle_xs().row_data(10).unwrap() - 140.,
        ui.get_panel_handle_ys().row_data(10).unwrap(),
    );
    h.repaint();
    assert!(ui.get_effects_open());
    let pixels = || {
        wait(&ctrl, || ctrl.settled());
        ctrl.last_hash()
    };
    let original = pixels();

    shot(&mut h, "effects-neutral");
    ui.set_vignette_more(true);
    ui.set_glow_more(true);
    ui.invoke_effects_adjust(0, -50., true);
    ui.invoke_effects_adjust(5, 65., true);
    ui.invoke_effects_adjust(6, 88., true);
    ui.invoke_effects_adjust(8, 50., true);
    shot(&mut h, "effects-more");
    h.scroll(1820., 950., -1500.);
    h.repaint();
    let y = || ui.get_panel_handle_ys().row_data(10).unwrap();
    let x = ui.get_panel_handle_xs().row_data(10).unwrap();

    for (i, offset) in [
        75., 107., 169., 199., 229., 319., 351., 383., 479., 541., 571.,
    ]
    .into_iter()
    .enumerate()
    {
        let old = ctrl.state().effects();
        let before = pixels();
        let at = if i == 0 { x - 179. } else { x - 105. };
        let dx = if matches!(i, 0 | 6 | 10) { -19. } else { 23. };
        pointer(&ui, 1, at, y() + offset);
        pointer(&ui, 0, at, y() + offset);
        pointer(&ui, 1, at + dx, y() + offset);
        pointer(&ui, 2, at + dx, y() + offset);
        h.repaint();
        let control = lx_semantic::effects::Control::ALL[i];
        assert_ne!(
            control.get(old),
            control.get(ctrl.state().effects()),
            "row {i}"
        );
        assert_ne!(before, pixels(), "row {i}");
        ctrl.undo();
        assert_eq!(pixels(), before);
        h.repaint();
    }
    for (i, dx) in [(1, 142.), (2, 50.)] {
        let before = pixels();
        click(&ui, x - dx, y() + 258.);
        h.repaint();
        assert_eq!(ctrl.state().effects().vignette_style as usize, i);
        assert_ne!(before, pixels());
        ctrl.undo();
        assert_eq!(before, pixels());
        h.repaint();
    }
    for (i, dx) in [(1, 142.), (2, 50.)] {
        let before = pixels();
        click(&ui, x - dx, y() + 444.);
        h.repaint();
        assert_eq!(ctrl.state().effects().glow_style as usize, i);
        assert_ne!(before, pixels());
        ctrl.undo();
        assert_eq!(before, pixels());
        h.repaint();
    }
    let before_cancel = pixels();
    let saved = ctrl.state().effects();
    let (sx, sy) = (x - 105., y() + 351.);
    pointer(&ui, 1, sx, sy);
    pointer(&ui, 0, sx, sy);
    pointer(&ui, 1, sx - 23., sy);
    assert_ne!(ctrl.state().effects(), saved);
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: slint::platform::Key::Escape.into(),
    });
    pointer(&ui, 2, sx - 23., sy);
    assert_eq!(ctrl.state().effects(), saved);
    assert_eq!(pixels(), before_cancel);
    click(&ui, sx, sy);
    click(&ui, sx, sy);
    assert_eq!(ctrl.state().effects().grain_size, 25.);
    assert_ne!(pixels(), before_cancel);
    ui.invoke_effects_reset();
    assert_eq!(pixels(), original);
}
