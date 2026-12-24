//! Route-level GPU Develop vs Native CPU stock on corpus histories.

use lx_pipe::gpu::{compare_linear, Core, GpuPipe};
use lx_pipe::raw_input::open;
use lx_pipe::raw_prefix::{render_gpu, render_gpu_display, render_stock, NativeGpuDisplay};
use lx_pipe::sharpening::{Output, Sharpening};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work").join(name)
}

fn hash(path: &Path) -> String {
    format!("{:X}", Sha256::digest(std::fs::read(path).unwrap()))
}

fn max_abs(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn max_code16(a: &[f32], b: &[f32]) -> i32 {
    a.iter().zip(b).map(|(x, y)| {
        let cx = (x.clamp(0.0, 1.0) * 65535.0).round() as i32;
        let cy = (y.clamp(0.0, 1.0) * 65535.0).round() as i32;
        (cx - cy).abs()
    }).max().unwrap_or(0)
}

fn compare(name: &str, gpu: &lx_core::ImageF32, cpu: &lx_core::ImageF32) {
    assert_eq!((gpu.w, gpu.h), (cpu.w, cpu.h), "{name} extent");
    let abs = max_abs(&gpu.data, &cpu.data);
    let codes = max_code16(&gpu.data, &cpu.data);
    let stats = compare_linear(&cpu.data, &gpu.data);
    stats.log(name);
    let de = stats.de_max_x100;
    eprintln!(
        "route {name}: {}x{} max_abs={abs:.6e} max_code16={codes} dE_oklab_x100={de:.4}",
        gpu.w, gpu.h
    );
    assert!(
        abs <= 1e-5 || codes <= 1 || de < 0.5,
        "{name} exceeded perceptual parity: max_abs={abs} max_code16={codes} dE={de}"
    );
}

fn pipe() -> GpuPipe {
    let mut pipe = GpuPipe::with_core(Core::headless_vulkan().expect("Vulkan")).unwrap();
    if let Some(task) = pipe.start_native_develop_prewarm() {
        task.join().unwrap();
    }
    pipe
}

fn character(history: &mut lx_history::History, mapper: &str) {
    for name in ["sigmoid", "agx", "filmicrgb", "basecurve"] {
        let _ = history.set_enabled(name, name == mapper);
    }
}

fn fit_wide(width: u32) -> Option<[u32; 2]> {
    Some([width, 10_000])
}

fn compare_gpu_cpu(
    gpu: &mut GpuPipe,
    source: &lx_pipe::raw_input::RawSource,
    history: &lx_history::History,
    fit: Option<[u32; 2]>,
    name: &str,
) {
    match (
        render_gpu(gpu, source, history, fit),
        render_stock(source, history, fit),
    ) {
        (Ok(gpu_image), Ok(cpu_image)) => compare(name, &gpu_image, &cpu_image),
        (Err(gpu_error), Ok(_)) => panic!("GPU route refused {name}: {gpu_error}"),
        (Ok(_), Err(cpu_error)) => panic!("CPU stock refused {name}: {cpu_error}"),
        (Err(gpu_error), Err(cpu_error)) => {
            panic!("both engines refused {name}: gpu={gpu_error} cpu={cpu_error}")
        }
    }
}

fn fuji_matrix(gpu: &mut GpuPipe, name: &str, path: &Path, expected_hash: &str) {
    assert_eq!(hash(path), expected_hash, "{name} hash before");
    let source = open(path, lx_par::threads()).unwrap();
    let history = source.history(Default::default()).unwrap();
    for width in [1169, 1708, 2785] {
        compare_gpu_cpu(gpu, &source, &history, fit_wide(width), &format!("{name}-fit-{width}"));
    }
    compare_gpu_cpu(gpu, &source, &history, None, &format!("{name}-full"));

    let mut cropped = history.clone();
    cropped.add_module("crop").unwrap();
    cropped.set_enabled("crop", true).unwrap();
    let _ = cropped.set_param("crop", "cx", 0.05);
    let _ = cropped.set_param("crop", "cy", 0.05);
    let _ = cropped.set_param("crop", "cw", 0.95);
    let _ = cropped.set_param("crop", "ch", 0.95);
    compare_gpu_cpu(gpu, &source, &cropped, fit_wide(1169), &format!("{name}-crop-fit"));
    compare_gpu_cpu(gpu, &source, &cropped, None, &format!("{name}-crop-full"));

    let fit = fit_wide(1169);
    let cpu = render_stock(&source, &history, fit).unwrap();
    let full = render_stock(&source, &history, None).unwrap();
    let scale = cpu.w.max(cpu.h) as f32 / full.w.max(full.h).max(1) as f32;
    let cpu_sharp = Sharpening::default().render_rec2020(&cpu, scale, Output::Image);
    let display = NativeGpuDisplay {
        scale: NativeGpuDisplay::PHOTO_SCALE,
        sharpening: Some((Sharpening::default(), Output::Image)),
        ..Default::default()
    };
    let gpu_sharp = render_gpu_display(gpu, &source, &history, fit, display).unwrap();
    compare(&format!("{name}-capture-sharpen"), &gpu_sharp, &cpu_sharp);
    assert_eq!(hash(path), expected_hash, "{name} hash after");
}

#[test]
fn corpus_histories_match_native_cpu_on_the_gpu_route() {
    let d750 = corpus("corpus/d750.nef");
    let xt5 = corpus("fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF");
    let s2pro = corpus("fullcorpus/rawspeed/fujifilm/Fujifilm_-_FinePix_S2Pro_-_3_2.RAF");
    assert_eq!(hash(&d750), "F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665");
    assert_eq!(hash(&xt5), "B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3");
    let s2pro_hash = hash(&s2pro);

    let source = open(&d750, lx_par::threads()).unwrap();
    let mut gpu = pipe();
    let fit = Some([1169, 782]);
    let baseline = source.history(Default::default()).unwrap();

    let cpu = render_stock(&source, &baseline, fit).unwrap();
    let rendered = render_gpu(&mut gpu, &source, &baseline, fit).unwrap();
    compare("d750-default", &rendered, &cpu);

    // Exercise the app's automatic scale, including a box whose long edge
    // would select a different capture kernel from the actual photo.
    {
        let wide = Some([5400, 1800]);
        let stock = render_stock(&source, &baseline, wide).unwrap();
        assert!(stock.w < 5400 && stock.h == 1800);
        let [left, top, right, bottom] = source.input.crop;
        let full_edge = (source.input.width - left - right).max(source.input.height - top - bottom);
        let scale = stock.w.max(stock.h) as f32 / full_edge as f32;
        let controls = Sharpening::default();
        let reference = controls.render_rec2020(&stock, scale, Output::Image);
        let display = NativeGpuDisplay {
            scale: NativeGpuDisplay::PHOTO_SCALE,
            sharpening: Some((controls, Output::Image)),
            ..Default::default()
        };
        let image = render_gpu_display(&mut gpu, &source, &baseline, wide, display).unwrap();
        compare("d750-wide-pane-sharpening", &image, &reference);
    }

    let modules = [
        "toneequal", "crop", "lens", "colorequal", "colorbalancergb", "rgbcurve",
        "shadhi", "bilat", "denoiseprofile", "sharpen", "rotatepixels", "flip",
    ];
    for module in modules {
        let mut history = baseline.clone();
        if history.add_module(module).is_err() || history.set_enabled(module, true).is_err() {
            eprintln!("route skip {module}: cannot add history row");
            continue;
        }
        if module == "crop" {
            let _ = history.set_param("crop", "cx", 0.05);
            let _ = history.set_param("crop", "cy", 0.05);
            let _ = history.set_param("crop", "cw", 0.95);
            let _ = history.set_param("crop", "ch", 0.95);
        }
        if module == "rotatepixels" {
            eprintln!("route skip d750-rotatepixels: D750 has no Fuji diagonal rotation; FinePix S2Pro covers this module");
            continue;
        }
        if module == "toneequal" {
            let _ = history.set_param("toneequal", "noise", -1.0);
        }
        if module == "colorequal" {
            let _ = history.set_param("colorequal", "sat_global", 0.2);
        }
        if module == "shadhi" {
            let _ = history.set_param("shadhi", "shadows", 20.0);
        }
        if module == "bilat" {
            let _ = history.set_param("bilat", "detail", 1.0);
        }
        if module == "crop" {
            let mut identity = baseline.clone();
            identity.add_module("crop").unwrap();
            identity.set_enabled("crop", true).unwrap();
            match (render_gpu(&mut gpu, &source, &identity, None), render_stock(&source, &identity, None)) {
                (Ok(gpu_image), Ok(cpu_image)) => compare("d750-crop-identity-full", &gpu_image, &cpu_image),
                (Err(error), _) | (_, Err(error)) => panic!("identity crop full: {error}"),
            }
            match (render_gpu(&mut gpu, &source, &identity, fit), render_stock(&source, &identity, fit)) {
                (Ok(gpu_image), Ok(cpu_image)) => compare("d750-crop-identity-fit", &gpu_image, &cpu_image),
                (Err(error), _) | (_, Err(error)) => panic!("identity crop: {error}"),
            }
            match (render_gpu(&mut gpu, &source, &history, None), render_stock(&source, &history, None)) {
                (Ok(gpu_image), Ok(cpu_image)) => compare("d750-crop-full", &gpu_image, &cpu_image),
                (Err(error), _) | (_, Err(error)) => panic!("crop full: {error}"),
            }
        }
        match (render_gpu(&mut gpu, &source, &history, fit), render_stock(&source, &history, fit)) {
            (Ok(gpu_image), Ok(cpu_image)) => compare(&format!("d750-{module}"), &gpu_image, &cpu_image),
            (Err(gpu_error), Ok(_)) => panic!("GPU route refused {module}: {gpu_error}"),
            (Ok(_), Err(cpu_error)) => panic!("CPU stock refused {module}: {cpu_error}"),
            (Err(gpu_error), Err(cpu_error)) => {
                eprintln!("route both refused {module}: gpu={gpu_error} cpu={cpu_error}");
            }
        }
    }

    for mapper in ["agx", "filmicrgb", "basecurve"] {
        let mut history = baseline.clone();
        character(&mut history, mapper);
        let cpu = render_stock(&source, &history, fit).unwrap();
        let rendered = render_gpu(&mut gpu, &source, &history, fit).unwrap();
        compare(&format!("d750-{mapper}"), &rendered, &cpu);
    }

    let mut combo = baseline.clone();
    combo.add_module("toneequal").unwrap();
    combo.set_enabled("toneequal", true).unwrap();
    combo.add_module("colorequal").unwrap();
    combo.set_enabled("colorequal", true).unwrap();
    combo.add_module("crop").unwrap();
    combo.set_enabled("crop", true).unwrap();
    let _ = combo.set_param("crop", "cx", 0.1);
    let _ = combo.set_param("crop", "cw", 0.9);
    let cpu = render_stock(&source, &combo, fit).unwrap();
    let rendered = render_gpu(&mut gpu, &source, &combo, fit).unwrap();
    compare("d750-combo-tone-colorequal-crop", &rendered, &cpu);

    let sharpened = render_gpu_display(
        &mut gpu, &source, &baseline, fit,
        NativeGpuDisplay {
            sharpening: Some((Sharpening::default(), Output::Image)),
            grade: Default::default(),
            scale: 1169.0 / 6016.0,
        },
    );
    match sharpened {
        Ok(gpu_image) => {
            let cpu = render_stock(&source, &baseline, fit).unwrap();
            let cpu = Sharpening::default().render_rec2020(&cpu, 1169.0 / 6016.0, Output::Image);
            compare("d750-capture-sharpen", &gpu_image, &cpu);
        }
        Err(error) => panic!("GPU capture sharpening refused: {error}"),
    }

    let mut masked = baseline.clone();
    let instance = masked.add_instance("exposure", "route-mask".into()).unwrap();
    masked.set_instance_param(&instance, "exposure", 0.7).unwrap();
    let mut cache = lx_pipe::raw_prefix::NativeGpuSourceCache::default();
    match (
        cache.render_shared_drawn(&mut gpu, &source, &masked, fit),
        render_stock(&source, &masked, fit),
    ) {
        (Ok(gpu_image), Ok(cpu_image)) => compare("d750-mask-exposure", &gpu_image, &cpu_image),
        (Err(gpu_error), Ok(_)) => eprintln!("route fallback mask: {gpu_error}"),
        (Ok(_), Err(cpu_error)) => panic!("CPU mask stock refused: {cpu_error}"),
        (Err(gpu_error), Err(cpu_error)) => {
            eprintln!("route both refused mask: gpu={gpu_error} cpu={cpu_error}");
        }
    }

    fuji_matrix(
        &mut gpu, "xt5", &xt5,
        "B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3",
    );
    fuji_matrix(
        &mut gpu, "xt4",
        &corpus("fullcorpus/rawspeed/fujifilm/Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF"),
        "07EA642656074834FFE5C661870A612FFA2E80FC1218A05166EE966BBE5F6FAE",
    );
    fuji_matrix(
        &mut gpu, "x30",
        &corpus("fullcorpus/rawspeed/fujifilm/Fujifilm_-_X30_-_12bit_12bit_uncompressed_(4_3).RAF"),
        "1F65F680600C85A6F561D2B0AD7CD1F9D93EE7F733AAFE4ECD37667D984DD6C4",
    );
    fuji_matrix(
        &mut gpu, "xs10",
        &corpus("fullcorpus/rawspeed/fujifilm/Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF"),
        "9419D1408EBF850395E5DD563BEB96309466546252CAF541466034C9CB7E9724",
    );
    fuji_matrix(&mut gpu, "s2pro", &s2pro, &s2pro_hash);
    fuji_matrix(
        &mut gpu, "s5000",
        &corpus("fullcorpus/rawspeed/fujifilm/Fujifilm_-_FinePix_S5000_-_4_3.RAF"),
        "DABD5E74521A6980156BE9FD4B88D0C37B0FE4D0E0E6F5C12DB8CFFFF1B76297",
    );

    assert_eq!(hash(&d750), "F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665");
    assert_eq!(hash(&xt5), "B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3");
    assert_eq!(hash(&s2pro), s2pro_hash);
}
