//! Presence and Defringe GPU export against the Native CPU picture, including band interiors.

use super::*;
use crate::display::{encode_rgba8, EncodeLut};
use crate::export::{OutputProfile, Settings};
use lx_chroma::colour::{linear_srgb_to_xyz, srgb_decode, xyz_to_cielab, D65};
use lx_semantic::ControlId;
use std::path::Path;

#[test]
fn presence_and_defringe_gpu_export_match_cpu_picture_and_band_seams() {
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

    let mut texture = baseline.clone();
    texture.set(ControlId::Texture, 40.0);
    let mut clarity = baseline.clone();
    clarity.set(ControlId::Clarity, 35.0);
    let mut dehaze = baseline.clone();
    dehaze.set(ControlId::Dehaze, 30.0);
    let mut defringe = baseline.clone();
    defringe.set_defringe(lx_semantic::defringe::Control::PurpleAmount, 70.0);

    let cases: [(&str, SemanticState); 4] = [
        ("texture", texture),
        ("clarity", clarity),
        ("dehaze", dehaze),
        ("defringe", defringe),
    ];

    for (name, state) in cases {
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
        let de = max_delta_e_2000(&gpu, &cpu);
        eprintln!(
            "P8-37 {name}: {}x{} max_abs={max_abs:.6e} max_code16={max_code} seam_abs={seam:.6e} dE2000={de:.4}",
            gpu.w, gpu.h
        );
        assert!(
            max_abs <= 1e-5 || max_code <= 1 || de < 0.5,
            "{name} exceeded 1e-5 linear, 1 code at 16 bit, or dE2000 0.5: max_abs={max_abs} max_code16={max_code} dE2000={de}"
        );
        assert!(
            seam <= 1e-5 || max_code <= 1 || de < 0.5,
            "{name} band seam exceeded 1e-5: seam_abs={seam} dE2000={de}"
        );
    }
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}

/// An unedited photo has capture sharpening on, so it takes the linear route.
/// Its resized export must not go back to a full-size readback and host resize.
#[test]
fn default_photo_resized_export_uses_the_gpu_finalscale() {
    let _quiet = crate::heavy_test();
    if crate::test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
        command.env_remove("LX_GPU");
        command.env_remove("LX_EXPORT_CPU_FINALSCALE");
    }) {
        return;
    }
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let before = lx_library::hash_file(&photo).unwrap();
    let settings = Settings {
        profile: OutputProfile::Rec2020,
        size: crate::export::Size::Percent(50.0),
        ..Settings::default()
    };
    let export = |settings: &Settings| {
        let mut doc = native::Document::open(&photo).unwrap();
        assert!(doc.baseline.sharpening().amount > 0.0, "the default photo is sharpened");
        let image = doc.export_opened(None, settings, None).unwrap().0;
        (image, doc.gpu_resizes())
    };
    let (gpu, resizes) = export(&settings);
    assert_eq!(resizes, 1, "the default photo was not resized on the GPU");
    unsafe { std::env::set_var("LX_EXPORT_CPU_FINALSCALE", "1") };
    let (host, resizes) = export(&settings);
    unsafe { std::env::remove_var("LX_EXPORT_CPU_FINALSCALE") };
    assert_eq!(resizes, 0);
    assert_eq!((gpu.w, gpu.h, gpu.channels), (host.w, host.h, host.channels));
    let max = gpu.data.iter().zip(&host.data).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(gpu.data.iter().chain(&host.data).all(|value| value.is_finite()));
    eprintln!("P8-56 default photo at 50%: {}x{} max_abs={max:e}", gpu.w, gpu.h);
    assert!(max <= 1e-5, "max_abs={max:e}");
    let original = Settings { size: crate::export::Size::Original, ..settings };
    assert_eq!(export(&original).1, 0, "original size has nothing to resize");
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}

