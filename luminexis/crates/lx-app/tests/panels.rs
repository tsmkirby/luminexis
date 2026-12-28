use lx_app::headless::Headless;
use slint::Model;
use std::{path::{Path, PathBuf}, process::Command, time::{Duration, Instant}};

const WAIT: Duration = test_support::COMPLETION;

fn ranks(h: &Headless) -> Vec<i32> {
    h.ui.get_panel_ranks().iter().collect()
}

fn settle(h: &mut Headless) {
    std::thread::sleep(Duration::from_millis(220));
    h.repaint();
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
}

fn handle(h: &Headless, id: usize) -> (f32, f32) {
    (h.ui.get_panel_handle_xs().row_data(id).unwrap(), h.ui.get_panel_handle_ys().row_data(id).unwrap())
}

fn wheel_geometry(ui: &lx_app::MainWindow) -> (f32, f32) {
    let top = ui.get_live_wheel_top();
    let bottom = ui.get_live_wheel_bottom();
    assert!(bottom > top);
    for y in ui.get_panel_handle_ys().iter() {
        assert!(y > bottom, "Live wheel must precede every reorderable card");
    }
    (top, bottom)
}

fn screenshot(h: &mut Headless, name: &str) {
    if let Some(dir) = std::env::var_os("LX_PANEL_SCREENSHOTS") {
        write_png(&PathBuf::from(dir).join(name), &h.render()).unwrap();
    }
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn panels_reorder_and_restart() {
    let phase = std::env::var("LX_PANEL_TEST_PHASE").unwrap_or_default();
    if phase.is_empty() {
        let parent = lx_app::data_dir();
        std::fs::create_dir_all(&parent).unwrap();
        let scratch = test_support::scratch("panels-");
        let mut phases = vec!["edit", "restart", "reset"];
        if std::env::var_os("LX_PANEL_GPU").is_some() { phases.push("gpu"); }
        for phase in phases {
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "panels_reorder_and_restart", "--nocapture"])
                .env("LX_PANEL_TEST_PHASE", phase)
                .env("LX_DATA", scratch.path())
                .env("LX_LIBRARY_STORE", scratch.path().join("catalogue"))
                .status().unwrap();
            assert!(status.success(), "{phase} failed");
        }
        return;
    }
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let fixture = common::CopiedRaw::new(raw);
    if phase == "gpu" {
        gpu_drag(fixture.path());
        return;
    }
    let mut h = Headless::new().unwrap();
    h.load_and_wait(fixture.path(), WAIT).unwrap();
    settle(&mut h);
    h.wait(WAIT, |h| h.ui.get_wheel_image().size().width > 0
        && !h.ui.get_harmony_advice().starts_with("Verifying")
        && !h.ui.get_harmony_summary().starts_with("Measuring")).unwrap();
    wheel_geometry(&h.ui);

    if phase == "reset" {
        assert_eq!(ranks(&h), [0, 1, 3, 5, 6, 9, 10, 2, 7, 4, 8]);
        assert!(h.ui.get_profile_open());
        assert!(!h.ui.get_light_open() && !h.ui.get_colour_open());
        assert!(h.ui.get_rendering_open());
        return;
    }
    if phase == "restart" {
        assert_eq!(ranks(&h), [2, 0, 3, 5, 6, 9, 10, 1, 7, 4, 8]);
        assert!(!h.ui.get_light_open());
        assert!(!h.ui.get_colour_open());
        assert!(h.ui.get_rendering_open());
        screenshot(&mut h, "panels-restarted.png");
        // Even the currently unavailable Optics/Detail controls have movable headers.
        let view_bottom = lx_app::headless::H as f32;
        let (x, y) = handle(&h, 4);
        if y > view_bottom - 24. {
            h.scroll(x, view_bottom - 80., view_bottom - 100. - y);
            settle(&mut h);
        }
        let (x, y) = handle(&h, 4);
        assert!(y < view_bottom, "Optics header must be visible: {y}");
        h.pointer_down(x, y);
        h.pointer_up(x, y);
        use slint::platform::Key;
        h.key_special(Key::Alt, true);
        h.key_special(Key::UpArrow, true);
        h.key_special(Key::UpArrow, false);
        h.key_special(Key::Alt, false);
        settle(&mut h);
        assert_eq!(ranks(&h), [2, 0, 3, 6, 5, 9, 10, 1, 7, 4, 8]);
        wheel_geometry(&h.ui);
        h.ui.invoke_reset_panel_order();
        settle(&mut h);
        assert_eq!(ranks(&h), [0, 1, 3, 5, 6, 9, 10, 2, 7, 4, 8]);
        wheel_geometry(&h.ui);
        assert!(h.ui.get_rendering_open());
        return;
    }

    assert_eq!(ranks(&h), [0, 1, 3, 5, 6, 9, 10, 2, 7, 4, 8]);
    assert!(h.ui.get_profile_open());
    assert!(h.ui.get_light_open() && !h.ui.get_colour_open());
    let original = h.ui.get_canvas_image().to_rgba8().unwrap();
    let state = h.ctrl.state();
    h.ui.set_light_open(false);
    h.ui.set_colour_open(false);
    settle(&mut h);
    screenshot(&mut h, "panels-default.png");
    let (x, y) = handle(&h, 0);
    let (_, target) = handle(&h, 7);
    assert!(target < 1040.0, "header must be visible: {target}");
    let geometry = (h.ui.get_photo_x(), h.ui.get_photo_y(), h.ui.get_photo_w(), h.ui.get_photo_h());
    let wheel = wheel_geometry(&h.ui);
    let panel_file = lx_app::default_paths().config.join("panels");
    let persisted = std::fs::read(&panel_file).unwrap();
    let modified = std::fs::metadata(&panel_file).unwrap().modified().unwrap();
    let last_input = h.ctrl.last_shown_input();
    h.pointer_down(x, y);
    h.pointer_move(x, target + 15.0);
    h.repaint();
    assert!(h.ui.get_panel_drag_active());
    h.key_special(slint::platform::Key::Escape, true);
    h.key_special(slint::platform::Key::Escape, false);
    h.pointer_up(x, target + 15.0);
    settle(&mut h);
    assert_eq!(ranks(&h), [0, 1, 3, 5, 6, 9, 10, 2, 7, 4, 8]);
    assert!(!h.ui.get_panel_drag_active());
    h.pointer_down(x, y);
    let mut timings = Vec::new();
    for step in 1..=20 {
        let start = Instant::now();
        h.pointer_move(x, y + (target + 15.0 - y) * step as f32 / 20.0);
        h.repaint();
        timings.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(geometry, (h.ui.get_photo_x(), h.ui.get_photo_y(), h.ui.get_photo_w(), h.ui.get_photo_h()));
        assert_eq!(wheel, wheel_geometry(&h.ui));
        h.ctrl.pump();
        assert!(h.ctrl.settled());
        assert_eq!(last_input, h.ctrl.last_shown_input());
        assert_eq!(ranks(&h), [0, 1, 3, 5, 6, 9, 10, 2, 7, 4, 8]);
    }
    assert!(h.ui.get_panel_drag_active());
    assert_eq!(h.ui.get_panel_drop_rank(), 2);
    assert_eq!(ranks(&h), [0, 1, 3, 5, 6, 9, 10, 2, 7, 4, 8]);
    assert_eq!(persisted, std::fs::read(&panel_file).unwrap());
    assert_eq!(modified, std::fs::metadata(&panel_file).unwrap().modified().unwrap());
    std::thread::sleep(Duration::from_millis(180));
    h.repaint();
    screenshot(&mut h, "panels-drag.png");
    h.pointer_up(x, target + 15.0);
    settle(&mut h);
    assert_eq!(ranks(&h), [2, 0, 3, 5, 6, 9, 10, 1, 7, 4, 8]);
    assert_eq!(wheel, wheel_geometry(&h.ui));

    // The moved header keeps focus. Keyboard moves in both directions.
    use slint::platform::Key;
    h.key_special(Key::Alt, true);
    h.key_special(Key::UpArrow, true);
    h.key_special(Key::UpArrow, false);
    h.key_special(Key::Alt, false);
    settle(&mut h);
        assert_eq!(ranks(&h), [1, 0, 3, 5, 6, 9, 10, 2, 7, 4, 8]);
    assert_eq!(wheel, wheel_geometry(&h.ui));
    assert!(h.ui.get_panel_announcement().contains("Profile moved to 2"));
    h.key_special(Key::Alt, true);
    h.key_special(Key::DownArrow, true);
    h.key_special(Key::DownArrow, false);
    h.key_special(Key::Alt, false);
    settle(&mut h);
    assert_eq!(ranks(&h), [2, 0, 3, 5, 6, 9, 10, 1, 7, 4, 8]);
    assert_eq!(wheel, wheel_geometry(&h.ui));
    h.ui.set_rendering_open(true);
    settle(&mut h);
    assert!(lx_app::controller::same_edit(&state, &h.ctrl.state()));
    assert!(original.as_slice() == h.ui.get_canvas_image().to_rgba8().unwrap().as_slice());
    // Force a fresh render at a different edit and then return to the original.
    h.ui.invoke_control_committed(2, 0.5);
    settle(&mut h);
    assert!(original.as_slice() != h.ui.get_canvas_image().to_rgba8().unwrap().as_slice());
    h.ui.invoke_control_committed(2, state.get(lx_semantic::ALL[2]) as f32);
    settle(&mut h);
    assert!(original.as_slice() == h.ui.get_canvas_image().to_rgba8().unwrap().as_slice());

    timings.sort_by(f64::total_cmp);
    eprintln!("drag software presentation: median {:.2} ms, p95 {:.2} ms, max {:.2} ms ({} frames)",
        timings[10], timings[18], timings[19], timings.len());
}

