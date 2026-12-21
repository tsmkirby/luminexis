// SPDX-License-Identifier: GPL-3.0-or-later

use lx_blend::{
    MaskPlane, Roi,
    drawn::{Identity, circle::Circle},
};
use lx_op_exposure::Data;
use lx_pipe::gpu::{
    GpuPipe, MaskedExposure, NativeExposureLayer, NativeExposureMask, NativeOptions,
};

#[test]
fn native_exposure_layer_blends_each_instance_with_shared_coverage() {
    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let [width, height] = [65, 53];
    let mosaic: Vec<_> = (0..width * height)
        .map(|i| match (i / width % 2, i % width % 2) {
            (0, 0) => 0.375,
            (1, 1) => 0.0625,
            _ => 0.1875,
        })
        .collect();
    pipe.upload_native_bayer(
        &mosaic,
        width,
        height,
        0x94949494,
        1.0,
        NativeOptions::default(),
    )
    .unwrap();
    let (baseline, scale) = pipe.capture_native_pre_mixer().unwrap();
    let display = pipe.read_display().unwrap();
    let roi = Roi {
        x: 0,
        y: 0,
        width: width as usize,
        height: height as usize,
        scale,
    };
    let mut weights = vec![0.0; mosaic.len()];
    let circle = Circle {
        center: [0.5, 0.5],
        radius: 0.2,
        feather: 0.17,
    };
    circle
        .rasterize_roi([width, height], roi, &Identity, &mut weights)
        .unwrap();

    let exposure = Data::from_committed(0.0, 1.0, 50.0, -4.0, false);
    let instances = [
        MaskedExposure {
            exposure,
            opacity_percent: 100.0,
        },
        MaskedExposure {
            exposure,
            opacity_percent: 50.0,
        },
    ];
    pipe.set_native_exposure_layers(&[NativeExposureLayer {
        coverage: NativeExposureMask::Plane(MaskPlane::new(roi, &weights).unwrap()),
        exposures: &instances,
    }])
    .unwrap();
    pipe.run().unwrap();
    assert_ne!(pipe.read_display().unwrap(), display);
    assert!(pipe.run().unwrap().stages.is_empty());

    let (edited, _) = pipe.capture_native_pre_mixer().unwrap();
    let mut samples = [0; 3];
    for ((before, after), &weight) in baseline
        .data
        .chunks_exact(4)
        .zip(edited.data.chunks_exact(4))
        .zip(&weights)
    {
        for channel in 0..3 {
            let pixel = before[channel];
            let expected = (pixel * (1.0 + weight)) * (1.0 + 0.5 * weight);
            let actual = after[channel];
            if weight == 0.0 || weight == 1.0 {
                samples[usize::from(weight == 1.0)] += 1;
                assert_eq!(actual.to_bits(), expected.to_bits());
            } else {
                samples[2] += 1;
                assert!((actual - expected).abs() <= 1e-5, "{actual} vs {expected}");
            }
        }
    }
    assert!(samples.into_iter().all(|count| count > 0));
    println!("RGB comparisons for zero, full and fractional weights: {samples:?}");

    pipe.set_native_exposure_layers(&[NativeExposureLayer {
        coverage: NativeExposureMask::Circle {
            circle,
            image_size: [width, height],
            roi,
        },
        exposures: &instances,
    }])
    .unwrap();
    let (resident, _) = pipe.capture_native_pre_mixer().unwrap();
    assert_eq!(resident.data.len(), edited.data.len());
    let error = resident
        .data
        .iter()
        .zip(&edited.data)
        .map(|(resident, uploaded)| (resident - uploaded).abs())
        .fold(0.0f32, f32::max);
    assert!(error <= 1e-5);
    println!(
        "GPU circle-to-exposure chain: {} samples, maximum absolute error {error}",
        resident.data.len()
    );

    let wrong = Roi { scale: 0.5, ..roi };
    pipe.set_native_exposure_layers(&[NativeExposureLayer {
        coverage: NativeExposureMask::Plane(MaskPlane::new(wrong, &weights).unwrap()),
        exposures: &instances,
    }])
    .unwrap();
    assert!(pipe.run().is_err());
    pipe.set_native_exposure_layers(&[]).unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), display);
    assert_eq!(pipe.uploads(), 1);
}
