use lx_app::{
    ExportState,
    controller::control_index,
    headless::{Headless, write_png},
    worker::RenderPath,
};
use lx_library::{Catalogue, hash_file};
use lx_semantic::{SemanticState, presence, spec};
use slint::{ComponentHandle, LogicalPosition, Model, platform::WindowEvent};
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn settle(ui: &mut Headless) {
    ui.wait(test_support::COMPLETION, |ui| {
        ui.ctrl.settled() || ui.ui.get_render_state() == "Error"
    })
    .unwrap();
    assert_ne!(ui.ui.get_render_state(), "Error", "{}", ui.ui.get_message());
}

fn gpu_forced_off() -> bool {
    std::env::var("LX_GPU").as_deref() == Ok("off")
}

fn native_engine() -> bool {
    matches!(
        std::env::var("LX_TEST_RENDER_ENGINE")
            .as_deref()
            .unwrap_or(lx_app::worker::Worker::DEFAULT_ENGINE),
        "native" | "native-vulkan"
    )
}

fn expected_gpu(masked: bool) -> bool {
    // Native Fit uses the GPU Presence path when the Vulkan document pipe is
    // active, otherwise the GPU capture-sharpening suffix. Drawn native masks
    // stay on the CPU compositor, and Bridge Presence uses the Native CPU
    // document path.
    !gpu_forced_off() && native_engine() && !masked
}

fn float_bits(h: &Headless) -> Vec<u32> {
    h.ctrl
        .last_float()
        .expect("Presence frame keeps a linear image")
        .data
        .iter()
        .map(|value| value.to_bits())
        .collect()
}

fn cpu_ref_dir() -> PathBuf {
    std::env::var_os("P709_PRESENCE_CPU_REF")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target"))
                .join("presence-cpu-ref")
        })
}

fn write_cpu_ref(dir: &Path, name: &str, bits: &[u32]) {
    std::fs::create_dir_all(dir).unwrap();
    let mut bytes = Vec::with_capacity(bits.len() * 4);
    for value in bits {
        bytes.extend(value.to_le_bytes());
    }
    std::fs::write(dir.join(format!("{name}.bits")), bytes).unwrap();
}

fn read_cpu_ref(dir: &Path, name: &str) -> Vec<u32> {
    std::fs::read(dir.join(format!("{name}.bits")))
        .unwrap()
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
        .collect()
}

fn ensure_cpu_reference() {
    if gpu_forced_off() || std::env::var_os("P709_PRESENCE_CPU_WRITE").is_some() {
        return;
    }
    let dir = cpu_ref_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let test = std::thread::current()
        .name()
        .expect("libtest supplies a test name")
        .to_string();
    let cpu_data = dir.join("data");
    std::fs::create_dir_all(&cpu_data).unwrap();
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", &test, "--include-ignored", "--nocapture"])
        .env("LX_ISOLATED_TEST_CASE", &test)
        .env("LX_GPU", "off")
        .env("P709_PRESENCE_CPU_WRITE", "1")
        .env("P709_PRESENCE_CPU_REF", &dir)
        .env("LX_DATA", &cpu_data)
        .env("LX_LIBRARY_STORE", cpu_data.join("library"))
        .output()
        .expect("start CPU Presence reference");
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success()
            && stdout
                .lines()
                .any(|line| line.starts_with("test result: ok. 1 passed;")),
        "CPU Presence reference failed\n{stdout}"
    );
}

fn assert_presence_frame(h: &Headless, name: &str, masked: bool, previous: Option<&[u32]>) {
    let info = h.ctrl.last_frame_info();
    assert_eq!(info.path, RenderPath::Native);
    assert_eq!(info.gpu, expected_gpu(masked), "{name} route");
    let bits = float_bits(h);
    if let Some(previous) = previous {
        assert_ne!(bits, previous, "{name} must change the Presence frame");
    }
    let dir = cpu_ref_dir();
    if std::env::var_os("P709_PRESENCE_CPU_WRITE").is_some() {
        write_cpu_ref(&dir, name, &bits);
    } else {
        assert_eq!(bits, read_cpu_ref(&dir, name), "{name} CPU reference");
    }
}

