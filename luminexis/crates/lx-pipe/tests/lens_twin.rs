use lx_lensfun::Database;
use lx_op_lens::{
    ImageMetadata, Interpolator, LensCorrection, LensParams, Method, Pipe, Roi, VignetteDisplay,
    embedded::{DngCorrection, EmbeddedCorrection},
};
use lx_pipe::gpu::{GpuPipe, Stage};
use std::sync::Arc;

const GATE: f32 = 1e-5;

#[path = "../examples/lens_raw/mod.rs"]
mod lens_raw;

fn check(cpu: &[f32], gpu: &[f32], label: &str) {
    assert_eq!(cpu.len(), gpu.len());
    let mut max = 0.0f32;
    let mut different = 0;
    let mut index = 0;
    for (i, (&a, &b)) in cpu.iter().zip(gpu).enumerate() {
        if a.to_bits() != b.to_bits() {
            different += 1;
            let error = (a - b).abs();
            assert!(error.is_finite(), "{label} at {i}: {a} versus {b}");
            if error > max {
                max = error;
                index = i;
            }
        }
    }
    assert!(
        max <= GATE,
        "{label}: max {max:e} at {index}: CPU {} GPU {}",
        cpu[index],
        gpu[index]
    );
    eprintln!(
        "{label}: {different}/{} changed words, max {max:e}",
        cpu.len()
    );
}

fn database() -> Database {
    let mut db = Database::default();
    db.load_data(r#"<lensdatabase version="1">
      <mount><name>Test Mount</name></mount>
      <camera><maker>Test Maker</maker><model>Test Camera</model><mount>Test Mount</mount><cropfactor>1</cropfactor></camera>
      <lens><maker>Test Maker</maker><model>Test Lens 35mm</model><mount>Test Mount</mount><cropfactor>1</cropfactor>
        <calibration>
          <distortion model="ptlens" focal="35" a="0.02" b="-0.03" c="0.01"/>
          <tca model="linear" focal="35" kr="1.004" kb="0.996"/>
          <vignetting model="pa" focal="35" aperture="4" distance="1000" k1="-0.2" k2="0.02" k3="-0.01"/>
        </calibration>
      </lens>
    </lensdatabase>"#).unwrap();
    db
}

fn metadata() -> EmbeddedCorrection {
    EmbeddedCorrection::Dng(DngCorrection {
        planes: 3,
        warp: [
            [1.003, -0.04, 0.008, 0.001, 0.0, 0.0],
            [1.0, -0.04, 0.01, 0.001, 0.0, 0.0],
            [0.997, -0.04, 0.012, 0.001, 0.0, 0.0],
        ],
        vignetting: [-0.18, 0.01, 0.001, 0.0001, 0.0],
        has_warp: true,
        has_vignette: true,
        ..Default::default()
    })
}

fn image_metadata(size: [i32; 2]) -> ImageMetadata<'static> {
    ImageMetadata {
        maker: "Test Maker",
        model: "Test Camera",
        lens: "Test Lens 35mm",
        crop: 1.0,
        focal: 35.0,
        aperture: 4.0,
        focus_distance: 0.0,
        monochrome: false,
        processed_size: size,
    }
}

