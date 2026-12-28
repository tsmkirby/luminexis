use lx_app::MenuState;
use lx_app::export::{OutputProfile, Settings, Size};
use lx_app::headless::{GpuHeadless, Headless};
use lx_app::worker::{Req, Worker};
use lx_semantic::sharpening::{Control, Values};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, SharedString};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WAIT: Duration = test_support::COMPLETION;

fn position(x: f32, y: f32) -> LogicalPosition {
    LogicalPosition::new(x, y)
}

fn key(h: &GpuHeadless, key: SharedString, down: bool) {
    h.dispatch_input(if down {
        WindowEvent::KeyPressed { text: key }
    } else {
        WindowEvent::KeyReleased { text: key }
    });
}

fn pointer(h: &GpuHeadless, x: f32, y: f32, down: bool) {
    let position = position(x, y);
    let button = PointerEventButton::Left;
    h.dispatch_input(if down {
        WindowEvent::PointerPressed { position, button }
    } else {
        WindowEvent::PointerReleased { position, button }
    });
}

fn movement(h: &GpuHeadless, x: f32, y: f32) {
    h.dispatch_input(WindowEvent::PointerMoved {
        position: position(x, y),
    });
}

fn track(h: &GpuHeadless, i: usize) -> (f32, f32, f32) {
    (
        h.ui.get_sharpening_slider_x().row_data(i).unwrap(),
        h.ui.get_sharpening_slider_y().row_data(i).unwrap() + 14.0,
        h.ui.get_sharpening_slider_w().row_data(i).unwrap(),
    )
}

fn settled(h: &GpuHeadless, alt: bool) {
    h.wait(WAIT, |h| {
        h.ctrl.settled()
            && h.ui.get_sharpening_preview_visible() == alt
            && (!h.ui.get_loupe_active() || h.ui.get_loupe_ready())
    })
    .unwrap();
}

fn patch(image: &image::RgbImage, x: f32, y: f32, side: u32) -> Vec<[u8; 3]> {
    let (x, y) = (x as u32, y as u32);
    (y..y + side)
        .flat_map(|row| (x..x + side).map(move |col| image.get_pixel(col, row).0))
        .collect()
}

fn neutral(patch: &[[u8; 3]]) -> bool {
    patch
        .iter()
        .all(|p| p.iter().max().unwrap() - p.iter().min().unwrap() <= 1)
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;

#[test]
fn sharpening_panel_offscreen() {
    let Ok(phase) = std::env::var("LX_SHARPEN_TEST_PHASE") else {
        let scratch = test_support::scratch("sharpening_panel-");
        let source = std::env::var_os("LX_SHARPEN_RAW")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/leica.dng")
            });
        let original = lx_library::hash_file(&source).unwrap();
        let path = scratch.path().join(source.file_name().unwrap());
        test_support::io_retry(|| std::fs::copy(&source, &path)).unwrap();
        for phase in ["edit", "reopen", "export"] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "sharpening_panel_offscreen", "--nocapture"])
                .env("LX_SHARPEN_TEST_PHASE", phase)
                .env("LX_SHARPEN_TEST_PHOTO", &path)
                .env("LX_DATA", scratch.path().join("data"))
                .env("LX_LIBRARY_STORE", scratch.path().join("catalogue"))
                .env("LX_LIBRARY_STORE", scratch.path().join("catalogue"))
                .status()
                .unwrap();
            assert!(status.success(), "{phase}");
        }
        assert_eq!(lx_library::hash_file(&source).unwrap(), original);
        assert_eq!(lx_library::hash_file(&path).unwrap(), original);
        return;
    };
    let path = PathBuf::from(std::env::var_os("LX_SHARPEN_TEST_PHOTO").unwrap());
    let saved = path.with_extension("expected.json");
    if phase == "edit" {
        edit(&path, &saved);
    } else if phase == "reopen" {
        let expected =
            lx_semantic::SemanticState::decode_edit(&std::fs::read(saved).unwrap(), None).unwrap();
        let mut h = Headless::new().unwrap();
        h.load_and_wait(&path, WAIT).unwrap();
        assert_eq!(h.ctrl.state().sharpening(), expected.sharpening());
        assert_eq!(h.ctrl.history_len(), 6);
        assert_eq!(h.ctrl.state().sharpening_preview(), None);
        assert!(!h.ui.get_sharpening_preview_visible());
        h.ctrl.undo();
        assert_eq!(h.ctrl.state().sharpening().masking, 55.0);
        h.ctrl.redo();
        assert_eq!(h.ctrl.state().sharpening(), expected.sharpening());
        // Owner decision, 2026-12-21 (P6-16).
        h.ui.invoke_sharpening_reset(Control::Amount as i32);
        assert_eq!(h.ctrl.state().sharpening().amount, 40.0);
        h.ctrl.flush_history().unwrap();
    } else {
        let state =
            lx_semantic::SemanticState::decode_edit(&std::fs::read(saved).unwrap(), None).unwrap();
        let worker = Worker::spawn_offscreen(lx_app::default_paths());
        let settings = Settings {
            profile: OutputProfile::Rec2020,
            size: Size::LongEdge(1200),
            ..Settings::default()
        };
        let render = |state| {
            let (reply, receive) = std::sync::mpsc::channel();
            worker
                .tx
                .send(Req::ExportFrame {
                    path: path.clone(),
                    state: Some(Box::new(state)),
                    settings: Box::new(settings.clone()),
                    reply,
                })
                .unwrap();
            receive.recv_timeout(WAIT).unwrap().unwrap().0
        };
        let image = render(state.clone());
        let with_alt = render(
            state
                .clone()
                .with_sharpening_preview(Some(Control::Masking)),
        );
        let mut neutral = state;
        neutral.set_sharpening(Control::Amount, 0.0);
        let unsharpened = render(neutral);
        assert_eq!((image.w, image.h), (unsharpened.w, unsharpened.h));
        assert_eq!(image.w.max(image.h), 1200);
        assert_ne!(image.data, unsharpened.data);
        assert_eq!(image.data, with_alt.data, "Alt never changes export");
    }
}

