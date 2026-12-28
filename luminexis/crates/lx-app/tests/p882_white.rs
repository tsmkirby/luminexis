//! One offscreen window per process. Originals are hash guarded by CopiedRaw.
use lx_app::headless::{GpuHeadless, Headless};
use lx_semantic::{ControlId, WbPreset};
use slint::{
    ComponentHandle, Model,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::time::Instant;
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;
use test_support::COMPLETION as T;

fn click(ui: &lx_app::MainWindow, x: f32, y: f32) {
    let position = slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    for e in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(e);
    }
}
fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    h.repaint();
}
fn shot(h: &mut Headless, name: &str) {
    let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scale = h.ui.window().scale_factor();
    let size = h.ui.window().size();
    let (x, y, w, height) = if name == "corner" {
        (
            h.ui.get_photo_x(),
            h.ui.get_photo_y(),
            h.ui.get_photo_w(),
            h.ui.get_photo_h(),
        )
    } else {
        (
            h.ui.get_wb_x() - 12.,
            h.ui.get_wb_y() - 76.,
            h.ui.get_wb_w() + 24.,
            if name == "menu" { 584. } else { 168. },
        )
    };
    let rgb = image::RgbImage::from_raw(size.width, size.height, h.render()).unwrap();
    let (x, y) = ((x * scale) as u32, (y * scale) as u32);
    image::imageops::crop_imm(
        &rgb,
        x,
        y,
        ((w * scale) as u32).min(size.width - x),
        ((height * scale) as u32).min(size.height - y),
    )
    .to_image()
    .save(dir.join(format!("{name}-{}.png", (100. * scale) as u32)))
    .unwrap();
}

fn export_chroma(path: &std::path::Path, state: lx_semantic::SemanticState, view: &lx_core::ImageF32) -> f64 {
    use lx_app::{
        export::{OutputProfile, Settings},
        worker::{Req, Worker},
    };
    let worker = Worker::spawn_offscreen(lx_app::default_paths());
    let (reply, receive) = std::sync::mpsc::channel();
    let settings = Settings {
        profile: OutputProfile::Rec2020,
        ..Settings::default()
    };
    worker
        .tx
        .send(Req::ExportFrame {
            path: path.to_owned(),
            state: Some(Box::new(state)),
            settings: Box::new(settings),
            reply,
        })
        .unwrap();
    let (frame, _) = receive.recv_timeout(T).unwrap().unwrap();
    eprintln!("export center 5x5 {}", chroma(&frame, 0.5, 0.5));
    let center = |n: u32| ((n/2) as f32 + 0.5) / n as f32;
    patch(
        &frame,
        center(view.w),
        center(view.h),
        (5. * frame.w as f32 / view.w as f32).round() as i32,
    )
}

fn chroma(image: &lx_core::ImageF32, u: f32, v: f32) -> f64 {
    patch(image, u, v, 5)
}
fn patch(image: &lx_core::ImageF32, u: f32, v: f32, n: i32) -> f64 {
    let mut rgb = [0.; 3];
    // A box of even width is centred between samples. Round its leading
    // edge once, in the same coordinates as the measured mosaic box.
    let origin = |v: f32, extent: u32| (v * extent as f32 - n as f32 * 0.5).round() as i32;
    for dy in 0..n {
        for dx in 0..n {
            let x = origin(u, image.w) + dx;
            let y = origin(v, image.h) + dy;
            let k = (y as usize * image.w as usize + x as usize) * image.channels as usize;
            for c in 0..3 {
                rgb[c] += image.data[k + c] / (n * n) as f32;
            }
        }
    }
    let [_, a, b] = lx_chroma::colour::linear_rec2020_to_oklab(rgb);
    a.hypot(b).into()
}

