use lx_app::controller::Controller;
use lx_app::pace::{self, Pace};
use lx_app::{data_dir, default_paths, headless, ImportState, MainWindow, DEFAULT_RAW, MAP_WORKSPACE_LINK};
use slint::ComponentHandle;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> std::process::ExitCode {
    lx_app::crash::install();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match run(&args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("lx-app: {e}");
            1
        }
    };
    lx_ai::runtime::leave(code)
}

fn run(args: &[String]) -> Result<(), String> {
    let raw_of = |idx: usize| PathBuf::from(args.get(idx).map(String::as_str).unwrap_or(DEFAULT_RAW));
    match args.first().map(String::as_str) {
        Some("--pipeline-probe") => lx_app::worker::pipeline_probe::run(
            &args[1..],
            std::env::var("LX_PIPELINE").ok().as_deref(),
        ),
        Some("--self-test") => {
            let source = PathBuf::from(args.get(1).ok_or("usage: lx-app --self-test PHOTO-FOLDER OUTPUT-FOLDER")?);
            let output = PathBuf::from(args.get(2).ok_or("usage: lx-app --self-test PHOTO-FOLDER OUTPUT-FOLDER")?);
            print!("{}", lx_app::smoke::run(&source, &output)?);
            Ok(())
        }
        Some("--screenshot") => {
            let out = PathBuf::from(args.get(1).ok_or("usage: lx-app --screenshot out.png [raw]")?);
            let shots = headless::run_screenshots(&out, &raw_of(2))?;
            println!("{}\n{}\n{}", shots.loaded.display(), shots.plus_one.display(), shots.before.display());
            Ok(())
        }
        Some("--screenshot-v2") => {
            let dir = PathBuf::from(args.get(1).ok_or("usage: lx-app --screenshot-v2 output-dir [raw]")?);
            print!("{}", headless::run_v2_screenshots(&dir, &raw_of(2))?);
            Ok(())
        }
        Some("--bench-export") => {
            let [_, raw, output] = args else {
                return Err("usage: lx-app --bench-export RAW OUTPUT-FOLDER".into());
            };
            println!("{}", headless::run_export_bench(raw.as_ref(), output.as_ref())
                .map_err(|error| error.to_string())?);
            Ok(())
        }
        Some("--bench-zoom") => {
            let shots = args.get(2).map(PathBuf::from);
            print!("{}", headless::run_zoom_bench(&raw_of(1), shots.as_deref())?);
            Ok(())
        }
        Some("--bench-zoom-drag") => {
            print!("{}", headless::run_zoom_drag_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--bench-loupe") => {
            let shots = args.get(2).map(PathBuf::from);
            print!("{}", headless::run_loupe_bench(&raw_of(1), shots.as_deref())?);
            Ok(())
        }
        Some("--bench-strips") => {
            print!("{}", headless::run_strip_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--bench-interaction") => {
            print!("{}", headless::run_interaction_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--bench-latency") => {
            println!("{}", headless::run_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--bench-fit-drag") => {
            println!("{}", headless::run_fit_drag_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--bench-fit-drag-gpu") => {
            println!("{}", headless::run_fit_drag_gpu_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--help") | Some("-h") => {
            println!("lx-app [raw …]\nlx-app --screenshot out.png [raw]   (offscreen, no window)\nlx-app --screenshot-v2 output-dir [raw]  (offscreen, no window)\nlx-app --self-test PHOTO-FOLDER OUTPUT-FOLDER  (offscreen import, develop, mask and export)\nlx-app --bench-export RAW OUTPUT-FOLDER  (offscreen, full-size JPEG 95)\nlx-app --bench-strips [raw]        (offscreen, no window)\nlx-app --bench-interaction [raw]   (offscreen, no window)\nlx-app --bench-latency [raw]       (offscreen, no window)\nlx-app --bench-fit-drag [raw]      (offscreen, no window)");
            Ok(())
        }
        Some(MAP_WORKSPACE_LINK) => run_gui(Vec::new(), Some(MAP_WORKSPACE_LINK)),
        _ => run_gui(if args.is_empty() { vec![raw_of(0)] } else { args.iter().map(PathBuf::from).collect() }, None),
    }
}

fn run_gui(raws: Vec<PathBuf>, workspace: Option<&str>) -> Result<(), String> {
    let paths = default_paths();
    lx_app::library_viewport::select_gui_backend()?;
    let worker = lx_app::worker::Worker::spawn(paths.clone());
    let ui = MainWindow::new().map_err(|e| e.to_string())?;
    worker.prepare_grade();
    let ctrl = Controller::new_started(&ui, paths, worker, Some(data_dir().join("latency.log")));
    ctrl.show_startup_notices();
    if let Some(first) = raws.first().cloned() {
        ctrl.set_photo_roll(raws);
        ctrl.load(&first);
    }
    if let Some(destination) = workspace {
        lx_app::request_map_workspace(&ui, destination);
    }
    let close_after_import = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let weak = ui.as_weak();
        let close_after_import = close_after_import.clone();
        ui.window().on_close_requested(move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<lx_app::ProfilePickerState>().invoke_close();
                let profile_import = ui.global::<lx_app::ProfileImportState>();
                if profile_import.get_working() { profile_import.invoke_cancel_work(); }
                let import = ui.global::<ImportState>();
                if import.get_working() {
                    close_after_import.set(true);
                    import.invoke_cancel();
                    return slint::CloseRequestResponse::KeepWindowShown;
                }
            }
            slint::CloseRequestResponse::HideWindow
        });
    }
    let timer = std::rc::Rc::new(slint::Timer::default());
    let pace = std::rc::Rc::new(std::cell::RefCell::new(Pace::new(Instant::now())));
    {
        let c = ctrl.clone();
        let pace = pace.clone();
        let this = std::rc::Rc::downgrade(&timer);
        let weak = ui.as_weak();
        let mut last_redraw = Instant::now();
        timer.start(slint::TimerMode::Repeated, pace::ACTIVE, move || {
            let answered = c.pump();
            let now = Instant::now();
            let mut pace = pace.borrow_mut();
            if answered || c.working() { pace.touch(now); }
            if let Some(timer) = this.upgrade() && timer.interval() != pace.interval(now) {
                timer.set_interval(pace.interval(now));
            }
            // PreventDefault bypasses WinitWindowAdapter::draw, including
            // its pending-redraw reset. Drive the native window directly.
            if last_redraw.elapsed() >= Duration::from_millis(33) {
                last_redraw = now;
                if lx_app::software_present::loss_latched() && let Some(ui) = weak.upgrade() {
                    ui.window().with_winit_window(|window| window.request_redraw());
                }
            }
            if close_after_import.get()
                && weak.upgrade().is_some_and(|ui| !ui.global::<ImportState>().get_working())
            {
                close_after_import.set(false);
                let _ = slint::quit_event_loop();
            }
        });
    }
    ui.invoke_focus_keys();
    use slint::winit_030::{WinitWindowAccessor, EventResult, winit::event::{WindowEvent, MouseScrollDelta, TouchPhase}};
    let weak = ui.as_weak();
    let mut control = false;
    let mut phased_scroll = false;
    let mut menu_input = lx_app::WinitMenuInput::default();
    let mut software = lx_app::software_present::SoftwarePaint::default();
    ui.window().on_winit_window_event(move |_, event| {
        let Some(ui) = weak.upgrade() else { return EventResult::Propagate };
        pace.borrow_mut().touch(Instant::now());
        if timer.interval() != pace::ACTIVE { timer.set_interval(pace::ACTIVE); }
        if matches!(event, WindowEvent::RedrawRequested) && lx_app::software_present::lost() {
            if let Err(error) = software.present(&ui) {
                eprintln!("Software presentation failed: {error}");
            }
            if !lx_app::software_present::loss_latched() {
                ui.window().with_winit_window(|window| window.request_redraw());
            }
            return EventResult::PreventDefault;
        }
        if let WindowEvent::DroppedFile(path) = event {
            if let Some(path) = path.to_str() {
                ui.global::<ImportState>().invoke_drop_path(path.into());
            }
            return EventResult::PreventDefault;
        }
        menu_input.observe(&ui, event);
        if matches!(event, WindowEvent::Focused(false)) { ui.invoke_cancel_pan(); control = false; phased_scroll = false; }
        if let WindowEvent::ModifiersChanged(modifiers) = event { control = modifiers.state().control_key(); }
        if let WindowEvent::MouseWheel { phase, .. } = event {
            if *phase == TouchPhase::Started { phased_scroll = true; }
            if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) { phased_scroll = false; }
        }
        if ui.get_zoom_input_active() {
            match event {
                WindowEvent::MouseWheel { delta: MouseScrollDelta::PixelDelta(delta), .. } => {
                    let scale = ui.get_device_scale() as f64;
                    ui.invoke_native_scroll((delta.x / scale) as f32, (delta.y / scale) as f32);
                    return EventResult::PreventDefault;
                }
                WindowEvent::MouseWheel { delta: MouseScrollDelta::LineDelta(x, y), .. } => {
                    // Windows exposes precision scrolling through fractional wheel
                    // deltas and horizontal messages. Ctrl-wheel is its pinch fallback.
                    if line_scroll_pans(*x, *y, phased_scroll, control, windows_touchpad()) {
                        ui.invoke_native_scroll(*x * 60., *y * 60.);
                    } else {
                        ui.invoke_native_pinch(1.15_f32.powf(*y));
                    }
                    return EventResult::PreventDefault;
                }
                WindowEvent::PinchGesture { delta, .. } => {
                    if delta.is_finite() { ui.invoke_native_pinch(delta.exp() as f32); }
                    return EventResult::PreventDefault;
                }
                _ => {}
            }
        }
        EventResult::Propagate
    });
    let result = ui.run().map_err(|e| e.to_string());
    ctrl.flush_history()?;
    result
}



/// Winit preserves pixel-vs-line on macOS but Windows maps both devices to
/// WM_MOUSEWHEEL. During native dispatch, query the original message source.
#[cfg(windows)]
fn windows_touchpad() -> Option<bool> {
    use windows_sys::Win32::UI::Input::{GetCurrentInputMessageSource, INPUT_MESSAGE_SOURCE, IMDT_MOUSE, IMDT_TOUCHPAD};
    let mut source = INPUT_MESSAGE_SOURCE::default();
    // SAFETY: the API writes a single initialized structure synchronously.
    if unsafe { GetCurrentInputMessageSource(&mut source) } == 0 { return None; }
    match source.deviceType {
        IMDT_TOUCHPAD => Some(true),
        IMDT_MOUSE => Some(false),
        _ => None,
    }
}
#[cfg(not(windows))]
fn windows_touchpad() -> Option<bool> { None }

fn line_scroll_pans(x: f32, y: f32, phased: bool, control: bool, touchpad: Option<bool>) -> bool {
    !control && (phased || x != 0.0 || touchpad.unwrap_or(y.fract().abs() > 0.001))
}

#[cfg(test)]
mod zoom_input_tests {
    use super::*;
    #[test]
    fn scroll_source_and_pinch_fallback() {
        assert!(line_scroll_pans(0., 1., false, false, Some(true)));
        assert!(!line_scroll_pans(0., 1., false, false, Some(false)));
        assert!(!line_scroll_pans(0., 0.2, false, false, Some(false)));
        assert!(line_scroll_pans(0., 0.2, false, false, None));
        assert!(line_scroll_pans(0., 1., true, false, None));
        assert!(line_scroll_pans(1., 0., false, false, None));
        assert!(!line_scroll_pans(0., 1., true, true, Some(true)));
        assert!(!line_scroll_pans(0., 1., false, false, None));
    }
}
