//! Exercises the real worker dispatch with the bridge forbidden in the process.
use super::*;
use crate::export::{Settings, Size};
use std::path::Path;
use std::time::Duration;

#[path = "../../../../test-support/mod.rs"]
mod test_support;

const WAIT: Duration = test_support::COMPLETION;

#[test]
fn native_routes_never_call_bridge() {
    let _quiet = crate::heavy_test();
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_FORBID_DTBRIDGE", "1")
            .env("LX_TEST_RENDER_ENGINE", "native")
            .env("LX_GPU", "off")
            .env("LX_FIT_PX", "256");
    }) {
        return;
    }
    let scratch = test_support::scratch("native-routes-");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    let mut sources = Vec::new();
    if std::env::var_os("LX_NATIVE_ROUTE_MANIFEST_ONLY").is_none() {
        sources.extend([
            (root.join("corpus/d750.nef"), None),
            (root.join("fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF"), None),
        ]);
        let patch = image::RgbImage::from_fn(104, 80, |x, y| {
            image::Rgb([(x * 2) as u8, (y * 3) as u8, (x + y) as u8])
        });
        for extension in ["jpg", "tiff", "png", "webp"] {
            let path = scratch.path().join("raster").with_extension(extension);
            patch.save(&path).unwrap();
            sources.push((path, None));
        }
    }
    if let Some(manifest) = std::env::var_os("LX_NATIVE_ROUTE_MANIFEST") {
        let manifest = std::fs::read_to_string(manifest).unwrap();
        sources.extend(manifest.lines().map(|line| {
            let (path, rejection) = line.split_once('\t')
                .map_or((line, None), |(path, error)| {
                    assert!(!error.is_empty(), "expected rejection reason for {path}");
                    (path, Some(error.to_owned()))
                });
            (PathBuf::from(path), rejection)
        }));
    }
    assert!(!sources.is_empty(), "Native route gate needs at least one source");
    let phase = std::env::var("LX_NATIVE_ROUTE_PHASE").ok();
    assert!(
        matches!(phase.as_deref(), None | Some("fit" | "loupe" | "export")),
        "unknown Native route phase {phase:?}"
    );
    let (_instance, _core) = crate::library_viewport::offscreen_core().unwrap();
    let worker = Worker::spawn_offscreen(crate::default_paths());
    let mut failed = Vec::new();
    for (source, rejection) in sources {
        let mut sidecar = source.as_os_str().to_owned();
        sidecar.push(".xmp");
        let sidecar = PathBuf::from(sidecar);
        let hashes = || {
            let original = lx_library::hash_file(&source).unwrap();
            let sidecar = sidecar.is_file().then(|| lx_library::hash_file(&sidecar).unwrap());
            (original, sidecar)
        };
        let before = hashes();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(reason) = rejection {
                check_rejected_routes(&worker, &source, &reason);
            } else {
                check_routes(&worker, &source, phase.as_deref());
            }
        }));
        assert_eq!(before, hashes(), "source or sidecar changed at {}", source.display());
        if result.is_err() {
            failed.push(source);
        } else {
            println!("Native worker routes passed for {}", source.display());
        }
    }
    assert!(failed.is_empty(), "Native worker route failures: {failed:?}");
}

fn check_rejected_routes(worker: &Worker, source: &Path, reason: &str) {
    let send = |request| worker.tx.send(request).unwrap();
    let check = |route: &str, error: &str| {
        assert!(error.contains(reason), "{route} {}: {error}", source.display());
    };
    let (saved, saved_history) = channel();
    saved.send(Default::default()).unwrap();
    send(Req::Load {
        raw: source.to_owned(), initial_harmony: None, saved_history, requested: Instant::now(),
    });
    match worker.rx.recv_timeout(WAIT).unwrap() {
        Msg::LoadFailed(error) => check("load", &error),
        _ => panic!("expected load rejection for {}", source.display()),
    }
    let (reply, result) = channel();
    send(Req::LibraryThumbnail { path: source.to_owned(), edge: 256, reply });
    check("thumbnail", &result.recv_timeout(WAIT).unwrap().unwrap_err().to_string());
    let (reply, result) = channel();
    send(Req::EditedThumbnail {
        path: source.to_owned(), edge: 256, state: Box::default(), reply,
    });
    check("edited thumbnail", &result.recv_timeout(WAIT).unwrap().unwrap_err().to_string());
    let (reply, result) = channel();
    send(Req::ExportFrame {
        path: source.to_owned(), state: None, settings: Box::default(), reply,
    });
    check("export", &result.recv_timeout(WAIT).unwrap().unwrap_err().to_string());
}

