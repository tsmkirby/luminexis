use lx_grade::{GradeV1, Handle};
use lx_pipe::gpu::{encode_rgba8, EncodeLut, GpuPipe, Stage};

#[test]
#[ignore = "explicit GPU safety gate after the isolated probes pass"]
fn grade_persistent_graph_gpu_gate() {
    let input: Vec<f32> = (0..64)
        .flat_map(|i| {
            let x = 0.01 + i as f32 / 100.0;
            [x, x * 0.8, x * 0.6, 1.0]
        })
        .collect();
    let mut pipe = GpuPipe::new().unwrap();
    pipe.upload_rgba(&input, 8, 8).unwrap();
    pipe.run().unwrap();
    let baseline = pipe.read_display().unwrap();
    let mapped = pipe.read_sigmoid().unwrap();
    let mut grade = GradeV1::default();
    grade.handles[1] = Handle { hue: 90.0, radius: 0.5, luminance: 0.0 };
    pipe.set_grade(grade);
    let report = pipe.run().unwrap();
    assert_eq!(report.stages, [Stage::Agx, Stage::Filmic, Stage::Grade, Stage::Display]);
    let mut linear = vec![0.0; mapped.len()];
    lx_grade::process(&mapped, &mut linear, &grade);
    let mut expected = vec![0; mapped.len()];
    encode_rgba8(&linear, &EncodeLut::new(), &mut expected);
    let display = pipe.read_display().unwrap();
    assert_ne!(display, baseline);
    assert_eq!(display.len(), expected.len());
    assert!(display.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1));
    pipe.set_grade(GradeV1::default());
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), baseline);
    assert_eq!(pipe.uploads(), 1);
}

#[test]
#[ignore = "explicit tiny GPU gate for the app's mapped checkpoint"]
fn mapped_grade_gpu_gate() {
    let (w, h) = match std::env::var("LX_GRADE_GPU_SIZE").as_deref() {
        Ok("fit") => (1600, 1069),
        Ok("full") => (6016, 4021),
        _ => (8, 8),
    };
    let data: Vec<f32> = (0..w * h).flat_map(|i| {
        let x = 0.01 + (i % 64) as f32 / 100.0;
        [x, x * 0.8, x * 0.6, 0.0]
    }).collect();
    let image = lx_core::ImageF32::new(w, h, 4, data).unwrap();
    let mut pipe = GpuPipe::new().unwrap();
    pipe.upload_mapped_image(&image).unwrap();
    let mut grade = GradeV1::default();
    for radius in [0.0, 0.5, 1.0, 0.0, 0.75] {
        if radius == 0.75 {
            grade.crossovers = lx_grade::Crossovers::from_controls(85., -70.);
        }
        let start = std::time::Instant::now();
        grade.handles[1] = Handle { hue: 90.0, radius, luminance: 0.0 };
        pipe.set_grade(grade);
        let report = pipe.run().unwrap();
        let ready = start.elapsed();
        let start = std::time::Instant::now();
        let mut display = vec![0; image.data.len()];
        pipe.read_display_into(&mut display).unwrap();
        eprintln!("mapped {w}x{h} radius={radius}: GPU ready {ready:?}, GPU {:?}, readback {:?}", report.gpu_total, start.elapsed());
        let mut linear = vec![0.0; image.data.len()];
        lx_grade::process(&image.data, &mut linear, &grade);
        let mut expected = vec![0; image.data.len()];
        encode_rgba8(&linear, &EncodeLut::new(), &mut expected);
        assert!(display.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1));
        assert_eq!(pipe.uploads(), 1);
    }
}

#[test]
#[ignore = "explicit resident latency probe; run tiny, then fit, then full"]
fn grade_resident_latency() {
    use std::time::Instant;
    let (width, height) = match std::env::var("LX_GRADE_GPU_SIZE").as_deref() {
        Ok("tiny") => (8, 8),
        Ok("fit") => (1600, 1066),
        Ok("full") => (5976, 3984),
        _ => panic!("select tiny, fit or full"),
    };
    let input: Vec<f32> = if std::env::var_os("LX_GRADE_GPU_FIXTURE").is_some() {
        use std::io::Read;
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../ports/fixtures/filmicrgb/leica_m10__enable_highlight_reconstruction-1_full.in.f32");
        let (full_w, full_h) = (5976usize, 3984usize);
        let mut full = vec![0.0f32; full_w * full_h * 4];
        std::fs::File::open(fixture).unwrap().read_exact(bytemuck::cast_slice_mut(&mut full)).unwrap();
        if width as usize == full_w {
            full
        } else {
            let mut fit = Vec::with_capacity(width as usize * height as usize * 4);
            for y in 0..height as usize {
                for x in 0..width as usize {
                    let at = 4 * (y * full_h / height as usize * full_w + x * full_w / width as usize);
                    fit.extend_from_slice(&full[at..at + 4]);
                }
            }
            fit
        }
    } else {
        (0..width * height)
            .flat_map(|i| {
                let x = 0.01 + (i % 100) as f32 / 100.0;
                [x, x * 0.8, x * 0.6, 1.0]
            })
            .collect()
    };
    let mut pipe = GpuPipe::new().unwrap();
    pipe.upload_rgba(&input, width, height).unwrap();
    pipe.run().unwrap();
    let mapped = pipe.read_sigmoid().unwrap();
    let mut grade = GradeV1::default();
    for hue in [90.0, 120.0, 150.0, 180.0, 210.0] {
        let start = Instant::now();
        grade.handles[1] = Handle { hue, radius: 0.5, luminance: 0.0 };
        pipe.set_grade(grade);
        let report = pipe.run().unwrap();
        let ready = start.elapsed();
        eprintln!("resident {width}x{height} hue={hue}: ready {ready:?}, wall {:?}, GPU {:?}, stages {:?}", report.wall, report.gpu_total, report.stage_gpu);
        assert_eq!(pipe.uploads(), 1);
    }
    // The correctness readback is outside the timed wheel changes.
    let mut linear = vec![0.0; mapped.len()];
    lx_grade::process(&mapped, &mut linear, &grade);
    let mut expected = vec![0; mapped.len()];
    encode_rgba8(&linear, &EncodeLut::new(), &mut expected);
    let display = pipe.read_display().unwrap();
    assert_eq!(display.len(), expected.len());
    assert!(display.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1));
}
