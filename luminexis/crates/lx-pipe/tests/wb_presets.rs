//! darktable's camera white-balance presets: the menu, the coefficients, and rendered parity.
//!
//! Selecting a preset in darktable writes the `wb_presets.json` channel multipliers into the temperature module
//! and nothing else (`temperature.c:1835-1913`), so the oracle is a darktable-cli render of the same RAW with a
//! history that carries those coefficients. Parity is the perceptual rule: max abs <= 1e-5 in linear float, or
//! within one 16-bit code, or dE2000 < 0.5 (`docs/PRIORITIES.md`).
//!
//! The Nikon D750, Canon EOS R6 and Sony files are read-only corpus photos; each test hashes them before and
//! after.

use lx_camdata::CameraData;
use lx_pipe::raw_input;
use lx_pipe::raw_prefix::{render_gpu, render_stock};
use lx_pipe::wb_menu;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[path = "../../../test-support/mod.rs"]
mod test_support;

const FIT: [u32; 2] = [1200, 1200];

/// Corpus photos whose cameras are listed in `wb_presets.json` with a Daylight-style preset.
struct Camera {
    name: &'static str,
    path: &'static str,
    /// The data-file spelling of the preset this test selects.
    preset: &'static str,
}

const CAMERAS: &[Camera] = &[
    // Twelve fine-tunable groups plus four Kelvin names; Daylight is "Direct Sunlight".
    Camera {
        name: "Nikon D750",
        path: concat!(
            env!("CARGO_MANIFEST_DIR"),
            r"\..\..\..\bench\work\corpus\d750.nef"
        ),
        preset: "Direct Sunlight",
    },
    // Six untuned names.
    Camera {
        name: "Canon EOS R6",
        path: concat!(
            env!("CARGO_MANIFEST_DIR"),
            r"\..\..\..\bench\work\corpus\canon.cr3"
        ),
        preset: "Daylight",
    },
    // Fourteen untuned names.
    Camera {
        name: "Sony ILCE-7RM3",
        path: concat!(
            env!("CARGO_MANIFEST_DIR"),
            r"\..\..\..\bench\work\fullcorpus\rawspeed\sony\Sony_-_ILCE-7RM3_-_12bit_12bit_uncompressed_(3_2).ARW"
        ),
        preset: "Daylight",
    },
];

fn hash_file(path: &Path) -> Vec<u8> {
    Sha256::digest(std::fs::read(path).unwrap()).to_vec()
}

fn camera_identity(path: &Path) -> String {
    let source = raw_input::open(path, 1).unwrap_or_else(|error| panic!("open {}: {error}", path.display()));
    let image = &source.metadata;
    format!("{} / {}", image.camera_make, image.camera_model)
}

#[test]
fn every_corpus_camera_builds_darktables_menu() {
    for camera in CAMERAS {
        let path = Path::new(camera.path);
        assert!(path.is_file(), "missing corpus photo {}", path.display());
        let before = hash_file(path);
        let source = raw_input::open(path, 1).unwrap();
        let menu = wb_menu::menu(&source);
        eprintln!(
            "{}: {}, {} camera rows, reference {:?}",
            camera.name,
            camera_identity(path),
            menu.rows.len(),
            menu.reference.map(|gains| gains.map(|g| (g * 1e6).round() / 1e6))
        );
        assert!(!menu.rows.is_empty(), "{} has no camera presets", camera.name);
        // The menu lists the data-file spelling this test selects.
        let row = menu
            .rows
            .iter()
            .find(|row| row.label.eq_ignore_ascii_case(camera.preset))
            .unwrap_or_else(|| panic!("{}: no {:?} row", camera.name, camera.preset));
        // Every row has the gains darktable would write: green normalised to 1 in the data file.
        for tuning in &row.tunings {
            assert_eq!(tuning.gains[1], 1.0, "{} green not 1", camera.name);
            assert!(tuning.gains[0].is_finite() && tuning.gains[2].is_finite());
        }
        assert_eq!(hash_file(path), before, "changed {}", path.display());
    }
}

