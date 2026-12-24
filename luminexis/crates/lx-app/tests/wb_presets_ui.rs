//! The white-balance preset menu through the offscreen UI: darktable's camera presets are listed, selecting one
//! applies it, and the render matches a darktable-cli render of the same photo with those coefficients.
//!
//! One test fn per process: Slint's platform can be set once, and the corpus photos are hashed before and after.

use lx_app::headless::Headless;
use lx_semantic::WbPreset;
use sha2::{Digest, Sha256};
use slint::Model;
use std::path::{Path, PathBuf};
use std::time::Duration;

const T: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;
mod common;

fn sha(path: &Path) -> [u8; 32] {
    Sha256::digest(std::fs::read(path).unwrap()).into()
}

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
}

/// A corpus photo whose camera is listed in `wb_presets.json`.
struct Camera {
    name: &'static str,
    path: PathBuf,
    /// The data-file spelling of the preset to select.
    preset: &'static str,
}

fn cameras() -> Vec<Camera> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    vec![
        Camera {
            name: "Nikon D750",
            path: root.join("corpus/d750.nef"),
            preset: "Direct Sunlight",
        },
        Camera {
            name: "Canon EOS R6",
            path: root.join("corpus/canon.cr3"),
            preset: "Daylight",
        },
        Camera {
            name: "Sony ILCE-7RM3",
            path: root.join("fullcorpus/rawspeed/sony/Sony_-_ILCE-7RM3_-_12bit_12bit_uncompressed_(3_2).ARW"),
            preset: "Daylight",
        },
    ]
}

fn max_abs(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

/// Box-average a packed RGBA frame to `grid` x `grid`, so two renders on slightly different Fit grids can be
/// compared without measuring the resampler.
fn downsample(data: &[f32], w: u32, h: u32, grid: u32) -> Vec<f32> {
    let mut out = vec![0.0; (grid * grid * 4) as usize];
    let mut counts = vec![0.0f32; (grid * grid) as usize];
    for y in 0..h {
        let gy = (y as u64 * u64::from(grid) / u64::from(h)) as u32;
        for x in 0..w {
            let gx = (x as u64 * u64::from(grid) / u64::from(w)) as u32;
            let src = ((y * w + x) * 4) as usize;
            let dst = ((gy.min(grid - 1) * grid + gx.min(grid - 1)) * 4) as usize;
            for c in 0..3 {
                out[dst + c] += data[src + c];
            }
            counts[(dst / 4) as usize] += 1.0;
        }
    }
    for (pixel, count) in out.chunks_exact_mut(4).zip(&counts) {
        if *count > 0.0 {
            for value in &mut pixel[..3] {
                *value /= count;
            }
        }
        pixel[3] = 1.0;
    }
    out
}

fn max_code16(a: &[f32], b: &[f32]) -> i32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            let code = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as i32;
            (code(*x) - code(*y)).abs()
        })
        .max()
        .unwrap_or(0)
}

