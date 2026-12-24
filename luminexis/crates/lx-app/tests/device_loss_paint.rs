use slint::wgpu_30::wgpu;
use slint::{ComponentHandle, Model};
use lx_app::headless::{EXPO, GpuHeadless};
use lx_app::ExportState;
use lx_library::Catalogue;
use lx_semantic::{ControlId, SemanticState};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn paint_through_loss_and_subsequent_edits() {
    if test_support::run_isolated() { return; }
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION).unwrap();
    h.ui.set_reduce_motion(true);
    h.repaint().unwrap();
    // Keep the card busy: the device-lost callback then arrives late, and the
    // loss must still be seen before the next paint.
    let busy = h.core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("busy"),
        size: 256 << 20,
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = h.core.device.create_command_encoder(&Default::default());
    for _ in 0..200 { encoder.clear_buffer(&busy, 0, None); }
    h.core.queue.submit([encoder.finish()]);
    h.core.device.destroy();
    assert!(lx_app::software_present::lost(), "loss seen before the next paint");
    // GpuHeadless::wait intentionally rejects a failed device. Pump the
    // controller and keep painting here, including before CPU replay lands.
    let mut previous = h.ctrl.last_hash();
    for committed in [false, true] {
        if committed {
            h.ctrl.control_commit(EXPO, -1.0);
        } else {
            h.ctrl.control_live(EXPO, 1.0);
        }
        let start = Instant::now();
        loop {
            h.ctrl.pump();
            h.repaint().unwrap();
            if h.ctrl.settled() && !h.ctrl.last_frame_info().gpu && h.ctrl.last_hash() != previous {
                break;
            }
            assert!(start.elapsed() < test_support::COMPLETION, "{}", h.ctrl.settle_debug());
            std::thread::sleep(Duration::from_millis(5));
        }
        previous = h.ctrl.last_hash();
        let rgb = h.capture_rgb().unwrap();
        assert!(rgb.windows(2).any(|pair| pair[0] != pair[1]));
    }
}

/// Moments of a FemtoVG draw at which the shared device is destroyed.
const DRAW_LOSS_MOMENTS: &[&str] = &[
    "setup",
    "before",
    "after",
    "thread-0",
    "thread-1",
    "thread-2",
    "thread-5",
];

#[test]
fn paint_when_device_lost_inside_draw() {
    if let Ok(moment) = std::env::var("LX_P840_DRAW_LOSS") {
        run_draw_loss_moment(&moment);
        return;
    }
    if test_support::run_isolated() {
        return;
    }
    // Each moment needs a fresh process: Slint's platform and the shared
    // device are process-wide, and a lost device cannot be reopened.
    let test = "paint_when_device_lost_inside_draw";
    for moment in DRAW_LOSS_MOMENTS {
        let temp = test_support::scratch("draw-loss-");
        let mut command = Command::new(std::env::current_exe().expect("test executable"));
        command
            .args(["--exact", test, "--include-ignored", "--nocapture"])
            .env("LX_ISOLATED_TEST_CASE", test)
            .env("LX_P840_DRAW_LOSS", moment)
            .env("LX_DATA", temp.path())
            .env("LX_LIBRARY_STORE", temp.path().join("library"));
        let output = command.output().expect("start draw-loss moment");
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success()
            || !stdout
                .lines()
                .any(|line| line.starts_with("test result: ok. 1 passed;"))
        {
            panic!(
                "{test} moment {moment} in {} exited {}\n{stdout}",
                temp.keep().display(),
                output.status
            );
        }
        print!("{stdout}");
    }
}

