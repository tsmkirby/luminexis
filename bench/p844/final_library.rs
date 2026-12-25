use lx_app::{ExportState, ImportState, headless::Headless};
use lx_library::*;
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::Path,
    sync::{Arc, atomic::{AtomicBool, Ordering}},
    thread,
    time::{Duration, Instant},
};

type Check<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct PreviewOnly;
impl ThumbnailRenderer for PreviewOnly {
    fn render(&self, _: &Path, _: u32) -> lx_library::Result<image::DynamicImage> {
        Err("no embedded preview".into())
    }
}

fn digest(cat: &Catalogue) -> Check<String> {
    let mut sum = blake3::Hasher::new();
    for id in cat.query(&Filter::default())? {
        let mut record = cat.photo(id)?.ok_or("record disappeared")?;
        record.colour = None;
        sum.update(format!("{record:?}").as_bytes());
    }
    Ok(sum.finalize().to_hex().to_string())
}

#[cfg(windows)]
fn lock_photo(path: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new().read(true).share_mode(0).open(path)
}

#[cfg(not(windows))]
fn lock_photo(_: &Path) -> std::io::Result<fs::File> {
    Err(std::io::Error::other("file-sharing fixture requires Windows"))
}

fn catalogue(root: &Path, scratch: &Path, workers: usize, faults: bool) -> Check<()> {
    let exiv = Exiv2::new(r"C:\msys64\ucrt64\bin\exiv2.exe");
    let mut cat = Catalogue::open(&scratch.join("scan"))?;
    let t = Instant::now();
    let report = cat.scan(root, &exiv, |_, _| true)?;
    println!("LIB_TIME scan {:.3} {report:?}", t.elapsed().as_secs_f64() * 1000.);
    println!("LIB_HASH scan {}", digest(&cat)?);
    let cache = ThumbnailCache::new(&cat, exiv.clone(), Arc::new(PreviewOnly));
    let requests: Vec<_> = cat.query(&Filter::default())?.into_iter().take(56)
        .map(|id| cat.photo(id).map(|row| ThumbnailRequest {
            file: row.unwrap().file, size: ThumbnailSize::Grid,
        })).collect::<lx_library::Result<_>>()?;
    let t = Instant::now();
    let mut thumbnails = Vec::new();
    let mut bad = 0;
    cache.visible_first(requests, [], workers, workers * 2, |output| match output {
        Ok(thumbnail) => {
            cat.save_signature(&thumbnail).unwrap();
            thumbnails.push((thumbnail.path, format!("{:?}", thumbnail.colour)));
        }
        Err(_) => bad += 1,
    });
    println!("LIB_TIME thumbnails {:.3} {} success {bad} missing", t.elapsed().as_secs_f64()*1000., thumbnails.len());
    let mut h = blake3::Hasher::new();
    thumbnails.sort();
    for (path, colour) in thumbnails { h.update(&fs::read(path)?); h.update(colour.as_bytes()); }
    println!("LIB_HASH thumbnails {}", h.finalize().to_hex());

    let mut imported = Catalogue::open(&scratch.join("import"))?;
    let cancel = AtomicBool::default();
    let preview = imported.preview_import(&[ImportSource { path: root.into(), card: false }],
                                          true, &exiv, &cancel, |_| ())?;
    let t = Instant::now();
    let result = imported.commit_import(&preview.items, &ImportMode::InPlace, &exiv, &cancel, |_, _| ())?;
    println!("LIB_TIME import {:.3} {result:?}", t.elapsed().as_secs_f64()*1000.);
    println!("LIB_HASH import {}", digest(&imported)?);
    if !faults { return Ok(()); }

    let mut stop_scan = Catalogue::open(&scratch.join("cancel-scan"))?;
    let scan = stop_scan.scan(root, &exiv, |i, _| i < 8)?;
    let remaining = stop_scan.query(&Filter::default())?.len();
    println!("LIB_CANCEL scan {scan:?} records={remaining}");
    assert!(scan.cancelled && remaining == 0);
    let mut stop_import = Catalogue::open(&scratch.join("cancel-import"))?;
    let result = stop_import.commit_import(&preview.items, &ImportMode::InPlace, &exiv, &cancel, |i, _| {
        if i >= 8 { cancel.store(true, Ordering::Release); }
    })?;
    println!("LIB_CANCEL import {result:?} records={}", stop_import.query(&Filter::default())?.len());
    assert!(result.cancelled);

    let broken = scratch.join("broken-source");
    fs::create_dir(&broken)?;
    let something = fs::read_dir(root)?.filter_map(|e| e.ok()).find(|e| e.path().is_file()).ok_or("empty source")?;
    let locked = broken.join(something.file_name());
    fs::copy(something.path(), &locked)?;
    #[cfg(windows)]
    {
        let mut permissions = fs::metadata(&locked)?.permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&locked, permissions)?;
    }
    let hold = lock_photo(&locked)?;
    let mut test = Catalogue::open(&scratch.join("broken-store"))?;
    let failed = test.scan(&broken, &exiv, |_, _| true);
    println!("LIB_UNREADABLE {failed:?} records={}", test.query(&Filter::default())?.len());
    drop(hold);
    let changed = test.scan(&broken, &exiv, |_, path| {
        // Only a task-local fault fixture changes, before its content read.
        let mut data = fs::read(path).unwrap();
        data.push(0);
        fs::write(path, data).unwrap();
        true
    });
    println!("LIB_CHANGED_DURING {changed:?} records={}", test.query(&Filter::default())?.len());
    assert!(changed.is_err_and(|error| error.to_string() == "File changed during scan"));
    assert!(test.query(&Filter::default())?.is_empty());
    test.scan(&broken, &exiv, |_, _| true)?;
    let id = test.query(&Filter::default())?.pop().ok_or("changed photo missing")?;
    let record = test.photo(id)?.ok_or("changed record missing")?;
    let actual = hash_file(&locked)?;
    println!("LIB_CHANGED hash_match={} record_size={} bytes={}", record.file.hash == actual, record.file.size, fs::metadata(&locked)?.len());
    assert_eq!(record.file.hash, actual);
    Ok(())
}