#[test]
fn daylight_preset_selects_and_matches_darktable_on_three_cameras() {
    let cli = std::env::var_os("DT_CLI").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin\darktable-cli.exe")
    });
    let oracle = cli.is_file().then_some(cli);
    let mut h = Headless::new().expect("headless");
    let mut report = String::new();
    for camera in cameras() {
        assert!(camera.path.is_file(), "missing corpus photo {}", camera.path.display());
        let before = sha(&camera.path);
        let raw = common::CopiedRaw::new(&camera.path);
        h.load_and_wait(raw.path(), T).unwrap_or_else(|error| panic!("{}: {error}", camera.name));
        h.render();
        let loaded_hash = h.ctrl.last_hash();

        // The menu is darktable's for this camera.
        let menu = h.ctrl.state().wb_menu.clone();
        assert_eq!(
            menu.choice(0).map(|choice| choice.preset.clone()),
            Some(WbPreset::AsShot),
            "{}",
            camera.name
        );
        assert!(
            matches!(menu.choice(1).map(|choice| &choice.preset), Some(WbPreset::CameraReference { .. })),
            "{}: no camera reference row",
            camera.name
        );
        let row = menu
            .choices()
            .iter()
            .position(|choice| match &choice.preset {
                WbPreset::Camera(wb) => wb.label.eq_ignore_ascii_case(camera.preset),
                _ => false,
            })
            .unwrap_or_else(|| panic!("{}: no {:?} row in the menu", camera.name, camera.preset));
        assert_eq!(h.ui.get_preset_labels().row_count() as usize, menu.len());
        assert_eq!(h.ui.get_preset_labels().row_data(row).unwrap().as_str(), camera.preset);

        // Selecting the row through the UI's callback path applies it.
        h.ctrl.preset_select(row);
        settle(&mut h);
        let selected = h.ctrl.state().wb_preset.clone();
        let WbPreset::Camera(wb) = &selected else {
            panic!("{}: selected {:?}, not a camera preset", camera.name, selected);
        };
        assert!(wb.label.eq_ignore_ascii_case(camera.preset), "{}: {:?}", camera.name, wb.label);
        assert_eq!(h.ui.get_preset_current(), row as i32);
        assert!(h.ui.get_preset_changed());
        assert_ne!(h.ctrl.last_hash(), loaded_hash, "{}: the preset changed nothing", camera.name);
        assert_eq!(h.ui.get_preset_text().as_str(), camera.preset);

        // The frame matches darktable's render of the same coefficients. darktable-cli's `--width/--height` is an
        // export box that floors the scale, so at the app's 1169x782 canvas it can land one row short and resample
        // the photo on a slightly different grid. Both frames are therefore reduced to the same coarse grid before
        // comparing. This grid uses displayed Oklab distance x100 with a strict 0.5 limit.
        let native = h.ctrl.last_float().expect("float frame");
        if let Some(cli) = &oracle {
            let (w, hh, data) = oracle_fit(cli, &camera.path, wb.gains, wb.position, (native.w, native.h));
            assert_eq!((native.w, native.h), (w, hh), "{}", camera.name);
            let grid = 64;
            let app = downsample(&native.data, native.w, native.h, grid);
            let oracle_grid = downsample(&data, w, hh, grid);
            let stats = lx_pipe::gpu::compare_linear(&app, &oracle_grid);
            stats.log(camera.name);
            let de = stats.de_max_x100;
            let codes = max_code16(&app, &oracle_grid);
            report.push_str(&format!(
                "{}: {} {}x{} vs darktable on a {grid}x{grid} grid: Oklab x100 max {de:.4}, p99.9 {:.4}, pixels >= 0.5 {}, max code16 {codes}\n",
                camera.name, camera.preset, native.w, native.h, stats.de_p999_x100, stats.de_ge_half
            ));
            assert!(de < 0.5, "{}: Oklab x100 {de} exceeds perceptual parity", camera.name);
        }

        // Undo returns the load exactly, and redo brings the preset back.
        let preset_hash = h.ctrl.last_hash();
        let entries = h.ctrl.history_len();
        h.ctrl.undo();
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), loaded_hash, "{}: undo is not the load", camera.name);
        assert_eq!(h.ctrl.state().wb_preset, WbPreset::AsShot);
        h.ctrl.redo();
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), preset_hash, "{}: redo lost the preset", camera.name);
        assert_eq!(h.ctrl.history_len(), entries, "{}: undo/redo changed the history length", camera.name);

        // The saved edit carries the preset, and Export renders through the same composed state.
        let saved = h.ctrl.state().encode_edit(None).expect("encode");
        let restored = lx_semantic::SemanticState::decode_edit(&saved, None).expect("decode");
        assert_eq!(restored.wb_preset, h.ctrl.state().wb_preset, "{}", camera.name);
        assert_eq!(restored.compose(), h.ctrl.state().compose(), "{}", camera.name);
        {
            let with_preset = export_with(&camera.path, &restored);
            let as_shot = export_with(&camera.path, &lx_semantic::SemanticState::default());
            let difference = max_abs(&with_preset.data, &as_shot.data);
            report.push_str(&format!(
                "{}: Export {}x{} with the preset differs from As Shot by max abs {difference:.6e}\n",
                camera.name, with_preset.w, with_preset.h
            ));
            assert!(difference > 1e-3, "{}: Export ignored the preset", camera.name);
        }

        // As Shot restores the load exactly.
        h.ctrl.preset_select(0);
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), loaded_hash, "{}: As Shot is not the load", camera.name);
        assert!(!h.ui.get_preset_changed());
        drop(raw);
        assert_eq!(sha(&camera.path), before, "{}: source RAW changed", camera.name);
    }
    eprintln!("WB PRESETS\n{report}");
}

/// Export the photo through the same composed state Export uses: the semantic writes applied to a history, then
/// `render_native_export` with a bounded size so the test does not hold a full-resolution float buffer.
fn export_with(path: &Path, state: &lx_semantic::SemanticState) -> lx_core::ImageF32 {
    let source = lx_pipe::raw_input::open(path, 1).expect("open");
    let mut history = source.history(Default::default()).expect("history");
    for write in state.compose() {
        history.set_param(write.module, write.field, write.value).unwrap();
    }
    for module in state.required_modules() {
        if history.set_enabled(module, true).is_err() {
            history.add_module(module).unwrap();
            history.set_enabled(module, true).unwrap();
        }
    }
    let mut settings = lx_app::export::Settings::default();
    settings.size = lx_app::export::Size::Fit(1200, 1200);
    let grade = lx_grade::GradeV1::default();
    lx_app::export::render_native_export(&source, &history, grade, &settings)
        .expect("native export")
        .0
}