fn gpu_drag(raw: &Path) {
    use lx_app::headless::GpuHeadless;
    use slint::{ComponentHandle, LogicalPosition, platform::{PointerEventButton, WindowEvent}};
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(raw, WAIT).unwrap();
    h.ui.invoke_reset_panel_order();
    h.ui.set_light_open(false);
    h.ui.set_colour_open(false);
    h.ui.set_rendering_open(false);
    h.wait(WAIT, |h| h.ctrl.settled() && h.ui.get_wheel_image().size().width > 0
        && !h.ui.get_harmony_advice().starts_with("Verifying")
        && !h.ui.get_harmony_summary().starts_with("Measuring")).unwrap();
    std::thread::sleep(Duration::from_millis(220));
    h.repaint().unwrap();
    h.repaint().unwrap();
    let x = h.ui.get_panel_handle_xs().row_data(0).unwrap();
    let y = h.ui.get_panel_handle_ys().row_data(0).unwrap();
    let target = h.ui.get_panel_handle_ys().row_data(7).unwrap() + 15.0;
    h.ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(x, y), button: PointerEventButton::Left,
    });
    let wheel = wheel_geometry(&h.ui);
    let last_input = h.ctrl.last_shown_input();
    let mut samples = Vec::new();
    for step in 1..=60 {
        let start = Instant::now();
        let offset = if step <= 30 { step } else { 60 - step };
        h.ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y + (target - y) * offset as f32 / 30.0),
        });
        let dispatch = start.elapsed();
        let pump_start = Instant::now();
        h.ctrl.pump();
        let pump = pump_start.elapsed();
        let paint = h.repaint_timed_with_layout(|| {
            // Force the lazy inspector geometry and target bindings needed by
            // the frame. Rendering can still evaluate other deferred bindings.
            std::hint::black_box(wheel_geometry(&h.ui));
            std::hint::black_box(h.ui.get_panel_drop_rank());
        }).unwrap();
        let total = start.elapsed();
        assert_eq!(wheel, wheel_geometry(&h.ui));
        assert!(h.ctrl.settled());
        assert_eq!(last_input, h.ctrl.last_shown_input());
        if step == 30 {
            assert!(h.ui.get_panel_drag_active());
            assert_eq!(h.ui.get_panel_drop_rank(), 2);
        }
        samples.push([total, dispatch, pump, paint.timers, paint.layout_probe,
            paint.render_and_submit, paint.completion_wait]);
    }
    h.ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(x, y), button: PointerEventButton::Left,
    });
    eprintln!("GPU offscreen drag breakdown ({} build, {} frames, ms):",
        if cfg!(debug_assertions) { "debug" } else { "release" }, samples.len());
    for (index, label) in ["input-to-completed-frame", "Slint pointer dispatch + handler",
        "controller pump", "Slint timers/animation", "inspector layout probe",
        "Slint render/submit (including deferred layout)", "GPU completion wait"].iter().enumerate() {
        let mut times: Vec<_> = samples.iter().map(|row| row[index].as_secs_f64() * 1000.0).collect();
        times.sort_by(f64::total_cmp);
        eprintln!("  {label}: median {:.3}, p95 {:.3}, max {:.3}",
            times[30], times[56], times[59]);
    }
}

mod common;
