use lx_app::{
    ColorState, LibraryState,
    controller::{control_index, same_edit},
    headless::GpuHeadless,
};
use lx_semantic::ControlId;
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{PointerEventButton, WindowEvent},
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod common;
#[path = "common/library_fixture.rs"]
mod library_fixture;

const TIMEOUT: Duration = test_support::COMPLETION;

fn click(scene: &GpuHeadless, x: i32, y: i32) {
    let position = LogicalPosition::new(x as f32, y as f32);
    let button = PointerEventButton::Left;
    scene
        .ui
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    scene
        .ui
        .window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    scene
        .ui
        .window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn capture(scene: &GpuHeadless, dir: Option<&Path>, name: &str) {
    scene.repaint().unwrap();
    if let Some(dir) = dir {
        capture::gpu_screenshot(&scene, &dir.join(name)).unwrap();
    }
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;

#[test]
fn color_workspace_analysis_reference_and_shoot() {
    if test_support::run_isolated() {
        return;
    }
    let review = std::env::var_os("LX_COLOR_REVIEW").map(PathBuf::from);
    if let Some(dir) = &review {
        std::fs::create_dir_all(dir).unwrap();
    }
    let data = lx_app::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let scratch = tempfile::tempdir_in(data).unwrap();
    let catalogue = library_fixture::synthetic_catalogue(scratch.path());
    let originals: Vec<_> = std::fs::read_dir(scratch.path().join("photos"))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let hash = lx_library::hash_file(&path).unwrap();
            (path, hash)
        })
        .collect();
    let source = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let scene = GpuHeadless::new().unwrap();
    scene.ctrl.install_library(catalogue).unwrap();
    let color = scene.ui.global::<ColorState>();
    let library = scene.ui.global::<LibraryState>();

    scene.repaint().unwrap();
    click(
        &scene,
        scene.ui.get_color_tab_x() as i32,
        scene.ui.get_color_tab_y() as i32,
    );
    assert!(scene.ui.get_color_mode());
    assert!(!color.get_ready());
    let input = scratch.path().join("photos/Frame-00003.jpg");
    scene.load_and_wait(&input, TIMEOUT).unwrap();
    let fit = Instant::now();
    scene
        .wait(TIMEOUT, |_| {
            if color.get_ready() && color.get_wheel().size().width == 0 {
                scene.repaint().unwrap();
            }
            color.get_ready() && color.get_wheel().size().width > 0
        })
        .unwrap();
    assert_eq!(color.get_current().fits.row_count(), 6);
    assert!(color.get_current().palette.row_count() >= 2);
    assert_eq!(
        color
            .get_current()
            .fits
            .iter()
            .filter(|fit| fit.nearest)
            .count(),
        1
    );
    eprintln!("Color settled Fit to analysis {:?}", fit.elapsed());

    scene.ui.invoke_harmony_select(6);
    scene
        .wait(TIMEOUT, |_| {
            scene.ui.get_harmony_advice() != "Verifying advice…"
        })
        .unwrap();
    assert_eq!(scene.ui.get_harmony_selected(), 6);
    assert!(scene.ui.get_harmony_summary().starts_with("Square"));
    scene.ui.invoke_harmony_select(0);

    scene
        .ctrl
        .control_commit(control_index(ControlId::Shadows), 20.);
    scene
        .wait(TIMEOUT, |_| {
            scene.ctrl.settled() && color.get_versions().row_count() == 2
        })
        .unwrap();
    let edit = scene.ctrl.state();
    let history_len = scene.ctrl.history_len();

    color.set_page(1);
    color.invoke_file(
        scratch
            .path()
            .join("absent.jpg")
            .to_string_lossy()
            .as_ref()
            .into(),
    );
    assert!(!color.get_reference_ready());
    assert!(color.get_reference_message().contains("could not be found"));
    let reference = Instant::now();
    color.invoke_file(
        scratch
            .path()
            .join("photos/Frame-00012.jpg")
            .to_string_lossy()
            .as_ref()
            .into(),
    );
    scene
        .wait(TIMEOUT, |_| color.get_reference_ready())
        .unwrap();
    assert_eq!(color.get_reference().name, "Frame-00012.jpg");
    assert_eq!(color.get_reference().fits.row_count(), 6);
    assert_eq!(color.get_deltas().row_count(), 10);
    assert!(
        color
            .get_deltas()
            .iter()
            .any(|delta| delta.current != delta.reference)
    );
    eprintln!("Color file reference ready {:?}", reference.elapsed());
    capture(&scene, review.as_deref(), "02-reference.png");

    let earlier = Instant::now();
    color.invoke_version(0);
    scene
        .wait(TIMEOUT, |_| color.get_reference_ready())
        .unwrap();
    assert!(color.get_reference().name.starts_with("Earlier edit"));
    assert_eq!(scene.ctrl.history_len(), history_len);
    assert!(same_edit(&edit, &scene.ctrl.state()));
    eprintln!("Color earlier edit ready {:?}", earlier.elapsed());
    capture(&scene, review.as_deref(), "03-earlier-edit.png");

    // A cleared in-flight comparison must not replace a newer selection.
    color.invoke_file(input.to_string_lossy().as_ref().into());
    color.invoke_clear_reference();
    color.set_page(2);
    let series = Instant::now();
    scene
        .wait(TIMEOUT, |_| color.get_series().row_count() > 0)
        .unwrap();
    assert_eq!(color.get_series().row_count(), 12);
    assert!(!color.get_reference_ready());
    assert!(color.get_series_next());
    assert!(
        color
            .get_series()
            .iter()
            .any(|row| row.current && row.anchor && row.distance == "0.000")
    );

    color.invoke_anchor_series(0);
    assert!(color.get_series().row_data(0).unwrap().anchor);
    assert_eq!(color.get_series().row_data(0).unwrap().distance, "0.000");
    eprintln!("Color series and anchor {:?}", series.elapsed());
    capture(&scene, review.as_deref(), "04-series.png");
    color.invoke_page_series(1);
    assert_eq!(color.get_series().row_count(), 3);
    assert!(color.get_series_prev());
    color.invoke_reference_series(0);
    scene
        .wait(TIMEOUT, |_| color.get_reference_ready())
        .unwrap();
    assert_eq!(color.get_page(), 1);
    assert_eq!(color.get_reference().name, "Frame-00012.jpg");
    assert!(same_edit(&edit, &scene.ctrl.state()));

    color.invoke_constellation();
    assert!(scene.ui.get_library_mode());
    assert!(!scene.ui.get_color_mode());
    assert_eq!(library.get_view(), 1);
    color.invoke_open();
    assert!(scene.ui.get_color_mode());
    assert!(!scene.ui.get_library_mode());
    scene.wait(TIMEOUT, |_| color.get_ready()).unwrap();

    color.set_page(0);
    scene.load_and_wait(source.path(), TIMEOUT).unwrap();
    // The 2026-12-21 owner decision (P6-16) adds sharpening to new edits.
    // Use the stock D750 render for the calibrated Square advice below.
    scene.ui.invoke_sharpening_commit(lx_semantic::sharpening::Control::Amount as i32, 0.0);
    scene
        .wait(TIMEOUT, |scene| scene.ctrl.settled() && scene.ctrl.live_instruments_current())
        .unwrap();
    scene.ui.invoke_harmony_select(6);
    scene
        .wait(TIMEOUT, |_| {
            color.get_ready() && scene.ui.get_harmony_detail().contains("Reachable")
        })
        .unwrap();
    assert!(!color.get_reference_ready());
    assert!(scene.ui.get_harmony_can_apply());
    capture(&scene, review.as_deref(), "01-analysis.png");
    let len = scene.ctrl.history_len();
    scene.ui.invoke_harmony_apply();
    scene
        .wait(TIMEOUT, |_| {
            scene.ctrl.history_len() == len + 1 && color.get_ready()
        })
        .unwrap();

    // The shared GPU device checks validation, submission and presentation.
    scene.repaint().unwrap();
    for (path, hash) in originals {
        assert_eq!(
            lx_library::hash_file(&path).unwrap(),
            hash,
            "{}",
            path.display()
        );
    }
}
