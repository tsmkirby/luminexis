use lcms2::{CIELab, CIELabExt, Intent, PixelFormat, Profile, Transform};
use lcms2_sys as ffi;
use moxcms::{ColorProfile, InterpolationMethod, Layout, RenderingIntent, TransformOptions};
use std::ptr;
use std::time::Instant;

fn serialize(profile: ffi::HPROFILE) -> Vec<u8> {
    unsafe {
        let mut size = 0;
        assert_ne!(
            ffi::cmsSaveProfileToMem(profile, ptr::null_mut(), &mut size),
            0
        );
        let mut bytes = vec![0; size as usize];
        assert_ne!(
            ffi::cmsSaveProfileToMem(profile, bytes.as_mut_ptr().cast(), &mut size),
            0
        );
        assert_ne!(ffi::cmsCloseProfile(profile), 0);
        bytes
    }
}

// Matrixless, with identity shapers and a cross-channel term in the 2^3 CLUT.
// The cross-channel term distinguishes tetrahedral from trilinear interpolation.
fn synthetic(version: f64) -> Vec<u8> {
    unsafe {
        let ctx = ptr::null_mut();
        let profile = ffi::cmsCreateProfilePlaceholder(ctx);
        assert!(!profile.is_null());
        ffi::cmsSetProfileVersion(profile, version);
        ffi::cmsSetDeviceClass(profile, ffi::ProfileClassSignature::DisplayClass);
        ffi::cmsSetColorSpace(profile, ffi::ColorSpaceSignature::RgbData);
        ffi::cmsSetPCS(profile, ffi::ColorSpaceSignature::LabData);
        let white = ffi::CIEXYZ {
            X: 0.9642,
            Y: 1.0,
            Z: 0.8249,
        };
        assert_ne!(
            ffi::cmsWriteTag(
                profile,
                ffi::TagSignature::MediaWhitePointTag,
                (&white as *const ffi::CIEXYZ).cast()
            ),
            0
        );
        let curve = ffi::cmsBuildGamma(ctx, 1.0);
        assert!(!curve.is_null());
        let curves = [curve.cast_const(); 3];
        for tag in [ffi::TagSignature::AToB0Tag, ffi::TagSignature::BToA0Tag] {
            let mut table = Vec::new();
            for r in 0..2 {
                for g in 0..2 {
                    for b in 0..2 {
                        table.extend([
                            (8192 + 8192 * (r + g + b) + 4096 * r * g) as u16,
                            (32768 + 4096 * (r - g)) as u16,
                            (32768 + 4096 * (b - g)) as u16,
                        ]);
                    }
                }
            }
            let pipeline = ffi::cmsPipelineAlloc(ctx, 3, 3);
            assert!(!pipeline.is_null());
            for stage in [
                ffi::cmsStageAllocToneCurves(ctx, 3, curves.as_ptr()),
                ffi::cmsStageAllocCLut16bit(ctx, 2, 3, 3, table.as_ptr()),
                ffi::cmsStageAllocToneCurves(ctx, 3, curves.as_ptr()),
            ] {
                assert!(!stage.is_null());
                assert_ne!(
                    ffi::cmsPipelineInsertStage(pipeline, ffi::StageLoc::AT_END, stage),
                    0
                );
            }
            assert_ne!(ffi::cmsWriteTag(profile, tag, pipeline.cast()), 0);
            ffi::cmsPipelineFree(pipeline);
        }
        ffi::cmsFreeToneCurve(curve);
        serialize(profile)
    }
}

fn lab(pixel: &[f32]) -> CIELab {
    CIELab {
        L: pixel[0] as f64,
        a: pixel[1] as f64,
        b: pixel[2] as f64,
    }
}

fn decode_lab(pixel: &[f32]) -> [f32; 3] {
    [
        pixel[0] * 100.0,
        pixel[1] * 255.0 - 128.0,
        pixel[2] * 255.0 - 128.0,
    ]
}

fn cube() -> Vec<[f32; 3]> {
    let mut samples = Vec::new();
    for r in 0..=48 {
        for g in 0..=48 {
            for b in 0..=48 {
                samples.push([r as f32 / 48.0, g as f32 / 48.0, b as f32 / 48.0]);
            }
        }
    }
    samples
}