#[test]
fn lens_methods_interpolators_and_roi() {
    let mut gpu = GpuPipe::new().expect("headless wgpu device");
    let db = database();
    let record = metadata();
    let dimensions = [73, 53];
    let roi_in = Roi::new(1, 3, 70, 49, 1.0);
    let pixels: Vec<_> = (0..roi_in.samples() * 4)
        .map(|i| (i.wrapping_mul(1297) % 811) as f32 / 811.0 - 0.125)
        .collect();
    let mut defaults = LensParams::default();
    defaults.reload_defaults(&db, image_metadata(dimensions), None);
    for (method, reverse, version) in [
        (Method::Lensfun, 0, 1),
        (Method::Lensfun, 1, 1),
        (Method::EmbeddedMetadata, 0, 0),
        (Method::EmbeddedMetadata, 0, 1),
        (Method::OnlyVignette, 0, 1),
    ] {
        let mut params = defaults.clone();
        params.has_been_set = 1;
        params.method = method as i32;
        params.inverse = reverse;
        params.metadata_version = version;
        params.vignette.strength = 0.25;
        let mut lens = LensCorrection::default();
        lens.commit(
            &db,
            &params,
            &mut defaults,
            Some(&record),
            dimensions,
            false,
        );
        if method == Method::Lensfun {
            assert_eq!(lens.available_corrections(dimensions, false).bits(), 7);
        }
        for interpolation in [
            Interpolator::Bilinear,
            Interpolator::Bicubic,
            Interpolator::Lanczos2,
            Interpolator::Lanczos3,
        ] {
            for (mask_display, request) in [
                (0, VignetteDisplay::default()),
                (
                    1,
                    VignetteDisplay {
                        mask: true,
                        full_pipe: true,
                    },
                ),
                (128, VignetteDisplay::default()),
            ] {
                let pipe = Pipe {
                    dimensions,
                    interpolation,
                    monochrome: false,
                    mask_display,
                };
                let roi = Roi::new(0, 1, 65, 45, 1.0);
                let mut cpu = vec![0.0; roi.samples() * 4];
                lens.process(pipe, request, 4, &pixels, roi_in, &mut cpu, roi)
                    .unwrap();
                let out = gpu
                    .eval_lens(&pixels, &lens, pipe, request, roi_in, roi)
                    .unwrap();
                check(
                    &cpu,
                    &out,
                    &format!(
                        "{method:?} reverse={reverse} v={version}, {interpolation:?}, mask {mask_display}"
                    ),
                );
                let top = Roi::new(roi.x, roi.y, roi.width, 17, 1.0);
                let bottom = Roi::new(
                    roi.x,
                    roi.y + top.height,
                    roi.width,
                    roi.height - top.height,
                    1.0,
                );
                if method != Method::Lensfun || mask_display != 128 {
                    let mut tiles = gpu
                        .eval_lens(&pixels, &lens, pipe, request, roi_in, top)
                        .unwrap();
                    tiles.extend(
                        gpu.eval_lens(&pixels, &lens, pipe, request, roi_in, bottom)
                            .unwrap(),
                    );
                    assert_eq!(tiles, out, "row tile seam");
                }
            }
        }
    }
}

#[test]
fn lens_reflects_tiny_scaled_border() {
    let mut gpu = GpuPipe::new().expect("headless wgpu device");
    let record = metadata();
    let mut defaults = LensParams::default();
    let params = LensParams {
        method: Method::EmbeddedMetadata as i32,
        metadata_version: 1,
        has_been_set: 1,
        ..Default::default()
    };
    let dimensions = [32, 24];
    let mut lens = LensCorrection::default();
    lens.commit(
        &database(),
        &params,
        &mut defaults,
        Some(&record),
        dimensions,
        false,
    );
    let input = Roi::new(6, 4, 2, 3, 0.5);
    let output = Roi::new(5, 3, 4, 5, 0.5);
    let pixels: Vec<_> = (0..input.samples() * 4).map(|i| i as f32 / 32.0).collect();
    let pipe = Pipe {
        dimensions,
        interpolation: Interpolator::Lanczos3,
        monochrome: true,
        mask_display: 128,
    };
    let display = VignetteDisplay::default();
    let mut cpu = vec![0.0; output.samples() * 4];
    lens.process(pipe, display, 4, &pixels, input, &mut cpu, output)
        .unwrap();
    let device = gpu
        .eval_lens(&pixels, &lens, pipe, display, input, output)
        .unwrap();
    check(&cpu, &device, "tiny scaled border");
}