#[test]
fn menu_matches_the_bundled_preset_file_exactly() {
    let database = lx_camdata::WhiteBalanceDatabase::bundled();
    for camera in CAMERAS {
        let path = Path::new(camera.path);
        let before = hash_file(path);
        let source = raw_input::open(path, 1).unwrap();
        let menu = wb_menu::menu(&source);
        // The menu's rows are the database's rows, in the same order, with the same gains.
        let image = &source.metadata;
        let identity = CameraData::bundled().identify(&image.camera_make, &image.camera_model);
        let expected = lx_camdata::wb_menu::menu(&database, &identity);
        assert_eq!(menu.rows.len(), expected.len(), "{}", camera.name);
        for (row, reference) in menu.rows.iter().zip(&expected) {
            assert_eq!(row.name, reference.name, "{}", camera.name);
            assert_eq!(row.label, reference.label, "{}", camera.name);
            assert_eq!(row.tunings.len(), reference.tunings.len(), "{}", camera.name);
            for (tuning, stored) in row.tunings.iter().zip(&reference.tunings) {
                assert_eq!(tuning.tuning, stored.tuning, "{}", camera.name);
                assert_eq!(tuning.gains, stored.channels, "{} at tuning {}", camera.name, stored.tuning);
            }
        }
        assert_eq!(hash_file(path), before, "changed {}", path.display());
    }
}

fn max_abs(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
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

/// Apply a camera preset through the semantic layer's own composition, as the app does.
fn with_preset(
    source: &lx_pipe::raw_input::RawSource,
    camera: &Camera,
    tuning: Option<i32>,
) -> (lx_history::History, lx_semantic::WbPreset) {
    let menu = wb_menu::menu(source);
    let rows = menu
        .rows
        .iter()
        .map(|row| lx_semantic::WbRow {
            name: row.name.clone(),
            label: row.label.clone(),
            default_tuning: row.default_tuning,
            tunings: row
                .tunings
                .iter()
                .map(|t| lx_semantic::WbTuning { tuning: t.tuning, gains: t.gains, xy: t.xy })
                .collect(),
        })
        .collect();
    let wb_menu = lx_semantic::WbMenu::from_rows(rows, menu.reference);
    let index = wb_menu
        .choices()
        .iter()
        .position(|choice| match &choice.preset {
            lx_semantic::WbPreset::Camera(wb) => wb.label.eq_ignore_ascii_case(camera.preset),
            _ => false,
        })
        .unwrap_or_else(|| panic!("{}: no {:?} menu row", camera.name, camera.preset));
    let mut preset = wb_menu.choice(index).unwrap().preset.clone();
    if let Some(tuning) = tuning {
        preset = wb_menu
            .choice(index)
            .unwrap()
            .tunings
            .iter()
            .find(|t| t.tuning == tuning)
            .map(|t| match &preset {
                lx_semantic::WbPreset::Camera(wb) => lx_semantic::WbPreset::Camera(lx_semantic::CameraWb {
                    tuning: t.tuning,
                    gains: t.gains,
                    xy: t.xy,
                    ..wb.clone()
                }),
                other => other.clone(),
            })
            .unwrap_or(preset);
    }
    let mut state = lx_semantic::SemanticState::default();
    state.capture_baseline(|_, _| None);
    state.wb_menu = wb_menu;
    state.daylight_gains = menu.reference.unwrap_or([1.0; 4]);
    state.set_preset(preset.clone());
    let mut history = source.history(Default::default()).expect("history");
    for write in state.compose() {
        history
            .set_param(write.module, write.field, write.value)
            .unwrap_or_else(|error| panic!("{}: set {}.{}: {error}", camera.name, write.module, write.field));
    }
    for module in state.required_modules() {
        if history.set_enabled(module, true).is_err() {
            history.add_module(module).unwrap_or_else(|error| panic!("{}: add {module}: {error}", camera.name));
            history.set_enabled(module, true).unwrap();
        }
    }
    (history, preset)
}

#[test]
fn camera_preset_reaches_the_temperature_module() {
    for camera in CAMERAS {
        let path = Path::new(camera.path);
        let before = hash_file(path);
        let source = raw_input::open(path, 1).unwrap();
        let (history, preset) = with_preset(&source, camera, None);
        let (gains, position) = preset.temperature_gains().expect("a camera preset owns temperature gains");
        for (field, value) in [("red", gains[0]), ("green", gains[1]), ("blue", gains[2]), ("various", gains[3])] {
            // The history stores `float` params, so compare at f32 precision.
            let got = history.get_param("temperature", field).unwrap();
            assert_eq!(
                got as f32,
                value as f32,
                "{}: temperature.{field} is {got}, expected {value}",
                camera.name
            );
        }
        assert_eq!(history.get_param("temperature", "preset").unwrap() as i32, position, "{}", camera.name);
        assert!(history.effective(&lx_history::Instance::base("temperature")).unwrap().enabled);
        assert_eq!(hash_file(path), before, "changed {}", path.display());
    }
}

#[test]
fn daylight_preset_matches_darktable_on_three_cameras() {
    let Some(cli) = darktable_cli() else { return };
    for camera in CAMERAS {
        parity(&cli, camera, None, "Daylight");
    }
}

/// A fine-tune value darktable offers on the D750's Direct Sunlight row (`-12..12`).
#[test]
fn fine_tuned_preset_matches_darktable() {
    let Some(cli) = darktable_cli() else { return };
    let d750 = &CAMERAS[0];
    for tuning in [-12, -5, 5, 12] {
        parity(&cli, d750, Some(tuning), &format!("Direct Sunlight {tuning:+}"));
    }
}

/// darktable's "camera reference": the camera's daylight multipliers, green normalised.
#[test]
fn camera_reference_matches_darktable_on_three_cameras() {
    let Some(cli) = darktable_cli() else { return };
    for camera in CAMERAS {
        let path = Path::new(camera.path);
        let before = hash_file(path);
        let source = raw_input::open(path, 1).unwrap();
        let menu = wb_menu::menu(&source);
        let gains = menu.reference.unwrap_or_else(|| panic!("{}: no daylight multipliers", camera.name));
        let preset = lx_semantic::WbPreset::CameraReference { gains };
        let native = render_stock(&source, &reference_history(&source, gains), Some(FIT)).unwrap();
        let oracle = oracle_fit(&cli, path, &preset).unwrap_or_else(|error| {
            panic!("{}: darktable-cli: {error}", camera.name)
        });
        assert_eq!((native.w, native.h), (oracle.w, oracle.h), "{}", camera.name);
        let max = max_abs(&native.data, &oracle.data);
        let codes = max_code16(&native.data, &oracle.data);
        eprintln!("{}: Camera reference vs darktable max abs {max:.6e} max code16 {codes}", camera.name);
        assert!(
            max <= 1e-5 || codes <= 1,
            "{}: camera reference max abs {max} ({codes} code16)",
            camera.name
        );
        assert_eq!(hash_file(path), before, "changed {}", path.display());
    }
}

fn darktable_cli() -> Option<PathBuf> {
    let cli = std::env::var_os("DT_CLI").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin\darktable-cli.exe")
    });
    if cli.is_file() {
        Some(cli)
    } else {
        eprintln!("skip: darktable-cli not staged at {}", cli.display());
        None
    }
}

