use lx_pipe::gpu::GpuPipe;
use lx_pipe::sharpening::{Output, Sharpening};

fn scene(w: usize, h: usize) -> Vec<f32> {
    (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let grain = ((x * 17 + y * 11 + x * y) % 127) as f32 / 126.0;
            let luma = if x < w / 2 {
                10.0 + 5.0 * grain
            } else {
                65.0 + 8.0 * grain
            };
            [luma, 8.0, -9.0, grain]
        })
        .collect()
}

#[test]
fn develop_default_sharpens_fit_and_matches_gpu() {
    let (w, h) = (1600, 1067);
    let source = scene(w, h);
    let controls = Sharpening::default();
    // Owner decision, 2026-12-21 (P6-16).
    assert_eq!(
        controls,
        Sharpening { amount: 40.0, radius: 1.0, detail: 25.0, masking: 55.0 }
    );
    let start = std::time::Instant::now();
    let cpu = controls.render(&source, w, h, 0.35, Output::Image, None);
    let cpu_time = start.elapsed();
    assert_ne!(cpu, source);

    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let eval = |pipe: &mut GpuPipe| {
        pipe.eval_sharpening(&source, w as u32, h as u32, controls, 0.35, Output::Image, None)
            .unwrap()
    };
    eval(&mut pipe);
    let start = std::time::Instant::now();
    let gpu = eval(&mut pipe);
    let gpu_time = start.elapsed();
    let max = cpu.iter().zip(&gpu).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(gpu.iter().all(|value| value.is_finite()));
    assert!(max <= 1.0e-5, "Develop default GPU max error {max:e}");

    // Compare the CPU digest across separate runs with LX_THREADS=1 and 8.
    let digest = cpu.iter().flat_map(|value| value.to_le_bytes())
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    println!(
        "Develop default {w}x{h}: CPU {cpu_time:?}, GPU with transfers {gpu_time:?}, max {max:e}, CPU digest {digest:016x}"
    );
}