fn check_routes(worker: &Worker, source: &Path, phase: Option<&str>) {
    let started = Instant::now();
    let (sender, saved_history) = channel();
    sender.send(Default::default()).unwrap();
    let send = |request| worker.tx.send(request).unwrap();
    send(Req::Load {
        raw: source.to_owned(), initial_harmony: None, saved_history, requested: Instant::now(),
    });
    let (baseline, stock) = match worker.rx.recv_timeout(WAIT).unwrap() {
        Msg::Loaded { state, frame, .. } => {
            assert_eq!(frame.info.path, RenderPath::Native);
            assert!(frame.px.0 > 0 && frame.px.1 > 0);
            (state, frame.hash)
        }
        Msg::LoadFailed(error) => panic!("load {}: {error}", source.display()),
        _ => panic!("missing load reply"),
    };

    if matches!(phase, None | Some("fit")) {
        let (reply, result) = channel();
        send(Req::LibraryThumbnail { path: source.to_owned(), edge: 256, reply });
        assert!(result.recv_timeout(WAIT).unwrap().unwrap().width() > 0);
    }

    let edited = Box::new(super::pipeline_probe::loupe_probe_state(&baseline));
    send(Req::Render(RenderReq { rev: 1, full: true }, edited.clone()));
    match worker.rx.recv_timeout(WAIT).unwrap() {
        Msg::Frame(frame) => {
            assert_eq!(frame.info.path, RenderPath::Native);
            assert_ne!(frame.hash, stock);
        }
        Msg::RenderFailed { error, .. } => panic!("edited Fit: {error}"),
        _ => panic!("missing edited Fit reply"),
    }
    if matches!(phase, None | Some("fit")) {
        let (reply, result) = channel();
        send(Req::EditedThumbnail { path: source.to_owned(), edge: 256, state: edited.clone(), reply });
        assert!(result.recv_timeout(WAIT).unwrap().unwrap().width() > 0);

        send(Req::Before);
        match worker.rx.recv_timeout(WAIT).unwrap() {
            Msg::Before { frame, .. } => assert_eq!(frame.hash, stock),
            Msg::Failed(error) => panic!("before Fit: {error}"),
            _ => panic!("missing before Fit reply"),
        }

        let rev = 2;
        worker.strip_rev.store(rev, Ordering::Relaxed);
        let states = RenderingCharacter::ALL.into_iter().map(|character| {
            let mut state = (*edited).clone();
            state.set_character(character);
            state
        }).collect();
        send(Req::Variants { rev, states });
        for expected in 0..RenderingCharacter::ALL.len() {
            match worker.rx.recv_timeout(WAIT).unwrap() {
                Msg::Variant { rev: actual, tile, result } => {
                    assert_eq!((actual, tile), (rev, expected));
                    assert!(result.unwrap().pixels.width() > 0);
                }
                _ => panic!("missing renderer comparison tile"),
            }
        }
    }

    if matches!(phase, None | Some("loupe")) {
        let setup = started.elapsed();
        let requested = Instant::now();
        send(Req::Loupe { token: 1, state: edited.clone(), view: None });
        match worker.rx.recv_timeout(WAIT).unwrap() {
            Msg::Loupe { result, .. } => assert!(result.unwrap().1.w > 0),
            _ => panic!("missing Loupe reply"),
        }
        println!(
            "Native Loupe {} setup {:?}, request {:?}",
            source.display(), setup, requested.elapsed(),
        );
    }

    if matches!(phase, None | Some("export")) {
        let (reply, result) = channel();
        send(Req::ExportFrame {
            path: source.to_owned(), state: Some(edited),
            settings: Box::new(Settings { size: Size::Fit(320, 320), ..Settings::default() }), reply,
        });
        let (export, icc) = result.recv_timeout(WAIT).unwrap().unwrap();
        assert!(export.w.max(export.h) <= 320 && !icc.is_empty());
    }
}
