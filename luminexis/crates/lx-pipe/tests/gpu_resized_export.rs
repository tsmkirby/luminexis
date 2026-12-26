//! A resized GPU export scales the finished picture, as the CPU export does.

use lx_op_filmicrgb::color::LIN_REC2020;
use lx_core::ImageF32;
use lx_op_finalscale::{Interpolator, Roi, Sampling};
use lx_pipe::gpu::{compare_linear, Core, GpuPipe};
use lx_pipe::raw_input;
use lx_pipe::raw_prefix::{render_export_lab, resize_export_lab, NativeGpuDisplay, NativeGpuSourceCache};
use lx_pipe::sharpening::{Output, Sharpening};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::Instant;

fn linear(lab: &ImageF32) -> Vec<f32> {
    let columns: [[f32; 4]; 3] = std::array::from_fn(|c| std::array::from_fn(|r| LIN_REC2020.matrix_out[r][c]));
    let mut rgb = vec![0.0; lab.data.len()];
    lx_op_colorout::lab_to_linear(&columns, &lab.data, &mut rgb);
    rgb
}

#[test]
fn resized_gpu_exports_match_the_cpu() {
    let mut pipe = GpuPipe::with_core(Core::headless_vulkan().expect("Vulkan")).unwrap();
    for name in ["d750.nef", "../fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus").join(name);
        let source = raw_input::open(&path, lx_par::threads()).expect("open");
        let history = source.history(Default::default()).expect("history");
        let mut cache = NativeGpuSourceCache::default();
        for scale in [1.0_f32, 0.5, 0.31, 1.2] {
            let roi = |w: u32, h: u32| -> Result<Roi, String> {
                Ok(Roi::new(0, 0, (w as f32 * scale) as i32, (h as f32 * scale) as i32, scale))
            };
            let mut gpu = None;
            let mut best = f64::MAX;
            for _ in 0..3 {
                let start = Instant::now();
                let lab = cache.render_lab(&mut pipe, &source, &history).unwrap();
                gpu = Some(resize_export_lab(lab, roi).unwrap());
                best = best.min(start.elapsed().as_secs_f64() * 1e3);
            }
            let gpu = gpu.unwrap();
            let cpu = render_export_lab(&source, &history, roi).unwrap();
            assert_eq!((gpu.w, gpu.h), (cpu.w, cpu.h), "{name} x{scale}");
            let width = gpu.w as usize;
            let (gpu, cpu) = (linear(&gpu), linear(&cpu));
            let abs = gpu.iter().zip(&cpu).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            let de = compare_linear(&cpu, &gpu).de_max_x100;
            eprintln!("resized export {name} x{scale}: {best:.0} ms, max_abs={abs:.3e} dE_oklab_x100={de:.4}");
            if scale == 0.31 {
                // The CPU reads a few columns fewer here and develops only
                // those, which moves the clipped-colour estimate and the edge.
                let inner = gpu.iter().zip(&cpu).enumerate()
                    .filter(|(i, _)| i / 4 % width < width - 8)
                    .map(|(_, (a, b))| (a - b).abs()).fold(0.0, f32::max);
                assert!(inner <= 1e-3 && de < 1.5, "{name} x{scale}: inner={inner} dE={de}");
            } else {
                assert!(abs <= 1e-5, "{name} x{scale}: max_abs={abs} dE={de}");
            }
        }
    }
}

#[test]
fn resident_bands_match_cpu_finalscale() {
    let mut pipe = GpuPipe::with_core(Core::headless().expect("headless GPU")).unwrap();
    for name in ["d750.nef", "../fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus").join(name);
        let source = raw_input::open(&path, lx_par::threads()).expect("open RAW");
        let history = source.history(Default::default()).unwrap();
        let mut cache = NativeGpuSourceCache::default();
        let lab = cache.render_lab(&mut pipe, &source, &history).unwrap();
        assert!(u64::from(lab.w) * u64::from(lab.h) > 16_000_000);
        for scale in [0.5_f32, 0.31, 0.83] {
            let roi = |w: u32, h: u32| -> Result<Roi, String> {
                Ok(Roi::new(0, 0, (w as f32 * scale) as i32 | 1, (h as f32 * scale) as i32 | 1, scale))
            };
            let expected = resize_export_lab(lab.clone(), roi).unwrap();
            let actual = cache.try_render_resized_lab(&mut pipe, &source, &history, roi)
                .unwrap().expect("GPU finalscale route");
            assert_eq!((actual.w, actual.h), (expected.w, expected.h));
            let (actual, expected) = (linear(&actual), linear(&expected));
            let max = actual.iter().zip(&expected).fold(0.0_f32, |max, (a, b)| {
                let error = (a - b).abs();
                if error.is_finite() { max.max(error) } else { f32::INFINITY }
            });
            let hash = |image: &[f32]| {
                let mut hash = DefaultHasher::new();
                for value in image { value.to_bits().hash(&mut hash); }
                hash.finish()
            };
            eprintln!("resident GPU finalscale {name} x{scale}: max_abs={max:e} gpu={:016x} cpu={:016x}",
                hash(&actual), hash(&expected));
            assert!(max <= 1e-5, "{name} x{scale}: max_abs={max:e}");
        }
    }
}

