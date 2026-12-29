//! Real Slint pointer input on the offscreen platform only.
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;
use lx_app::{MainWindow, headless::Headless};
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{PointerEventButton, WindowEvent},
};
use std::path::Path;

fn drag(ui: &MainWindow, x: f32, y: f32, dx: f32) {
    let button = PointerEventButton::Left;
    let position = LogicalPosition::new(x, y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    let position = LogicalPosition::new(x + dx, y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn settled(h: &mut Headless) -> u64 {
    h.wait(test_support::COMPLETION, |h| h.ctrl.settled())
        .unwrap();
    h.ctrl.last_hash()
}

#[test]
fn jpeg_has_only_remaining_fringes() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let tmp = test_support::scratch("ca-jpeg-");
    let path = tmp.path().join("edge.jpg");
    image::RgbImage::from_fn(769, 513, |x, y| {
        let edge = |d| {
            if ((x + d) / 17 + y / 31) % 2 == 0 {
                191u8
            } else {
                53u8
            }
        };
        image::Rgb([edge(3), edge(1), edge(0)])
    })
    .save(&path)
    .unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&path, test_support::COMPLETION).unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    ui.set_profile_open(false);
    ui.set_light_open(false);
    ui.set_optics_open(true);
    h.resize(1920, 1080);
    h.repaint();
    h.scroll(1820., 950., -1500.);
    h.repaint();
    let off = settled(&mut h);
    assert!(!ui.get_ca_reason().is_empty());
    drag(&ui, ui.get_ca_x() + 9., ui.get_ca_y() + 13., 0.);
    h.repaint();
    assert!(!h.ctrl.state().chromatic_aberration().raw);
    drag(
        &ui,
        ui.get_ca_slider_x() + 12.,
        ui.get_ca_slider_y() + 10.,
        36.,
    );
    h.repaint();
    assert_ne!(settled(&mut h), off);
    h.ctrl.undo();
    assert_eq!(settled(&mut h), off);
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn ca_panel_pixels() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let path = std::env::var_os("LX_CA_PHOTO")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/leica.dng")
        });
    let copy = common::CopiedRaw::new(path);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(copy.path(), test_support::COMPLETION)
        .unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    ui.set_profile_open(false);
    ui.set_light_open(false);
    ui.set_optics_open(true);
    h.resize(1920, 1080);
    h.repaint();
    h.scroll(1820., 950., -1500.);
    h.repaint();
    let off = settled(&mut h);
    assert_eq!(ui.get_ca_reason().as_str(), "");
    assert!(!ui.get_ca_raw());
    assert_eq!(ui.get_ca_amount(), 0);
    drag(&ui, ui.get_ca_x() + 9., ui.get_ca_y() + 13., 0.);
    h.repaint();
    assert!(h.ctrl.state().chromatic_aberration().raw);
    let raw = settled(&mut h);
    assert_ne!(raw, off);
    drag(
        &ui,
        ui.get_ca_slider_x() + 12.,
        ui.get_ca_slider_y() + 10.,
        36.,
    );
    h.repaint();
    assert!(h.ctrl.state().chromatic_aberration().amount > 0);
    let both = settled(&mut h);
    assert_ne!(both, raw);
    h.ctrl.undo();
    assert_eq!(settled(&mut h), raw);
    h.ctrl.undo();
    assert_eq!(settled(&mut h), off);
    h.ctrl.redo();
    h.ctrl.redo();
    assert_eq!(settled(&mut h), both);
    let current = h.ctrl.state();
    let saved = current.encode_edit(None).unwrap();
    let restored = lx_semantic::SemanticState::decode_edit(&saved, None).unwrap();
    assert_eq!(
        restored.chromatic_aberration(),
        current.chromatic_aberration()
    );

    if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        ui.set_ca_more(true);
        for scale in [1., 1.5] {
            ui.window().dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
            ui.set_device_scale(scale);
            let (w, height) = ((1920. * scale) as u32, (1080. * scale) as u32);
            h.resize(w, height);
            h.repaint();
            h.scroll(1820., 950., -1500.);
            h.repaint();
            let frame = image::RgbImage::from_raw(w, height, h.render()).unwrap();
            let left = (1540. * scale) as u32;
            let top = ((ui.get_panel_handle_ys().row_data(6).unwrap() - 34.) * scale) as u32;
            image::imageops::crop_imm(&frame, left, top, w - left, height - top)
                .to_image()
                .save(Path::new(&dir).join(format!("optics-{}.png", (scale * 100.) as u32)))
                .unwrap();
        }
    }
}
