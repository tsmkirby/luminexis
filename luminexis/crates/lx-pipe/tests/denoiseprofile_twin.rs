// SPDX-License-Identifier: GPL-3.0-or-later
use lx_op_denoiseprofile::{Camera, Geometry, NLM, Params, commit};
use lx_pipe::gpu::{GpuPipe, NativeOptions, Stage};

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
