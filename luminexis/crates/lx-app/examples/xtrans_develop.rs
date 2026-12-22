//! Offscreen X-Trans capture and comparison against the unmodified darktable
//! reconstruction in the same runtime. Use a fresh LX_DATA for each run.
use lx_app::headless::{Headless, write_png};
use lx_dtbridge::{Engine, RenderSize};
use lx_pipe::gpu::XTransMode;

#[path = "../../lx-pipe/src/bridge_swap.rs"]
mod bridge_swap;
use std::path::Path;
use std::time::Duration;

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let raw = Path::new(
        args.first()
            .expect("usage: xtrans_develop RAW OUTPUT.png | --compare | --full"),
    );
    match args.get(1).and_then(|arg| arg.to_str()) {
        Some("--compare") => compare(raw, false),
        Some("--full") => compare(raw, true),
        Some(path) => {
            let wait = Duration::from_secs(180);
            let mut app = Headless::new().unwrap();
            app.load_and_wait(raw, wait).unwrap();
            app.wait(wait, |h| {
                h.ctrl.settled()
                    && h.ctrl.live_instruments_current()
                    && !h.ui.get_harmony_advice().starts_with("Verifying")
                    && !h.ui.get_harmony_summary().starts_with("Measuring")
            })
            .unwrap();
            let (w, h) = app.ctrl.last_frame_px();
            assert!(w > 0 && h > 0 && app.ctrl.last_hash() != 0);
            write_png(Path::new(path), &app.render()).unwrap();
            println!("Develop frame {w}x{h} hash={:016x}", app.ctrl.last_hash());
        }
        None => panic!("specify an output PNG, --compare or --full"),
    }
}

fn compare(raw: &Path, full: bool) {
    let paths = lx_app::default_paths();
    let engine = Engine::start(&paths.runtime, &paths.config, &paths.cache).unwrap();
    if std::env::var_os("LX_XTRANS_PIPE_TRACE").is_some() {
        engine.preview_trace(true).unwrap();
    }
    let id = engine.load(raw).unwrap();
    let module = "demosaic";
    let field = "demosaicing_method";
    let render = || {
        if full {
            engine.render(id, RenderSize::Full)
        } else {
            engine.preview_render(id, RenderSize::Fit(1600, 1600))
        }
        .unwrap()
    };
    assert_eq!(
        engine.get_param(id, module, field).unwrap(),
        XTransMode::Markesteijn1 as i32 as f64
    );
    let modes = if full {
        &XTransMode::ALL[..1]
    } else {
        &XTransMode::ALL[..]
    };
    // The stock bridge chooses its FDC variant from the image ISO and the
    // configured crossover. One call to method 1028 covers that selection.
    for &mode in modes.iter().filter(|&&mode| mode != XTransMode::FdcPure) {
        engine
            .set_param(id, module, field, f64::from(mode.method()))
            .unwrap();
        let stock = render();
        assert!(
            bridge_swap::install_xtrans(&engine, || None).unwrap(),
            "stage the X-Trans bridge DLL"
        );
        let gpu = render();
        engine.unswap_process(module).unwrap();
        assert_eq!((stock.w, stock.h), (gpu.w, gpu.h));
        let mut different = 0;
        let mut max = 0.0f32;
        let mut squared_error = 0.0f64;
        for (&a, &b) in stock.data.iter().zip(&gpu.data) {
            different += usize::from(a.to_bits() != b.to_bits());
            let error = (a - b).abs();
            assert!(error.is_finite());
            max = max.max(error);
            squared_error += f64::from(error).powi(2);
        }
        let label = if mode == XTransMode::FdcHybrid {
            "FDC (ISO crossover)".to_owned()
        } else {
            format!("{mode:?}")
        };
        println!(
            "{label} {}x{} max={max:.9} rms={:.9} different={different}/{}",
            stock.w,
            stock.h,
            (squared_error / stock.data.len() as f64).sqrt(),
            stock.data.len()
        );
    }
}