fn edit(path: &Path, saved: &Path) {
    let h = GpuHeadless::new().unwrap();
    let ui = &h.ui;
    ui.set_reduce_motion(true);
    h.load_and_wait(path, WAIT).unwrap();
    // Owner decision, 2026-12-21 (P6-16).
    assert_eq!(h.ctrl.state().sharpening().amount, 40.0);
    assert_eq!(h.ctrl.state().sharpening(), Values::default());
    ui.set_profile_open(false);
    ui.set_light_open(false);
    ui.set_colour_open(false);
    ui.set_rendering_open(false);
    h.repaint().unwrap();
    // The card starts below the window; bring it into view as a user would.
    h.dispatch_input(WindowEvent::PointerScrolled {
        position: position(1820.0, 950.0),
        delta_x: 0.0,
        delta_y: -220.0,
    });
    h.repaint().unwrap();
    let x = ui.get_panel_handle_xs().row_data(4).unwrap() - 165.0;
    let y = ui.get_panel_handle_ys().row_data(4).unwrap();
    assert!(y < lx_app::headless::H as f32);
    movement(&h, x, y);
    pointer(&h, x, y, true);
    pointer(&h, x, y, false);
    h.repaint().unwrap();
    assert!(ui.get_detail_open());
    // Let the existing inspector scroll expose the entire expanded card.
    h.dispatch_input(WindowEvent::PointerScrolled {
        position: position(x, y),
        delta_x: 0.0,
        delta_y: -220.0,
    });
    h.repaint().unwrap();
    assert!(track(&h, 3).1 < lx_app::headless::H as f32 - 14.0);
    assert_eq!(h.ctrl.history_len(), 1);

    let (x, y, w) = track(&h, 0);
    let x = x + 12.0;
    movement(&h, x, y);
    pointer(&h, x, y, true);
    let warm = Instant::now();
    movement(&h, x + w * 0.35, y);
    settled(&h, false);
    eprintln!(
        "Sharpening cold Fit {:.2} ms",
        warm.elapsed().as_secs_f64() * 1000.0
    );
    let measurement = test_support::Measurement::begin("sharpening-fit");
    let mut times = Vec::new();
    for i in 0..20 {
        let start = Instant::now();
        movement(&h, x + w * (0.38 + i as f32 * 0.012), y);
        settled(&h, false);
        h.repaint().unwrap();
        let info = h.ctrl.last_frame_info();
        assert!(info.gpu);
        assert_eq!(info.readback_bytes, 0);
        assert_eq!(h.ctrl.history_len(), 1);
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    eprintln!(
        "Sharpening Fit input to completed offscreen frame min/p50/p95/max {:.2}/{:.2}/{:.2}/{:.2} ms (n=20)",
        times[0], times[9], times[18], times[19],
    );
    assert!(times[18] <= 150.0, "Fit p95 {:.2} ms exceeded 150 ms; verify CPU and GPU load before interpreting the timing", times[18]);
    drop(measurement);
    pointer(&h, x + w * (0.38 + 19.0 * 0.012), y, false);
    settled(&h, false);
    assert_eq!(h.ctrl.history_len(), 2);

    let scratch = tempfile::tempdir_in(lx_app::data_dir()).unwrap();
    let review = std::env::var_os("LX_SHARPEN_REVIEW")
        .map(PathBuf::from)
        .unwrap_or_else(|| scratch.path().to_owned());
    std::fs::create_dir_all(&review).unwrap();
    ui.set_loupe_size(320);
    let photo = (
        ui.get_photo_x(),
        ui.get_photo_y(),
        ui.get_photo_w(),
        ui.get_photo_h(),
    );
    movement(&h, photo.0 + photo.2 * 0.55, photo.1 + photo.3 * 0.46);
    ui.invoke_menu_loupe();
    settled(&h, false);
    assert!(ui.get_loupe_ready() && ui.get_detail_width() > ui.get_photo_width());
    let prior = h.ctrl.history_len();
    let mut fit_modes = HashSet::new();
    let mut loupe_modes = HashSet::new();
    for (i, id) in Control::ALL.into_iter().enumerate() {
        let (x, y, w) = track(&h, i);
        let x = x + w * 0.48;
        let dx = if i == 0 { -0.12 } else { 0.27 };
        movement(&h, x, y);
        if i % 2 == 0 {
            key(&h, Key::Alt.into(), true);
        }
        pointer(&h, x, y, true);
        if i % 2 == 1 {
            key(&h, Key::Alt.into(), true);
        }
        let end = x + w * dx;
        let started = Instant::now();
        movement(&h, end, y);
        settled(&h, true);
        assert_eq!(h.ctrl.history_len(), prior + i);
        assert!(ui.get_loupe_active() && ui.get_loupe_ready());
        let stem = id.label().to_ascii_lowercase();
        let capture = review.join(format!("{stem}-alt.png"));
        h.repaint().unwrap();
        eprintln!(
            "Sharpening {} Alt + Loupe to completed offscreen frame {:.2} ms",
            id.label(),
            started.elapsed().as_secs_f64() * 1000.0
        );
        capture::gpu_screenshot(&h, &capture).unwrap();
        let alt = image::open(&capture).unwrap().to_rgb8();
        let fit_at = (photo.0 + photo.2 * 0.14, photo.1 + photo.3 * 0.39);
        // Include window edges as well as the smooth glass inside the Loupe.
        let extent = ui.get_loupe_extent();
        let loupe_at = (
            ui.get_stage_left() + ui.get_loupe_x() + extent * 0.29,
            ui.get_stage_top() + ui.get_loupe_y() + extent * 0.29,
        );
        let fit = patch(&alt, fit_at.0, fit_at.1, 24);
        let loupe = patch(&alt, loupe_at.0, loupe_at.1, (extent * 0.42) as u32);
        assert!(neutral(&fit), "{id:?} Fit is grayscale");
        assert!(neutral(&loupe), "{id:?} Loupe is grayscale");
        fit_modes.insert(fit.clone());
        loupe_modes.insert(loupe.clone());

        key(&h, Key::Alt.into(), false);
        settled(&h, false);
        h.repaint().unwrap();
        assert_eq!(
            ui.global::<MenuState>().get_open_index(),
            -1,
            "{id:?} Alt drag"
        );
        let capture = review.join(format!("{stem}.png"));
        capture::gpu_screenshot(&h, &capture).unwrap();
        let normal = image::open(capture).unwrap().to_rgb8();
        assert_ne!(fit, patch(&normal, fit_at.0, fit_at.1, 24));
        assert_ne!(
            loupe,
            patch(&normal, loupe_at.0, loupe_at.1, (extent * 0.42) as u32)
        );
        pointer(&h, end, y, false);
        settled(&h, false);
        assert_eq!(h.ctrl.history_len(), prior + i + 1);
    }
    assert_eq!(fit_modes.len(), 4);
    assert_eq!(loupe_modes.len(), 4);
    let state = h.ctrl.state();
    assert_eq!(ui.get_sharpening_changed(), 4);
    h.ctrl.undo();
    settled(&h, false);
    assert_eq!(h.ctrl.state().sharpening().masking, 55.0);
    h.ctrl.redo();
    settled(&h, false);
    assert_eq!(h.ctrl.state(), state);
    h.ctrl.flush_history().unwrap();
    let encoded = state.encode_edit(None).unwrap();
    test_support::io_retry(|| std::fs::write(saved, &encoded)).unwrap();
}
