// SPDX-License-Identifier: GPL-3.0-or-later
use lx_blend::{Roi, drawn::PointTransform};
use lx_pipe::masks::{MaskGeometry, MaskRender, MaskStage, MaskTransportError, prepare_raster};

fn read_word(bytes: &mut &[u8]) -> u32 {
    let (word, rest) = bytes.split_at(4);
    *bytes = rest;
    u32::from_le_bytes(word.try_into().unwrap())
}

fn roi(x: i32, y: i32, width: usize, height: usize) -> Roi {
    Roi {
        x,
        y,
        width,
        height,
        scale: 0.75,
    }
}

fn main() {
    let capture = std::fs::read(std::env::args_os().nth(1).expect("registration capture")).unwrap();
    let (magic, mut capture) = capture.split_at(4);
    assert_eq!(magic, b"LXRH");
    let input = roi(0, 0, 71, 53);
    let flipped = roi(0, 0, 53, 71);
    let cropped = roi(7, 11, 41, 57);
    let rotated = roi(-3, 2, 37, 39);
    let crop = MaskGeometry::Crop {
        data: lx_op_crop::Data {
            aspect: 0.0,
            cx: 0.125,
            cy: 0.15625,
            cw: 0.875,
            ch: 0.96875,
            ratio_n: 0,
            ratio_d: 0,
        },
        buffer: lx_op_crop::Roi::with_scale(0, 0, 53, 71, 0.75),
        pipe: lx_op_crop::Pipe::from_bits(0),
    };
    let rotation = MaskGeometry::RotatePixels {
        data: lx_op_rotatepixels::Committed {
            origin: [9, 13],
            matrix: [0.8, -0.6, 0.6, 0.8],
            enabled: true,
        },
        buffer_scale: 0.75,
        input_scale: 0.5,
    };
    let stages = [
        MaskStage {
            instance: 20,
            active: true,
            writes_raster: true,
            input,
            output: input,
            geometry: MaskGeometry::None,
        },
        MaskStage {
            instance: 1,
            active: false,
            writes_raster: false,
            input,
            output: cropped,
            geometry: MaskGeometry::None,
        },
        MaskStage {
            instance: 17,
            active: true,
            writes_raster: true,
            input,
            output: flipped,
            geometry: MaskGeometry::Flip {
                orientation: 6,
                buffer_dimensions: [97, 83],
            },
        },
        MaskStage {
            instance: 5,
            active: true,
            writes_raster: false,
            input: flipped,
            output: cropped,
            geometry: crop,
        },
        MaskStage {
            instance: 9,
            active: true,
            writes_raster: false,
            input: cropped,
            output: cropped,
            geometry: MaskGeometry::None,
        },
        MaskStage {
            instance: 2,
            active: true,
            writes_raster: false,
            input: cropped,
            output: rotated,
            geometry: rotation,
        },
        MaskStage {
            instance: 6,
            active: true,
            writes_raster: false,
            input: rotated,
            output: cropped,
            geometry: MaskGeometry::None,
        },
    ];
    let mut render = MaskRender::new(&stages).unwrap();
    for (i, (source, roi)) in [(20, input), (17, flipped)].into_iter().enumerate() {
        let weights: Vec<_> = (0..roi.width * roi.height)
            .map(|j| ((i * 107 + j * 73 + j / roi.width * 19) % 401) as f32 / 512.0)
            .collect();
        render.publish(source, 19, roi, weights.into()).unwrap();
    }
    let mut points_count = 0;
    let mut samples_count = 0;
    let mut planes_count = 0;
    for target in [17, 5, 9, 2, 6] {
        let transform = render.points_through(target).unwrap();
        for backward in [false, true] {
            let mut points = [[0.0, 0.0], [1.375, -0.3], [-6.5, 74.875], [48.45, 11.17]];
            if backward {
                assert!(transform.backward(&mut points));
            } else {
                assert!(transform.forward(&mut points));
            }
            for v in points.as_flattened() {
                assert_eq!(
                    v.to_bits(),
                    read_word(&mut capture),
                    "point at target {target}, backward={backward}"
                );
                points_count += 1;
            }
        }
        for source in [20, 17] {
            let count = read_word(&mut capture) as usize;
            let actual = render.raster(source, 19, target);
            if count == 0 {
                if target == 6 {
                    assert!(matches!(actual, Err(MaskTransportError::MissingDistortion)));
                } else {
                    assert!(actual.unwrap().is_none());
                }
                continue;
            }
            let actual = actual.unwrap().unwrap();
            assert_eq!(actual.plane().weights().len(), count);
            for v in actual.plane().weights() {
                assert_eq!(
                    v.to_bits(),
                    read_word(&mut capture),
                    "source {source} through {target}"
                );
            }
            planes_count += 1;
            samples_count += count;
        }
    }

    let first = render.raster(20, 19, 5).unwrap().unwrap();
    let second = render.raster(20, 19, 9).unwrap().unwrap();
    assert_eq!(
        first.plane().weights().as_ptr(),
        second.plane().weights().as_ptr()
    );
    let mut consumer = vec![0.0; cropped.width * cropped.height];
    prepare_raster(&mut consumer, cropped, Some(second.plane()), 62.5, true).unwrap();
    for (actual, &published) in consumer.iter().zip(second.plane().weights()) {
        assert_eq!(actual.to_bits(), ((1.0 - published) * 0.625).to_bits());
    }
    let other = render.raster(17, 19, 9).unwrap().unwrap();
    render
        .publish(20, 19, input, vec![0.25; input.width * input.height].into())
        .unwrap();
    let replaced = render.raster(20, 19, 9).unwrap().unwrap();
    assert!(replaced.plane().weights().iter().all(|&w| w == 0.25));
    let retained = render.raster(17, 19, 9).unwrap().unwrap();
    assert_eq!(
        other.plane().weights().as_ptr(),
        retained.plane().weights().as_ptr()
    );
    render.remove(20, 19).unwrap();
    assert!(render.raster(20, 19, 9).unwrap().is_none());
    assert!(
        MaskRender::new(&stages)
            .unwrap()
            .raster(17, 19, 9)
            .unwrap()
            .is_none()
    );
    assert!(render.raster(1, 19, 9).unwrap().is_none());
    prepare_raster(&mut consumer, cropped, None, 62.5, true).unwrap();
    assert!(consumer.iter().all(|&w| w.to_bits() == 0));
    check_lens_chain(&mut capture);
    assert!(capture.is_empty());
    println!(
        "{points_count} point coordinates and {planes_count} raster planes ({samples_count} samples) exact"
    );
}