fn parity(cli: &Path, camera: &Camera, tuning: Option<i32>, label: &str) {
    let path = Path::new(camera.path);
    let before = hash_file(path);
    let source = raw_input::open(path, 1).unwrap();
    let (history, preset) = with_preset(&source, camera, tuning);
    let native = render_stock(&source, &history, Some(FIT)).unwrap();
    let oracle = oracle_fit(cli, path, &preset)
        .unwrap_or_else(|error| panic!("{} {label}: darktable-cli: {error}", camera.name));
    assert_eq!((native.w, native.h), (oracle.w, oracle.h), "{} {label}", camera.name);
    let max = max_abs(&native.data, &oracle.data);
    let codes = max_code16(&native.data, &oracle.data);
    eprintln!("{}: {label} {}x{} vs darktable max abs {max:.6e} max code16 {codes}",
        camera.name, native.w, native.h);
    assert!(
        max <= 1e-5 || codes <= 1,
        "{} {label}: max abs {max} ({codes} code16) exceeds perceptual parity",
        camera.name
    );
    assert_eq!(hash_file(path), before, "changed {}", path.display());
}

/// A history with the temperature module holding `gains` at "camera reference".
fn reference_history(source: &lx_pipe::raw_input::RawSource, gains: [f64; 4]) -> lx_history::History {
    let mut history = source.history(Default::default()).expect("history");
    for (field, value) in [("red", gains[0]), ("green", gains[1]), ("blue", gains[2]), ("various", gains[3])] {
        history.set_param("temperature", field, value).unwrap();
    }
    history.set_param("temperature", "preset", 3.0).unwrap();
    history.set_enabled("temperature", true).unwrap();
    history
}

