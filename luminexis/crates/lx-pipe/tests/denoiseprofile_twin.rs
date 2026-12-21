// SPDX-License-Identifier: GPL-3.0-or-later
use lx_op_denoiseprofile::{Camera, Geometry, NLM, Params, WAVELETS, commit};
use lx_pipe::gpu::{BayerPreview, GpuPipe, NativeOptions, Stage};

#[test]
fn native_profiled_denoise_runs_on_demosaiced_rgb() {
    let mut pipe = GpuPipe::new().unwrap();
    let (w, h) = (65, 53);
    let mosaic: Vec<_> = (0..w * h)
        .map(|i| 0.01 + (i % 107) as f32 / 200.0)
        .collect();
    pipe.upload_native_bayer(&mosaic, w, h, 0x94949494, 1.0, NativeOptions::default())
        .unwrap();
    let report = pipe.run().unwrap();
    assert!(!report.stages.contains(&Stage::DenoiseProfile));
    let baseline = pipe.read_display().unwrap();

    let params = Params {
        mode: NLM,
        nbhood: 3.0,
        ..Params::default()
    };
    let settings = commit(&params, None, Camera::default());
    pipe.set_native_denoiseprofile(Some((
        settings,
        Geometry::full_frame(w as usize, h as usize),
    )))
    .unwrap();
    let report = pipe.run().unwrap();
    assert!(
        report
            .stages
            .windows(3)
            .any(|stages| { stages == [Stage::Demosaic, Stage::DenoiseProfile, Stage::Lens] })
    );
    if report.gpu_total.is_some() {
        assert!(
            report
                .stage_gpu
                .iter()
                .any(|&(stage, time)| { stage == Stage::DenoiseProfile && !time.is_zero() })
        );
    }
    assert_ne!(pipe.read_display().unwrap(), baseline);

    pipe.set_native_denoiseprofile(None).unwrap();
    let report = pipe.run().unwrap();
    assert!(!report.stages.contains(&Stage::DenoiseProfile));
    assert_eq!(pipe.read_display().unwrap(), baseline);
}

#[test]
fn native_profiled_denoise_replays_at_half_and_fit() {
    let mut pipe = GpuPipe::new().unwrap();
    let (w, h) = (129, 97);
    let mosaic: Vec<_> = (0..w * h)
        .map(|i| 0.01 + (i % 107) as f32 / 200.0)
        .collect();
    pipe.upload_native_bayer(&mosaic, w, h, 0x94949494, 1.0, NativeOptions::default())
        .unwrap();
    let geometry = Geometry::full_frame(w as usize, h as usize);
    let previews = [0.5, 35.0 / w as f32].map(|scale| BayerPreview {
        scale,
        interpolation: lx_op_finalscale::Interpolator::Bilinear,
        want_detail_mask: false,
    });
    let baselines = previews.map(|preview| {
        pipe.set_native_bayer_preview(Some(preview)).unwrap();
        pipe.run().unwrap();
        let pixels = pipe.read_display().unwrap();
        assert_eq!(
            pixels.len(),
            (w as f32 * preview.scale) as usize * (h as f32 * preview.scale) as usize * 4
        );
        pixels
    });

    for mode in [NLM, WAVELETS] {
        let settings = commit(
            &Params {
                mode,
                nbhood: 3.0,
                ..Params::default()
            },
            None,
            Camera::default(),
        );
        pipe.set_native_denoiseprofile(Some((settings, geometry)))
            .unwrap();
        for (preview, baseline) in previews.into_iter().zip(&baselines) {
            pipe.set_native_bayer_preview(Some(preview)).unwrap();
            let report = pipe.run().unwrap();
            assert!(
                report.stages.windows(3).any(|stages| {
                    stages == [Stage::Demosaic, Stage::DenoiseProfile, Stage::Lens]
                })
            );
            let denoised = pipe.read_display().unwrap();
            assert_eq!(denoised.len(), baseline.len());
            assert_ne!(&denoised, baseline);
        }
        pipe.set_native_denoiseprofile(None).unwrap();
        pipe.run().unwrap();
        assert_eq!(pipe.read_display().unwrap(), baselines[1]);
    }
}