/// A mask overlay on a default photo is composited on the GPU at full size. A
/// smaller export has to resize that composite before it is read back.
#[test]
fn masked_resized_export_uses_the_gpu_finalscale() {
    let _quiet = crate::heavy_test();
    if crate::test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
        command.env_remove("LX_GPU");
        command.env_remove("LX_EXPORT_CPU_FINALSCALE");
    }) {
        return;
    }
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let before = lx_library::hash_file(&photo).unwrap();
    // A parametric layer outside a group takes the overlay route.
    let mut range = lx_semantic::masks::Layer::new(1);
    range.components.push(lx_semantic::masks::Component::new(lx_semantic::masks::Source::Parametric {
        channel: 0,
        points: [0.05, 0.2, 0.8, 0.95],
    }));
    range.adjustments.exposure = 0.35;
    let settings = Settings {
        profile: OutputProfile::Rec2020,
        size: crate::export::Size::Percent(50.0),
        ..Settings::default()
    };
    let export = |settings: &Settings, masked: bool| {
        let mut doc = native::Document::open(&photo).unwrap();
        let mut state = doc.baseline.clone();
        assert!(state.sharpening().amount > 0.0, "the default photo is sharpened");
        if masked {
            state.mask_layers = vec![range.clone()];
            assert!(!crate::masks::native::needed(&state.mask_layers), "this mask no longer takes the overlay route");
        }
        let image = doc.export_opened(Some(&state), settings, None).unwrap().0;
        (image, doc.gpu_resizes())
    };
    let (gpu, resizes) = export(&settings, true);
    assert_eq!(resizes, 1, "the composite was not resized on the GPU");
    unsafe { std::env::set_var("LX_EXPORT_CPU_FINALSCALE", "1") };
    let (host, resizes) = export(&settings, true);
    unsafe { std::env::remove_var("LX_EXPORT_CPU_FINALSCALE") };
    assert_eq!(resizes, 0);
    assert_eq!((gpu.w, gpu.h, gpu.channels), (host.w, host.h, host.channels));
    let max = gpu.data.iter().zip(&host.data).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(gpu.data.iter().chain(&host.data).all(|value| value.is_finite()));
    eprintln!("P8-57 masked photo at 50%: {}x{} max_abs={max:e}", gpu.w, gpu.h);
    assert!(max <= 1e-5, "max_abs={max:e}");
    assert!(export(&settings, false).0.data != gpu.data, "the mask changed nothing");
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}

/// The file of a default photo is built from 8-bit rows. They have to be the
/// bytes that the encoder made from the whole float picture.
#[test]
fn default_photo_jpeg_rows_match_the_float_picture() {
    let _quiet = crate::heavy_test();
    use crate::export::{Format, Picture, Size};
    if crate::test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
        command.env_remove("LX_GPU");
    }) {
        return;
    }
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let before = lx_library::hash_file(&photo).unwrap();
    let jpeg = Settings { format: Format::Jpeg { quality: 95, subsampling: Default::default() }, ..Settings::default() };
    let mut doc = native::Document::open(&photo).unwrap();
    assert!(doc.baseline.sharpening().amount > 0.0, "the default photo is sharpened");
    for profile in [OutputProfile::Srgb, OutputProfile::Rec2020] {
        let settings = Settings { size: Size::Original, sharpening: None, profile, ..jpeg.clone() };
        let (float, float_icc) = doc.export_opened(None, &settings, None).unwrap();
        let (picture, icc) = doc.export_file(None, &settings, None).unwrap();
        let Picture::Rgb8 { w, h, data } = picture else { panic!("the default photo went through a float picture") };
        assert_eq!((w, h, icc.len()), (float.w, float.h, float_icc.len()));
        let expected = float.data.chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]].map(|v| (v * 255.0).clamp(0.0, 255.0).round() as u8));
        assert_eq!(data.len(), float.data.len() / 4 * 3);
        assert!(data.iter().copied().eq(expected), "8-bit rows differ from the float picture");
    }
    let half = Settings { size: Size::Percent(50.0), ..jpeg };
    assert!(matches!(doc.export_file(None, &half, None).unwrap().0, Picture::Float(_)));
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}

#[test]
fn local_mask_adjustments_gpu_export_match_cpu_picture_and_band_seams() {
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

    let mut contrast = lx_semantic::masks::Layer::new(1);
    contrast.components.push(lx_semantic::masks::Component::new(lx_semantic::masks::Source::Circle {
        center: [0.48, 0.52],
        radius: 0.22,
        feather: 0.08,
    }));
    contrast.adjustments.set_local_value("basic.contrast", 40.0);

    let mut white_balance = lx_semantic::masks::Layer::new(2);
    white_balance.components.push(lx_semantic::masks::Component::new(lx_semantic::masks::Source::Circle {
        center: [0.55, 0.45],
        radius: 0.2,
        feather: 0.07,
    }));
    white_balance.adjustments.set_local_value("basic.temp", 25.0);
    white_balance.adjustments.set_local_value("basic.tint", -10.0);

    let cases: [(&str, SemanticState); 2] = [
        ("local-contrast", {
            let mut state = baseline.clone();
            state.mask_layers = vec![contrast];
            state
        }),
        ("local-wb", {
            let mut state = baseline.clone();
            state.mask_layers = vec![white_balance];
            state
        }),
    ];

    for (name, state) in cases {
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
        let de = max_delta_e_2000(&gpu, &cpu);
        eprintln!(
            "P8-37 {name}: {}x{} max_abs={max_abs:.6e} max_code16={max_code} seam_abs={seam:.6e} dE2000={de:.4}",
            gpu.w, gpu.h
        );
        assert!(
            max_abs <= 1e-5 || max_code <= 1 || de < 0.5,
            "{name} exceeded 1e-5 linear, 1 code at 16 bit, or dE2000 0.5: max_abs={max_abs} max_code16={max_code} dE2000={de}"
        );
        assert!(
            seam <= 1e-5 || max_code <= 1 || de < 0.5,
            "{name} band seam exceeded 1e-5: seam_abs={seam} dE2000={de}"
        );
    }
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}

