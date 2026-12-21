use lx_op_demosaic_rcd::{Roi, basics, ppg, preview};
use lx_pipe::gpu::{BayerDualOptions, BayerMode, BayerPreview, GpuPipe, NativeOptions, Stage};

const PHASES: [u32; 4] = [0x94949494, 0x61616161, 0x49494949, 0x16161616];

fn mosaic(width: u32, height: u32) -> Vec<f32> {
    (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| (((17 * x + 31 * y + 7 * x * y) % 173) as f32 - 42.0) / 128.0)
        })
        .collect()
}

#[test]
fn rcd_and_ppg_output_bit_hash() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let mut digest = 0xcbf2_9ce4_8422_2325u64;
    let mut lanes = 0;
    for (width, height) in [(2, 1), (19, 23), (20, 20), (119, 95), (173, 211)] {
        let input = mosaic(width, height);
        for filters in PHASES {
            for output in [
                pipe.eval_rcd(&input, width, height, filters, 1.0).unwrap(),
                pipe.eval_bayer_ppg(&input, width, height, filters, 0.0).unwrap(),
                pipe.eval_bayer_ppg(&input, width, height, filters, 0.25).unwrap(),
            ] {
                assert_eq!(output.len(), input.len() * 4);
                lanes += output.len();
                for sample in output {
                    for byte in sample.to_bits().to_le_bytes() {
                        digest ^= u64::from(byte);
                        digest = digest.wrapping_mul(0x0100_0000_01b3);
                    }
                }
            }
        }
    }
    println!("RCD/PPG FNV-1a {digest:016x} across {lanes} f32 lanes");
    if let Ok(expected) = std::env::var("LX_RCD_EXPECTED_HASH") {
        assert_eq!(format!("{digest:016x}"), expected);
    }
}

fn compare(expected: &[f32], actual: &[f32], tolerance: f32, context: impl std::fmt::Debug) {
    assert_eq!(actual.len(), expected.len());
    let mut max = 0.0f32;
    let mut distinct = 0;
    for (lane, (&cpu, &gpu)) in expected.iter().zip(actual).enumerate() {
        let error = (gpu - cpu).abs();
        distinct += usize::from(gpu.to_bits() != cpu.to_bits());
        max = max.max(error);
        assert!(
            if tolerance == 0.0 {
                gpu.to_bits() == cpu.to_bits()
            } else {
                error <= tolerance
            },
            "{context:?} lane {lane}: CPU {cpu}, GPU {gpu}, error {error}"
        );
    }
    println!(
        "{context:?}: {distinct}/{} lanes differ, max {max:e}",
        actual.len()
    );
}