fn progress(mode: &str, source: &Path, scratch: &Path, publication: Option<&Path>) -> Check<()> {
    let default_path = scratch.join("published");
    let publication = publication.unwrap_or(&default_path);
    let mut app = Headless::new()?;
    #[cfg(feature = "final")]
    let mut pace = lx_app::pace::Pace::new(Instant::now() - Duration::from_secs(3));
    let import = mode == "import-progress";
    let cancel = mode == "cancel-tiff";
    if import {
        app.ctrl.install_library(Catalogue::open(&scratch.join("progress-catalogue"))?)?;
        app.ui.global::<ImportState>().invoke_drop_path(source.to_string_lossy().as_ref().into());
        let ready = |app: &Headless| {
            let view = app.ui.global::<ImportState>();
            !view.get_scanning() && view.get_ready()
        };
        app.wait(Duration::from_secs(60), ready)?;
        {
            let view = app.ui.global::<ImportState>();
            view.set_copy_mode(false);
            view.invoke_options_changed();
        }
        app.wait(Duration::from_secs(60), ready)?;
        let view = app.ui.global::<ImportState>();
        view.invoke_start();
        assert!(view.get_working());
    } else {
        app.load_and_wait(source, Duration::from_secs(120))?;
        let view = app.ui.global::<ExportState>();
        view.invoke_open(0);
        view.set_destination(publication.to_string_lossy().as_ref().into());
        view.set_format(2);
        view.set_compression(1);
        view.set_size(0);
        view.invoke_enqueue(false);
        assert_eq!(view.get_rows().row_count(), 1, "{}", view.get_message());
    }
    let start = Instant::now();
    let (mut paints, mut changes, mut sent_cancel) = (0, 0, false);
    let mut last = String::new();
    loop {
        let answered = app.ctrl.pump();
        let (active,status) = if import {
            let view = app.ui.global::<ImportState>();
            (view.get_working(), format!("{} {}", view.get_status(), view.get_last_result()))
        } else {
            let view = app.ui.global::<ExportState>();
            let row = view.get_rows().row_data(0).ok_or("export row missing")?;
            if cancel && !sent_cancel && row.status == "Encoding" {
                view.invoke_cancel(0);
                sent_cancel = true;
            }
            (row.active, format!("{} {:.3}", row.status, row.progress))
        };
        if status != last { changes += 1; println!("PROGRESS {status}"); last = status; }
        app.repaint();
        paints += 1;
        if !active { break; }
        if start.elapsed() > Duration::from_secs(120) { return Err("progress wait exceeded two minutes".into()); }
        #[cfg(feature = "final")]
        {
            let now = Instant::now();
            if answered || app.ctrl.working() { pace.touch(now); }
            thread::sleep(pace.interval(now));
        }
        #[cfg(not(feature = "final"))]
        {
            let _ = answered;
            thread::sleep(Duration::from_millis(4));
        }
    }
    let files = fs::read_dir(publication).map(|rows| rows.count()).unwrap_or(0);
    println!("PROGRESS_END repaints={paints} transitions={changes} sent_cancel={sent_cancel} files={files}");
    if cancel { assert!(sent_cancel && files == 0 && last.contains("Cancelled")); }
    if mode == "export-progress" { assert!(files == 1 && last.contains("Saved")); }
    Ok(())
}

fn main() -> Check<()> {
    let args: Vec<_> = std::env::args().collect();
    let source = Path::new(&args[2]);
    let scratch = Path::new(&args[3]);
    if matches!(args[1].as_str(), "library" | "library-speed") {
        catalogue(source, scratch, args[4].parse()?, args[1] == "library")
    } else {
        progress(&args[1], source, scratch, args.get(4).map(Path::new))
    }
}