#[test]
fn cropped_local_mask_gpu_export_matches_cpu_picture() {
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
    let mut state = native_edit_root(&photo).unwrap();
    let mut geometry = state.geometry();
    geometry.set_crop([0.12, 0.1, 0.88, 0.9]);
    state.set_geometry(geometry);
    let mut layer = lx_semantic::masks::Layer::new(1);
    layer.components.push(lx_semantic::masks::Component::new(lx_semantic::masks::Source::Circle {
        center: [0.5, 0.5],
        radius: 0.28,
        feather: 0.08,
    }));
    layer.adjustments.set_local_value("basic.contrast", 35.0);
    state.mask_layers = vec![layer];

    let gpu = native::Document::export(&photo, Some(&state), &settings).unwrap().0;
    unsafe { std::env::set_var("LX_GPU", "off") };
    let cpu = native::Document::export(&photo, Some(&state), &settings).unwrap().0;
    unsafe { std::env::remove_var("LX_GPU") };
    assert_eq!((gpu.w, gpu.h, gpu.channels), (cpu.w, cpu.h, cpu.channels));
    let mut max_abs = 0.0f32;
    let mut max_code = 0i32;
    for (a, b) in gpu.data.iter().zip(&cpu.data) {
        assert!(a.is_finite() && b.is_finite());
        max_abs = max_abs.max((a - b).abs());
        let ca = (a.clamp(0.0, 1.0) * 65535.0).round() as i32;
        let cb = (b.clamp(0.0, 1.0) * 65535.0).round() as i32;
        max_code = max_code.max((ca - cb).abs());
    }
    let de = max_delta_e_2000(&gpu, &cpu);
    eprintln!(
        "P8-37 crop-local: {}x{} max_abs={max_abs:.6e} max_code16={max_code} dE2000={de:.4}",
        gpu.w, gpu.h
    );
    assert!(
        max_abs <= 1e-5 || max_code <= 1 || de < 0.5,
        "crop-local exceeded 1e-5 linear, 1 code at 16 bit, or dE2000 0.5: max_abs={max_abs} max_code16={max_code} dE2000={de}"
    );
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}

fn max_delta_e_2000(a: &lx_core::ImageF32, b: &lx_core::ImageF32) -> f32 {
    let lut = EncodeLut::new();
    let mut left = vec![0u8; a.data.len()];
    let mut right = vec![0u8; b.data.len()];
    encode_rgba8(a, &lut, &mut left);
    encode_rgba8(b, &lut, &mut right);
    left.chunks_exact(4)
        .zip(right.chunks_exact(4))
        .map(|(p, q)| delta_e_2000(lab_of(p), lab_of(q)))
        .fold(0.0, f32::max)
}

fn lab_of(px: &[u8]) -> [f32; 3] {
    let rgb = [
        srgb_decode(f32::from(px[0]) / 255.0),
        srgb_decode(f32::from(px[1]) / 255.0),
        srgb_decode(f32::from(px[2]) / 255.0),
    ];
    xyz_to_cielab(linear_srgb_to_xyz(rgb), D65)
}