#[test]
fn bayer_modes_and_preview() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for (width, height, ow, oh, scale) in [
        (63, 47, 31, 23, 0.5),
        (62, 48, 23, 18, 0.371),
        (113, 91, 15, 12, 0.137),
    ] {
        let input = mosaic(width, height);
        let (w, h) = (width as usize, height as usize);
        for filters in PHASES {
            let mut expected = vec![0.0; w * h * 4];
            for mode in [
                BayerMode::Ppg,
                BayerMode::Vng4,
                BayerMode::Monochrome,
                BayerMode::PhotositeColor,
            ] {
                match mode {
                    BayerMode::Ppg => {
                        ppg::demosaic_ppg(&mut expected, &input, w, h, filters, 0.0, 100000)
                    }
                    BayerMode::Vng4 => lx_op_demosaic_xtrans::vng_bayer(
                        &mut expected,
                        &input,
                        w,
                        h,
                        filters,
                        false,
                    ),
                    BayerMode::Monochrome => {
                        basics::passthrough_monochrome(&mut expected, &input, w, h)
                    }
                    BayerMode::PhotositeColor => basics::passthrough_color(
                        &mut expected,
                        &input,
                        w,
                        h,
                        filters,
                        &[[0; 6]; 6],
                    ),
                    _ => unreachable!(),
                }
                let out = pipe
                    .eval_bayer(&input, width, height, filters, 1.0, mode)
                    .unwrap();
                compare(
                    &expected,
                    &out,
                    if matches!(mode, BayerMode::Ppg | BayerMode::Vng4) {
                        1e-5
                    } else {
                        0.0
                    },
                    (mode, filters, width),
                );
            }
            ppg::demosaic_ppg(&mut expected, &input, w, h, filters, 0.25, 100000);
            let out = pipe
                .eval_bayer_ppg(&input, width, height, filters, 0.25)
                .unwrap();
            compare(&expected, &out, 1e-5, ("PPG median", filters, width));
            let ri = Roi::new(0, 0, w as i64, h as i64);
            let ro = Roi {
                scale,
                ..Roi::new(0, 0, ow as i64, oh as i64)
            };
            expected.resize(ro.samples() * 4, 0.0);
            for mode in [
                BayerMode::Rcd,
                BayerMode::Monochrome,
                BayerMode::PhotositeColor,
            ] {
                preview::clip_and_zoom(
                    &mut expected,
                    &input,
                    &ri,
                    &ro,
                    filters,
                    mode != BayerMode::Rcd,
                )
                .unwrap();
                let out = pipe
                    .eval_bayer_preview(&input, [width, height], [ow, oh], filters, scale, mode)
                    .unwrap();
                compare(&expected, &out, 1e-5, (mode, filters, scale));
            }
        }
    }
}

#[test]
fn lmmse_refinements_and_tile_boundaries() {
    use lx_op_demosaic_rcd::{Ctx, Data, ImgFacts, method, process};

    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for [width, height] in [[15, 17], [16, 17], [32, 37], [39, 42], [119, 95], [128, 130], [289, 257], [689, 689]] {
        let mut input = mosaic(width, height);
        if width == 689 { input.iter_mut().for_each(|v| *v += 0.375); }
        let roi = Roi::new(0, 0, width.into(), height.into());
        for filters in PHASES {
            let scaler = 1.25;
            let ctx = Ctx { processed_maximum: [scaler; 4], ..Ctx::full(filters) };
            for refine in 0..=4 {
                let data = Data {
                    demosaicing_method: method::LMMSE,
                    lmmse_refine: refine as i32,
                    ..Data::default()
                };
                let mut expected = vec![0.0; input.len() * 4];
                process(&data, &ctx, &ImgFacts::default(), &roi, &input, &roi, &mut expected).unwrap();
                let out = pipe.eval_lmmse(&input, [width, height], filters, scaler, refine).unwrap();
                compare(&expected, &out, 1e-5, ("LMMSE", [width, height], filters, refine));
            }
        }
    }
}

#[test]
fn amaze_primary_dual_and_small_halo() {
    use lx_op_demosaic_rcd::{Ctx, Data, ImgFacts, process};

    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for [width, height] in [[15, 17], [16, 17], [29, 151], [151, 31], [33, 35], [49, 35], [119, 95], [131, 135], [289, 257], [689, 689]] {
        let mut input = mosaic(width, height);
        if width == 689 { input.iter_mut().for_each(|v| *v += 0.375); }
        if width == 49 { input.iter_mut().for_each(|v| *v = 0.45 + *v * 1e-6); }
        let roi = Roi::new(0, 0, width.into(), height.into());
        for filters in PHASES {
            for (mode, threshold, mask) in [(BayerMode::Amaze, 0.0, false),
                                           (BayerMode::AmazeDual, 0.2, false),
                                           (BayerMode::AmazeDual, 0.0, true)] {
                let clip = if width == 689 { 1.25 } else { 1.0 };
                let dual = BayerDualOptions { threshold, white_balance: Some([2.2, 1.0, 1.6]), show_mask: mask };
                let ctx = Ctx { processed_maximum: [clip, 1.8, 1.6, 0.0], white_balance: dual.white_balance,
                                show_dual_mask: mask, ..Ctx::full(filters) };
                let data = Data { demosaicing_method: mode as i32, dual_thrs: threshold, ..Data::default() };
                let mut expected = vec![0.0; input.len() * 4];
                process(&data, &ctx, &ImgFacts::default(), &roi, &input, &roi, &mut expected).unwrap();
                let out = pipe.eval_bayer_with_dual(&input, width, height, filters, clip, mode, dual).unwrap();
                compare(&expected, &out, 1e-5, (mode, [width, height], filters, mask));
            }
        }
    }
}

