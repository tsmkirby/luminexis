use lx_pipe::gpu::GpuPipe;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

fn floats(path: &Path) -> Vec<f32> {
    fs::read(path)
        .unwrap()
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
        .collect()
}

#[test]
fn presence_twins_against_shipped_opencl() {
    let dir = PathBuf::from(std::env::var_os("P534_ORACLE_DIR").expect(
        "set P534_ORACLE_DIR to captures from tools/module_oracle/p534_capture.py --opencl",
    ));
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let mut failures = Vec::new();
    for (name, w, h, scale, fw, fh) in [
        ("atrous-curves", 67, 53, 1.0, 257, 191),
        ("atrous-fit", 49, 33, 0.25, 257, 191),
        ("atrous-tiny", 5, 3, 1.0, 5, 3),
        ("hazeremoval-adaptive", 67, 53, 0.25, 257, 191),
        ("hazeremoval-legacy", 67, 53, 0.25, 257, 191),
        ("hazeremoval-tiles", 529, 41, 1.0, 529, 41),
    ] {
        let stem = dir.join(name);
        let input = floats(&stem.with_extension("in.f32"));
        let expected = floats(&stem.with_extension("opencl.f32"));
        let blob = fs::read(stem.with_extension("params")).unwrap();
        let mut run = || {
            if name.starts_with("atrous") {
                let frame = lx_op_atrous::Frame {
                    width: w,
                    height: h,
                    full_width: fw,
                    full_height: fh,
                    scale,
                    input_scale: 1.0,
                };
                let params = lx_op_atrous::Params::from_history(2, &blob).unwrap();
                pipe.eval_atrous(&input, &params, frame).unwrap()
            } else {
                let params = lx_op_hazeremoval::Params::from_history(3, &blob).unwrap();
                pipe.eval_hazeremoval(&input, w as u32, h as u32, params, scale, 1.0)
                    .unwrap()
            }
        };
        let _cold = run();
        let time = Instant::now();
        let actual = run();
        let elapsed = time.elapsed();
        assert_eq!(actual.len(), expected.len());
        let max = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| {
                let err = (a - b).abs();
                assert!(err.is_finite(), "{name}: nonfinite values {a} and {b}");
                err
            })
            .fold(0.0, f32::max);
        eprintln!(
            "{name}, {} lanes, max abs {max:e}, upload + compute + readback {:.3} ms",
            actual.len(),
            elapsed.as_secs_f64() * 1e3
        );
        if max > 1e-5 {
            failures.push(format!("{name}: max abs {max:e} exceeds 1e-5"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn develop_presence_twins_match_cpu_across_strength_changes() {
    let dir = PathBuf::from(std::env::var_os("P534_ORACLE_DIR").expect("Presence oracle captures"));
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for (name, w, h, scale, fw, fh) in [
        ("atrous-curves", 67, 53, 1.0, 257, 191),
        ("atrous-fit", 49, 33, 0.25, 257, 191),
        ("hazeremoval-adaptive", 67, 53, 0.25, 257, 191),
        ("hazeremoval-legacy", 67, 53, 0.25, 257, 191),
        ("hazeremoval-tiles", 529, 41, 1.0, 529, 41),
    ] {
        let stem = dir.join(name);
        let mut input = floats(&stem.with_extension("in.f32"));
        let blob = fs::read(stem.with_extension("params")).unwrap();
        for edit in 0..3 {
            if edit == 2 {
                // Same geometry and new upstream pixels must invalidate the cache.
                input[0] *= 0.5;
            }
            let mut expected = vec![0.0; input.len()];
            let actual = if name.starts_with("atrous") {
                let frame = lx_op_atrous::Frame {
                    width: w,
                    height: h,
                    full_width: fw,
                    full_height: fh,
                    scale,
                    input_scale: 1.0,
                };
                let mut params = lx_op_atrous::Params::from_history(2, &blob).unwrap();
                if edit != 0 {
                    params.y[0][2] += 0.2;
                }
                lx_op_atrous::process(&input, &mut expected, &params, frame);
                pipe.develop_atrous(&input, &params, frame).unwrap()
            } else {
                let mut params = lx_op_hazeremoval::Params::from_history(3, &blob).unwrap();
                if edit != 0 {
                    params.strength *= -0.5;
                }
                lx_op_hazeremoval::process_exact(&input, &mut expected, w, h, params, scale, 1.0);
                pipe.develop_hazeremoval(&input, [w as u32, h as u32], params, scale)
                    .unwrap()
            };
            assert_eq!(actual.len(), expected.len());
            let mut max = 0.0f32;
            for (gpu, cpu) in actual.into_iter().zip(expected) {
                let error = (gpu - cpu).abs();
                assert!(error.is_finite(), "{name} edit {edit}");
                max = max.max(error);
            }
            eprintln!("{name} edit {edit}: CPU max abs {max:e}");
            assert!(max <= 1e-5, "{name} edit {edit}: CPU max abs {max:e}");
        }
    }
    let (w, h) = (81, 59);
    let input = floats(&dir.join("hazeremoval-tiles.in.f32"))[..w * h * 4]
        .chunks_exact(4)
        .flat_map(|p| [p[0] * 60.0, p[1] * 20.0, p[2] * 20.0, p[3]])
        .collect::<Vec<_>>();
    for detail in [0.6, -0.6] {
        let params = lx_op_bilat::Params {
            mode: lx_op_bilat::Mode::LocalLaplacian,
            sigma_r: 0.5,
            sigma_s: 0.5,
            detail,
            midtone: 0.35,
        };
        let mut expected = input.clone();
        lx_op_bilat::process_single_thread_reference(
            &input,
            &mut expected,
            w,
            h,
            &params,
            1.0,
            1.0,
        );
        let actual = pipe
            .develop_clarity(&input, [w as u32, h as u32], &params, 1.0)
            .unwrap();
        assert_eq!(actual.len(), expected.len());
        for (gpu, cpu) in actual.into_iter().zip(expected) {
            assert!(
                (gpu - cpu).abs() <= 1e-5,
                "Clarity {detail}: GPU {gpu}, CPU {cpu}"
            );
        }
    }
}

/// Texture and Dehaze on sides past 8,192 px, where Texture keeps one detail
/// plane and Dehaze submits each row of tiles on its own. Needs no captures.
#[test]
fn develop_presence_matches_the_cpu_on_long_sides() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for (w, h) in [(8_193_usize, 41_usize), (11_648, 67), (59, 11_648), (8_288, 1_061)] {
        let rgb: Vec<f32> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let noise = ((i as u32).wrapping_mul(2_654_435_761) >> 16) as f32 / 65_535.0;
                let base = 0.1 + 0.6 * (x + y) as f32 / (w + h) as f32;
                let edge = if (x / 131 + y / 47) % 2 == 0 { 0.2 } else { 0.0 };
                [base + edge + 0.02 * noise, base + 0.5 * edge, 0.9 * base + 0.03 * noise, noise]
            })
            .collect();
        let compare = |name: &str, gpu: Vec<f32>, cpu: Vec<f32>| {
            assert_eq!(gpu.len(), cpu.len());
            let mut worst = (0.0_f32, 0);
            for (i, (gpu, cpu)) in gpu.iter().zip(&cpu).enumerate() {
                let error = (gpu - cpu).abs();
                assert!(error.is_finite(), "{name} {w}x{h} at {i}");
                if error > worst.0 {
                    worst = (error, i);
                }
            }
            eprintln!("{name} {w}x{h}: CPU max abs {:e} at {}", worst.0, worst.1);
            assert!(worst.0 <= 1e-5, "{name} {w}x{h}: {:e} at {}", worst.0, worst.1);
        };

        let params = lx_op_hazeremoval::Params {
            strength: 0.4,
            distance: 0.2,
            compatibility_mode: false,
            adaptive: true,
        };
        let mut cpu = vec![0.0; rgb.len()];
        lx_op_hazeremoval::process_exact(&rgb, &mut cpu, w, h, params, 1.0, 1.0);
        let gpu = pipe.develop_hazeremoval(&rgb, [w as u32, h as u32], params, 1.0).unwrap();
        compare("Dehaze", gpu, cpu);

        let lab: Vec<f32> = rgb
            .chunks_exact(4)
            .flat_map(|p| [p[0] * 60.0, p[1] * 20.0, p[2] * 20.0, p[3]])
            .collect();
        let frame = lx_op_atrous::Frame {
            width: w,
            height: h,
            full_width: w,
            full_height: h,
            scale: 1.0,
            input_scale: 1.0,
        };
        let mut params = lx_op_atrous::Params::default();
        params.y[0][2] = 0.8;
        params.y[0][4] = 0.7;
        assert!(lx_op_atrous::bands(&params, frame).len() > 1);
        // The second strength runs without a wavelet cache to start from.
        for strength in [0.8, 0.3] {
            params.y[0][2] = strength;
            let mut cpu = vec![0.0; lab.len()];
            lx_op_atrous::process(&lab, &mut cpu, &params, frame);
            let gpu = pipe.develop_atrous(&lab, &params, frame).unwrap();
            compare("Texture", gpu, cpu);
        }
    }
}