pub(super) fn delta_e_2000(lab1: [f32; 3], lab2: [f32; 3]) -> f32 {
    let [l1, a1, b1] = lab1.map(f64::from);
    let [l2, a2, b2] = lab2.map(f64::from);
    let c1 = (a1 * a1 + b1 * b1).sqrt();
    let c2 = (a2 * a2 + b2 * b2).sqrt();
    let cbar = 0.5 * (c1 + c2);
    let g = 0.5 * (1.0 - (cbar.powi(7) / (cbar.powi(7) + 25f64.powi(7))).sqrt());
    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let c1p = (a1p * a1p + b1 * b1).sqrt();
    let c2p = (a2p * a2p + b2 * b2).sqrt();
    let h1p = b1.atan2(a1p).to_degrees().rem_euclid(360.0);
    let h2p = b2.atan2(a2p).to_degrees().rem_euclid(360.0);
    let dlp = l2 - l1;
    let dcp = c2p - c1p;
    let mut dhp = h2p - h1p;
    if dhp > 180.0 {
        dhp -= 360.0;
    } else if dhp < -180.0 {
        dhp += 360.0;
    }
    if c1p * c2p == 0.0 {
        dhp = 0.0;
    }
    let dhp_term = 2.0 * (c1p * c2p).sqrt() * (dhp.to_radians() / 2.0).sin();
    let lbar = 0.5 * (l1 + l2);
    let cbarp = 0.5 * (c1p + c2p);
    let hsum = h1p + h2p;
    let hbar = if c1p * c2p == 0.0 {
        hsum
    } else if (h1p - h2p).abs() <= 180.0 {
        0.5 * hsum
    } else if hsum < 360.0 {
        0.5 * (hsum + 360.0)
    } else {
        0.5 * (hsum - 360.0)
    };
    let t = 1.0 - 0.17 * (hbar - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hbar).to_radians().cos()
        + 0.32 * (3.0 * hbar + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hbar - 63.0).to_radians().cos();
    let dtheta = 30.0 * (-(((hbar - 275.0) / 25.0).powi(2))).exp();
    let rc = 2.0 * (cbarp.powi(7) / (cbarp.powi(7) + 25f64.powi(7))).sqrt();
    let sl = 1.0 + (0.015 * (lbar - 50.0).powi(2)) / (20.0 + (lbar - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cbarp;
    let sh = 1.0 + 0.015 * cbarp * t;
    let rt = -(2.0 * dtheta).to_radians().sin() * rc;
    ((dlp / sl).powi(2)
        + (dcp / sc).powi(2)
        + (dhp_term / sh).powi(2)
        + rt * (dcp / sc) * (dhp_term / sh))
        .sqrt() as f32
}


/// Hash the exported samples, excluding the timestamp in the ICC header.
#[test]
fn original_presence_export_fingerprint() {
    let _quiet = crate::heavy_test();
    if crate::test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan").env_remove("LX_GPU");
    }) { return; }
    let work = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    let mut inputs = vec![work.join("corpus/d750.nef")];
    if std::env::var_os("LX_P875_THREE_CAMERAS").is_some() {
        inputs.push(work.join("fullcorpus/nikon/Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF"));
        inputs.push(work.join("fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF"));
    }
    for photo in inputs {
        let before = lx_library::hash_file(&photo).unwrap();
        let mut doc = native::Document::open(&photo).unwrap();
        let mut state = doc.baseline.clone();
        for id in [ControlId::Texture, ControlId::Clarity, ControlId::Dehaze] {
            state.set(id, 30.);
        }
        let settings = Settings { profile: OutputProfile::Rec2020, ..Default::default() };
        let image = doc.export_opened(Some(&state), &settings, None).unwrap().0;
        assert_eq!(doc.gpu_resizes(), 0);
        assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
        assert!(image.data.iter().all(|x| x.is_finite()));
        eprintln!("P8-75 original {}x{} {:016x}", image.w, image.h, fnv(&image.data));
    }
}

#[test]
fn resized_presence_matches_host_linear_and_png16() {
    let _quiet = crate::heavy_test();
    if crate::test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan")
            .env_remove("LX_GPU").env_remove("LX_EXPORT_CPU_FINALSCALE");
    }) { return; }
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let before = lx_library::hash_file(&photo).unwrap();
    for id in [ControlId::Texture, ControlId::Clarity, ControlId::Dehaze] {
        let export = |gpu: bool| {
            let temp = crate::test_support::scratch("presence-png-");
            let settings = Settings {
                destination: temp.path().to_owned(),
                profile: OutputProfile::Rec2020,
                format: crate::export::Format::Png { sixteen_bit: true },
                size: crate::export::Size::Percent(50.),
                ..Default::default()
            };
            let mut doc = native::Document::open(&photo).unwrap();
            let mut state = doc.baseline.clone();
            state.set(id, 30.);
            let (image, icc) = doc.export_opened(Some(&state), &settings, None).unwrap();
            assert_eq!(doc.gpu_resizes(), u64::from(gpu), "{id:?}");
            assert!(image.data.iter().all(|x| x.is_finite()));
            let path = crate::export::publish(&image, &icc, &settings, &Default::default(),
                &photo, 1, &Default::default()).unwrap();
            let png = image::open(path).unwrap();
            let rgb = png.as_rgb16().unwrap();
            assert_eq!(rgb.dimensions(), (image.w, image.h));
            (image, rgb.as_raw().clone())
        };
        let (gpu, a) = export(true);
        unsafe { std::env::set_var("LX_EXPORT_CPU_FINALSCALE", "1") };
        let (host, b) = export(false);
        unsafe { std::env::remove_var("LX_EXPORT_CPU_FINALSCALE") };
        assert_eq!((gpu.w, gpu.h, gpu.channels), (host.w, host.h, host.channels));
        let linear = gpu.data.iter().zip(&host.data).map(|(a,b)| (a-b).abs()).fold(0., f32::max);
        let code = a.iter().zip(&b).map(|(a,b)| a.abs_diff(*b)).max().unwrap();
        eprintln!("P8-75 {id:?} linear={linear:e} png16={code}");
        assert!(linear <= 1e-5 && code <= 1);
    }
    assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
}