fn check_lens_chain(capture: &mut &[u8]) {
    use lx_op_lens::embedded::{EmbeddedCorrection, SonyCorrection};
    use lx_op_lens::{Interpolator, LensCorrection, LensParams, Method, Pipe};
    let metadata = EmbeddedCorrection::Sony(SonyCorrection {
        count: 4,
        distortion: [0, -55, -108, -210, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        red: [0; 16],
        blue: [0; 16],
        vignetting: [0; 16],
    });
    let pipe = Pipe {
        dimensions: [97, 83],
        interpolation: Interpolator::Lanczos3,
        monochrome: false,
        mask_display: 0,
    };
    let params = LensParams {
        method: Method::EmbeddedMetadata as i32,
        metadata_version: 1,
        metadata_scale: 1.1,
        has_been_set: 1,
        ..LensParams::default()
    };
    let mut lens = LensCorrection::default();
    lens.commit(
        &lx_lensfun::Database::default(),
        &params,
        &mut LensParams::default(),
        Some(&metadata),
        pipe.dimensions,
        false,
    );
    assert_ne!(lens.available_corrections(pipe.dimensions, false).bits(), 0);
    let input = roi(0, 0, 72, 62);
    let warped = roi(7, 11, 55, 43);
    let flipped = roi(3, 4, 43, 55);
    let stages = [
        MaskStage {
            instance: 0,
            active: true,
            writes_raster: true,
            input,
            output: input,
            geometry: MaskGeometry::None,
        },
        MaskStage {
            instance: 1,
            active: true,
            writes_raster: false,
            input,
            output: warped,
            geometry: MaskGeometry::Lens { data: &lens, pipe },
        },
        MaskStage {
            instance: 2,
            active: true,
            writes_raster: false,
            input: warped,
            output: flipped,
            geometry: MaskGeometry::Flip {
                orientation: 6,
                buffer_dimensions: [97, 83],
            },
        },
    ];
    let seed = vec![[1.0, 2.0], [42.75, 53.125], [-0.25, 11.0], [85.25, 71.5]];
    let mut render = MaskRender::new(&stages).unwrap();
    let transform = render.points_through(2).unwrap();
    let mut actual = seed.clone();
    let mut reference = seed.clone();
    lens.distort_transform(pipe, &mut reference);
    assert_ne!(reference, seed);
    lx_op_flip::distort_transform(6, 97, 83, reference.as_flattened_mut());
    assert!(transform.forward(&mut actual));
    assert_eq!(actual, reference);
    for v in actual.as_flattened() {
        assert_eq!(v.to_bits(), read_word(capture), "lens/flip point");
    }
    let mut actual = seed.clone();
    let mut reference = seed;
    lx_op_flip::distort_backtransform(6, 97, 83, reference.as_flattened_mut());
    lens.distort_backtransform(pipe, &mut reference);
    assert!(transform.backward(&mut actual));
    assert_eq!(actual, reference);
    for v in actual.as_flattened() {
        assert_eq!(v.to_bits(), read_word(capture), "lens/flip point");
    }

    let weights: Vec<_> = (0..input.width * input.height)
        .map(|i| (i * 17 % 109) as f32 / 128.0)
        .collect();
    let mut expected_warp = vec![0.0; warped.width * warped.height];
    lens.distort_mask(
        pipe,
        &weights,
        lx_op_lens::Roi::new(0, 0, 72, 62, 0.75),
        &mut expected_warp,
        lx_op_lens::Roi::new(7, 11, 55, 43, 0.75),
    )
    .unwrap();
    assert!(expected_warp.iter().any(|&v| (v * 128.0).fract() != 0.0));
    let mut expected_flip = vec![0.0; flipped.width * flipped.height];
    lx_op_flip::distort_mask(
        6,
        lx_op_flip::Rect::new(55, 43),
        &expected_warp,
        &mut expected_flip,
    )
    .unwrap();
    render.publish(0, 19, input, weights.into()).unwrap();
    for (id, expected) in [(1, expected_warp), (2, expected_flip)] {
        let plane = render.raster(0, 19, id).unwrap().unwrap();
        for v in plane.plane().weights() {
            assert_eq!(
                v.to_bits(),
                read_word(capture),
                "shipped lens mask through {id}"
            );
        }
        assert!(
            plane
                .plane()
                .weights()
                .iter()
                .zip(expected)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
    println!(
        "native embedded lens/flip composition: 16 point coordinates and 4730 mask samples exact"
    );
}