/// darktable's Fit render of `raw` with `gains` at temperature combo `position`, sized to `target`.
///
/// darktable's `--width/--height` is an export box, and it floors the scale before applying it, so a box of the
/// target size can come back a row or a column short of the app's `Fit`. The box is nudged by one pixel until the
/// export lands on the target extent, which makes the two frames directly comparable.
fn oracle_fit(
    cli: &Path,
    raw: &Path,
    gains: [f64; 4],
    position: i32,
    target: (u32, u32),
) -> (u32, u32, Vec<f32>) {
    for (dw, dh) in [(0, 0), (1, 0), (0, 1), (1, 1), (2, 0), (0, 2)] {
        let box_size = (target.0 + dw, target.1 + dh);
        let (w, h, data) = oracle_export(cli, raw, gains, position, box_size);
        if (w, h) == target {
            return (w, h, data);
        }
    }
    panic!("darktable-cli cannot be made to export exactly {}x{}", target.0, target.1);
}

fn oracle_export(
    cli: &Path,
    raw: &Path,
    gains: [f64; 4],
    position: i32,
    (width, height): (u32, u32),
) -> (u32, u32, Vec<f32>) {
    use tiff::decoder::{Decoder, DecodingResult, Limits};
    let install = cli.parent().and_then(Path::parent).expect("darktable install tree");
    let scratch = test_support::scratch("p817-wb-ui");
    let job = scratch.path().join(format!("oracle-{width}x{height}"));
    std::fs::create_dir_all(&job).unwrap();
    let source = job.join(raw.file_name().unwrap());
    std::fs::copy(raw, &source).unwrap();
    let xmp = job.join("preset.xmp");
    std::fs::write(&xmp, temperature_xmp(gains, position)).unwrap();
    let out = job.join("out.tif");
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(runtime.join("bin")).chain(std::env::split_paths(&inherited)),
    )
    .unwrap();
    let output = std::process::Command::new(cli)
        .env("PATH", path)
        .arg(&source)
        .arg(&xmp)
        .arg(out.to_str().unwrap().replace('\\', "/"))
        .args(["--width", &width.to_string(), "--height", &height.to_string(), "--icc-type", "LIN_REC2020", "--icc-intent",
            "RELATIVE_COLORIMETRIC", "--hq", "false", "--apply-custom-presets", "false", "--core", "--datadir"])
        .arg(install.join("share/darktable"))
        .arg("--moduledir")
        .arg(install.join("lib/darktable"))
        .arg("--configdir")
        .arg(job.join("config"))
        .arg("--cachedir")
        .arg(job.join("cache"))
        .arg("--tmpdir")
        .arg(&job)
        .args(["--library", ":memory:", "--conf", "write_sidecar_files=never", "--conf",
            "plugins/imageio/format/tiff/bpp=32", "--conf", "plugins/imageio/format/tiff/compress=0",
            "--conf", "opencl=FALSE", "--disable-opencl"])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap_or_else(|error| panic!("{}: {error}", cli.display()));
    assert!(
        output.status.success() && out.is_file(),
        "darktable-cli failed ({})\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut decoder = Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).unwrap()))
        .unwrap()
        .with_limits(Limits::unlimited());
    let (w, hh) = decoder.dimensions().unwrap();
    let DecodingResult::F32(rgb) = decoder.read_image().unwrap() else {
        panic!("darktable did not write float TIFF samples");
    };
    let mut data = vec![0.0; w as usize * hh as usize * 4];
    for (pixel, source) in data.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
        pixel[..3].copy_from_slice(source);
    }
    let _ = std::fs::remove_dir_all(&job);
    (w, hh, data)
}

/// darktable's history XMP with one temperature instance: four `float` gains and the `int` preset.
fn temperature_xmp(gains: [f64; 4], position: i32) -> String {
    let mut params = Vec::new();
    for gain in gains {
        params.extend_from_slice(&(gain as f32).to_le_bytes());
    }
    params.extend_from_slice(&position.to_le_bytes());
    let hex: String = params.iter().map(|byte| format!("{byte:02x}")).collect();
    let blend = "gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ=";
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 4.4.0-Exiv2">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:darktable="http://darktable.sf.net/"
   darktable:xmp_version="5" darktable:raw_params="0" darktable:auto_presets_applied="0" darktable:history_end="1">
   <darktable:history><rdf:Seq>
    <rdf:li darktable:num="0" darktable:operation="temperature" darktable:enabled="1" darktable:modversion="4" darktable:params="{hex}" darktable:multi_name="" darktable:multi_name_hand_edited="0" darktable:multi_priority="0" darktable:blendop_version="14" darktable:blendop_params="{blend}"/>
   </rdf:Seq></darktable:history>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#
    )
}
