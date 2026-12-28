//! Tone Curve through Slint's real event dispatch, with isolated settings.
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;
use lx_app::{
    CurveState, MainWindow,
    controller::Controller,
    headless::{GpuHeadless, Headless},
};
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{Key, PointerEventButton, WindowEvent},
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
fn key(ui: &MainWindow, k: Key, down: bool) {
    let text = k.into();
    ui.window().dispatch_event(if down {
        WindowEvent::KeyPressed { text }
    } else {
        WindowEvent::KeyReleased { text }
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
        let rgb = h.render();
        let frame = image::RgbImage::from_raw(w, height, rgb).unwrap();
        let left = (h.ui.get_curve_x() - 26.).max(0.) * scale;
        let crop = image::imageops::crop_imm(&frame, left as u32, 0, w - left as u32, height);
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
fn exercise(
    ui: &MainWindow,
    ctrl: &Controller,
    gpu: Option<&GpuHeadless>,
    mut paint: impl FnMut(&str),
) {
    let g = ui.global::<CurveState>();
    ui.set_reduce_motion(true);
    ui.set_profile_open(false);
    ui.set_light_open(false);
    assert!(!ui.get_curve_open());
    assert_eq!(ui.get_panel_ranks().row_data(7), Some(2));
    ui.invoke_focus_row(2);
    ui.set_light_open(false);
    wait(ctrl, || ctrl.settled());
    let pixels = || {
        wait(ctrl, || ctrl.settled());
        if let Some(h) = gpu {
            use std::hash::Hasher;
            let buf = h.capture_rgb().unwrap();
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            let stride = ui.window().size().width as usize * 3;
            let centre = (ui.get_photo_x() + ui.get_photo_w() * 0.5) as usize * 3;
            let top = (ui.get_photo_y() + ui.get_photo_h() * 0.5) as usize;
            for row in top..top + 140 {
                hash.write(&buf[row * stride + centre..row * stride + centre + 600]);
            }
            hash.finish()
        } else {
            ctrl.last_hash()
        }
    };
    let baseline = pixels();
    let undo = |expected| {
        ctrl.undo();
        assert_eq!(pixels(), expected);
    };
    paint("closed");
    assert_eq!(g.get_histogram(), 0, "a closed card asks for nothing");
    let header = || {
        click(
            ui,
            ui.get_panel_handle_xs().row_data(7).unwrap() - 140.,
            ui.get_panel_handle_ys().row_data(7).unwrap(),
        )
    };
    header();
    paint("");
    assert!(ui.get_curve_open());
    wait(ctrl, || ctrl.settled() && g.get_histogram() > 0);
    let hist = g.get_histogram();
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(ui.get_curve_x() + 40., ui.get_curve_y() - 50.),
        delta_x: 0.,
        // Leave the tabs in view however long the panel stack is.
        delta_y: 243. - ui.get_curve_y(),
    });
    paint("");
    let pos = |u: f32, v: f32| {
        (
            ui.get_curve_x() + u * ui.get_curve_size(),
            ui.get_curve_y() + (1. - v) * ui.get_curve_size(),
        )
    };
    let drag = |u, v, a, b| {
        let (x, y) = pos(u, v);
        let (xx, yy) = pos(a, b);
        pointer(ui, 1, x, y);
        pointer(ui, 0, x, y);
        pointer(ui, 1, xx, yy);
        pointer(ui, 2, xx, yy);
    };
    let (x, y) = pos(0.62, 0.6);
    eprintln!(
        "graph {} {} {} pointer {x} {y}",
        ui.get_curve_x(),
        ui.get_curve_y(),
        ui.get_curve_size()
    );
    pointer(ui, 1, x, y);
    paint("parametric");
    assert_eq!(g.get_region(), 2);
    pointer(ui, 0, x, y);
    let mut times = vec![];
    for i in 1..=40 {
        let start = Instant::now();
        pointer(ui, 1, x, y - i as f32);
        // Include the graph raster normally evaluated lazily at paint.
        std::hint::black_box(g.invoke_plot(
            g.get_revision(),
            ui.get_curve_size() as i32,
            1.,
            g.get_region(),
            g.get_histogram(),
        ));
        times.push(start.elapsed().as_secs_f64() * 1000.);
    }
    times.sort_by(f64::total_cmp);
    eprintln!(
        "40 live moves dispatch + plot ms min {:.4} median {:.4} p95 {:.4} max {:.4}",
        times[0], times[20], times[37], times[39]
    );
    pointer(ui, 2, x, y - 40.);
    assert!(ctrl.state().tone_curve().parametric.lights > 0.);
    assert_ne!(pixels(), baseline);
    undo(baseline);
    pointer(ui, 0, x, y);
    pointer(ui, 1, x, y - 32.);
    key(ui, Key::Escape, true);
    key(ui, Key::Escape, false);
    pointer(ui, 2, x, y - 32.);
    assert_eq!(pixels(), baseline);
    let (sx, sy) = pos(0.5, 0.);
    pointer(ui, 0, sx, sy + 12.);
    pointer(ui, 1, sx + 25., sy + 12.);
    pointer(ui, 2, sx + 25., sy + 12.);
    assert!(ctrl.state().tone_curve().parametric.splits[1] > 0.55);
    click(ui, sx + 25., sy + 12.);
    click(ui, sx + 25., sy + 12.);
    assert_eq!(
        ctrl.state().tone_curve().parametric.splits,
        [0.25, 0.5, 0.75]
    );
    undo(baseline);
    assert!(ctrl.state().tone_curve().parametric.splits[1] > 0.55);
    undo(baseline);
    // Sliders participate in the same edit and cancel protocol.
    let (tx, ty) = (sx + 12., sy + 71.);
    pointer(ui, 0, tx, ty);
    pointer(ui, 1, tx + 25., ty);
    assert!(ctrl.state().tone_curve().parametric.lights > 0.);
    key(ui, Key::Escape, true);
    key(ui, Key::Escape, false);
    pointer(ui, 2, tx + 25., ty);
    assert_eq!(pixels(), baseline);
    assert!(ctrl.state().tone_curve().parametric.is_identity());
    click(
        ui,
        ui.get_curve_x() + ui.get_curve_size() * 0.64,
        ui.get_curve_y() - 26.,
    );
    paint("");
    assert_eq!(g.get_view(), 0);
    assert_eq!(pixels(), baseline);
    key(ui, Key::Delete, true);
    key(ui, Key::Delete, false);
    assert_eq!(g.get_points().row_count(), 2);
    drag(0., 0., 0.05, 0.1);
    assert_ne!(pixels(), baseline);
    undo(baseline);
    drag(0.4, 0.52, 0.44, 0.61);
    let added = pixels();
    assert_ne!(added, baseline);
    undo(baseline);
    ctrl.redo();
    assert_eq!(pixels(), added);
    drag(0.44, 0.61, 0.47, 0.72);
    assert_ne!(pixels(), added);
    undo(added);
    key(ui, Key::UpArrow, true);
    key(ui, Key::UpArrow, false);
    assert_ne!(pixels(), added);
    undo(added);
    // Replace the selected anchor's output in the real TextInput.
    click(
        ui,
        ui.get_curve_x() + ui.get_curve_size() - 28.,
        ui.get_curve_y() + ui.get_curve_size() + 26.,
    );
    key(ui, Key::Control, true);
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "a".into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "a".into() });
    key(ui, Key::Control, false);
    for digit in ["1", "9", "0"] {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: digit.into() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: digit.into() });
    }
    key(ui, Key::Return, true);
    key(ui, Key::Return, false);
    assert_eq!(
        ctrl.state().tone_curve().points[0].as_slice()[1][1],
        190. / 255.
    );
    assert_ne!(pixels(), added);
    undo(added);
    key(ui, Key::Delete, true);
    key(ui, Key::Delete, false);
    assert_eq!(pixels(), baseline);
    undo(added);
    let (ax, ay) = pos(0.44, 0.61);
    let position = LogicalPosition::new(ax, ay);
    let button = PointerEventButton::Right;
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(pixels(), baseline);
    undo(added);
    click(ui, ax, ay);
    click(ui, ax, ay);
    assert_eq!(pixels(), baseline);
    undo(added);
    drag(0.2, 0.15, 0.2, 0.15);
    drag(0.78, 0.83, 0.78, 0.83);
    assert_eq!(g.get_points().row_count(), 5);
    let rgb = pixels();
    paint("rgb");
    click(ui, ui.get_curve_x() + 70., ui.get_curve_y() - 26.);
    assert_eq!(g.get_view(), 1);
    paint("red");
    click(ui, ui.get_curve_x() + 224., ui.get_curve_y() - 26.);
    assert_eq!(g.get_view(), 4);
    paint("rg");
    assert_eq!(pixels(), rgb);
    drag(0.5, 0.5, 0.5, 0.64);
    assert_ne!(pixels(), rgb);
    undo(rgb);
    click(
        ui,
        ui.get_curve_x() + ui.get_curve_size() - 15.,
        ui.get_curve_y() - 61.,
    );
    paint("");
    click(ui, ui.get_curve_x() + 120., ui.get_curve_y() - 154.);
    paint("");
    assert_eq!(g.get_handling(), 1);
    assert_ne!(pixels(), rgb);
    undo(rgb);
    assert_eq!(g.get_histogram(), hist);
    let keep = *ctrl.state().tone_curve();
    ui.invoke_light_auto();
    wait(ctrl, || !ctrl.light_auto_pending() && ctrl.settled());
    assert_eq!(ctrl.state().tone_curve(), &keep);
    assert_ne!(pixels(), rgb);
    undo(rgb);
    wait(ctrl, || g.get_histogram() > 0 && g.get_histogram() != hist);
    click(
        ui,
        ui.get_panel_handle_xs().row_data(7).unwrap() - 44.,
        ui.get_panel_handle_ys().row_data(7).unwrap(),
    );
    assert_eq!(g.get_count(), 0);
    assert_eq!(pixels(), baseline);
    header();
    paint("");
    assert!(!ui.get_curve_open());
    let px = ui.get_photo_x() + ui.get_photo_w() * 0.45;
    let py = ui.get_photo_y() + ui.get_photo_h() * 0.35;
    let photo = |dx, dy| {
        pointer(ui, 1, px, py);
        assert_eq!(g.get_marker() >= 0., ui.get_curve_open());
        key(ui, Key::Shift, true);
        pointer(ui, 0, px, py);
        pointer(ui, 1, px + dx, py + dy);
        if dy == -40. {
            let selected = g.get_points().row_data(g.get_selected() as usize).unwrap();
            assert_eq!(selected.x, g.get_marker(), "pressed tone during drag");
            assert_eq!(selected.y, g.get_output());
        }
        pointer(ui, 2, px + dx, py + dy);
        key(ui, Key::Shift, false);
    };
    photo(1., -54.);
    assert!(!ctrl.state().tone_curve().parametric.is_identity());
    assert_ne!(pixels(), baseline);
    undo(baseline);
    header();
    paint("");
    wait(ctrl, || g.get_histogram() > 0);
    photo(1., -40.);
    // Release resumes hover at the release location. Revisit the original pixel.
    pointer(ui, 1, px, py);
    assert_eq!(g.get_view(), 0);
    let selected = g.get_points().row_data(g.get_selected() as usize).unwrap();
    assert_eq!(selected.x, g.get_marker());
    assert_eq!(selected.y, g.get_output());
    assert_eq!(g.get_rgb().row_count(), 3);
    assert_ne!(pixels(), baseline);
    undo(baseline);
    photo(45., 2.);
    assert!(ctrl.state().tone_curve().is_identity());
    assert!(ctrl.state().mixer_edit_count() > 0);
    assert_ne!(pixels(), baseline);
    undo(baseline);
}
fn run(gpu: bool) {
    if test_support::run_isolated() {
        return;
    }
    let raw = common::CopiedRaw::new(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef"),
    );
    if gpu {
        let h = GpuHeadless::new().unwrap();
        h.load_and_wait(raw.path(), test_support::COMPLETION)
            .unwrap();
        exercise(&h.ui, &h.ctrl, Some(&h), |_| h.repaint().unwrap());
    } else {
        let mut h = Headless::new().unwrap();
        h.load_and_wait(raw.path(), test_support::COMPLETION)
            .unwrap();
        let ui = h.ui.clone_strong();
        let ctrl = h.ctrl.clone();
        exercise(&ui, &ctrl, None, |name| {
            h.repaint();
            if !name.is_empty() {
                shot(&mut h, name);
            }
        });
    }
}
#[test]
fn curve_software() {
    run(false)
}
#[test]
fn curve_shared() {
    run(true)
}
