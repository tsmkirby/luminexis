//! Focused robustness checks: crash reports, catalogue backup, GPU fallback, readable errors.

use lx_app::controller::CmdOutcome;
use lx_app::headless::Headless;
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn scratch() -> tempfile::TempDir {
    test_support::scratch("p802-")
}

#[test]
fn panic_writes_a_local_crash_report() {
    if std::env::var("LX_P802_PANIC").as_deref() == Ok("1") {
        lx_app::crash::install();
        lx_app::crash::log("p802 panic fixture");
        panic!("p802 deliberate panic");
    }
    let temp = scratch();
    let crashes = temp.path().join("crashes");
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "panic_writes_a_local_crash_report", "--nocapture"])
        .env("LX_P802_PANIC", "1")
        .env("LX_CRASH_DIR", &crashes)
        .env("LX_DATA", temp.path())
        .status()
        .unwrap();
    assert!(!status.success(), "the child panic must fail the process");
    let reports: Vec<_> = std::fs::read_dir(&crashes)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt"))
        .collect();
    assert_eq!(reports.len(), 1, "one crash report");
    let text = std::fs::read_to_string(&reports[0]).unwrap();
    assert!(text.contains("p802 deliberate panic"), "{text}");
    assert!(text.contains("version:"), "{text}");
    assert!(text.contains("os:"), "{text}");
    assert!(text.contains("gpu:"), "{text}");
    assert!(text.contains("backtrace:"), "{text}");
    assert!(text.contains("p802 panic fixture"), "{text}");
    assert!(!text.to_ascii_lowercase().contains("upload"), "{text}");
}

#[test]
fn next_start_offers_the_crash_folder() {
    if test_support::run_isolated() {
        return;
    }
    let crashes = lx_app::crash::crashes_dir();
    std::fs::create_dir_all(&crashes).unwrap();
    std::fs::write(crashes.join("crash-1-panic.txt"), "fixture").unwrap();
    let mut app = Headless::new().unwrap();
    app.ctrl.show_startup_notices();
    app.repaint();
    let notice = app.ui.get_notice();
    assert!(
        notice.contains("crash report"),
        "startup notice missing: {notice}"
    );
    assert!(app.ui.get_notice_open_folder());
}

#[test]
fn backup_catalogue_menu_command_writes_a_copy() {
    if test_support::run_isolated() {
        return;
    }
    let app = Headless::new().unwrap();
    assert!(matches!(
        app.ctrl.run_command("Back up catalogue now"),
        CmdOutcome::Applied(_)
    ));
    let store = PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
    let backups: Vec<_> = std::fs::read_dir(&store)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("catalogue-backup-") && name.ends_with(".sqlite3"))
        .collect();
    assert_eq!(backups.len(), 1, "{backups:?}");
}

#[test]
fn gpu_fallback_follows_the_env_switches() {
    if let Ok(case) = std::env::var("LX_P802_GPU") {
        lx_app::crash::install();
        let backend = lx_app::library_viewport::probe_render_backend();
        println!("BACKEND={}", backend.name);
        println!("MESSAGE={}", backend.message);
        match case.as_str() {
            "vulkan-off" => assert_ne!(backend.name, "Vulkan", "{}", backend.message),
            "dx12-off" => assert_ne!(backend.name, "DX12", "{}", backend.message),
            "both-off" => {
                assert_eq!(backend.name, "CPU", "{}", backend.message);
                assert!(backend.message.contains("CPU rendering"), "{}", backend.message);
            }
            other => panic!("unknown GPU case {other}"),
        }
        return;
    }

    let run = |case: &str, extra: &[(&str, &str)]| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "gpu_fallback_follows_the_env_switches", "--nocapture"])
            .env("LX_P802_GPU", case)
            .env_remove("WGPU_BACKEND")
            .env_remove("LX_GPU");
        for (key, value) in extra {
            command.env(key, value);
        }
        let output = command.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "{case} failed\n{stdout}\n{stderr}"
        );
        stdout.into_owned()
    };

    let vulkan_off = run("vulkan-off", &[("WGPU_BACKEND", "dx12")]);
    assert!(
        vulkan_off.contains("BACKEND=DX12") || vulkan_off.contains("BACKEND=CPU"),
        "{vulkan_off}"
    );
    let dx12_off = run("dx12-off", &[("WGPU_BACKEND", "vulkan")]);
    assert!(
        dx12_off.contains("BACKEND=Vulkan") || dx12_off.contains("BACKEND=CPU"),
        "{dx12_off}"
    );
    let both_off = run("both-off", &[("WGPU_BACKEND", "gl")]);
    assert!(both_off.contains("BACKEND=CPU"), "{both_off}");
    assert!(both_off.contains("CPU rendering"), "{both_off}");
}

#[test]
fn corrupt_file_error_names_the_file() {
    if test_support::run_isolated() {
        return;
    }
    let temp = scratch();
    let bad = temp.path().join("broken-holiday.NEF");
    std::fs::write(&bad, b"this is not a raw file").unwrap();
    let mut app = Headless::new().unwrap();
    let error = app
        .load_and_wait(&bad, Duration::from_secs(30))
        .expect_err("corrupt file must fail");
    assert!(error.contains("broken-holiday.NEF"), "{error}");
    assert!(
        error.to_ascii_lowercase().contains("unsupported")
            || error.to_ascii_lowercase().contains("corrupt")
            || error.contains("Cannot open"),
        "{error}"
    );
}

#[test]
fn disk_full_and_missing_gpu_feature_messages_are_readable() {
    let export = lx_app::errors::export_io(
        std::io::Error::from_raw_os_error(112),
        Path::new("export-out.jpg"),
    );
    assert!(export.contains("disk is full"), "{export}");
    assert!(export.contains("export-out.jpg"), "{export}");
    let import = lx_app::errors::import_io(
        std::io::Error::from_raw_os_error(112),
        Path::new("card-image.NEF"),
    );
    assert!(import.contains("disk is full"), "{import}");
    assert!(import.contains("card-image.NEF"), "{import}");
    let gpu = lx_app::errors::readable_gpu("rawprepare: unsupported on this adapter (SHADER_F64)");
    assert!(gpu.contains("SHADER_F64"), "{gpu}");
    assert!(gpu.contains("CPU"), "{gpu}");
}
