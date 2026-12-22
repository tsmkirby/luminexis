use lx_app::headless::Headless;
use lx_library::hash_file;
use lx_semantic::masks::{AiKind, Source};
use std::{fs, path::PathBuf, process::Command, time::Duration};

#[test]
fn subject_mask_uses_an_installed_model_at_full_resolution() {
    let Some(input) = std::env::var_os("LX_MASK_AI_TEST_INPUT") else {
        let root = std::env::var_os("LX_TEST_ARTIFACTS")
            .map_or_else(lx_app::data_dir, PathBuf::from)
            .join("p615-ai-test");
        fs::create_dir_all(&root).unwrap();
        let scratch = tempfile::tempdir_in(root).unwrap();
        let photo = scratch.path().join("subject.png");
        image::RgbImage::from_fn(384, 256, |x, y| {
            let inside = (x as i32 - 190).pow(2) + (y as i32 - 137).pow(2) < 78 * 78;
            image::Rgb(if inside {
                [205, 118, 52]
            } else {
                [35, 77, 118]
            })
        })
        .save(&photo)
        .unwrap();
        let hash = hash_file(&photo).unwrap();
        // Both children reopen the same photo. Isolate their catalogues even
        // when the parent suite supplies an explicit library store.
        let consent = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "subject_mask_uses_an_installed_model_at_full_resolution",
                "--nocapture",
            ])
            .env("LX_MASK_AI_TEST_INPUT", &photo)
            .env("LX_MASK_AI_TEST_CONSENT", "1")
            .env("LX_DATA", scratch.path().join("consent-app"))
            .env("LX_LIBRARY_STORE", scratch.path().join("consent-catalogue"))
            .env("XDG_CACHE_HOME", scratch.path().join("empty-cache"))
            .env_remove("LX_MASK_MODELS")
            .status()
            .unwrap();
        assert!(consent.success());
        let mut inference = Command::new(std::env::current_exe().unwrap());
        inference
            .args(["--exact", "subject_mask_uses_an_installed_model_at_full_resolution", "--nocapture"])
            .env("LX_MASK_AI_TEST_INPUT", &photo)
            .env("LX_DATA", scratch.path().join("app"))
            .env("LX_LIBRARY_STORE", scratch.path().join("inference-catalogue"));
        #[cfg(windows)]
        inference
            .env("LX_MASK_MODELS", std::env::var_os("LX_MASK_MODELS").unwrap_or_else(|| "C:/Dev/LUMINEXIS_data/models".into()))
            .env("LUMINEXIS_ORT_DYLIB", std::env::var_os("LUMINEXIS_ORT_DYLIB").unwrap_or_else(|| {
                "C:/Dev/LUMINEXIS_data/runtime/onnxruntime-1.28.0-cpu-windows-x64/onnxruntime.dll".into()
            }));
        #[cfg(not(windows))]
        std::env::var_os("LX_MASK_MODELS").expect("LX_MASK_MODELS must point to the installed test model store");
        let status = inference.status().unwrap();
        assert_eq!(hash_file(&photo).unwrap(), hash);
        assert!(status.success());
        return;
    };
    let mut app = Headless::new().unwrap();
    app.load_and_wait(&PathBuf::from(input), Duration::from_secs(60))
        .unwrap();
    app.ui.set_masks_open(true);
    app.ui.invoke_mask_action("new".into(), 0);
    if std::env::var_os("LX_MASK_AI_TEST_CONSENT").is_some() {
        for (tool, expected) in [
            (10, "ImageNet"),
            (11, "MIT"),
            (13, "SAM License"),
            (15, "Apache-2.0"),
        ] {
            app.ui.invoke_mask_action("add".into(), tool);
            assert!(
                app.ui.get_mask_license().contains(expected),
                "{}",
                app.ui.get_mask_license()
            );
            app.ui.invoke_mask_action("license".into(), 0);
            assert!(app.ui.get_mask_license().is_empty());
            assert!(app.ctrl.state().mask_layers[0].components.is_empty());
        }
        app.ui.invoke_mask_action("add".into(), 14);
        app.ui.invoke_mask_pointer(0, 0.4, 0.5);
        app.ui.invoke_mask_pointer(2, 0.4, 0.5);
        assert!(app.ui.get_mask_license().contains("SA-1B"));
        app.ui.invoke_mask_action("license".into(), 0);
        assert!(app.ctrl.state().mask_layers[0].components.is_empty());
        return;
    }
    app.ui.invoke_mask_action("add".into(), 10);
    assert!(
        app.ui.get_mask_license().is_empty(),
        "offline model store never offers a download"
    );
    app.wait(Duration::from_secs(180), |app| {
        !app.ctrl.state().mask_layers[0].components.is_empty()
            || app.ui.get_mask_message() != "Creating AI mask…"
    })
    .unwrap();
    let state = app.ctrl.state();
    let Some(Source::Ai {
        kind: AiKind::Subject,
        map,
        ..
    }) = state.mask_layers[0]
        .components
        .first()
        .map(|component| &component.source)
    else {
        panic!("Subject inference failed: {}", app.ui.get_mask_message());
    };
    assert_eq!(
        (map.width, map.height, map.values.len()),
        (384, 256, 384 * 256)
    );
}