#[test]
fn presence_global_local_and_export() {
    if test_support::run_isolated() {
        return;
    }
    ensure_cpu_reference();
    let original = std::env::var_os("P534_REVIEW_RAW")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(lx_app::DEFAULT_RAW));
    let original_hash = hash_file(&original).unwrap();
    let root = lx_app::data_dir();
    std::fs::create_dir_all(&root).unwrap();
    let scratch = tempfile::tempdir_in(&root).unwrap();
    let photo = scratch
        .path()
        .join("Presence")
        .with_extension(original.extension().unwrap());
    std::fs::copy(&original, &photo).unwrap();
    let photo_hash = hash_file(&photo).unwrap();
    let review = std::env::var_os("P534_REVIEW").map(PathBuf::from);
    if let Some(review) = &review {
        std::fs::create_dir_all(review).unwrap();
    }

    let mut h = Headless::new().unwrap();
    h.ui.set_reduce_motion(true);
    h.load_and_wait(&photo, test_support::COMPLETION).unwrap();
    settle(&mut h);
    let neutral = h.ctrl.last_hash();
    if review.is_some() {
        h.repaint();
        h.scroll(1610.0, 699.0, -380.0);
        h.repaint();
    }
    for id in presence::IDS {
        let label = spec(id).label;
        let row = control_index(id);
        assert_eq!(h.ui.get_rows().row_data(row).unwrap().label.as_str(), label);
        let mut hashes = Vec::new();
        for (name, value) in [("minus100", -100.0), ("zero", 0.0), ("plus100", 100.0)] {
            h.ui.invoke_control_committed(row as i32, value as f32);
            settle(&mut h);
            hashes.push(h.ctrl.last_hash());
            if value == 0.0 {
                assert_eq!(h.ctrl.last_hash(), neutral);
            } else {
                assert_presence_frame(
                    &h,
                    &format!("global-{}-{name}", label.to_lowercase()),
                    false,
                    None,
                );
                assert_ne!(h.ctrl.last_hash(), neutral);
            }
            if let Some(review) = &review {
                let requested = std::env::var("P534_REVIEW_CONTROL").ok();
                if requested
                    .as_deref()
                    .is_none_or(|control| control.eq_ignore_ascii_case(label))
                {
                    let shot = format!("{}-{name}.png", label.to_lowercase());
                    write_png(&review.join(shot), &h.render()).unwrap();
                }
            }
        }
        assert_ne!(hashes[0], hashes[2]);
        assert_ne!(hashes[0], neutral);
        assert_ne!(hashes[2], neutral);
        h.ctrl.undo();
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), neutral);
        h.ctrl.redo();
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), hashes[2]);

        let mut timings = Vec::new();
        for value in [80.0, 60.0, 40.0, 20.0, -20.0] {
            let start = Instant::now();
            h.ui.invoke_control_live(row as i32, value);
            settle(&mut h);
            h.repaint();
            timings.push(start.elapsed().as_secs_f64() * 1e3);
        }
        eprintln!(
            "{label} Fit {:?} live change to paint in ms {timings:?}",
            h.ctrl.last_frame_px()
        );
        h.ui.invoke_control_reset(row as i32);
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), neutral);
    }

    h.ui.set_masks_open(true);
    h.ui.invoke_mask_action("new".into(), 0);
    h.ui.invoke_mask_action("add".into(), 4);
    h.ui.invoke_mask_pointer(0, 0.5, 0.5);
    h.ui.invoke_mask_pointer(2, 0.73, 0.6);
    h.ui.invoke_mask_action("overlay".into(), 0);
    h.ui.invoke_mask_action("adjustments".into(), 8);
    settle(&mut h);
    let mut last = h.ctrl.last_hash();
    for id in presence::IDS {
        let key = spec(id).key;
        assert!(
            h.ui.get_mask_adjustment_parameters()
                .iter()
                .any(|row| row.key == key)
        );
        h.ui.invoke_mask_value(key.into(), 60.0, true);
        settle(&mut h);
        assert_presence_frame(&h, &format!("local-{key}-60"), true, None);
        assert_ne!(h.ctrl.last_hash(), last, "{key}");
        last = h.ctrl.last_hash();
    }
    h.ctrl.control_commit(control_index(presence::IDS[0]), 35.0);
    settle(&mut h);
    assert_presence_frame(&h, "global-and-local", true, None);
    assert_ne!(h.ctrl.last_hash(), last);
    h.ctrl.flush_history().unwrap();
    let store = std::env::var_os("LX_LIBRARY_STORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| lx_app::default_paths().config.join("library"));
    let catalogue = Catalogue::open(&store).unwrap();
    let photo_id = catalogue
        .photo_id_at(&photo.canonicalize().unwrap())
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
    assert_eq!(restored.mask_layers, h.ctrl.state().mask_layers);
    assert_eq!(restored.get(presence::IDS[0]), 35.0);

    let destination = scratch.path().join("export");
    let view = h.ui.global::<ExportState>();
    view.invoke_open(0);
    view.set_destination(destination.to_string_lossy().as_ref().into());
    view.set_format(4);
    view.set_profile(3);
    view.set_size(1);
    view.set_size_value("320".into());
    view.invoke_enqueue(false);
    h.wait(test_support::COMPLETION, |h| {
        h.ui.global::<ExportState>()
            .get_rows()
            .row_data(0)
            .is_some_and(|row| !row.active)
    })
    .unwrap();
    let row = h.ui.global::<ExportState>().get_rows().row_data(0).unwrap();
    assert!(row.status.starts_with("Saved "), "{}", row.status);
    assert!(destination.join("Presence.png").is_file());
    assert_eq!(hash_file(&photo).unwrap(), photo_hash);
    assert_eq!(hash_file(&original).unwrap(), original_hash);
}

