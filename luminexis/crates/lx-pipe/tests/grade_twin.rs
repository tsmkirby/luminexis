use lx_grade::{GradeV1, Handle};

#[test]
fn grade_wgsl_validates_without_device() {
    let source = include_str!("../src/gpu/grade.wgsl");
    let module = naga::front::wgsl::parse_str(source).expect("valid WGSL");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("valid grading shader");
}

#[test]
#[ignore = "explicit GPU safety probe, one tiny tile"]
fn grade_tiny_gpu_gate() {
    let mut pipe = lx_pipe::gpu::GpuPipe::new().unwrap();
    let input: Vec<f32> = (0..64)
        .flat_map(|i| {
            let x = i as f32 / 64.0;
            [x, x * 0.8, x * 0.6, 1.0]
        })
        .collect();
    for grade in [
        GradeV1::default(),
        GradeV1 {
            handles: [
                Handle {
                    hue: 120.0,
                    radius: 0.5,
                    luminance: 0.0,
                },
                Handle {
                    hue: 240.0,
                    radius: 0.5,
                    luminance: 0.0,
                },
                Handle {
                    hue: 30.0,
                    radius: 0.5,
                    luminance: 0.0,
                },
            ],
            ..Default::default()
        },
    ] {
        let mut cpu = vec![0.0; input.len()];
        lx_grade::process(&input, &mut cpu, &grade);
        let (gpu, time, longest) = pipe.eval_grade_timed(&input, 8, 8, &grade).unwrap();
        let mut maximum = 0.0f32;
        for (a, b) in cpu.iter().zip(gpu) {
            assert!(a.is_finite() && b.is_finite());
            maximum = maximum.max((a - b).abs());
            if grade.is_identity() {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }
        eprintln!("grade max abs = {maximum:e}, GPU {time:?}, longest wait {longest:?}");
        assert!(maximum <= 1e-5, "max abs: {maximum:e}");
    }
}


#[test]
#[ignore = "explicit GPU safety gate; run tiny, then fit, then full"]
fn grade_fixture_gpu_gate() {
    use std::io::Read;
    use std::time::Instant;
    let (width, height) = match std::env::var("LX_GRADE_GPU_SIZE").as_deref() {
        Ok("fit") => (1600, 1066),
        Ok("full") => (5976, 3984),
        _ => panic!("select fit or full explicitly after the smaller probe passes"),
    };
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/fixtures/filmicrgb/leica_m10__enable_highlight_reconstruction-1_full.in.f32");
    let (full_w, full_h) = (5976usize, 3984usize);
    let mut full = vec![0.0f32; full_w * full_h * 4];
    std::fs::File::open(fixture).unwrap().read_exact(bytemuck::cast_slice_mut(&mut full)).unwrap();
    let input = if width == full_w as u32 {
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
    };
    let grade = GradeV1 {
        handles: [
            Handle { hue: 120.0, radius: 0.5, luminance: 0.0 },
            Handle { hue: 240.0, radius: 0.5, luminance: 0.0 },
            Handle { hue: 30.0, radius: 0.5, luminance: 0.0 },
        ],
        ..Default::default()
    };
    for grade in [grade, GradeV1 { crossovers: lx_grade::Crossovers::from_controls(90., 65.), ..grade }] {
        let mut cpu = vec![0.0; input.len()];
        lx_grade::process(&input, &mut cpu, &grade);
        let mut pipe = lx_pipe::gpu::GpuPipe::new().unwrap();
        let start = Instant::now();
        let (gpu, stage, longest) = pipe.eval_grade_timed(&input, width, height, &grade).unwrap();
        let wall = start.elapsed();
        let mut maximum = 0.0f32;
        let mut worst = 0;
        for (index, (a, b)) in cpu.iter().zip(gpu.iter()).enumerate() {
            assert!(a.is_finite() && b.is_finite(), "nonfinite lane {index}");
            let error = (a - b).abs();
            if error > maximum {
                maximum = error;
                worst = index;
            }
        }
        eprintln!("{width}x{height}: max abs {maximum:e} at lane {worst}, GPU {stage:?}, wall {wall:?}, longest submission wait {longest:?}");
        eprintln!("worst input {:?}, CPU {}, GPU {}", &input[worst / 4 * 4..worst / 4 * 4 + 4], cpu[worst], gpu[worst]);
        assert!(maximum <= 1e-5, "max abs: {maximum:e}");
    }
}

#[test]
fn tone_curve_gpu() {
    use lx_grade::curve::Handling;
    let Ok(mut pipe) = lx_pipe::gpu::GpuPipe::new() else {
        eprintln!("no GPU adapter");
        return;
    };
    let input: Vec<_> = (0..127*97).flat_map(|i| {
        let x = i as f32 / 12000.;
        [x, (x * 71.).fract(), 1.05 - x, 0.75]
    }).collect();
    for handling in [Handling::Natural, Handling::PerChannel, Handling::LuminanceOnly] {
        let mut grade = GradeV1::default();
        grade.curve.handling = handling;
        grade.curve.parametric.highlights = -60.;
        for i in 0..6 {
            grade.curve.points[i].add([0.5, 0.6]).unwrap();
        }
        let mut cpu = vec![0.; input.len()];
        lx_grade::process(&input, &mut cpu, &grade);
        let gpu = pipe.eval_grade(&input, 127, 97, &grade).unwrap();
        let max = cpu.iter().zip(gpu).map(|(a,b)| (a-b).abs()).fold(0f32, f32::max);
        eprintln!("{handling:?} max {max:e}");
        assert!(max <= 1e-5);
    }
}