#[test]
fn synthetic_input_and_output_gate() {
    evaluate(false);
}

#[test]
fn synthetic_with_explicit_intent_fallback_and_generic_lab() {
    evaluate(true);
}

fn evaluate(workaround: bool) {
    let lab_bytes = serialize(unsafe { ffi::cmsCreateLab4Profile(ptr::null()) });
    let reference_lab = Profile::new_icc(&lab_bytes).unwrap();
    let mut candidate_lab = if workaround {
        ColorProfile::new_lab()
    } else {
        ColorProfile::new_from_slice(&lab_bytes).unwrap()
    };
    if workaround {
        candidate_lab.pcs = moxcms::DataColorSpace::Lab;
        fill_missing_intents(&mut candidate_lab);
    }
    let samples = cube();
    let lab_samples: Vec<_> = samples.iter().map(|p| decode_lab(p)).collect();
    let mut failed = 0;
    for version in [2.1, 4.3] {
        let bytes = synthetic(version);
        let reference = Profile::new_icc(&bytes).unwrap();
        assert!(!reference.is_matrix_shaper());
        let mut candidate = ColorProfile::new_from_slice(&bytes).unwrap();
        if workaround {
            fill_missing_intents(&mut candidate);
        }
        for (intent, rendering_intent) in [
            (Intent::Perceptual, RenderingIntent::Perceptual),
            (
                Intent::RelativeColorimetric,
                RenderingIntent::RelativeColorimetric,
            ),
            (Intent::Saturation, RenderingIntent::Saturation),
            (
                Intent::AbsoluteColorimetric,
                RenderingIntent::AbsoluteColorimetric,
            ),
        ] {
            let options = TransformOptions {
                rendering_intent,
                allow_use_cicp_transfer: false,
                prefer_fixed_point: false,
                interpolation_method: InterpolationMethod::Tetrahedral,
                ..Default::default()
            };
            let to_lab = Transform::<[f32; 3], [f32; 3]>::new(
                &reference,
                PixelFormat::RGB_FLT,
                &reference_lab,
                PixelFormat::Lab_FLT,
                intent,
            )
            .unwrap();
            let from_lab = Transform::<[f32; 3], [f32; 3]>::new(
                &reference_lab,
                PixelFormat::Lab_FLT,
                &reference,
                PixelFormat::RGB_FLT,
                intent,
            )
            .unwrap();
            for output in [false, true] {
                let (src, dst) = if output {
                    (&candidate_lab, &candidate)
                } else {
                    (&candidate, &candidate_lab)
                };
                let transform = match src.create_transform_f32(
                    Layout::Rgb,
                    dst,
                    Layout::Rgb,
                    options,
                ) {
                    Ok(t) => t,
                    Err(e) => {
                        println!("workaround={workaround} v{version} {intent:?} output={output}: construction FAILED {e:?}");
                        failed += 1;
                        continue;
                    }
                };
                let mut expected = vec![[0.0; 3]; samples.len()];
                let start = Instant::now();
                if output {
                    from_lab.transform_pixels(&lab_samples, &mut expected);
                } else {
                    to_lab.transform_pixels(&samples, &mut expected);
                }
                let reference_time = start.elapsed();
                let mut actual = vec![0.0; samples.len() * 3];
                let input = samples.as_flattened();
                let start = Instant::now();
                transform.transform(input, &mut actual).unwrap();
                let candidate_time = start.elapsed();
                let mut threaded = vec![0.0; actual.len()];
                lx_par::par_bands_mut(&mut threaded, 3, 1024, |offset, band| {
                    transform
                        .transform(&input[offset * 3..offset * 3 + band.len()], band)
                        .unwrap();
                });
                let invariant = actual
                    .iter()
                    .zip(&threaded)
                    .all(|(a, b)| a.to_bits() == b.to_bits());
                let mut actual: Vec<[f32; 3]> = actual
                    .chunks_exact(3)
                    .map(|p| {
                        if output {
                            [p[0], p[1], p[2]]
                        } else {
                            decode_lab(p)
                        }
                    })
                    .collect();
                let mut max_abs = 0.0f64;
                let mut max_de = 0.0f64;
                // Input gate compares linear D50 XYZ via the reference Lab?XYZ transform.
                // Synthetic output samples are linear device coordinates.
                let mut expected_lab = expected.clone();
                let mut actual_lab = actual.clone();
                if output {
                    to_lab.transform_pixels(&expected, &mut expected_lab);
                    to_lab.transform_pixels(&actual, &mut actual_lab);
                } else {
                    let xyz = Profile::new_xyz();
                    let to_xyz = Transform::<[f32; 3], [f32; 3]>::new(
                        &reference_lab,
                        PixelFormat::Lab_FLT,
                        &xyz,
                        PixelFormat::XYZ_FLT,
                        Intent::RelativeColorimetric,
                    )
                    .unwrap();
                    to_xyz.transform_pixels(&expected_lab, &mut expected);
                    to_xyz.transform_pixels(&actual_lab, &mut actual);
                }
                for (((got, want), got_lab), want_lab) in actual
                    .iter()
                    .zip(&expected)
                    .zip(&actual_lab)
                    .zip(&expected_lab)
                {
                    for c in 0..3 {
                        assert!(got[c].is_finite() && want[c].is_finite());
                        max_abs = max_abs.max((got[c] as f64 - want[c] as f64).abs());
                    }
                    max_de =
                        max_de.max(lab(got_lab).cie2000_delta_e(&lab(want_lab), 1.0, 1.0, 1.0));
                }
                let pass = max_abs <= 1e-4 && max_de <= 0.1 && invariant;
                println!("workaround={workaround} v{version} {intent:?} output={output}: dE00={max_de:.8} max_abs={max_abs:.8} invariant={invariant} lcms={reference_time:?} moxcms={candidate_time:?} pass={pass}");
                failed += usize::from(!pass);
            }
        }
    }
    assert_eq!(failed, 0, "P4-69 parity gate failed");
}

