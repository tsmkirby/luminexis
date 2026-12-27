//! Masked GPU export against the Native CPU picture, including band interiors.

use super::*;
use crate::export::{OutputProfile, Settings};
use lx_semantic::masks::{Component, Layer, Source};
use std::path::Path;

#[test]
fn masked_gpu_export_matches_cpu_picture_and_band_seams() {
    let _quiet = crate::heavy_test();
    if crate::test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
        command.env_remove("LX_GPU");
    }) {
        return;
    }
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let before = lx_library::hash_file(&photo).unwrap();
    let settings = Settings {
        profile: OutputProfile::Rec2020,
        ..Settings::default()
    };
    let baseline = native_edit_root(&photo).unwrap();

    let mut circle = Layer::new(1);
    circle.components.push(Component::new(Source::Circle {
        center: [0.48, 0.52],
        radius: 0.22,
        feather: 0.08,
    }));
    circle.adjustments.exposure = 0.7;

    let mut gradient = Layer::new(2);
    gradient.components.push(Component::new(Source::Geometry {
        shape: lx_mask::Shape::Linear {
            from: [0.15, 0.2],
            to: [0.85, 0.8],
        },
    }));
    gradient.adjustments.exposure = -0.45;

    let mut range = Layer::new(3);
    range.components.push(Component::new(Source::Parametric {
        channel: 0,
        points: [0.05, 0.2, 0.8, 0.95],
    }));
    range.adjustments.exposure = 0.35;

    let mut grouped = [
        Layer::group(10),
        Layer::new(11),
        Layer::new(12),
    ];
    grouped[1].parent = Some(10);
    grouped[2].parent = Some(10);
    grouped[1].components.push(Component::new(Source::Circle {
        center: [0.35, 0.5],
        radius: 0.16,
        feather: 0.06,
    }));
    grouped[2].components.push(Component::new(Source::Ellipse {
        center: [0.66, 0.55],
        radii: [0.14, 0.18],
        feather: 0.05,
    }));
    grouped[2].components.push(Component {
        source: Source::Path {
            points: vec![[0.33, 0.42], [0.43, 0.52], [0.34, 0.59]],
            feather: 0.015,
        },
        mode: lx_mask::Mode::Subtract,
        invert: false,
    });
    grouped[0].adjustments.exposure = 0.55;
    grouped[1].adjustments.exposure = -0.25;

    let cases: [(&str, Vec<Layer>); 4] = [
        ("circle", vec![circle]),
        ("gradient", vec![gradient]),
        ("parametric", vec![range]),
        ("grouped", grouped.to_vec()),
    ];

    for (name, layers) in cases {
        let mut state = baseline.clone();
        state.mask_layers = layers;
        let gpu = native::Document::export(&photo, Some(&state), &settings).unwrap().0;
        unsafe { std::env::set_var("LX_GPU", "off") };
        let cpu = native::Document::export(&photo, Some(&state), &settings).unwrap().0;
        unsafe { std::env::remove_var("LX_GPU") };
        assert_eq!((gpu.w, gpu.h, gpu.channels), (cpu.w, cpu.h, cpu.channels), "{name} extent");
        let mut max_abs = 0.0f32;
        let mut max_code = 0i32;
        for (a, b) in gpu.data.iter().zip(&cpu.data) {
            assert!(a.is_finite() && b.is_finite(), "{name} non-finite");
            max_abs = max_abs.max((a - b).abs());
            let ca = (a.clamp(0.0, 1.0) * 65535.0).round() as i32;
            let cb = (b.clamp(0.0, 1.0) * 65535.0).round() as i32;
            max_code = max_code.max((ca - cb).abs());
        }
        let mut seam = 0.0f32;
        let stride = gpu.w as usize * 4;
        for y in [1472usize, 2944, 4416] {
            if y == 0 || y >= gpu.h as usize {
                continue;
            }
            for row in [y - 1, y, y + 1] {
                if row >= gpu.h as usize {
                    continue;
                }
                let start = row * stride;
                for (a, b) in gpu.data[start..start + stride].iter().zip(&cpu.data[start..start + stride]) {
                    seam = seam.max((a - b).abs());
                }
            }
        }
        eprintln!(
            "P8-27 {name}: {}x{} max_abs={max_abs:.6e} max_code16={max_code} seam_abs={seam:.6e}",
            gpu.w, gpu.h
        );
        assert!(
            max_abs <= 1e-5 || max_code <= 1,
            "{name} exceeded 1e-5 linear or 1 code at 16 bit: max_abs={max_abs} max_code16={max_code}"
        );
        assert!(
            seam <= 1e-5 || max_code <= 1,
            "{name} band seam exceeded 1e-5: seam_abs={seam}"
        );
    }
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}
