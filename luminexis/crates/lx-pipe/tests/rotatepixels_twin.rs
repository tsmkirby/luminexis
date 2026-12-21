#[path = "../../../../ports/lx-op-rotatepixels/tests/captures/mod.rs"]
mod captures;

use captures::{CORPUS, Capture, SYNTHETIC, load};
use lx_op_rotatepixels::{Interpolator, Roi, commit_params, reload_defaults};
use lx_pipe::gpu::{BayerPreview, GpuPipe, NativeOptions, Stage};

fn compare(pipe: &mut GpuPipe, c: Capture) -> (usize, f32) {
    let gpu = pipe
        .eval_rotatepixels(
            &c.input,
            c.committed,
            c.roi_in,
            c.roi_out,
            c.iscale,
            c.filter,
        )
        .unwrap();
    assert_eq!(gpu.len(), c.output.len());
    let mut max = 0.0f32;
    for (i, (value, expected)) in gpu.iter().zip(&c.output).enumerate() {
        let error = (value - expected).abs();
        assert!(
            error <= 1e-5,
            "{} lane {i}, WGSL {value} vs oracle {expected}, error {error}",
            c.name
        );
        max = max.max(error);
    }
    if gpu.len() > 1_000_000 {
        let mut times = Vec::new();
        let mut walls = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            pipe.eval_rotatepixels(
                &c.input,
                c.committed,
                c.roi_in,
                c.roi_out,
                c.iscale,
                c.filter,
            )
            .unwrap();
            times.push(pipe.last_twin_time());
            walls.push(start.elapsed());
        }
        times.sort_unstable();
        walls.sort_unstable();
        println!(
            "{} WGSL median: {:.3} ms GPU, {:.3} ms including transfer, max error {max:e}",
            c.name,
            times[3].as_secs_f64() * 1e3,
            walls[3].as_secs_f64() * 1e3,
        );
    }
    (gpu.len(), max)
}

#[test]
fn wgsl_matches_synthetic_captures() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (mut lanes, mut max) = (0, 0.0f32);
    for case in SYNTHETIC {
        for filter in Interpolator::ALL {
            let (n, error) = compare(&mut pipe, load(case, filter, 1));
            lanes += n;
            max = max.max(error);
        }
    }
    println!("24 synthetic captures, {lanes} lanes, max error {max:e}");
}

#[test]
fn wgsl_matches_finepix_captures() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (mut lanes, mut max) = (0, 0.0f32);
    for case in CORPUS {
        let (n, error) = compare(&mut pipe, load(case, Interpolator::FRESH_CONFIG, 1));
        lanes += n;
        max = max.max(error);
    }
    println!("2 corpus captures, {lanes} lanes, max error {max:e}");
}

#[test]
fn native_graph_rotates_before_lens_and_flip() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (width, height) = (81, 83);
    let mosaic: Vec<_> = (0..width * height)
        .map(|i| 0.05 + (i % 41) as f32 / 100.0)
        .collect();
    pipe.upload_native_bayer(
        &mosaic,
        width,
        height,
        0x94949494,
        1.0,
        NativeOptions {
            orientation: 5,
            ..Default::default()
        },
    )
    .unwrap();
    let (params, enabled) = reload_defaults(32);
    let data = commit_params(params, enabled);
    let filter = Interpolator::Lanczos3;
    pipe.set_native_rotatepixels(Some((data, filter))).unwrap();
    let report = pipe.run().unwrap();
    assert!(report.stages.windows(4).any(|s| s
        == [
            Stage::Demosaic,
            Stage::RotatePixels,
            Stage::Lens,
            Stage::Flip
        ]));
    let expected = data.modify_roi_out(
        Roi::new(0, 0, width as i32, height as i32, 1.0),
        1.0,
        filter,
    );
    let texture = pipe.display_texture().unwrap();
    assert_eq!(
        (texture.width(), texture.height()),
        (expected.height as u32, expected.width as u32)
    );
    assert!(pipe.run().unwrap().stages.is_empty());

    pipe.set_native_bayer_preview(Some(BayerPreview {
        scale: 0.5,
        interpolation: filter,
        want_detail_mask: false,
    }))
    .unwrap();
    pipe.run().unwrap();
    let texture = pipe.display_texture().unwrap();
    assert_eq!(
        (texture.width(), texture.height()),
        (expected.height as u32 / 2, expected.width as u32 / 2)
    );

    pipe.set_native_bayer_preview(None).unwrap();
    pipe.set_native_rotatepixels(None).unwrap();
    assert!(!pipe.run().unwrap().stages.contains(&Stage::RotatePixels));
    let texture = pipe.display_texture().unwrap();
    assert_eq!((texture.width(), texture.height()), (height, width));
}