// This experiment fills absent intent tags using the perceptual LUT, as lcms2
// does for these synthetic profiles. It does not emulate BPC or absolute adaptation.
fn fill_missing_intents(profile: &mut ColorProfile) {
    if profile.lut_a_to_b_colorimetric.is_none() {
        profile.lut_a_to_b_colorimetric = profile.lut_a_to_b_perceptual.clone();
    }
    if profile.lut_a_to_b_saturation.is_none() {
        profile.lut_a_to_b_saturation = profile.lut_a_to_b_perceptual.clone();
    }
    if profile.lut_b_to_a_colorimetric.is_none() {
        profile.lut_b_to_a_colorimetric = profile.lut_b_to_a_perceptual.clone();
    }
    if profile.lut_b_to_a_saturation.is_none() {
        profile.lut_b_to_a_saturation = profile.lut_b_to_a_perceptual.clone();
    }
}

#[test]
fn captured_output_profile_gate() {
    let fixture_root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ports/fixtures/colorout");
    let mut profiles: Vec<_> = std::fs::read_dir(fixture_root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_str().unwrap();
            (name.starts_with("builtins-") && name.ends_with("i0-lcms.profile.icc"))
                || name.starts_with("p434-shaper") && name.ends_with(".icc")
                || name.starts_with("synthetic-") && name.ends_with(".icc")
                || name == "p434-proof-narrow.icc"
        })
        .collect();
    profiles.sort();
    assert!(!profiles.is_empty());
    let lab_bytes = serialize(unsafe { ffi::cmsCreateLab4Profile(ptr::null()) });
    let reference_lab = Profile::new_icc(&lab_bytes).unwrap();
    let xyz = Profile::new_xyz();
    let mut candidate_lab = ColorProfile::new_lab();
    candidate_lab.pcs = moxcms::DataColorSpace::Lab;
    fill_missing_intents(&mut candidate_lab);
    let mut failed = 0;
    let samples = cube();
    for path in profiles {
        let name = path.file_name().unwrap().to_str().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let reference = Profile::new_icc(&bytes).unwrap();
        let mut candidate = match ColorProfile::new_from_slice(&bytes) {
            Ok(profile) => profile,
            Err(e) => {
                println!("{name}: parse FAILED {e:?}");
                failed += 4;
                continue;
            }
        };
        fill_missing_intents(&mut candidate);
        // Generate in-gamut Lab samples from each device's dense RGB cube using
        // lcms2. Score RGB?Lab and linear RGB?XYZ after the candidate output.
        let to_lab = Transform::<[f32; 3], [f32; 3]>::new(
            &reference,
            PixelFormat::RGB_FLT,
            &reference_lab,
            PixelFormat::Lab_FLT,
            Intent::RelativeColorimetric,
        )
        .unwrap();
        let to_xyz = Transform::<[f32; 3], [f32; 3]>::new(
            &reference,
            PixelFormat::RGB_FLT,
            &xyz,
            PixelFormat::XYZ_FLT,
            Intent::RelativeColorimetric,
        )
        .unwrap();
        let mut source_lab = vec![[0.0; 3]; samples.len()];
        to_lab.transform_pixels(&samples, &mut source_lab);
        let normalized: Vec<[f32; 3]> = source_lab
            .iter()
            .map(|p| [p[0] / 100.0, (p[1] + 128.0) / 255.0, (p[2] + 128.0) / 255.0])
            .collect();
        for (intent, rendering_intent) in [
            (Intent::Perceptual, RenderingIntent::Perceptual),
            (
                Intent::RelativeColorimetric,
                RenderingIntent::RelativeColorimetric,
            ),
            (Intent::Saturation, RenderingIntent::Saturation),
            (
                Intent::AbsoluteColorimetric,
                RenderingIntent::AbsoluteColorimetric,
            ),
        ] {
            let options = TransformOptions {
                rendering_intent,
                allow_use_cicp_transfer: false,
                prefer_fixed_point: false,
                interpolation_method: InterpolationMethod::Tetrahedral,
                allow_extended_range_rgb_xyz: true,
                ..Default::default()
            };
            let transform = match candidate_lab.create_transform_f32(
                Layout::Rgb,
                &candidate,
                Layout::Rgb,
                options,
            ) {
                Ok(t) => t,
                Err(e) => {
                    println!("{name} {intent:?}: construction FAILED {e:?}");
                    failed += 1;
                    continue;
                }
            };
            let oracle = Transform::<[f32; 3], [f32; 3]>::new(
                &reference_lab,
                PixelFormat::Lab_FLT,
                &reference,
                PixelFormat::RGB_FLT,
                intent,
            )
            .unwrap();
            let mut expected = vec![[0.0; 3]; samples.len()];
            oracle.transform_pixels(&source_lab, &mut expected);
            let mut actual = vec![[0.0; 3]; samples.len()];
            if let Err(e) =
                transform.transform(normalized.as_flattened(), actual.as_flattened_mut())
            {
                println!("{name} {intent:?}: execution FAILED {e:?}");
                failed += 1;
                continue;
            }
            let mut got_lab = vec![[0.0; 3]; samples.len()];
            let mut want_lab = got_lab.clone();
            let mut got_xyz = got_lab.clone();
            let mut want_xyz = got_lab.clone();
            to_lab.transform_pixels(&actual, &mut got_lab);
            to_lab.transform_pixels(&expected, &mut want_lab);
            to_xyz.transform_pixels(&actual, &mut got_xyz);
            to_xyz.transform_pixels(&expected, &mut want_xyz);
            let mut max_abs = 0.0f64;
            let mut max_de = 0.0f64;
            for (((got, want), gl), wl) in
                got_xyz.iter().zip(&want_xyz).zip(&got_lab).zip(&want_lab)
            {
                for c in 0..3 {
                    let delta = (got[c] as f64 - want[c] as f64).abs();
                    max_abs = max_abs.max(if delta.is_finite() {
                        delta
                    } else {
                        f64::INFINITY
                    });
                }
                let de = lab(gl).cie2000_delta_e(&lab(wl), 1.0, 1.0, 1.0);
                max_de = max_de.max(if de.is_finite() { de } else { f64::INFINITY });
            }
            let pass = max_abs <= 1e-4 && max_de <= 0.1;
            println!("{name} {intent:?}: dE00={max_de:.8} max_abs_xyz={max_abs:.8} pass={pass}");
            failed += usize::from(!pass);
        }
    }
    assert_eq!(failed, 0, "captured profile parity failures");
}
