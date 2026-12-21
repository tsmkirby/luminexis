// SPDX-License-Identifier: GPL-3.0-or-later
use lx_blend::{MaskPlane, Roi, raw, refinement};

fn read_words(bytes: &mut &[u8], count: usize) -> Vec<f32> {
    let (samples, rest) = bytes.split_at(count * 4);
    *bytes = rest;
    samples
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

fn compare(label: &str, got: &[f32], expected: &[f32]) -> usize {
    assert_eq!(got.len(), expected.len(), "{label}");
    let mut errors = 0;
    for (index, (&actual, &reference)) in got.iter().zip(expected).enumerate() {
        if actual.to_bits() != reference.to_bits() {
            if errors == 0 {
                eprintln!(
                    "{label}[{index}] {actual} ({:08x}) != {reference} ({:08x})",
                    actual.to_bits(),
                    reference.to_bits()
                );
            }
            errors += 1;
        }
    }
    println!("{label}: {} / {} exact", got.len() - errors, got.len());
    errors
}

fn main() {
    let capture = std::fs::read(std::env::args_os().nth(1).expect("refinement capture")).unwrap();
    let (magic, mut bytes) = capture.split_at(4);
    assert_eq!(magic, b"LXR2");
    let shapes = read_words(&mut bytes, 1)[0].to_bits();
    let mut errors = 0;
    for shape in 0..shapes {
        let meta = read_words(&mut bytes, 3);
        let roi = Roi {
            x: 0,
            y: 0,
            width: meta[0].to_bits() as usize,
            height: meta[1].to_bits() as usize,
            scale: meta[2],
        };
        let n = roi.width * roi.height;
        let mask = read_words(&mut bytes, n);
        let expected = read_words(&mut bytes, n);
        let guide = read_words(&mut bytes, 4 * n);
        let mut blurred = mask.clone();
        refinement::blur(&mut blurred, roi, 2.375, 1.0).unwrap();
        errors += compare(&format!("{shape} blur"), &blurred, &expected);
        for (index, (window, weight, epsilon)) in [(1, 1.0, 1.0), (3, 10.0, 0.5), (7, 100.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            let got = refinement::guided_feather(
                MaskPlane::new(roi, &mask).unwrap(),
                &guide,
                4,
                window,
                weight,
                epsilon,
            )
            .unwrap();
            errors += compare(
                &format!("{shape} feather {index}"),
                &got,
                &read_words(&mut bytes, n),
            );
        }
        let rgb: &[[f32; 4]] = guide.as_chunks::<4>().0;
        for (i, (temperature, level)) in [(None, 0.54375), (Some([1.73, 1.0, 2.39]), -0.3175)]
            .into_iter()
            .enumerate()
        {
            let expected = read_words(&mut bytes, n);
            let expected_response = read_words(&mut bytes, n);
            let detail = read_words(&mut bytes, n);
            let scharr = refinement::scharr(rgb, roi, temperature).unwrap();
            errors += compare(&format!("{shape} scharr {i}"), &scharr, &expected);
            let response =
                refinement::detail_response(MaskPlane::new(roi, &expected).unwrap(), level)
                    .unwrap();
            errors += compare(
                &format!("{shape} response {i}"),
                &response,
                &expected_response,
            );
            let got =
                refinement::detail_mask(MaskPlane::new(roi, &scharr).unwrap(), level).unwrap();
            errors += compare(&format!("{shape} detail {i}"), &got, &detail);
        }
        for (i, (brightness, opacity)) in [0.0, 0.435, -0.742, 1.0, -1.0, 0.0, 0.93]
            .into_iter()
            .zip([77.17, 59.3, 92.7, 100.0, 100.0, 0.01, 0.009])
            .enumerate()
        {
            let mut current = mask.clone();
            if i == 6 {
                current.fill(0.0);
            } else {
                raw::prepare_mask(&mut current, opacity, i == 0 || i == 2);
            }
            if i == 1 {
                refinement::blur(&mut current, roi, 2.375, 1.0).unwrap();
            }
            refinement::tone_curve(
                &mut current,
                if i & 1 != 0 { -0.667 } else { 0.213 },
                brightness,
                opacity,
            );
            errors += compare(
                &format!("{shape} raster refine {i}"),
                &current,
                &read_words(&mut bytes, n),
            );
        }
        let guide_roi = Roi {
            x: -1,
            y: -1,
            width: roi.width + 2,
            height: roi.height + 2,
            ..roi
        };
        let mut wider = vec![0.0; guide_roi.width * guide_roi.height * 4];
        for y in 0..roi.height {
            let start = ((y + 1) * guide_roi.width + 1) * 4;
            wider[start..start + roi.width * 4]
                .copy_from_slice(&guide[y * roi.width * 4..][..roi.width * 4]);
        }
        let output: Vec<_> = guide.iter().map(|x| 1.0 - x).collect();
        use refinement::FeatherGuide::*;
        for (i, feather_guide) in [
            InputBeforeBlur,
            OutputBeforeBlur,
            InputAfterBlur,
            OutputAfterBlur,
        ]
        .into_iter()
        .enumerate()
        {
            let mut current = mask.clone();
            raw::prepare_mask(&mut current, 54.375, false);
            refinement::PostRefinement {
                feather_radius: 1.85,
                feather_guide,
                feather_version: (i & 1) as u32,
                blur_radius: 2.375,
                contrast: 0.137,
                brightness: -0.215,
                opacity_percent: 54.375,
            }
            .apply(
                &mut current,
                roi,
                1.0,
                Some(refinement::RefinementImages {
                    input: &wider,
                    input_roi: guide_roi,
                    output: &output,
                    channels: 4,
                    space: lx_blend::ColorSpace::DisplayRgb,
                }),
            )
            .unwrap();
            errors += compare(
                &format!("{shape} post chain {i}"),
                &current,
                &read_words(&mut bytes, n),
            );
        }
    }
    assert!(bytes.is_empty());
    assert_eq!(errors, 0, "different mask samples");
}