#[test]
fn resident_finalscale_preserves_cpu_resize_routes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let source = raw_input::open(&path, lx_par::threads()).expect("open D750");
    let history = source.history(Default::default()).unwrap();
    let mut pipe = GpuPipe::with_core(Core::headless().expect("headless GPU")).unwrap();
    let mut cache = NativeGpuSourceCache::default();
    for scale in [1.0_f32, 1.2, 0.02] {
        let roi = |w: u32, h: u32| Ok(Roi::new(0, 0, (w as f32 * scale) as i32, (h as f32 * scale) as i32, scale));
        assert!(cache.try_render_resized_lab(&mut pipe, &source, &history, roi).unwrap().is_none());
    }
    for (module, field, value) in [
        ("crop", "cx", 0.10),
        ("flip", "orientation", f64::from(lx_op_flip::orientation::FLIP_HORIZONTALLY)),
        ("flip", "orientation", f64::from(lx_op_flip::orientation::ROTATE_CW_90_DEG)),
        ("rotatepixels", "angle", -45.0),
    ] {
        let mut edited = history.clone();
        edited.add_module(module).unwrap();
        edited.set_enabled(module, true).unwrap();
        edited.set_param(module, field, value).unwrap();
        let roi = |w: u32, h: u32| Ok(Roi::new(0, 0, (w / 2) as i32, (h / 2) as i32, 0.5));
        assert!(cache.try_render_resized_lab(&mut pipe, &source, &edited, roi).unwrap().is_none(), "{module}");
    }
    assert_eq!(cache.mosaic_uploads(), 0, "fallback is selected before sensor rendering");
}

/// Orientation, crop and a module that reads across pixels keep the whole
/// picture together. The GPU resize still has to match the host one.
#[test]
fn whole_picture_edits_resize_on_the_gpu_like_the_host() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let source = raw_input::open(&path, lx_par::threads()).expect("open D750");
    let history = source.history(Default::default()).unwrap();
    let mut pipe = GpuPipe::with_core(Core::headless().expect("headless GPU")).unwrap();
    let mut cache = NativeGpuSourceCache::default();
    let half = |w: u32, h: u32| -> Result<Roi, String> {
        Ok(Roi::new(0, 0, (w / 2) as i32, (h / 2) as i32, 0.5))
    };
    assert!(cache.try_render_whole_resized_lab(&mut pipe, &source, &history, half).unwrap().is_none(),
        "a per-pixel edit stays in sensor bands");
    for (module, field, value) in [
        ("crop", "cx", 0.10),
        ("flip", "orientation", f64::from(lx_op_flip::orientation::ROTATE_CW_90_DEG)),
        ("colorequal", "sat_blue", 1.4),
    ] {
        let mut edited = history.clone();
        edited.add_module(module).unwrap();
        edited.set_enabled(module, true).unwrap();
        edited.set_param(module, field, value).unwrap();
        let full = cache.render_lab(&mut pipe, &source, &edited).unwrap();
        for scale in [0.5_f32, 0.31, 0.83, 0.02] {
            let roi = |w: u32, h: u32| -> Result<Roi, String> {
                Ok(Roi::new(0, 0, (w as f32 * scale) as i32, (h as f32 * scale) as i32, scale))
            };
            let expected = resize_export_lab(full.clone(), roi).unwrap();
            let (actual, on_gpu) = cache.try_render_whole_resized_lab(&mut pipe, &source, &edited, roi)
                .unwrap().expect("whole-picture route");
            assert_eq!(on_gpu, scale != 0.02, "{module} x{scale}");
            assert_eq!((actual.w, actual.h), (expected.w, expected.h), "{module} x{scale}");
            let max = linear(&actual).iter().zip(&linear(&expected)).fold(0.0_f32, |max, (a, b)| {
                let error = (a - b).abs();
                if error.is_finite() { max.max(error) } else { f32::INFINITY }
            });
            eprintln!("whole-picture GPU finalscale {module} x{scale}: max_abs={max:e}");
            assert!(max <= 1e-5, "{module} x{scale}: max_abs={max:e}");
        }
    }
    assert_eq!(cache.mosaic_uploads(), 1, "every render shares one sensor upload");
}

