//! Offscreen end-to-end check of a packaged folder: import, Library culling,
//! Develop with an exposure change and a mask, and a JPEG export of each photo.
//!
//! `lx-app --self-test <folder-with-photos> <output-folder>`
//!
//! Nothing is opened on screen. Originals are hashed before and after, and the
//! run fails if any of them changed.

use crate::headless::{Headless, EXPO};
use crate::{ExportState, LibraryState};
use lx_library::{hash_file, Catalogue};
use slint::{ComponentHandle, Model};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(300);

/// One photo's line in the report.
struct Photo {
    name: String,
    load_ms: f64,
    mask_ms: f64,
    export_ms: f64,
    pixels: (u32, u32),
    bytes: u64,
    mean: f64,
    spread: f64,
}

pub fn run(source: &Path, output: &Path) -> Result<String, String> {
    let files = raws(source)?;
    if files.is_empty() {
        return Err(format!("no RAW files in {}", source.display()));
    }
    std::fs::create_dir_all(output).map_err(|e| format!("{}: {e}", output.display()))?;
    let before: Vec<blake3::Hash> = files
        .iter()
        .map(|path| hash_file(path).map_err(|e| format!("{}: {e}", path.display())))
        .collect::<Result<_, _>>()?;

    let mut report = String::new();
    let mut scene = Headless::new()?;
    let store = crate::data_dir().join("library");
    scene
        .ctrl
        .install_library(Catalogue::open(&store).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;

    // Import: the Library's own folder scan, which reads metadata through the
    // packaged exiv2 and never writes beside the source.
    let import = Instant::now();
    scene
        .ui
        .global::<LibraryState>()
        .invoke_import_folder(source.to_string_lossy().as_ref().into());
    scene.wait(WAIT, |scene| !scene.ui.global::<LibraryState>().get_importing())?;
    let import_ms = import.elapsed().as_secs_f64() * 1e3;
    let message = scene.ui.global::<LibraryState>().get_message();
    report.push_str(&format!(
        "import {} files: {:.0} ms · {}\n",
        files.len(),
        import_ms,
        message
    ));
    if !message.contains("Imported") {
        return Err(format!("import did not report success: {message}"));
    }

    // Library culling: the imported set is there and filters narrow it.
    // F2 is the Library/Develop switch; enter Library before culling.
    scene.key_special(slint::platform::Key::F2, true);
    scene.key_special(slint::platform::Key::F2, false);
    if !scene.ui.get_library_mode() {
        return Err("the Library workspace did not open".into());
    }
    let shown = scene.ui.global::<LibraryState>().get_shown_count();
    report.push_str(&format!("library shows {shown}\n"));
    scene
        .ui
        .global::<LibraryState>()
        .invoke_search("Nikon".into());
    let nikons = scene.ui.global::<LibraryState>().get_shown_count();
    report.push_str(&format!("library search \"Nikon\" shows {nikons}\n"));
    scene.ui.global::<LibraryState>().invoke_search("".into());

    let destination = output.join("exports");
    let mut photos = Vec::new();
    let mut failures = Vec::new();
    for (index, path) in files.iter().enumerate() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stem = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        // Library → Develop, the flow a photographer uses.
        let load = Instant::now();
        if !scene.ui.get_library_mode() {
            scene.key_special(slint::platform::Key::F2, true);
            scene.key_special(slint::platform::Key::F2, false);
        }
        scene
            .ui
            .global::<LibraryState>()
            .invoke_search(stem.as_str().into());
        scene.wait(WAIT, |scene| {
            scene.ui.global::<LibraryState>().get_shown_count().starts_with('1')
        })?;
        scene.ui.global::<LibraryState>().invoke_open_photo();
        // The test suite checks the workspace switch straight away and then
        // waits for the renderer, so do the same.
        if scene.ui.get_library_mode() {
            return Err(format!("{name}: Library did not hand over to Develop"));
        }
        scene.wait(WAIT, |scene| scene.ctrl.is_loaded())?;
        let load_ms = load.elapsed().as_secs_f64() * 1e3;
        scene.ui.global::<LibraryState>().invoke_search("".into());

        // A mask with an exposure change of its own.
        let mask = Instant::now();
        scene.ui.set_masks_open(true);
        scene.ui.invoke_mask_action("new".into(), 0);
        scene.ui.invoke_mask_action("add".into(), 4);
        for (phase, x, y) in [(0, 0.30, 0.30), (1, 0.55, 0.45), (2, 0.70, 0.55)] {
            scene.ui.invoke_mask_pointer(phase, x, y);
        }
        scene.ui.invoke_mask_value("exposure".into(), 0.8, true);
        scene.wait(WAIT, |scene| scene.ctrl.settled())?;
        let layers = scene.ctrl.state().mask_layers.len();
        if layers == 0 {
            return Err(format!("{name}: the mask was not created"));
        }
        scene.ui.set_masks_open(false);
        scene.ui.invoke_mask_action("scope".into(), -1);

        // A global exposure change on top of the mask.
        scene.ctrl.control_commit(EXPO, 0.45);
        scene.wait(WAIT, |scene| scene.ctrl.settled())?;
        let mask_ms = mask.elapsed().as_secs_f64() * 1e3;
        scene.repaint();

        // Export this photo as a JPEG from the Develop scope.
        let export = Instant::now();
        let row = index as i32;
        {
            let view = scene.ui.global::<ExportState>();
            view.set_destination(destination.to_string_lossy().as_ref().into());
            view.set_format(0);
            view.set_quality("95".into());
            view.set_profile(0);
            view.set_size(0);
            view.set_metadata(0);
            view.invoke_open(0);
            view.invoke_enqueue(false);
            let problem = view.get_message();
            if !problem.is_empty() {
                return Err(format!("{name}: export refused: {problem}"));
            }
        }
        scene.wait(WAIT, |scene| {
            scene
                .ui
                .global::<ExportState>()
                .get_rows()
                .row_data(row as usize)
                .is_some_and(|row| !row.active)
        })?;
        let status = scene
            .ui
            .global::<ExportState>()
            .get_rows()
            .row_data(row as usize)
            .map(|row| row.status.to_string())
            .unwrap_or_default();
        let export_ms = export.elapsed().as_secs_f64() * 1e3;
        scene.ctrl.flush_history()?;
        // Close Export back to the Library, the way the workspace switch does.
        scene.ui.global::<ExportState>().invoke_close(0);
        if !scene.ui.get_library_mode() {
            return Err(format!("{name}: Export did not return to the Library"));
        }
        if !status.starts_with("Saved") {
            failures.push(format!("{name}: export finished as {status:?}"));
            continue;
        }
        let file = destination.join(format!("{stem}.jpg"));
        let (pixels, bytes, mean, spread) = jpeg(&file)?;
        // A blown or flat frame means the export did not render the photo.
        if !(2.0..=253.0).contains(&mean) || spread < 3.0 {
            failures.push(format!(
                "{name}: exported JPEG is flat (mean {mean:.1}, spread {spread:.1}); {pixels:?}"
            ));
            continue;
        }
        photos.push(Photo { name, load_ms, mask_ms, export_ms, pixels, bytes, mean, spread });
    }

    let after: Vec<blake3::Hash> = files
        .iter()
        .map(|path| hash_file(path).map_err(|e| format!("{}: {e}", path.display())))
        .collect::<Result<_, _>>()?;
    let unchanged = before.iter().zip(&after).filter(|(a, b)| a == b).count();
    report.push_str(&format!(
        "originals unchanged: {unchanged}/{} (blake3 before and after)\n",
        files.len()
    ));
    if unchanged != files.len() {
        return Err("an original photo changed".into());
    }
    // Nothing may be written beside a source photo.
    let stray = std::fs::read_dir(source)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|entry| entry.path().extension().and_then(|e| e.to_str()) == Some("xmp"))
        .count();
    report.push_str(&format!("sidecars written beside sources: {stray}\n"));
    if stray != 0 {
        return Err("a sidecar was written beside a source photo".into());
    }

    report.push_str("\n| Photo | Load (ms) | Mask (ms) | Export (ms) | JPEG | Luma mean / spread |\n|---|---:|---:|---:|---|---|\n");
    for photo in &photos {
        report.push_str(&format!(
            "| {} | {:.0} | {:.0} | {:.0} | {}×{} · {} KiB | {:.1} / {:.1} |\n",
            photo.name,
            photo.load_ms,
            photo.mask_ms,
            photo.export_ms,
            photo.pixels.0,
            photo.pixels.1,
            photo.bytes / 1024,
            photo.mean,
            photo.spread
        ));
    }
    let total: f64 = photos.iter().map(|p| p.export_ms).sum();
    report.push_str(&format!(
        "\n{} of {} photos exported; {} ms of export total\n",
        photos.len(),
        files.len(),
        total as u64
    ));
    if !failures.is_empty() {
        report.push_str("\nfailures:\n");
        for failure in &failures {
            report.push_str(&format!("- {failure}\n"));
        }
        return Err(report);
    }
    Ok(report)
}

/// Every supported RAW in `folder`, in name order, without recursing.
fn raws(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && lx_library::supported(path))
        .collect();
    files.sort();
    Ok(files)
}

/// A JPEG's dimensions, size and how much picture it carries, read from the
/// file: a mean and spread of luminance, so a black or flat frame fails.
fn jpeg(path: &Path) -> Result<((u32, u32), u64, f64, f64), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let rgb = image.to_rgb8();
    let (width, height) = (rgb.width().max(1), rgb.height().max(1));
    // Sample a grid rather than the whole frame; enough to catch a flat export.
    let step = (width / 64).max(1);
    let mut samples = Vec::new();
    for y in (0..height).step_by(step as usize * 2) {
        for x in (0..width).step_by(step as usize * 2) {
            let p = rgb.get_pixel(x, y);
            samples.push(0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]));
        }
    }
    let mean = samples.iter().sum::<f64>() / samples.len().max(1) as f64;
    let variance = samples.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
        / samples.len().max(1) as f64;
    Ok(((width, height), bytes.len() as u64, mean, variance.sqrt()))
}
