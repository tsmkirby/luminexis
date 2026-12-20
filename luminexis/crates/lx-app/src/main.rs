use lx_app::controller::Controller;
use lx_app::{data_dir, default_paths, headless, MainWindow, DEFAULT_RAW};
use slint::ComponentHandle;
use std::path::PathBuf;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match run(&args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("lx-app: {e}");
            1
        }
    };
    std::process::exit(code);
}

fn run(args: &[String]) -> Result<(), String> {
    let raw_of = |idx: usize| PathBuf::from(args.get(idx).map(String::as_str).unwrap_or(DEFAULT_RAW));
    match args.first().map(String::as_str) {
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
        Some("--bench-loupe") => {
            let shots = args.get(2).map(PathBuf::from);
            print!("{}", headless::run_loupe_bench(&raw_of(1), shots.as_deref())?);
            Ok(())
        }
        Some("--bench-strips") => {
            print!("{}", headless::run_strip_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--bench-latency") => {
            println!("{}", headless::run_bench(&raw_of(1))?);
            Ok(())
        }
        Some("--help") | Some("-h") => {
            println!("lx-app [raw …]\nlx-app --screenshot out.png [raw]   (offscreen, no window)\nlx-app --screenshot-v2 output-dir [raw]  (offscreen, no window)\nlx-app --bench-strips [raw]        (offscreen, no window)\nlx-app --bench-latency [raw]       (offscreen, no window)");
            Ok(())
        }
        _ => run_gui(if args.is_empty() { vec![raw_of(0)] } else { args.iter().map(PathBuf::from).collect() }),
    }
}

fn run_gui(raws: Vec<PathBuf>) -> Result<(), String> {
    lx_app::library_viewport::select_gui_backend()?;
    let ui = MainWindow::new().map_err(|e| e.to_string())?;
    let ctrl = Controller::new(&ui, default_paths(), Some(data_dir().join("latency.log")));
    let first = raws[0].clone();
    ctrl.set_photo_roll(raws);
    ctrl.load(&first);
    let timer = slint::Timer::default();
    {
        let c = ctrl.clone();
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(4), move || {
            c.pump();
        });
    }
    ui.invoke_focus_keys();
    ui.run().map_err(|e| e.to_string())
}