#[test]
fn native_lens_defaults_history_and_order() {
    let mut gpu = GpuPipe::new().expect("headless wgpu device");
    let [w, h] = [143, 127];
    let input: Vec<_> = (0..w * h)
        .map(|i| (23 + i * 29 % 389) as f32 / 500.0)
        .collect();
    gpu.upload_native_bayer(
        &input,
        w as u32,
        h as u32,
        0x9494_9494,
        1.0,
        Default::default(),
    )
    .unwrap();
    gpu.run().unwrap();
    let baseline = gpu.read_display().unwrap();
    let db = Arc::new(database());
    let image = image_metadata([w, h]);
    assert_eq!(
        gpu.set_native_lens_metadata(db.clone(), image, None)
            .unwrap(),
        Method::Lensfun
    );
    let report = gpu.run().unwrap();
    let at = report
        .stages
        .iter()
        .position(|stage| *stage == Stage::Lens)
        .unwrap();
    assert_eq!(
        &report.stages[(at - 1)..=(at + 1)],
        &[Stage::Demosaic, Stage::Lens, Stage::Flip]
    );
    assert_ne!(gpu.read_display().unwrap(), baseline);
    assert_eq!(
        gpu.set_native_lens_metadata(db, image, Some(metadata()))
            .unwrap(),
        Method::EmbeddedMetadata
    );
    gpu.run().unwrap();
    let embedded = gpu.read_display().unwrap();
    assert_ne!(embedded, baseline);

    let mut params = LensParams {
        method: Method::OnlyVignette as i32,
        has_been_set: 1,
        ..Default::default()
    };
    params.vignette.strength = 0.6;
    let bytes = params.to_bytes();
    gpu.set_native_lens_module(Some((10, &bytes)), true)
        .unwrap();
    gpu.run().unwrap();
    let manual = gpu.read_display().unwrap();
    assert_ne!(manual, baseline);
    assert_ne!(manual, embedded);
    gpu.set_native_lens_module(Some((10, &bytes)), true)
        .unwrap();
    assert!(gpu.run().unwrap().stages.is_empty());
    gpu.set_native_lens_module(None, false).unwrap();
    assert!(
        !gpu.run()
            .unwrap()
            .stage_gpu
            .iter()
            .any(|(stage, _)| *stage == Stage::Lens)
    );
    assert_eq!(gpu.read_display().unwrap(), baseline);
    assert_eq!(gpu.uploads(), 1);
}

#[test]
#[ignore = "full-resolution corpus needs the P4-86 linear PPMs and RAWs"]
fn lens_full_resolution_corpus() {
    let mut gpu = GpuPipe::new().expect("headless wgpu device");
    for case in lens_raw::CASES {
        let (pixels, mut lens, pipe, roi) = lens_raw::load(case);
        let mut cpu = vec![0.0; pixels.len()];
        lens.process(
            pipe,
            VignetteDisplay::default(),
            4,
            &pixels,
            roi,
            &mut cpu,
            roi,
        )
        .unwrap();
        let device = gpu
            .eval_lens(&pixels, &lens, pipe, VignetteDisplay::default(), roi, roi)
            .unwrap();
        check(&cpu, &device, case);
    }
}