#[test]
fn endpoints_and_mask() {
    let (w, h) = (103, 69);
    let mut source = scene(w, h);
    source[0] = -0.0;
    let p = Sharpening {
        amount: 0.0,
        detail: 100.0,
        masking: 80.0,
        ..Default::default()
    };
    let idle = p.render(&source, w, h, 1.0, Output::Image, None);
    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let gpu = pipe
        .eval_sharpening(&source, w as u32, h as u32, p, 1.0, Output::Image, None)
        .unwrap();
    assert!(
        gpu.iter()
            .zip(&source)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    assert!(
        idle.iter()
            .zip(&source)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );

    let p = Sharpening {
        amount: 50.0,
        radius: 2.0,
        detail: 0.0,
        masking: 0.0,
    };
    let mut usm = source.clone();
    lx_op_sharpen::process(
        &lx_op_sharpen::commit(&lx_op_sharpen::Params::default()),
        &source,
        w,
        h,
        1.0,
        1.0,
        &mut usm,
    );
    let low = p.render(&source, w, h, 1.0, Output::Image, None);
    let gpu = pipe
        .eval_sharpening(&source, w as u32, h as u32, p, 1.0, Output::Image, None)
        .unwrap();
    assert!(
        gpu.iter()
            .zip(&usm)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    assert!(
        low.iter()
            .zip(&usm)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );

    let all = p.render(&source, w, h, 1.0, Output::Masking, None);
    assert!(all.chunks_exact(4).all(|p| p[0] == 100.0));
    let p = Sharpening {
        masking: 100.0,
        ..p
    };
    let mask = p.render(&source, w, h, 1.0, Output::Masking, None);
    assert!(mask[4 * (w * 30 + w / 2)] > 20.0);
    let flat = vec![36.0; source.len()];
    let mask = p.render(&flat, w, h, 1.0, Output::Masking, None);
    assert!(mask.chunks_exact(4).all(|p| p[0] < 0.001));
}

#[test]
fn registered_mask_matches_shipped_darktable() {
    let (w, h) = (79, 47);
    let lab = vec![0.0; w * h * 4];
    let scharr: Vec<_> = (0..w * h)
        .map(|i| ((i * 31 + i / w * 57) % 123) as f32 * 0.000071)
        .collect();
    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let mut hash = 0xcbf29ce484222325u64;
    for masking in [25.0, 63.0, 100.0] {
        let p = Sharpening {
            masking,
            ..Default::default()
        };
        let preview = p.render(&lab, w, h, 1.0, Output::Masking, Some(&scharr));
        let gpu = pipe
            .eval_sharpening(
                &lab,
                w as u32,
                h as u32,
                p,
                1.0,
                Output::Masking,
                Some(&scharr),
            )
            .unwrap();
        let max = preview
            .iter()
            .zip(gpu)
            .map(|(cpu, gpu)| (cpu - gpu).abs())
            .fold(0.0, f32::max);
        assert!(max <= 1.0e-5, "registered mask {masking}: {max:e}");
        for pixel in preview.chunks_exact(4) {
            for byte in pixel[0].to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
    }
    // Shipped libdarktable.dll: dt_masks_calc_detail_blend followed by
    // dt_gaussian_fast_blur (sigma 2, min 0, max 1, one channel).
    assert_eq!(hash, 0x403e1542c3945e76);
}

#[test]
fn gpu_sharpening_outputs_match_cpu() {
    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let mut failures = Vec::new();
    for (w, h, radius, scale) in [
        (67, 51, 0.8, 1.0),
        (93, 91, 2.0, 0.7),
        (81, 2061, 1.0, 1.0),
        (17, 3984, 2.0, 1.0),
    ] {
        let source = scene(w, h);
        for detail in [0.0, 38.0, 100.0] {
            let p = Sharpening {
                amount: 100.0,
                radius,
                detail,
                masking: if detail == 38.0 { 63.0 } else { 0.0 },
            };
            for output in [
                Output::Masking,
                Output::Radius,
                Output::Image,
                Output::Amount,
                Output::Detail,
            ] {
                let cpu = p.render(&source, w, h, scale, output, None);
                let gpu = pipe
                    .eval_sharpening(&source, w as u32, h as u32, p, scale, output, None)
                    .unwrap();
                let max = cpu
                    .iter()
                    .zip(&gpu)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                assert!(gpu.iter().all(|v| v.is_finite()));
                println!("{w}x{h} detail={detail} {output:?} max={max:e}");
                if max > 1.0e-5 {
                    let i = cpu
                        .iter()
                        .zip(&gpu)
                        .position(|(a, b)| (a - b).abs() == max)
                        .unwrap();
                    failures.push(format!(
                        "{w}x{h} detail={detail} {output:?} max={max:e} at {} {}: {} vs {}",
                        i / 4 % w,
                        i / 4 / w,
                        cpu[i],
                        gpu[i]
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn increasing_detail_reinforces_fine_structure() {
    let (w, h) = (65, 61);
    let details = [0.0, 1.0, 10.0, 25.0, 50.0, 75.0, 100.0];
    for vertical in [false, true] {
        let source: Vec<f32> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let phase = if vertical { x } else { x + y };
                [45.0 + 10.0 * (phase & 1) as f32, 8.0, -9.0, 1.0]
            })
            .collect();
        for tick in 2..=12 {
            let radius = tick as f32 * 0.25;
            for amount in [0.0, 10.0, 25.0, 50.0, 100.0, 150.0] {
                for masking in [0.0, 50.0, 100.0] {
                    // The checkerboard cancels the Scharr stencil. Use a
                    // registered edge plane to exercise a nonzero mask.
                    let gradient = vec![0.005; w * h];
                    let mut previous = f32::NEG_INFINITY;
                    for detail in details {
                        let controls = Sharpening {
                            radius,
                            amount,
                            masking,
                            detail,
                        };
                        let out =
                            controls.render(&source, w, h, 1.0, Output::Image, Some(&gradient));
                        if amount == 0.0 {
                            assert_eq!(out, source);
                        }
                        // Every adjacent pair has opposite phase in X.
                        let mut contrast = 0.0;
                        for y in 13..h - 13 {
                            for x in 13..w - 14 {
                                let left = 4 * (y * w + x);
                                let right = left + 4;
                                let signed =
                                    (out[right] - out[left]).copysign(source[right] - source[left]);
                                assert_eq!(signed, out[right] - out[left]);
                                contrast += signed.abs();
                            }
                        }
                        if amount != 0.0 {
                            assert!(
                                contrast > previous,
                                "radius={radius} amount={amount} masking={masking} detail={detail}"
                            );
                        }
                        previous = contrast;
                    }
                }
            }
        }
    }
}

#[test]
fn resident_sharpening_and_alt_outputs_feed_the_graph() {
    let mut reference = GpuPipe::new().expect("offscreen GPU");
    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let (w, h) = (83, 67);
    let source = scene(w, h);
    pipe.upload_rgba(&source, w as u32, h as u32).unwrap();
    let mut controls = Sharpening {
        amount: 70.0,
        radius: 1.0,
        detail: 35.0,
        masking: 55.0,
    };
    for output in [
        Output::Image,
        Output::Amount,
        Output::Radius,
        Output::Detail,
        Output::Masking,
        Output::Image,
    ] {
        pipe.set_sharpening(Some(controls), 1.0, output).unwrap();
        pipe.run().unwrap();
        let gpu = pipe.read_sigmoid().unwrap();
        let expected_lab = controls.render(&source, w, h, 1.0, output, None);
        reference
            .upload_rgba(&expected_lab, w as u32, h as u32)
            .unwrap();
        reference.run().unwrap();
        let cpu = reference.read_sigmoid().unwrap();
        let max = cpu
            .iter()
            .zip(&gpu)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(max <= 1.0e-5, "{output:?} {max:e}");
        if output == Output::Masking {
            controls.amount = 0.0;
        }
    }
    assert_eq!(pipe.uploads(), 1);
}

#[test]
fn native_bayer_graph_renders_sharpening_and_alt_previews() {
    use lx_pipe::gpu::NativeOptions;

    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let (w, h) = (77, 69);
    let mosaic: Vec<_> = (0..w * h)
        .map(|i| 0.02 + ((i * 17 + i / w * 11) % 127) as f32 / 200.0)
        .collect();
    pipe.upload_native_bayer(&mosaic, w, h, 0x94949494, 1.0, NativeOptions::default())
        .unwrap();
    pipe.run().unwrap();
    let baseline = pipe.read_display().unwrap();
    let controls = Sharpening {
        amount: 50.0,
        radius: 1.0,
        detail: 25.0,
        masking: 60.0,
    };
    for output in [
        Output::Image,
        Output::Amount,
        Output::Radius,
        Output::Detail,
        Output::Masking,
    ] {
        pipe.set_sharpening(Some(controls), 1.0, output).unwrap();
        pipe.run().unwrap();
        let display = pipe.read_display().unwrap();
        assert_ne!(baseline, display, "{output:?}");
        if output != Output::Image {
            assert!(
                display
                    .chunks_exact(4)
                    .all(|p| p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1),
                "{output:?}"
            );
        }
    }
    pipe.set_sharpening(
        Some(Sharpening {
            amount: 0.0,
            ..controls
        }),
        1.0,
        Output::Image,
    )
    .unwrap();
    pipe.run().unwrap();
    assert_eq!(baseline, pipe.read_display().unwrap());
    assert_eq!(pipe.uploads(), 1);
}
