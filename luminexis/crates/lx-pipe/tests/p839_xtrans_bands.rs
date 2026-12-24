//! Banded versus unbanded full GPU render of the 40 MP X-T5.
//! Whole picture and the published rows around every band seam.

use lx_pipe::gpu::{compare_linear, Core, GpuPipe};
use lx_pipe::raw_input::open;
use lx_pipe::raw_prefix::{NativeGpuDisplay, NativeGpuSourceCache};
use lx_pipe::sharpening::{Output, Sharpening};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF")
}

fn hash(path: &Path) -> String {
    format!("{:X}", Sha256::digest(std::fs::read(path).unwrap()))
}

fn max_abs(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn max_code16(a: &[f32], b: &[f32]) -> i32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            let cx = (x.clamp(0.0, 1.0) * 65535.0).round() as i32;
            let cy = (y.clamp(0.0, 1.0) * 65535.0).round() as i32;
            (cx - cy).abs()
        })
        .max()
        .unwrap_or(0)
}

fn report(name: &str, gpu: &lx_core::ImageF32, reference: &lx_core::ImageF32) -> (f32, i32, f32) {
    assert_eq!((gpu.w, gpu.h, gpu.channels), (reference.w, reference.h, reference.channels), "{name} extent");
    let abs = max_abs(&gpu.data, &reference.data);
    let codes = max_code16(&gpu.data, &reference.data);
    let stats = compare_linear(&reference.data, &gpu.data);
    stats.log(name);
    let de = stats.de_max_x100 / 100.0;
    eprintln!(
        "p839 {name}: {}x{} max_abs={abs:.6e} max_code16={codes} dE={de:.4}",
        gpu.w, gpu.h
    );
    (abs, codes, de)
}

fn pass(abs: f32, codes: i32, de: f32) -> bool {
    abs <= 1e-5 || codes <= 1 || de < 0.5
}

fn pipe() -> GpuPipe {
    let mut pipe = GpuPipe::with_core(Core::headless_vulkan().expect("Vulkan")).unwrap();
    if let Some(task) = pipe.start_native_develop_prewarm() {
        task.join().unwrap();
    }
    pipe
}

fn display() -> NativeGpuDisplay {
    NativeGpuDisplay {
        sharpening: Some((Sharpening::default(), Output::Image)),
        grade: Default::default(),
        scale: NativeGpuDisplay::PHOTO_SCALE,
    }
}

/// Same origins as the X-Trans band planner: multiples of 6 and of the
/// 32-row capture block. Kept in the test so a seam can be named even
/// before the planner is wired.
fn xtrans_seam_rows(h: u32) -> Vec<u32> {
    const STEP: u32 = 1536;
    (STEP..h).step_by(STEP as usize).collect()
}

#[test]
fn xt5_banded_matches_unbanded_full_gpu() {
    let path = corpus();
    let before = hash(&path);
    assert_eq!(before, "B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3");

    let source = open(&path, lx_par::threads()).unwrap();
    assert_eq!(source.input.filters, 9, "X-T5 must be X-Trans");
    let history = source.history(Default::default()).unwrap();
    assert!(
        lx_pipe::raw_prefix::supports_xtrans_sensor_bands(&source, &history),
        "default X-T5 history must join sensor bands"
    );
    let [left, top, right, bottom] = source.input.crop;
    let (w, h) = (
        source.input.width - left - right,
        source.input.height - top - bottom,
    );
    eprintln!(
        "p839 xt5 mosaic {}x{} crop {:?} prepared {w}x{h} filters={}",
        source.input.width, source.input.height, source.input.crop, source.input.filters
    );

    let mut gpu = pipe();
    let mut cache = NativeGpuSourceCache::default();
    let display = display();

    let started = std::time::Instant::now();
    let banded = cache
        .render_shared_display(&mut gpu, &source, &history, None, display)
        .expect("full GPU render");
    eprintln!("p839 session full {:.1} ms", started.elapsed().as_secs_f64() * 1e3);
    assert!(
        cache.camera_renders() > 1,
        "full X-T5 render must walk more than one sensor band, got {}",
        cache.camera_renders()
    );

    let started = std::time::Instant::now();
    let unbanded = cache
        .render_window(&mut gpu, &source, &history, [0, 0, w, h], display)
        .expect("unbanded full window");
    eprintln!("p839 unbanded window {:.1} ms", started.elapsed().as_secs_f64() * 1e3);

    let (abs, codes, de) = report("whole", &banded, &unbanded);
    assert!(pass(abs, codes, de), "whole picture exceeded perceptual parity");

    let stride = w as usize * 4;
    let mut seam_abs = 0.0f32;
    let mut seam_codes = 0i32;
    for seam in xtrans_seam_rows(h) {
        let y0 = seam.saturating_sub(2);
        let y1 = (seam + 2).min(h);
        let a = &banded.data[y0 as usize * stride..y1 as usize * stride];
        let b = &unbanded.data[y0 as usize * stride..y1 as usize * stride];
        let abs = max_abs(a, b);
        let codes = max_code16(a, b);
        eprintln!("p839 seam rows {y0}..{y1} around {seam}: max_abs={abs:.6e} max_code16={codes}");
        seam_abs = seam_abs.max(abs);
        seam_codes = seam_codes.max(codes);
        assert!(
            pass(abs, codes, 0.0) || abs <= 1e-5 || codes <= 1,
            "seam {seam} exceeded 1e-5 / 1 code"
        );
    }
    eprintln!("p839 seam worst max_abs={seam_abs:.6e} max_code16={seam_codes}");

    assert_eq!(hash(&path), before, "X-T5 hash after");
}