#[test]
fn presence_on_native_raster() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native");
    }) {
        return;
    }
    let scratch = test_support::scratch("presence-raster-");
    let photo = scratch.path().join("Presence.png");
    image::RgbImage::from_fn(240, 160, |x, y| {
        let detail = ((x / 4 + y / 4) % 2 * 18) as u8;
        image::Rgb([
            95 + (x / 3) as u8 + detail,
            110 + (y / 3) as u8,
            142 + detail,
        ])
    })
    .save(&photo)
    .unwrap();
    let original = hash_file(&photo).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&photo, test_support::COMPLETION).unwrap();
    settle(&mut h);
    let neutral = h.ctrl.last_hash();
    for id in presence::IDS {
        let row = control_index(id) as i32;
        h.ui.invoke_control_committed(row, 70.0);
        settle(&mut h);
        assert_eq!(h.ctrl.last_frame_info().path, RenderPath::Native);
        assert_ne!(h.ctrl.last_hash(), neutral, "{}", spec(id).label);
        h.ui.invoke_control_reset(row);
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), neutral);
    }

    h.ui.set_masks_open(true);
    h.ui.invoke_mask_action("new".into(), 0);
    h.ui.invoke_mask_action("add".into(), 4);
    h.ui.invoke_mask_pointer(0, 0.5, 0.5);
    h.ui.invoke_mask_pointer(2, 0.73, 0.6);
    h.ui.invoke_mask_action("overlay".into(), 0);
    h.ui.invoke_mask_action("adjustments".into(), 8);
    h.ui.invoke_mask_value(spec(presence::IDS[2]).key.into(), 70.0, true);
    settle(&mut h);
    assert_eq!(h.ctrl.last_frame_info().path, RenderPath::Native);
    assert_ne!(h.ctrl.last_hash(), neutral);
    assert_eq!(hash_file(&photo).unwrap(), original);
}

#[test]
fn presence_gpu_fit_and_loupe() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE",
            std::env::var("P534_GPU_ENGINE").as_deref().unwrap_or("native-vulkan"));
        command.env_remove("LX_GPU");
    }) {
        return;
    }
    let scratch = test_support::scratch("presence-gpu-");
    let raw = std::env::var_os("P534_DRAG_RAW").map(PathBuf::from);
    let photo = raw.clone().unwrap_or_else(|| scratch.path().join("Presence GPU.png"));
    if raw.is_none() {
        image::RgbImage::from_fn(640, 448, |x, y| {
            let detail = ((x / 4 + y / 4) % 2 * 18) as u8;
            image::Rgb([95 + (x / 5) as u8 + detail, 70 + (y / 3) as u8, 142 + detail])
        }).save(&photo).unwrap();
    }
    let original = hash_file(&photo).unwrap();
    let h = lx_app::headless::GpuHeadless::new().unwrap();
    let timeout = test_support::COMPLETION;
    let loaded = h.load_and_wait(&photo, timeout);
    assert_eq!(hash_file(&photo).unwrap(), original);
    loaded.unwrap();
    h.ui.set_reduce_motion(true);
    h.repaint().unwrap();
    // Finish the baseline Loupe prefetch before measuring Fit changes.
    h.wait(timeout, |h| h.ui.get_detail_width() > 0).unwrap();
    let neutral = h.ctrl.last_hash();
    for id in presence::IDS {
        let row = control_index(id) as i32;
        h.ui.invoke_control_committed(row, 100.0);
        h.wait(timeout, |h| h.ctrl.settled()).unwrap();
        assert_ne!(h.ctrl.last_hash(), neutral, "{}", spec(id).label);
        assert!(h.ctrl.last_frame_info().gpu, "{:?}", h.ctrl.last_frame_info());
        let mut times = Vec::new();
        for strength in [80.0, 60.0, 40.0, 20.0, -20.0] {
            let started = Instant::now();
            h.ui.invoke_control_live(row, strength);
            h.wait(timeout, |h| h.ctrl.settled()).unwrap();
            assert!(h.ctrl.last_frame_info().gpu, "{:?}", h.ctrl.last_frame_info());
            h.repaint().unwrap();
            times.push(started.elapsed().as_secs_f64() * 1e3);
        }
        eprintln!("{} GPU Fit {:?} callback to paint ms {times:?}", spec(id).label, h.ctrl.last_frame_px());
        h.ui.invoke_control_reset(row);
        h.wait(timeout, |h| h.ctrl.settled()).unwrap();
        assert_eq!(h.ctrl.last_hash(), neutral);
    }
    // Use the small fixture for the Loupe regression. The optional RAW run
    // measures Fit independently from full-resolution presentation.
    if raw.is_none() {
        h.ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(
                h.ui.get_photo_x() + h.ui.get_photo_w() * 0.45,
                h.ui.get_photo_y() + h.ui.get_photo_h() * 0.45,
            ),
        });
        h.ui.invoke_menu_loupe();
        assert!(h.ui.get_loupe_active());
        h.wait(timeout, |h| h.ui.get_loupe_ready()).unwrap();
        let before = h.ui.get_loupe_image();
        let row = control_index(presence::IDS[2]) as i32;
        h.ui.invoke_control_committed(row, 65.0);
        h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_loupe_ready()).unwrap();
        h.repaint().unwrap();
        assert_ne!(h.ui.get_loupe_image(), before);
    }
    assert_eq!(hash_file(&photo).unwrap(), original);
}