#[test]
fn white_row() {
    if test_support::run_isolated() {
        return;
    }
    if let Some(path) = std::env::var_os("LX_REOPEN_PICK") {
        let mut h = Headless::new().unwrap();
        h.load_and_wait(std::path::Path::new(&path), T).unwrap();
        settle(&mut h);
        assert!(matches!(h.ctrl.state().wb_preset, WbPreset::Picked(..)));
        assert_eq!(
            h.ctrl.last_hash().to_string(),
            std::env::var("LX_PICK_HASH").unwrap()
        );
        return;
    }
    let original = std::env::var("LX_PICK_RAW").unwrap_or(lx_app::DEFAULT_RAW.into());
    let raw = common::CopiedRaw::new(original);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw.path(), T).unwrap();
    h.ui.set_reduce_motion(true);
    h.ui.invoke_focus_row(2);
    h.ui.invoke_focus_keys();
    settle(&mut h);
    let (x, y, w) = (h.ui.get_wb_x(), h.ui.get_wb_y(), h.ui.get_wb_w());
    eprintln!("row {x} {y} {w}, reason {}", h.ui.get_wb_reason());
    shot(&mut h, "shot");
    click(&h.ui, x + 100., y);
    h.wait(T, |h| {
        h.ctrl.settled() && !h.ctrl.state().needs_auto_estimate()
    })
    .unwrap();
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::Auto);
    shot(&mut h, "auto");
    let menu = h.ctrl.state().wb_menu;
    let longest = menu
        .choices()
        .iter()
        .enumerate()
        .filter(|(_, r)| matches!(r.preset, WbPreset::Camera(_)))
        .max_by_key(|(_, r)| r.label.len())
        .unwrap()
        .0;
    h.ctrl.preset_select(longest);
    settle(&mut h);
    shot(&mut h, "long");
    click(&h.ui, x + w - 52., y);
    assert!(h.ui.get_preset_open());
    shot(&mut h, "menu");
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    assert!(!h.ui.get_preset_open());
    click(&h.ui, x + w - 16., y);
    assert!(h.ui.get_picking());
    let (l, t, pw, ph) = (
        h.ui.get_photo_x(),
        h.ui.get_photo_y(),
        h.ui.get_photo_w(),
        h.ui.get_photo_h(),
    );
    h.pointer_move(l + pw - 9., t + ph - 9.);
    assert_eq!(h.ui.get_pick_grid().row_count(), 25);
    shot(&mut h, "corner");
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    assert!(!h.ui.get_picking());
    let tap = |h: &Headless| {
        h.key("w", true);
        h.key("w", false);
    };
    tap(&h);
    assert!(h.ui.get_picking());
    tap(&h);
    assert!(!h.ui.get_picking());
    h.ui.set_hand_tool(true);
    tap(&h);
    assert!(h.ui.get_picking() && !h.ui.get_hand_tool());
    h.ui.set_photo_mode(1);
    h.repaint();
    assert!(!h.ui.get_picking());
    tap(&h);
    assert_eq!(h.ui.get_photo_mode(), 0);
    let (u, v) = (0.5, 0.5);
    let (px, py) = (l + u * pw, t + v * ph);
    let before = h.ctrl.last_hash();
    let steps = h.ctrl.history_len();
    let start = Instant::now();
    for i in 0..100 {
        h.pointer_move(px + i as f32 * 0.1, py);
    }
    eprintln!("hover average {:?}", start.elapsed() / 100);
    h.key_special(Key::Shift, true);
    let start = Instant::now();
    click(&h.ui, px, py);
    eprintln!(
        "click {:?} {:?} {}",
        start.elapsed(),
        h.ctrl.state().wb_preset,
        h.ui.get_pick_error()
    );
    h.key_special(Key::Shift, false);
    assert!(h.ui.get_picking());
    assert!(matches!(h.ctrl.state().wb_preset, WbPreset::Picked(..)));
    assert_eq!(h.ctrl.history_len(), steps + 1);
    tap(&h);
    settle(&mut h);
    let picked = h.ctrl.state().wb_preset;
    let after = h.ctrl.last_hash();
    let frame = h.ctrl.last_float().unwrap();
    let fit = chroma(&frame, u, v);
    let export = export_chroma(raw.path(), h.ctrl.state(), &frame);
    eprintln!("fit chroma {fit} export chroma {export}");
    assert!(fit < 0.004 && export < 0.004);
    assert_ne!(before, after);
    shot(&mut h, "picked");
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), before);
    h.ctrl.redo();
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), after);
    h.ctrl.control_commit(0, 12.);
    h.ctrl.control_commit(1, -5.);
    settle(&mut h);
    let steps = h.ctrl.history_len();
    click(&h.ui, x + 30., y);
    settle(&mut h);
    assert!(h.ctrl.state().camera_white());
    click(&h.ui, x + 30., y);
    settle(&mut h);
    assert_eq!(h.ctrl.history_len(), steps + 2);
    let restored = h.ctrl.state();
    assert_eq!(restored.wb_preset, picked);
    assert_eq!(
        (restored.get(ControlId::Temp), restored.get(ControlId::Tint)),
        (12., -5.)
    );
    tap(&h);
    click(&h.ui, px, py);
    assert!(!h.ui.get_picking());
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), after);
    h.ctrl.flush_history().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "white_row", "--nocapture"])
        .env("LX_REOPEN_PICK", raw.path())
        .env("LX_PICK_HASH", after.to_string())
        .status()
        .unwrap();
    assert!(status.success());

    // Enter crop from the picker. Crop owns presses until it closes.
    tap(&h);
    assert!(h.ui.get_picking());
    h.key("r", true);
    h.key("r", false);
    settle(&mut h);
    assert!(h.ui.get_geometry_open() && !h.ui.get_picking());
    let (left, top, width, height) = (
        h.ui.get_photo_x(),
        h.ui.get_photo_y(),
        h.ui.get_photo_w(),
        h.ui.get_photo_h(),
    );
    h.pointer_down(left + 2., top + height - 2.);
    h.pointer_move(left + width * 0.03, top + height * 0.97);
    h.pointer_up(left + width * 0.03, top + height * 0.97);
    h.key("r", true);
    h.key("r", false);
    settle(&mut h);
    assert_ne!(
        h.ctrl.state().geometry().crop,
        lx_semantic::geometry::Edit::FULL
    );
    h.ui.invoke_geometry_orientation(1);
    settle(&mut h);
    h.ui.invoke_geometry_orientation(2);
    settle(&mut h);
    assert!(h.ctrl.state().geometry().mirror);
    h.ui.invoke_focus_keys();
    tap(&h);
    // Track the original subject through the crop, not the new frame centre.
    let [l, t, r, b] = h.ctrl.state().geometry().crop;
    click(
        &h.ui,
        h.ui.get_photo_x() + h.ui.get_photo_w() * (0.5 - l) / (r - l),
        h.ui.get_photo_y() + h.ui.get_photo_h() * (0.5 - t) / (b - t),
    );
    assert!(!h.ui.get_picking(), "{}", h.ui.get_pick_error());
    settle(&mut h);
    assert!(matches!(h.ctrl.state().wb_preset, WbPreset::Picked(..)));
}

