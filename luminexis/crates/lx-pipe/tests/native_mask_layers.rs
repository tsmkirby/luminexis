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

#[test]
fn xmp_exposure_history_drives_live_drawn_parametric_and_shared_raster_masks() {
    use lx_blend::{
        BlendMode, display,
        ranges::Parameters,
        raw,
        rgb_mask::{MaskSettings, RgbMaskSpace, make_parametric_mask},
    };
    use lx_history::{BlendParams, History, ImageMetadata, LoadOptions, read_xmp};
    use lx_op_exposure::ImageBias;

    fn hex(data: &[u8]) -> String {
        data.iter().map(|value| format!("{value:02x}")).collect()
    }
    fn put(bytes: &mut [u8], offset: usize, word: u32) {
        bytes[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }
    fn float_bytes(values: &[f32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    let mut rows = String::new();
    let ranges = [0.08f32, 0.24, 0.42, 0.72];
    let exposures = [1.0f32, -0.75, 0.4];
    let opacities = [75.0f32, 50.0, 40.0];
    for (n, (exposure, opacity)) in exposures.into_iter().zip(opacities).enumerate() {
        let mut params = vec![0; 28];
        put(&mut params, 8, exposure.to_bits());
        let mut blend = vec![0; 420];
        put(
            &mut blend,
            0,
            if n == 0 {
                BlendParams::UNIFORM | BlendParams::DRAWN | BlendParams::PARAMETRIC
            } else {
                BlendParams::UNIFORM | BlendParams::RASTER
            },
        );
        put(&mut blend, 4, 3);
        put(&mut blend, 8, 0x18);
        put(&mut blend, 16, opacity.to_bits());
        if n == 0 {
            put(&mut blend, 24, 40);
            put(&mut blend, 28, 1 << 5);
            blend[148..164].copy_from_slice(&float_bytes(&ranges));
        } else {
            blend[388..396].copy_from_slice(b"exposure");
            put(&mut blend, 416, u32::from(n == 2));
        }
        rows.push_str(&format!(
            r#"<rdf:li d:num="{n}" d:operation="exposure" d:multi_priority="{n}" d:modversion="7"
                d:enabled="1" d:params="{}" d:blendop_version="14" d:blendop_params="{}"/>"#,
            hex(&params),
            hex(&blend),
        ));
    }
    let mut group = vec![0; 16];
    put(&mut group, 0, 41);
    put(&mut group, 8, 3);
    put(&mut group, 12, 0.85f32.to_bits());
    let circle_bytes = float_bytes(&[0.5, 0.5, 0.19, 0.23]);
    let mut stroke_group = group.clone();
    let mut brush_child = [0; 16];
    put(&mut brush_child, 0, 42);
    put(&mut brush_child, 8, 11);
    put(&mut brush_child, 12, 0.73f32.to_bits());
    stroke_group.extend(brush_child);
    let mut path_child = [0; 16];
    put(&mut path_child, 0, 43);
    put(&mut path_child, 8, 11);
    put(&mut path_child, 12, 0.75f32.to_bits());
    stroke_group.extend(path_child);
    let mut brush = Vec::new();
    for knot in [
        [0.30, 0.30, 0.25, 0.27, 0.40, 0.35, 0.022, 0.028, 0.7, 0.4],
        [0.70, 0.45, 0.58, 0.43, 0.76, 0.48, 0.044, 0.031, 0.9, 0.8],
    ] {
        brush.extend(float_bytes(&knot));
        brush.extend(2u32.to_le_bytes());
    }
    let mut path = Vec::new();
    for knot in [
        [0.17, 0.53, 0.15, 0.58, 0.26, 0.41, 0.030, 0.044],
        [0.30, 0.48, 0.27, 0.45, 0.35, 0.58, 0.025, 0.026],
        [0.26, 0.72, 0.32, 0.70, 0.20, 0.68, 0.052, 0.041],
    ] {
        path.extend(float_bytes(&knot));
        path.extend(2u32.to_le_bytes());
    }
    let xml = format!(
        r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:d="http://darktable.sf.net/">
          <rdf:Description d:xmp_version="5" d:iop_order_version="0" d:history_end="3"
              d:auto_presets_applied="1"
              d:iop_order_list="rawprepare,0,flip,0,exposure,0,exposure,1,exposure,2,crop,0,colorin,0,gamma,0">
            <d:history><rdf:Seq>{rows}</rdf:Seq></d:history>
            <d:masks_history><rdf:Seq>
              <rdf:li d:mask_num="0" d:mask_id="40" d:mask_type="4" d:mask_version="6"
                d:mask_nb="3" d:mask_src="0000000000000000" d:mask_points="{}"/>
              <rdf:li><rdf:Description d:mask_num="0" d:mask_id="41" d:mask_type="1" d:mask_version="6"
                d:mask_nb="1" d:mask_src="0000000000000000" d:mask_points="{}"/></rdf:li>
              <rdf:li d:mask_num="0" d:mask_id="42" d:mask_type="64" d:mask_version="6"
                d:mask_nb="2" d:mask_src="0000000000000000" d:mask_points="{}"/>
              <rdf:li d:mask_num="0" d:mask_id="43" d:mask_type="2" d:mask_version="6"
                d:mask_nb="3" d:mask_src="0000000000000000" d:mask_points="{}"/>
              <rdf:li d:mask_num="2" d:mask_id="41" d:mask_type="1" d:mask_version="6"
                d:mask_nb="1" d:mask_src="0000000000000000" d:mask_points="{}"/>
              <rdf:li d:mask_num="2" d:mask_id="40" d:mask_type="4" d:mask_version="6"
                d:mask_nb="1" d:mask_src="0000000000000000" d:mask_points="{}"/>
            </rdf:Seq></d:masks_history>
          </rdf:Description></rdf:RDF>"##,
        hex(&stroke_group),
        hex(&float_bytes(&[0.2, 0.2, 0.05, 0.1])),
        hex(&brush),
        hex(&path),
        hex(&circle_bytes),
        hex(&group),
    );
    let mut history = History::load_import(
        ImageMetadata::default(),
        LoadOptions::default(),
        read_xmp(&xml).unwrap(),
    )
    .unwrap();
    assert!(history.import_issues().is_empty());
    assert_eq!(history.active_forms()[0].points, circle_bytes);
    let cursor = history.active_rows().len();
    history.set_cursor(cursor - 1).unwrap();
    assert_eq!(history.active_forms()[0].id, 40);
    history.set_cursor(cursor).unwrap();

    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let [width, height] = [147, 127];
    let mosaic: Vec<_> = (0..width * height)
        .map(|i| 0.05 + (i / width + i % width) as f32 / 750.0)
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
    let baseline_display = pipe.read_display().unwrap();
    let roi = Roi {
        x: 0,
        y: 0,
        width: width as usize,
        height: height as usize,
        scale,
    };
    let bias = ImageBias {
        exposure_bias: None,
        highlight_preservation: 0.0,
    };
    pipe.set_native_exposure_history(Some(&history), bias, None)
        .unwrap();
    let (edited, _) = pipe.capture_native_pre_mixer().unwrap();
    let display = pipe.read_display().unwrap();
    assert_ne!(display, baseline_display);

    let mut input = baseline.data;
    let mut output = vec![0.0; input.len()];
    let mut producer = vec![0.0; mosaic.len()];
    Circle {
        center: [0.5, 0.5],
        radius: 0.19,
        feather: 0.23,
    }
    .rasterize_roi([width, height], roi, &Identity, &mut producer)
    .unwrap();
    for weight in &mut producer {
        *weight *= 0.85;
    }
    for n in 0..3 {
        let data = Data::from_committed(0.0, exposures[n], 0.0, 0.0, false);
        lx_op_exposure::process(&data, &input, mosaic.len(), 4, &mut output);
        let consumer;
        let weights = if n == 0 {
            let mut settings = Parameters::for_space(lx_blend::ColorSpace::DisplayRgb);
            settings.flags = 1 << 5;
            settings.points[5] = ranges;
            make_parametric_mask(
                &input,
                roi,
                &output,
                roi,
                &mut producer,
                &settings,
                MaskSettings {
                    opacity_percent: opacities[n],
                    conditional: true,
                    inclusive: false,
                    invert: false,
                },
                RgbMaskSpace::Display(None),
            )
            .unwrap();
            &producer
        } else {
            consumer = {
                let mut weights = producer.clone();
                raw::prepare_mask(&mut weights, opacities[n], n == 2);
                weights
            };
            &consumer
        };
        display::blend(
            &input,
            roi,
            &mut output,
            roi,
            MaskPlane::new(roi, weights).unwrap(),
            BlendMode::NORMAL,
            false,
        )
        .unwrap();
        std::mem::swap(&mut input, &mut output);
    }
    assert!(producer.iter().any(|&weight| weight > 0.0 && weight < 0.75));
    let mut compared = 0;
    for (expected, actual) in input.chunks_exact(4).zip(edited.data.chunks_exact(4)) {
        for (expected, actual) in expected[..3].iter().zip(&actual[..3]) {
            assert_eq!(expected.to_bits(), actual.to_bits(), "sample {compared}");
            compared += 1;
        }
    }
    assert_eq!(compared, mosaic.len() * 3);
    assert!(pipe.run().unwrap().stages.is_empty());
    history.set_cursor(cursor - 1).unwrap();
    pipe.set_native_exposure_history(Some(&history), bias, None)
        .unwrap();
    pipe.run().unwrap();
    let strokes = pipe.read_display().unwrap();
    assert_ne!(strokes, display);
    assert_ne!(strokes, baseline_display);
    pipe.set_native_exposure_history(None, bias, None).unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), baseline_display);
    println!("stored forms and shared raster exposure chain: {compared} exact RGB samples");
}