/// A Fit render of the same photo with darktable's temperature coefficients for `preset`.
///
/// The XMP writes the four gains and the combo position, which is exactly what darktable's
/// `_preset_tune_callback` commits (`temperature.c:1835-1913`); channelmixerrgb is left at its own defaults so
/// its commit derives the adaptation from the published gains, as in the GUI.
fn oracle_fit(cli: &Path, raw: &Path, preset: &lx_semantic::WbPreset) -> Result<lx_core::ImageF32, String> {
    let install = cli.parent().and_then(Path::parent).ok_or("darktable install tree not found")?;
    let job = test_support::scratch("p817-wb");
    let stem = raw.file_stem().unwrap().to_string_lossy().replace(|c: char| !c.is_ascii_alphanumeric(), "_");
    let job = job.path().join(stem);
    let _ = std::fs::remove_dir_all(&job);
    std::fs::create_dir_all(&job).map_err(|error| error.to_string())?;
    let source = job.join(raw.file_name().unwrap());
    std::fs::copy(raw, &source).map_err(|error| error.to_string())?;
    let xmp = job.join("preset.xmp");
    let (gains, position) = preset.temperature_gains().ok_or("not a temperature preset")?;
    std::fs::write(&xmp, temperature_xmp(gains, position)).map_err(|error| error.to_string())?;
    let out = job.join("out.tif");
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(runtime.join("bin")).chain(std::env::split_paths(&inherited)))
        .map_err(|error| error.to_string())?;
    let output = std::process::Command::new(cli)
        .env("PATH", path)
        .arg(&source)
        .arg(&xmp)
        .arg(out.to_str().unwrap().replace('\\', "/"))
        .args(["--width", "1200", "--height", "1200", "--icc-type", "LIN_REC2020", "--icc-intent",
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
        .map_err(|error| format!("{}: {error}", cli.display()))?;
    if !output.status.success() || !out.is_file() {
        return Err(format!(
            "exit {}\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let image = read_tiff(&out)?;
    let _ = std::fs::remove_dir_all(&job);
    Ok(image)
}

/// darktable's history XMP carrying one temperature instance.
///
/// `dt_iop_temperature_params_t` v4 is four `float` gains and an `int` preset (`temperature.c:68-75`), packed
/// little-endian as the history XMP stores module params.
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

fn read_tiff(path: &Path) -> Result<lx_core::ImageF32, String> {
    use tiff::decoder::{Decoder, DecodingResult, Limits};
    let mut decoder = Decoder::new(std::io::BufReader::new(
        std::fs::File::open(path).map_err(|error| error.to_string())?,
    ))
    .map_err(|error| error.to_string())?
    .with_limits(Limits::unlimited());
    let (w, h) = decoder.dimensions().map_err(|error| error.to_string())?;
    let DecodingResult::F32(rgb) = decoder.read_image().map_err(|error| error.to_string())? else {
        return Err("darktable did not write float TIFF samples".into());
    };
    let mut data = vec![0.0; w as usize * h as usize * 4];
    for (pixel, source) in data.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
        pixel[..3].copy_from_slice(source);
    }
    Ok(lx_core::ImageF32 { w, h, channels: 4, data })
}

#[test]
fn the_gpu_route_carries_a_camera_preset() {
    let camera = &CAMERAS[0];
    let path = Path::new(camera.path);
    let before = hash_file(path);
    let source = raw_input::open(path, 1).unwrap();
    let (history, _) = with_preset(&source, camera, None);
    let cpu = render_stock(&source, &history, Some(FIT)).unwrap();
    let mut gpu = lx_pipe::gpu::GpuPipe::with_core(lx_pipe::gpu::Core::headless_vulkan().expect("Vulkan"))
        .expect("GPU pipe");
    let rendered = render_gpu(&mut gpu, &source, &history, Some(FIT)).unwrap();
    assert_eq!((rendered.w, rendered.h), (cpu.w, cpu.h));
    let max = max_abs(&rendered.data, &cpu.data);
    let codes = max_code16(&rendered.data, &cpu.data);
    eprintln!("D750 Daylight GPU vs native CPU max abs {max:.6e} max code16 {codes}");
    assert!(max <= 1e-5 || codes <= 1, "GPU route max abs {max} ({codes} code16)");
    assert_eq!(hash_file(path), before, "changed {}", path.display());
}