#[test]
fn shared_white() {
    if test_support::run_isolated() {
        return;
    }
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(raw.path(), T).unwrap();
    h.ui.invoke_focus_row(2);
    h.ui.invoke_focus_keys();
    h.repaint().unwrap();
    let ui = &h.ui;
    click(ui, ui.get_wb_x() + ui.get_wb_w() - 16., ui.get_wb_y());
    assert!(ui.get_picking());
    click(
        ui,
        ui.get_photo_x() + ui.get_photo_w() * 0.5,
        ui.get_photo_y() + ui.get_photo_h() * 0.5,
    );
    assert!(!ui.get_picking(), "{}", ui.get_pick_error());
    assert!(matches!(h.ctrl.state().wb_preset, WbPreset::Picked(..)));
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    let frame = h.ctrl.last_float().unwrap();
    let fit = chroma(&frame, 0.5, 0.5);
    let export = export_chroma(raw.path(), h.ctrl.state(), &frame);
    eprintln!("shared chroma {fit} export chroma {export}");
    assert!(fit < 0.004 && export < 0.004);
    ui.invoke_menu_zoom(1.);
    h.wait(T, |h| h.ui.get_zoom_ready()).unwrap();
    h.repaint().unwrap();
    click(ui, ui.get_wb_x() + ui.get_wb_w() - 16., ui.get_wb_y());
    assert!(ui.get_picking());
    click(
        ui,
        ui.get_photo_x() + ui.get_photo_w() * 0.5,
        ui.get_photo_y() + ui.get_photo_h() * 0.5,
    );
    assert!(!ui.get_picking(), "{}", ui.get_pick_error());
    h.wait(T, |h| h.ctrl.settled() && h.ui.get_zoom_ready())
        .unwrap();
}