#[test]
#[ignore = "full native graph on local high-resolution corpus RAWs"]
fn native_lens_full_raw_corpus() {
    use lx_pipe::gpu::{EncodeLut, NativeOptions, encode_rgba8};

    let mut db = Database::default();
    assert!(db.load_directory(lens_raw::root().join("bench/work/lensfun-db/version_1")));
    let db = Arc::new(db);
    let lut = EncodeLut::new();
    for case in ["nikon-z62", "fuji-xt5", "sony-a7r5"] {
        let path = lens_raw::raw_path(case);
        let raw = rawler::decode_file(&path).unwrap();
        let rawler::RawImageData::Integer(samples) = &raw.data else {
            panic!("{case} requires an integer mosaic");
        };
        assert_eq!(raw.cpp, 1);
        let black = &raw.blacklevel;
        let white = raw.whitelevel.0[0] as f32;
        let mosaic: Vec<_> = samples
            .iter()
            .enumerate()
            .map(|(i, &sample)| {
                let x = i % raw.width;
                let y = i / raw.width;
                let b = black.levels[y % black.height * black.width + x % black.width].as_f32();
                (f32::from(sample) - b) / (white - b)
            })
            .collect();
        let [w, h] = [raw.width as u32, raw.height as u32];
        let dimensions = [w as i32, h as i32];
        let full = Roi::new(0, 0, dimensions[0], dimensions[1], 1.0);
        let fit = Roi::new(0, 0, dimensions[0] / 8, dimensions[1] / 8, 0.125);
        let kernel = Interpolator::Lanczos3;
        let options = NativeOptions {
            finalscale: Some((fit, kernel)),
            ..Default::default()
        };
        let mut gpu = GpuPipe::new().expect("headless wgpu device");
        let cfa = &raw.camera.cfa;
        let rgb = if cfa.width == 6 {
            let xt = std::array::from_fn(|y| std::array::from_fn(|x| cfa.color_at(y, x) as u8));
            gpu.upload_native_xtrans(&mosaic, w, h, xt, options)
                .unwrap();
            gpu.eval_xtrans(&mosaic, w, h, &xt, Default::default())
                .unwrap()
        } else {
            let filters = (0..16).fold(0u32, |bits, i| {
                bits | (cfa.color_at(i / 2, i % 2) as u32) << (i * 2)
            });
            gpu.upload_native_bayer(&mosaic, w, h, filters, 1.0, options)
                .unwrap();
            gpu.eval_rcd(&mosaic, w, h, filters, 1.0).unwrap()
        };
        drop(mosaic);
        let (maker, model, name, focal, aperture, expected_method) = match case {
            "nikon-z62" => (
                "Nikon",
                "Nikon Z 6_2",
                "Nikkor Z 24-200mm f/4-6.3 VR",
                70.0,
                6.0,
                Method::Lensfun,
            ),
            "fuji-xt5" => (
                "Fujifilm",
                "X-T5",
                "XF18mmF2 R",
                18.0,
                4.0,
                Method::EmbeddedMetadata,
            ),
            _ => (
                "Sony",
                "ILCE-7RM5",
                "FE 50mm f/1.2 GM",
                50.0,
                1.2,
                Method::EmbeddedMetadata,
            ),
        };
        let image = ImageMetadata {
            maker,
            model,
            lens: name,
            focal,
            aperture,
            crop: 1.0,
            focus_distance: 0.0,
            processed_size: dimensions,
            monochrome: false,
        };
        assert_eq!(
            gpu.set_native_lens_source(db.clone(), image, &path)
                .unwrap(),
            expected_method
        );
        let report = gpu.run().unwrap();
        assert!(report.stages.contains(&Stage::Lens));
        let actual = gpu.read_display().unwrap();

        let record = lx_op_lens::embedded::extract_embedded(&path, Default::default()).unwrap();
        let mut defaults = LensParams::default();
        defaults.reload_defaults(&db, image, record.as_ref());
        let mut lens = LensCorrection::default();
        lens.commit(
            &db,
            &defaults.clone(),
            &mut defaults,
            record.as_ref(),
            dimensions,
            false,
        );
        assert_ne!(lens.available_corrections(dimensions, false).bits(), 0);
        let pipe = Pipe {
            dimensions,
            interpolation: Interpolator::Bicubic,
            monochrome: false,
            mask_display: 0,
        };
        let mut corrected = vec![0.0; rgb.len()];
        lens.process(
            pipe,
            VignetteDisplay::default(),
            4,
            &rgb,
            full,
            &mut corrected,
            full,
        )
        .unwrap();
        drop(rgb);
        let sigmoid = lx_op_sigmoid::commit_params(&lx_op_sigmoid::Params::default());
        let mapped = gpu.eval_sigmoid(&corrected, w, h, &sigmoid).unwrap();
        drop(corrected);
        let mut scaled = vec![0.0; fit.samples() * 4];
        lx_op_finalscale::process(
            kernel,
            lx_op_finalscale::Sampling::Plain,
            &mut scaled,
            &fit,
            &mapped,
            &full,
        )
        .unwrap();
        let mut expected = vec![0; scaled.len()];
        encode_rgba8(&scaled, &lut, &mut expected);
        assert_eq!(actual.len(), expected.len());
        let mut max = 0;
        let mut different = 0;
        for (&a, &b) in actual.iter().zip(&expected) {
            max = max.max(a.abs_diff(b));
            different += usize::from(a != b);
        }
        assert!(max <= 1, "{case} maximum display code difference: {max}");
        eprintln!(
            "{case} native {w}x{h}, {different}/{} changed display bytes, max {max}",
            expected.len()
        );
    }
}