fn run_draw_loss_moment(moment: &str) {
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION).unwrap();
    h.ui.set_reduce_motion(true);
    // Keep an uncommitted edit live so a mid-draw loss cannot discard it.
    h.ctrl.control_live(EXPO, 0.75);
    let device = (*h.core.device).clone();
    match moment {
        "setup" | "before" | "after" => {
            let destroy_at = moment.to_owned();
            let device = device.clone();
            h.ui.window()
                .set_rendering_notifier(move |state, _| {
                    let hit = match destroy_at.as_str() {
                        "setup" => matches!(state, slint::RenderingState::RenderingSetup),
                        "before" => matches!(state, slint::RenderingState::BeforeRendering),
                        "after" => matches!(state, slint::RenderingState::AfterRendering),
                        _ => false,
                    };
                    if hit {
                        device.destroy();
                    }
                })
                .unwrap();
        }
        delay if delay.starts_with("thread-") => {
            let millis: u64 = delay["thread-".len()..].parse().unwrap();
            let device = device.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(millis));
                device.destroy();
            });
        }
        other => panic!("unknown draw-loss moment {other}"),
    }
    // First GPU paint uploads glyphs that are not yet in the atlas. A loss
    // here currently panics in FemtoVG; the window must stay alive.
    let _ = h.repaint();
    assert!(
        lx_app::software_present::lost(),
        "loss during {moment} must be visible before the next paint"
    );
    h.repaint().unwrap();
    let rgb = h.capture_rgb().unwrap();
    assert!(rgb.windows(2).any(|pair| pair[0] != pair[1]));
    assert!((h.ctrl.value(ControlId::Exposure) - 0.75).abs() < 1e-9);

    let previous = h.ctrl.last_hash();
    h.ctrl.control_commit(EXPO, -1.0);
    let start = Instant::now();
    loop {
        h.ctrl.pump();
        h.repaint().unwrap();
        if h.ctrl.settled() && !h.ctrl.last_frame_info().gpu && h.ctrl.last_hash() != previous {
            break;
        }
        assert!(
            start.elapsed() < test_support::COMPLETION,
            "{}",
            h.ctrl.settle_debug()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let rgb = h.capture_rgb().unwrap();
    assert!(rgb.windows(2).any(|pair| pair[0] != pair[1]));
    assert!((h.ctrl.value(ControlId::Exposure) + 1.0).abs() < 1e-9);
    h.ctrl.flush_history().unwrap();
    let store = std::env::var_os("LX_LIBRARY_STORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| lx_app::default_paths().config.join("library"));
    let catalogue = Catalogue::open(&store).unwrap();
    let photo_id = catalogue
        .photo_id_at(&raw.path().canonicalize().unwrap())
        .unwrap()
        .unwrap();
    let saved = catalogue
        .load_edit_history(photo_id, SemanticState::decode_edit)
        .unwrap();
    let restored = &saved
        .steps
        .iter()
        .find(|step| step.id == saved.cursor)
        .unwrap()
        .state;
    assert!((restored.get(ControlId::Exposure) + 1.0).abs() < 1e-9);
}

const TEXTURE: usize = 10;
const JOB_LOSS_CASES: &[&str] = &["zoom", "mask", "texture", "export"];

#[test]
fn worker_survives_loss_during_gpu_jobs() {
    if let Ok(case) = std::env::var("LX_P840_JOB_LOSS") {
        run_job_loss_case(&case);
        return;
    }
    if test_support::run_isolated() {
        return;
    }
    let test = "worker_survives_loss_during_gpu_jobs";
    for case in JOB_LOSS_CASES {
        let temp = test_support::scratch("job-loss-");
        let mut command = Command::new(std::env::current_exe().expect("test executable"));
        command
            .args(["--exact", test, "--include-ignored", "--nocapture"])
            .env("LX_ISOLATED_TEST_CASE", test)
            .env("LX_P840_JOB_LOSS", case)
            .env("LX_DATA", temp.path())
            .env("LX_LIBRARY_STORE", temp.path().join("library"));
        let output = command.output().expect("start job-loss case");
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success()
            || !stdout
                .lines()
                .any(|line| line.starts_with("test result: ok. 1 passed;"))
        {
            panic!(
                "{test} case {case} in {} exited {}\n{stdout}",
                temp.keep().display(),
                output.status
            );
        }
        print!("{stdout}");
    }
}

fn run_job_loss_case(case: &str) {
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION).unwrap();
    h.ui.set_reduce_motion(true);
    h.repaint().unwrap();
    let device = (*h.core.device).clone();
    match case {
        "zoom" => {
            h.ui.set_zoom_center_x(0.5);
            h.ui.set_zoom_center_y(0.5);
            h.ui.set_zoom_level(1.0);
            h.ui.invoke_zoom_update();
            destroy_soon(device, 2);
            pump_until_lost(&h);
        }
        "mask" => {
            h.ui.set_masks_open(true);
            h.ui.invoke_mask_action("new".into(), 0);
            h.ui.invoke_mask_action("add".into(), 0);
            h.ui.invoke_mask_pointer(0, 0.25, 0.25);
            destroy_soon(device, 1);
            h.ui.invoke_mask_pointer(1, 0.55, 0.40);
            h.ui.invoke_mask_pointer(2, 0.40, 0.55);
            pump_until_lost(&h);
        }
        "texture" => {
            h.ctrl.control_live(TEXTURE, 40.0);
            destroy_soon(device, 2);
            pump_until_lost(&h);
        }
        "export" => {
            let destination = lx_app::data_dir().join("export-loss");
            fs::create_dir_all(&destination).unwrap();
            {
                let view = h.ui.global::<ExportState>();
                view.invoke_open(0);
                view.set_destination(destination.to_string_lossy().as_ref().into());
                view.set_format(4);
                view.set_profile(3);
                view.set_size(1);
                view.set_size_value("640".into());
                view.invoke_refresh();
                destroy_soon(device, 2);
                view.invoke_enqueue(false);
            }
            wait_export_after_loss(&h, &destination, raw.path());
        }
        other => panic!("unknown job-loss case {other}"),
    }
    assert!(
        lx_app::software_present::lost(),
        "loss during {case} must be visible before the next paint"
    );
    h.repaint().unwrap();
    let previous = h.ctrl.last_hash();
    h.ctrl.control_commit(EXPO, -1.0);
    let start = Instant::now();
    loop {
        h.ctrl.pump();
        h.repaint().unwrap();
        if h.ctrl.settled() && !h.ctrl.last_frame_info().gpu && h.ctrl.last_hash() != previous {
            break;
        }
        assert!(
            start.elapsed() < test_support::COMPLETION,
            "{}",
            h.ctrl.settle_debug()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let rgb = h.capture_rgb().unwrap();
    assert!(rgb.windows(2).any(|pair| pair[0] != pair[1]));
    assert!((h.ctrl.value(ControlId::Exposure) + 1.0).abs() < 1e-9);
    h.ctrl.flush_history().unwrap();
    let store = std::env::var_os("LX_LIBRARY_STORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| lx_app::default_paths().config.join("library"));
    let catalogue = Catalogue::open(&store).unwrap();
    let photo_id = catalogue
        .photo_id_at(&raw.path().canonicalize().unwrap())
        .unwrap()
        .unwrap();
    let saved = catalogue
        .load_edit_history(photo_id, SemanticState::decode_edit)
        .unwrap();
    let restored = &saved
        .steps
        .iter()
        .find(|step| step.id == saved.cursor)
        .unwrap()
        .state;
    assert!((restored.get(ControlId::Exposure) + 1.0).abs() < 1e-9);
}

fn destroy_soon(device: wgpu::Device, millis: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(millis));
        device.destroy();
    });
}

fn pump_until_lost(h: &GpuHeadless) {
    let start = Instant::now();
    while !lx_app::software_present::lost() {
        h.ctrl.pump();
        let _ = h.repaint();
        assert!(
            start.elapsed() < test_support::COMPLETION,
            "device loss was not observed ({})",
            h.ctrl.settle_debug()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_export_after_loss(h: &GpuHeadless, destination: &Path, raw: &Path) {
    let start = Instant::now();
    loop {
        h.ctrl.pump();
        let _ = h.repaint();
        let row = h.ui.global::<ExportState>().get_rows().row_data(0);
        if row.as_ref().is_some_and(|row| !row.active) {
            break;
        }
        assert!(
            start.elapsed() < test_support::COMPLETION,
            "export did not finish after device loss ({})",
            h.ctrl.settle_debug()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let row = h.ui.global::<ExportState>().get_rows().row_data(0).unwrap();
    let files: Vec<_> = fs::read_dir(destination)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("png"))
        .collect();
    let temps: Vec<_> = fs::read_dir(destination)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name.to_string_lossy().starts_with(".luminexis-export-"))
        .collect();
    assert!(temps.is_empty(), "partial export leftover {temps:?}");
    if row.status.starts_with("Saved ") {
        assert_eq!(files.len(), 1, "saved export {:?}", files);
        let pixels = png_bytes(&files[0]);
        assert!(pixels.windows(2).any(|pair| pair[0] != pair[1]));
        assert!(files[0].metadata().unwrap().len() > 64);
        let _ = raw;
    } else {
        assert!(
            files.is_empty(),
            "failed export left {:?} ({})",
            files,
            row.status
        );
        assert!(
            !row.status.is_empty(),
            "failed export must report a clear error"
        );
    }
}

fn png_bytes(path: &Path) -> Vec<u8> {
    let mut decoder = png::Decoder::new(fs::File::open(path).unwrap())
        .read_info()
        .unwrap();
    let mut pixels = vec![0; decoder.output_buffer_size()];
    decoder.next_frame(&mut pixels).unwrap();
    pixels
}
