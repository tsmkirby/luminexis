use lx_app::{headless::GpuHeadless, worker::RenderPath};
use lx_library::hash_file;
use std::{
    path::Path,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(60);

#[test]
fn fit_drag_keeps_mask_and_unchanged_exposure_resident() {
    let review = std::env::var_os("LX_TEST_ARTIFACTS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/masks-panel-review"),
        |root| std::path::PathBuf::from(root).join("masks-panel-review"),
    );
    std::fs::create_dir_all(&review).unwrap();
    let inputs = tempfile::tempdir_in(&review).unwrap();
    let photo = inputs.path().join("GPU mask fixture.png");
    image::RgbImage::from_fn(1280, 800, |x, y| {
        image::Rgb([
            (25 + x / 12) as u8,
            (35 + y / 8) as u8,
            (45 + (x + y) / 20) as u8,
        ])
    })
    .save(&photo)
    .unwrap();
    let original = hash_file(&photo).unwrap();
    let h = GpuHeadless::new().unwrap();
    h.ui.set_reduce_motion(true);
    h.load_and_wait(&photo, WAIT).unwrap();
    h.ui.set_masks_open(true);
    let action = |name: &str, value| h.ui.invoke_mask_action(name.into(), value);
    let point = |phase, x, y| h.ui.invoke_mask_pointer(phase, x, y);
    let exposure = |value, commit| h.ui.invoke_mask_value("exposure".into(), value, commit);
    let settle = || {
        h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
        h.repaint().unwrap();
    };

    action("new", 0);
    action("add", 4);
    point(0, 0.2, 0.2);
    point(2, 0.65, 0.6);
    h.ui.invoke_mask_value("refine".into(), 0.2, true);
    exposure(0.4, true);
    settle();
    action("duplicate", 0);
    exposure(0.7, true);
    settle();
    assert_eq!(h.ctrl.state().mask_layers.len(), 2);
    assert_eq!(h.ctrl.last_frame_info().path, RenderPath::Gpu);
    assert_eq!(h.ctrl.last_frame_info().mask_layers_rendered, 1);

    let mut sliders = Vec::new();
    for n in 0..20 {
        let start = Instant::now();
        exposure(0.3 + 0.03 * n as f32, false);
        settle();
        sliders.push(start.elapsed());
        let frame = h.ctrl.last_frame_info();
        assert_eq!(frame.path, RenderPath::Gpu);
        assert_eq!(frame.readback_bytes, 0);
        assert_eq!(frame.mask_upload_bytes, 0);
        assert_eq!(frame.mask_layers_rendered, 1);
    }
    exposure(0.87, true);
    action("add", 0);
    point(0, 0.1, 0.8);
    settle();
    let mut brushes = Vec::new();
    for n in 1..=20 {
        let start = Instant::now();
        point(1, 0.1 + 0.025 * n as f32, 0.8);
        settle();
        brushes.push(start.elapsed());
        let frame = h.ctrl.last_frame_info();
        assert_eq!(frame.path, RenderPath::Gpu);
        assert_eq!(frame.readback_bytes, 0);
        assert_eq!(frame.mask_upload_bytes, 0);
        assert_eq!(frame.mask_layers_rendered, 1);
        assert!((1..20_000).contains(&frame.mask_dirty_pixels));
        assert!(h.ui.get_mask_overlay_visible());
    }
    point(2, 0.60, 0.8);
    settle();
    let report = |label, mut samples: Vec<Duration>| {
        samples.sort_unstable();
        eprintln!(
            "{label} {} samples, median {:?}, p95 {:?}, max {:?}",
            samples.len(),
            samples[samples.len() / 2],
            samples[(95 * samples.len()).div_ceil(100) - 1],
            samples.last().unwrap()
        );
    };
    eprintln!("GPU Fit {:?}", h.ctrl.last_frame_px());
    report("Exposure", sliders);
    report("Brush", brushes);
    h.ctrl.flush_history().unwrap();
    assert_eq!(hash_file(&photo).unwrap(), original);
}
