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
    assert!(
        idle.iter()
            .zip(&source)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );

    let p = Sharpening {
        amount: 50.0,
        radius: 2.0,
        ..Default::default()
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
    let mut hash = 0xcbf29ce484222325u64;
    for masking in [25.0, 63.0, 100.0] {
        let p = Sharpening {
            masking,
            ..Default::default()
        };
        let preview = p.render(&lab, w, h, 1.0, Output::Masking, Some(&scharr));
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
                Output::Image,
                Output::Amount,
                Output::Radius,
                Output::Detail,
                Output::Masking,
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
                assert!(
                    max <= 1.0e-5,
                    "{w}x{h} detail={detail} {output:?} max={max:e}"
                );
            }
        }
    }
}
