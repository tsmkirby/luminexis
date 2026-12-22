//! Canon EOS R6 Mark III and PowerShot V1 CR3 files must load and Fit-render.
//! Other corpus CR3 files stay within perceptual parity of darktable 5.6.2.

use lx_pipe::raw_input;
use lx_pipe::raw_prefix::render_stock;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tiff::decoder::{Decoder, DecodingResult, Limits};

const FIT: [u32; 2] = [1600, 1600];
const R6III_RAW: &str =
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_EOS_R6_Mark_III_-_RAW_(3_2).CR3";
const R6III_CRAW: &str =
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_EOS_R6_Mark_III_-_CRAW_(3_2).CR3";
const V1_CRAW: &str =
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_PowerShot_V1_-_CRAW_(3_2).CR3";

const OTHER_CR3: &[&str] = &[
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_EOS_250D_-_C-RAW_(1_1).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_EOS_R5_-_RAW__1.6_crop__dual-pixel_(3_2).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_C-RAW__1_1_(1_1).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_C-RAW__16_9_(16_9).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_C-RAW__3_2_(3_2).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_C-RAW__4_3_(4_3).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_RAW__1_1_(1_1).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_RAW__16_9_(16_9).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_RAW__3_2_(3_2).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw\cr3\Canon_-_PowerShot_SX70_HS_-_RAW__4_3_(4_3).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_EOS-1D_X_Mark_III_-_3_2.CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_EOS_R_-_3_2.CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_EOS_R5_-_3_2.CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_EOS_R5_Mark_II_-_CRAW_(3_2).CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_EOS_R6_-_3_2.CR3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_EOS_R6_Mark_II_-_3_2.cr3",
    r"C:\Dev\LUMINEXIS_data\corpus\libraw-extra\cr3-more\Canon_-_EOS_RP_-_3_2.CR3",
];

fn hash_file(path: &Path) -> Vec<u8> {
    Sha256::digest(fs::read(path).unwrap()).to_vec()
}

fn scratch() -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\Dev-temp\luminexis\P8-07\target\test-tmp"));
    let path = base.join("p807");
    fs::create_dir_all(&path).unwrap();
    path
}

fn stats(pixels: &[f32], channels: usize) -> (f32, f32, f32) {
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    let mut sum = 0.0f64;
    let mut n = 0u64;
    for px in pixels.chunks_exact(channels) {
        for &v in &px[..3] {
            min = min.min(v);
            max = max.max(v);
            sum += f64::from(v);
            n += 1;
        }
    }
    (min, max, (sum / n as f64) as f32)
}

fn native_fit(path: &Path) -> lx_core::ImageF32 {
    let source = raw_input::open(path, 1).unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    let matrix = source
        .metadata
        .standard_camera_matrix
        .expect("camera matrix");
    assert!(
        matrix[0].is_finite() && matrix.iter().any(|&v| v != 0.0),
        "{} missing camera matrix",
        path.display()
    );
    assert!(
        source.input.white > 1000,
        "{} white {}",
        path.display(),
        source.input.white
    );
    let history = source.history(Default::default()).expect("history");
    render_stock(&source, &history, Some(FIT)).unwrap_or_else(|e| panic!("Fit {}: {e}", path.display()))
}