/// Photos at default sharpening leave the graph as linear Rec.2020. Finalscale
/// must follow the full-size sharpening, in bands and on whole pictures, with
/// the pixels of the host resize that these exports used before.
#[test]
fn sharpened_exports_resize_on_the_gpu_like_the_host() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    let mut pipe = GpuPipe::with_core(Core::headless().expect("headless GPU")).unwrap();
    let display = NativeGpuDisplay {
        sharpening: Some((Sharpening::default(), Output::Image)),
        scale: NativeGpuDisplay::PHOTO_SCALE,
        ..Default::default()
    };
    assert!(Sharpening::default().amount > 0.0);
    for (name, cropped) in [
        ("corpus/d750.nef", false),
        ("corpus/d750.nef", true),
        ("fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF", false),
    ] {
        let source = raw_input::open(&corpus.join(name), lx_par::threads()).expect("open RAW");
        let mut history = source.history(Default::default()).unwrap();
        if cropped {
            history.add_module("crop").unwrap();
            history.set_enabled("crop", true).unwrap();
            history.set_param("crop", "cx", 0.10).unwrap();
        }
        let mut cache = NativeGpuSourceCache::default();
        let (full, resized) = cache
            .render_export_linear(&mut pipe, &source, &history, false, display, None).unwrap();
        assert!(!resized);
        assert_eq!(cache.gpu_resizes(), 0);
        let mut expected_resizes = 0;
        for scale in [0.5_f32, 0.31, 0.83, 1.0, 0.02] {
            let roi = |w: u32, h: u32| -> Result<Roi, String> {
                Ok(Roi::new(0, 0, (w as f32 * scale) as i32, (h as f32 * scale) as i32, scale))
            };
            let before = cache.camera_renders();
            let (actual, resized) = cache
                .render_export_linear(&mut pipe, &source, &history, false, display, Some(&roi)).unwrap();
            assert_eq!(cropped, cache.camera_renders() - before <= 1, "{name} bands");
            // No reduction, or too many taps for one dispatch: the host resizes.
            let on_gpu = scale != 1.0 && scale != 0.02;
            expected_resizes += u64::from(on_gpu);
            assert_eq!(resized, on_gpu, "{name} x{scale}");
            assert_eq!(cache.gpu_resizes(), expected_resizes, "{name} x{scale}");
            let expected = if on_gpu {
                let output = roi(full.w, full.h).unwrap();
                let input = Roi::new(0, 0, full.w as i32, full.h as i32, 1.0);
                let mut data = vec![0.0; output.width as usize * output.height as usize * 4];
                lx_op_finalscale::process(
                    Interpolator::Lanczos3, Sampling::Export, &mut data, &output, &full.data, &input,
                ).unwrap();
                assert_eq!((actual.w as i32, actual.h as i32), (output.width, output.height));
                data
            } else {
                assert_eq!((actual.w, actual.h), (full.w, full.h));
                full.data.clone()
            };
            let max = actual.data.iter().zip(&expected).fold(0.0_f32, |max, (a, b)| {
                let error = (a - b).abs();
                if error.is_finite() { max.max(error) } else { f32::INFINITY }
            });
            eprintln!("sharpened GPU finalscale {name} cropped={cropped} x{scale}: max_abs={max:e}");
            assert!(max <= 1e-5, "{name} cropped={cropped} x{scale}: max_abs={max:e}");
        }
    }
}

#[test]
fn a_released_frame_renders_again_with_the_same_pixels() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let source = raw_input::open(&path, lx_par::threads()).expect("open D750");
    let mut cropped = source.history(Default::default()).unwrap();
    cropped.add_module("crop").unwrap();
    cropped.set_enabled("crop", true).unwrap();
    cropped.set_param("crop", "cx", 0.10).unwrap();
    let mut pipe = GpuPipe::with_core(Core::headless().expect("headless GPU")).unwrap();
    let mut cache = NativeGpuSourceCache::default();
    let before = cache.render_lab(&mut pipe, &source, &cropped).unwrap();
    let held = pipe.memory();
    pipe.release_frame();
    let left = pipe.memory();
    assert!(left.image_bytes == 0 && left.pool_bytes < held.pool_bytes / 4,
        "{} of {} pool bytes left", left.pool_bytes, held.pool_bytes);
    let after = cache.render_lab(&mut pipe, &source, &cropped).unwrap();
    assert!(before.data.iter().zip(&after.data).all(|(a, b)| a.to_bits() == b.to_bits()));
}

/// The demosaic of a Fit view works in the highlights scratch. It used to hold
/// a second full-sensor RGB next to it: 58 bytes a pixel on Bayer, 67 on X-Trans.
#[test]
fn a_fit_view_shares_its_full_sensor_scratch() {
    for name in ["d750.nef", "../fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus").join(name);
        let source = raw_input::open(&path, lx_par::threads()).expect("open");
        let history = source.history(Default::default()).unwrap();
        let mut edited = history.clone();
        edited.set_param("highlights", "clip", 0.5).unwrap();
        let fit = Some([1169, 782]);
        let mut pipe = GpuPipe::with_core(Core::headless().expect("headless GPU")).unwrap();
        let mut cache = NativeGpuSourceCache::default();
        let first = cache.render_shared(&mut pipe, &source, &history, fit, None).unwrap();
        let pixels = source.input.width as u64 * source.input.height as u64;
        let peak = pipe.memory().peak_pool_bytes;
        eprintln!("{name}: {} bytes a pixel", peak / pixels);
        assert!(peak < pixels * 54, "{name}: peak {peak} for {pixels} pixels");
        // The next renders start in scratch that still holds other pixels.
        let other = cache.render_shared(&mut pipe, &source, &edited, fit, None).unwrap();
        assert!(first.data != other.data);
        let again = cache.render_shared(&mut pipe, &source, &history, fit, None).unwrap();
        assert!(first.data.iter().zip(&again.data).all(|(a, b)| a.to_bits() == b.to_bits()), "{name}");
    }
}