#[test]
fn rcd_dual_blend_and_mask_match_cpu() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (width, height) = (119, 95);
    let input = mosaic(width, height);
    let (w, h) = (width as usize, height as usize);
    for filters in PHASES {
        for (threshold, white_balance, show_mask) in [
            (0.0, None, false),
            (0.2, None, false),
            (0.37, Some([2.2, 1.0, 1.6]), false),
            (0.0, Some([2.2, 1.0, 1.6]), true),
        ] {
            let options = BayerDualOptions {
                threshold,
                white_balance,
                show_mask,
            };
            let mut expected = vec![0.0; input.len() * 4];
            lx_op_demosaic_rcd::rcd::rcd_demosaic(&mut expected, &input, w, h, filters, 1.0);
            lx_op_demosaic_xtrans::blend_bayer_dual(&mut expected, &input, w, h, filters, options);
            let actual = pipe
                .eval_bayer_with_dual(
                    &input,
                    width,
                    height,
                    filters,
                    1.0,
                    BayerMode::RcdDual,
                    options,
                )
                .unwrap();
            compare(&expected, &actual, 1e-5, (filters, options));
        }
    }
}

#[test]
fn rcd_dual_matches_across_bands() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (width, height, filters) = (119, 271, PHASES[2]);
    let (w, h) = (width as usize, height as usize);
    let input = mosaic(width, height);
    let options = BayerDualOptions {
        threshold: 0.37,
        white_balance: Some([2.2, 1.0, 1.6]),
        show_mask: false,
    };
    let mut expected = vec![0.0; input.len() * 4];
    lx_op_demosaic_rcd::rcd::rcd_demosaic(&mut expected, &input, w, h, filters, 1.0);
    lx_op_demosaic_xtrans::blend_bayer_dual(&mut expected, &input, w, h, filters, options);
    let actual = pipe.eval_bayer_with_dual(
        &input, width, height, filters, 1.0, BayerMode::RcdDual, options,
    ).unwrap();
    compare(&expected, &actual, 1e-5, "RCD dual across bands");
}

#[test]
fn native_bayer_selection_invalidates_demosaic() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let input = mosaic(63, 47);
    pipe.upload_native_bayer(&input, 63, 47, PHASES[0], 1.0, NativeOptions::default())
        .unwrap();
    for mode in [
        BayerMode::Monochrome,
        BayerMode::PhotositeColor,
        BayerMode::Ppg,
        BayerMode::Vng4,
        BayerMode::RcdDual,
        BayerMode::Amaze,
        BayerMode::AmazeDual,
        BayerMode::Rcd,
    ] {
        pipe.set_native_demosaicing_method(mode as i32).unwrap();
        let report = pipe.run().unwrap();
        assert!(report.stages.contains(&Stage::Demosaic));
    }
    assert!(pipe.run().unwrap().stages.is_empty());
    assert_eq!(pipe.uploads(), 1);
    pipe.set_native_demosaicing_method(6).unwrap();
    assert!(pipe.run().unwrap().stages.contains(&Stage::Demosaic));
    pipe.set_native_lmmse_refine(4).unwrap();
    assert!(pipe.run().unwrap().stages.contains(&Stage::Demosaic));
    assert!(pipe.set_native_lmmse_refine(5).is_err());
    assert!(pipe.run().unwrap().stages.is_empty());
    pipe.set_native_demosaicing_method(2049).unwrap();
    pipe.run().unwrap();
    pipe.set_native_bayer_dual_options(BayerDualOptions { threshold: 0.37, ..Default::default() }).unwrap();
    assert!(pipe.run().unwrap().stages.contains(&Stage::Demosaic));
    assert_eq!(pipe.uploads(), 1);
}