fn oracle_fit(raw: &Path) -> ((u32, u32), Vec<f32>) {
    let cli = std::env::var_os("DT_CLI").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin\darktable-cli.exe")
    });
    let install = PathBuf::from(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install");
    let job = scratch().join(raw.file_stem().unwrap());
    let _ = fs::remove_dir_all(&job);
    fs::create_dir_all(&job).unwrap();
    let source = job.join(raw.file_name().unwrap());
    let out = job.join("out.tif");
    fs::copy(raw, &source).unwrap();
    let output = Command::new(&cli)
        .arg(&source)
        .arg(out.to_str().unwrap().replace('\\', "/"))
        .args([
            "--width",
            "1600",
            "--height",
            "1600",
            "--icc-type",
            "LIN_REC2020",
            "--icc-intent",
            "RELATIVE_COLORIMETRIC",
            "--hq",
            "false",
            "--apply-custom-presets",
            "false",
            "--core",
            "--datadir",
        ])
        .arg(install.join("share/darktable"))
        .arg("--moduledir")
        .arg(install.join("lib/darktable"))
        .arg("--configdir")
        .arg(job.join("config"))
        .arg("--cachedir")
        .arg(job.join("cache"))
        .arg("--tmpdir")
        .arg(&job)
        .args([
            "--library",
            ":memory:",
            "--conf",
            "write_sidecar_files=never",
            "--conf",
            "plugins/imageio/format/tiff/bpp=32",
            "--conf",
            "plugins/imageio/format/tiff/compress=0",
            "--conf",
            "opencl=FALSE",
            "--disable-opencl",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|err| panic!("{}: {err}", cli.display()));
    if !output.status.success() || !out.is_file() {
        panic!(
            "oracle failed ({}) writing {}\nstdout:\n{}\nstderr:\n{}",
            output.status,
            out.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let mut decoder = Decoder::new(BufReader::new(fs::File::open(&out).unwrap()))
        .unwrap()
        .with_limits(Limits::unlimited());
    let dims = decoder.dimensions().unwrap();
    let DecodingResult::F32(rgb) = decoder.read_image().unwrap() else {
        panic!("oracle did not produce float TIFF samples");
    };
    let _ = fs::remove_dir_all(&job);
    (dims, rgb)
}

fn max_abs_rgb(native: &lx_core::ImageF32, oracle: &[f32]) -> f32 {
    max_abs_rgb_inset(native, oracle, 0)
}

fn max_abs_rgb_inset(native: &lx_core::ImageF32, oracle: &[f32], inset: u32) -> f32 {
    let mut max = 0.0f32;
    let w = native.w;
    let h = native.h;
    for y in inset..h.saturating_sub(inset) {
        for x in inset..w.saturating_sub(inset) {
            let i = (y * w + x) as usize;
            let px = &native.data[i * native.channels as usize..][..3];
            for c in 0..3 {
                max = max.max((px[c] - oracle[i * 3 + c]).abs());
            }
        }
    }
    max
}

fn photographic(path: &Path, image: &lx_core::ImageF32) {
    let (min, max, mean) = stats(&image.data, image.channels as usize);
    println!(
        "native Fit {} {}x{} min {min:.5} max {max:.5} mean {mean:.5}",
        path.display(),
        image.w,
        image.h
    );
    assert!(
        mean > 0.02 && mean < 0.95 && max - min > 0.05,
        "{} Fit is not a photographic frame: min {min} max {max} mean {mean}",
        path.display()
    );
}

#[test]
fn r6_mark_iii_raw_loads_and_fit_renders() {
    let path = Path::new(R6III_RAW);
    let before = hash_file(path);
    let image = native_fit(path);
    photographic(path, &image);
    let ((ow, oh), rgb) = oracle_fit(path);
    let (omin, omax, omean) = stats(&rgb, 3);
    println!("oracle Fit R6III RAW {ow}x{oh} min {omin:.5} max {omax:.5} mean {omean:.5}");
    if omean > 0.02 && omean < 0.95 {
        assert_eq!((image.w, image.h), (ow, oh));
        let max = max_abs_rgb(&image, &rgb);
        println!("R6III RAW vs darktable max abs {max:.6e}");
        assert!(max <= 1e-5, "R6III RAW max abs {max}");
    } else {
        println!("darktable 5.6.2 Fit for R6 Mark III is degenerate; native photographic check stands");
    }
    assert_eq!(hash_file(path), before);
}

#[test]
fn r6_mark_iii_craw_loads_and_fit_renders() {
    let path = Path::new(R6III_CRAW);
    let before = hash_file(path);
    let image = native_fit(path);
    photographic(path, &image);
    let ((ow, oh), rgb) = oracle_fit(path);
    let (omin, omax, omean) = stats(&rgb, 3);
    println!("oracle Fit R6III CRAW {ow}x{oh} min {omin:.5} max {omax:.5} mean {omean:.5}");
    if omean > 0.02 && omean < 0.95 {
        assert_eq!((image.w, image.h), (ow, oh));
        let max = max_abs_rgb(&image, &rgb);
        println!("R6III CRAW vs darktable max abs {max:.6e}");
        assert!(max <= 1e-5, "R6III CRAW max abs {max}");
    } else {
        println!("darktable 5.6.2 Fit for R6 Mark III CRAW is degenerate; native photographic check stands");
    }
    assert_eq!(hash_file(path), before);
}

#[test]
fn powershot_v1_craw_loads_and_fit_renders() {
    let path = Path::new(V1_CRAW);
    let before = hash_file(path);
    let image = native_fit(path);
    photographic(path, &image);
    let ((ow, oh), rgb) = oracle_fit(path);
    let (omin, omax, omean) = stats(&rgb, 3);
    println!("oracle Fit V1 {ow}x{oh} min {omin:.5} max {omax:.5} mean {omean:.5}");
    if omean > 0.02 && omean < 0.95 {
        assert_eq!((image.w, image.h), (ow, oh));
        let max = max_abs_rgb(&image, &rgb);
        println!("V1 vs darktable max abs {max:.6e}");
        assert!(max <= 1e-5, "V1 max abs {max}");
    } else {
        println!("darktable 5.6.2 Fit for PowerShot V1 is degenerate; native photographic check stands");
    }
    assert_eq!(hash_file(path), before);
}

#[test]
fn other_corpus_cr3_fit_matches_darktable() {
    for raw in OTHER_CR3 {
        let path = Path::new(raw);
        let before = hash_file(path);
        let image = native_fit(path);
        photographic(path, &image);
        let ((ow, oh), rgb) = oracle_fit(path);
        assert_eq!((image.w, image.h), (ow, oh), "{}", path.display());
        let max = max_abs_rgb(&image, &rgb);
        let interior = max_abs_rgb_inset(&image, &rgb, 8);
        let (_, _, omean) = stats(&rgb, 3);
        println!(
            "other {} native {}x{} vs oracle mean {omean:.5} max abs {max:.6e} interior {interior:.6e}",
            path.display(),
            image.w,
            image.h
        );
        assert!(
            interior <= 1e-5,
            "{} vs darktable interior max abs {interior} (full {max})",
            path.display()
        );
        assert_eq!(hash_file(path), before, "changed {}", path.display());
    }
}