#[test]
fn native_preview_selects_bayer_route_and_scales_geometry() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (w, h, filters) = (77, 63, PHASES[0]);
    let src = mosaic(w, h);
    let options = NativeOptions {
        orientation: 5,
        crop: Some(lx_op_crop::Roi::new(4, 6, 42, 52)),
        ..Default::default()
    };
    pipe.upload_native_bayer(&src, w, h, filters, 1.0, options).unwrap();
    let preview = BayerPreview {
        scale: 0.5,
        interpolation: lx_op_finalscale::Interpolator::Bilinear,
        want_detail_mask: false,
    };
    pipe.set_native_bayer_preview(Some(preview)).unwrap();
    pipe.set_native_bayer_mode(BayerMode::Rcd).unwrap();
    assert!(pipe.run().unwrap().stages.contains(&Stage::Demosaic));
    assert_eq!((pipe.width(), pipe.height()), (21, 26));
    let half = pipe.read_display().unwrap();
    let sampled = pipe.eval_bayer_preview(&src, [w, h], [38, 31], filters, 0.5, BayerMode::Rcd).unwrap();
    let mut flipped = vec![0.0; sampled.len()];
    lx_op_flip::process(5, lx_op_flip::Rect::new(38, 31), 4, &sampled, &mut flipped).unwrap();
    let mut exposed = vec![0.0; sampled.len()];
    lx_op_exposure::process(
        &lx_op_exposure::Data::from_committed(0.0, 0.0, 50.0, -4.0, false),
        &flipped, 38 * 31, 4, &mut exposed,
    );
    let mut cropped = vec![0.0; 21 * 26 * 4];
    lx_op_crop::process(
        &exposed, &lx_op_crop::Roi::new(0, 0, 31, 38),
        &mut cropped, &lx_op_crop::Roi::new(2, 3, 21, 26),
    ).unwrap();
    let sigmoid = lx_op_sigmoid::commit_params(&lx_op_sigmoid::Params::default());
    let mapped = pipe.eval_sigmoid(&cropped, 21, 26, &sigmoid).unwrap();
    let mut expected = vec![0; half.len()];
    lx_pipe::gpu::encode_rgba8(&mapped, &lx_pipe::gpu::EncodeLut::new(), &mut expected);
    assert_eq!(half, expected);
    for mode in [BayerMode::Ppg, BayerMode::PhotositeColor, BayerMode::RcdDual, BayerMode::AmazeDual, BayerMode::Lmmse] {
        pipe.set_native_bayer_mode(mode).unwrap();
        pipe.run().unwrap();
        assert_eq!(pipe.read_display().unwrap(), half);
    }
    pipe.set_native_bayer_mode(BayerMode::Monochrome).unwrap();
    pipe.run().unwrap();
    assert_ne!(pipe.read_display().unwrap(), half);

    pipe.set_native_bayer_mode(BayerMode::RcdDual).unwrap();
    pipe.set_native_bayer_preview(Some(BayerPreview { want_detail_mask: true, ..preview })).unwrap();
    pipe.run().unwrap();
    let full = pipe.read_display().unwrap();
    assert_ne!(full, half);
    pipe.set_native_bayer_mode(BayerMode::Rcd).unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), full);

    pipe.set_native_bayer_preview(Some(BayerPreview { scale: 0.6, ..preview })).unwrap();
    pipe.run().unwrap();
    let above_cutoff = pipe.read_display().unwrap();
    pipe.set_native_bayer_preview(Some(BayerPreview { scale: 0.6, want_detail_mask: true, ..preview })).unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), above_cutoff);
    assert!(pipe.run().unwrap().stages.is_empty());
    assert_eq!(pipe.uploads(), 1);
}
