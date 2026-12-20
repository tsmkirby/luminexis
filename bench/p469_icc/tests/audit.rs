// Audit entry point. Reuse the original corpus generator and helpers without
// editing the committed gate or changing its assertions.
include!("parity.rs");

const INTENTS: [(Intent, RenderingIntent); 4] = [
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
];

fn pcs() -> ColorProfile {
    // Linear identity RGB coordinates represent physical D50 XYZ, not ICC
    // u1.15 normalized PCS encoding. This selects the matrix/shaper API.
    let mut p = ColorProfile::new_srgb();
    p.red_colorant = moxcms::Xyzd::new(1., 0., 0.);
    p.green_colorant = moxcms::Xyzd::new(0., 1., 0.);
    p.blue_colorant = moxcms::Xyzd::new(0., 0., 1.);
    let curve = Some(moxcms::ToneReprCurve::Lut(vec![]));
    p.cicp = None;
    p.red_trc = curve.clone();
    p.green_trc = curve.clone();
    p.blue_trc = curve;
    p
}

fn xyz_lab(p: [f32; 3]) -> [f32; 3] {
    let f = |x: f32| {
        if x > 216. / 24389. {
            x.cbrt()
        } else {
            (24389. / 27. * x + 16.) / 116.
        }
    };
    let (x, y, z) = (f(p[0] / 0.9642), f(p[1]), f(p[2] / 0.8249));
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}
fn lab_xyz(p: [f32; 3]) -> [f32; 3] {
    let f = |x: f32| {
        if x > 6. / 29. {
            x * x * x
        } else {
            (116. * x - 16.) * 27. / 24389.
        }
    };
    let y = (p[0] + 16.) / 116.;
    [
        0.9642 * f(y + p[1] / 500.),
        f(y),
        0.8249 * f(y - p[2] / 200.),
    ]
}
fn norm(p: [f32; 3]) -> [f32; 3] {
    [p[0] / 100., (p[1] + 128.) / 255., (p[2] + 128.) / 255.]
}
fn score(a: &[[f32; 3]], b: &[[f32; 3]]) -> (f64, f64) {
    let mut de: f64 = 0.;
    let mut abs: f64 = 0.;
    for (&a, &b) in a.iter().zip(b) {
        for i in 0..3 {
            assert!(a[i].is_finite() && b[i].is_finite());
            abs = abs.max((a[i] - b[i]).abs() as f64);
        }
        de = de.max(lab(&xyz_lab(a)).cie2000_delta_e(&lab(&xyz_lab(b)), 1., 1., 1.));
    }
    (de, abs)
}
fn reference(
    bytes: &[u8],
    input: &[[f32; 3]],
    intent: Intent,
    output: bool,
    flags: u32,
    proof: Option<&[u8]>,
) -> Vec<[f32; 3]> {
    unsafe {
        let p = ffi::cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32);
        let l = ffi::cmsCreateLab4Profile(ffi::cmsD50_xyY());
        let q = proof
            .map(|b| ffi::cmsOpenProfileFromMem(b.as_ptr().cast(), b.len() as u32))
            .unwrap_or(ptr::null_mut());
        let t = if output {
            ffi::cmsCreateProofingTransform(
                l,
                PixelFormat::LabA_FLT,
                p,
                PixelFormat::RGBA_FLT,
                q,
                intent,
                Intent::RelativeColorimetric,
                flags,
            )
        } else {
            ffi::cmsCreateTransform(
                p,
                PixelFormat::RGBA_FLT,
                l,
                PixelFormat::LabA_FLT,
                intent,
                flags,
            )
        };
        assert!(!t.is_null());
        let src: Vec<_> = input.iter().map(|p| [p[0], p[1], p[2], 0.73f32]).collect();
        let mut dst = vec![[0.0f32; 4]; src.len()];
        ffi::cmsDoTransform(
            t,
            src.as_ptr().cast(),
            dst.as_mut_ptr().cast(),
            src.len() as u32,
        );
        ffi::cmsDeleteTransform(t);
        ffi::cmsCloseProfile(p);
        ffi::cmsCloseProfile(l);
        if !q.is_null() {
            ffi::cmsCloseProfile(q);
        }
        dst.into_iter().map(|p| [p[0], p[1], p[2]]).collect()
    }
}
fn convert(
    src: &ColorProfile,
    dst: &ColorProfile,
    input: &[[f32; 3]],
    intent: RenderingIntent,
    extended: bool,
) -> Result<Vec<[f32; 3]>, String> {
    let t = src
        .create_transform_f32(
            Layout::Rgb,
            dst,
            Layout::Rgb,
            TransformOptions {
                rendering_intent: intent,
                allow_use_cicp_transfer: false,
                prefer_fixed_point: false,
                interpolation_method: InterpolationMethod::Tetrahedral,
                allow_extended_range_rgb_xyz: extended,
                ..Default::default()
            },
        )
        .map_err(|e| format!("{e:?}"))?;
    let mut result = vec![[0.; 3]; input.len()];
    t.transform(input.as_flattened(), result.as_flattened_mut())
        .map_err(|e| format!("{e:?}"))?;
    Ok(result)
}
fn captured() -> Vec<std::path::PathBuf> {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ports/fixtures/colorout");
    let mut paths: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_str().unwrap();
            (n.starts_with("builtins-") && n.ends_with("i0-lcms.profile.icc"))
                || (n.starts_with("p434-shaper") || n.starts_with("synthetic-"))
                    && n.ends_with(".icc")
                || n == "p434-proof-narrow.icc"
        })
        .collect();
    paths.sort();
    paths
}
fn report(label: &str, a: &[[f32; 3]], b: &[[f32; 3]]) {
    let (de, abs) = score(a, b);
    println!(
        "{label}: dE00={de:.8} max_abs={abs:.8} pass={}",
        de <= 0.1 && abs <= 1e-4
    );
}
#[test]
fn audited_gate() {
    let samples = cube();
    let xyz = pcs();
    let proof = std::fs::read(
        captured()
            .into_iter()
            .find(|p| p.file_name().unwrap() == "p434-proof-narrow.icc")
            .unwrap(),
    )
    .unwrap();
    let mut generic = ColorProfile::new_lab();
    generic.pcs = moxcms::DataColorSpace::Lab;
    fill_missing_intents(&mut generic);
    let mut profiles: Vec<_> = captured()
        .into_iter()
        .map(|p| {
            (
                p.file_name().unwrap().to_str().unwrap().to_owned(),
                std::fs::read(p).unwrap(),
            )
        })
        .collect();
    for v in [2.1, 4.3] {
        profiles.push((format!("LUT-v{v}"), synthetic(v)));
    }
    // Bradford = inverse(B) * diag(B*D50 / B*D65) * B, applied to
    // primary XYZ columns scaled to darktable D65 xy=(0.31271,0.32902).
    // D50=(0.9642,1,0.8249); calculated independently in Python.
    let anchors = [
        (
            "builtins-t1i0-lcms.profile.icc",
            [
                [0.43603685, 0.38512367, 0.14303948],
                [0.22248179, 0.71691275, 0.06060546],
                [0.01392234, 0.09707819, 0.71389947],
            ],
            0,
        ),
        (
            "builtins-t2i0-lcms.profile.icc",
            [
                [0.60973990, 0.20527893, 0.14918117],
                [0.31111137, 0.62568095, 0.06320768],
                [0.01946856, 0.06087923, 0.74455221],
            ],
            1,
        ),
        (
            "builtins-t4i0-lcms.profile.icc",
            [
                [0.67347482, 0.16567546, 0.12504972],
                [0.27904056, 0.67534734, 0.04561210],
                [-0.00193271, 0.02998144, 0.79685127],
            ],
            2,
        ),
    ];
    for (name, bytes) in profiles {
        let mut p = ColorProfile::new_from_slice(&bytes).unwrap();
        fill_missing_intents(&mut p);
        let matrix = unsafe {
            let raw = ffi::cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32);
            let ok = ffi::cmsIsMatrixShaper(raw) != 0
                && INTENTS.iter().all(|(i, _)| {
                    ffi::cmsIsCLUT(raw, *i, 0) == 0 && ffi::cmsIsCLUT(raw, *i, 1) == 0
                });
            ffi::cmsCloseProfile(raw);
            ok
        };
        let source_lab = if matrix {
            reference(
                &bytes,
                &samples,
                Intent::RelativeColorimetric,
                false,
                0,
                None,
            )
        } else {
            samples.iter().map(|p| decode_lab(p)).collect()
        };
        let source_xyz: Vec<_> = source_lab.iter().copied().map(lab_xyz).collect();
        if let Some((_, m, trc)) = anchors.iter().find(|(n, _, _)| *n == name) {
            let analytic: Vec<_> = samples
                .iter()
                .map(|p| {
                    let v = p.map(|x| match trc {
                        0 => {
                            if x <= 0.04045 {
                                x / 12.92
                            } else {
                                ((x + 0.055) / 1.055).powf(2.4)
                            }
                        }
                        1 => x.powf(563. / 256.),
                        _ => x,
                    });
                    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
                })
                .collect();
            report(&format!("ANCHOR {name} lcms"), &source_xyz, &analytic);
            match convert(
                &p,
                &xyz,
                &samples,
                RenderingIntent::RelativeColorimetric,
                true,
            ) {
                Ok(a) => report(&format!("ANCHOR {name} mox"), &a, &analytic),
                Err(e) => println!("ANCHOR {name} {e}"),
            }
        }
        for (intent, ri) in INTENTS {
            let want = reference(&bytes, &samples, intent, false, 0, None);
            let want_xyz: Vec<_> = want.into_iter().map(lab_xyz).collect();
            if !matrix && intent == Intent::RelativeColorimetric {
                let bpc: Vec<_> = reference(
                    &bytes,
                    &samples,
                    intent,
                    false,
                    ffi::FLAGS_BLACKPOINTCOMPENSATION,
                    None,
                )
                .into_iter()
                .map(lab_xyz)
                .collect();
                report(
                    &format!("BPC {name} explicit input relative"),
                    &bpc,
                    &want_xyz,
                );
                let perceptual: Vec<_> =
                    reference(&bytes, &samples, Intent::Perceptual, false, 0, None)
                        .into_iter()
                        .map(lab_xyz)
                        .collect();
                report(
                    &format!("INTENT {name} perceptual vs relative lcms"),
                    &perceptual,
                    &want_xyz,
                );
            }
            if intent == Intent::AbsoluteColorimetric {
                let relative: Vec<_> = reference(
                    &bytes,
                    &samples,
                    Intent::RelativeColorimetric,
                    false,
                    0,
                    None,
                )
                .into_iter()
                .map(lab_xyz)
                .collect();
                report(
                    &format!("INTENT {name} absolute vs relative lcms"),
                    &want_xyz,
                    &relative,
                );
            }
            let got = if matrix {
                convert(&p, &xyz, &samples, ri, true)
            } else {
                convert(&p, &generic, &samples, ri, true)
                    .map(|a| a.iter().map(|p| lab_xyz(decode_lab(p))).collect())
            };
            match got {
                Ok(a) => report(
                    &format!("{name} {intent:?} input matrix={matrix}"),
                    &a,
                    &want_xyz,
                ),
                Err(e) => println!("{name} {intent:?} input construction {e}"),
            }
            if intent == Intent::RelativeColorimetric && name.starts_with("synthetic-mask") {
                if let Ok(a) = convert(&p, &xyz, &samples, ri, false) {
                    report(&format!("CONTROL {name} bounded input"), &a, &want_xyz);
                }
            }
            let want = reference(&bytes, &source_lab, intent, true, 0, None);
            if name == "builtins-t1i0-lcms.profile.icc" || !matrix {
                let eval = |v: &[[f32; 3]]| {
                    reference(&bytes, v, Intent::RelativeColorimetric, false, 0, None)
                        .into_iter()
                        .map(lab_xyz)
                        .collect::<Vec<_>>()
                };
                let flags = ffi::FLAGS_SOFTPROOFING | ffi::FLAGS_NOCACHE;
                let without = reference(&bytes, &source_lab, intent, true, flags, Some(&proof));
                let with = reference(
                    &bytes,
                    &source_lab,
                    intent,
                    true,
                    flags | ffi::FLAGS_BLACKPOINTCOMPENSATION,
                    Some(&proof),
                );
                report(
                    &format!("BPC {name} {intent:?} proof only"),
                    &eval(&with),
                    &eval(&without),
                );
                report(
                    &format!("PROOF {name} {intent:?} total"),
                    &eval(&with),
                    &eval(&want),
                );
            }
            let normalized: Vec<_> = source_lab.iter().copied().map(norm).collect();
            let got = if matrix {
                convert(&xyz, &p, &source_xyz, ri, true)
            } else {
                convert(&generic, &p, &normalized, ri, true)
            };
            match got {
                Ok(a) => {
                    let eval = |v: &[[f32; 3]]| {
                        reference(&bytes, v, Intent::RelativeColorimetric, false, 0, None)
                            .into_iter()
                            .map(lab_xyz)
                            .collect::<Vec<_>>()
                    };
                    report(
                        &format!("{name} {intent:?} output matrix={matrix}"),
                        &eval(&a),
                        &eval(&want),
                    );
                    if !matrix {
                        let max_rgb = a
                            .iter()
                            .zip(&want)
                            .flat_map(|(a, b)| (0..3).map(move |i| (a[i] - b[i]).abs()))
                            .fold(0.0f32, f32::max);
                        println!("{name} {intent:?} output device max_abs={max_rgb:.8}");
                    }
                }
                Err(e) => println!("{name} {intent:?} output construction {e}"),
            }
        }
    }
    let de = lab(&[50., 2.6772, -79.7751]).cie2000_delta_e(&lab(&[50., 0., -82.7485]), 1., 1., 1.);
    println!("CIEDE2000 known pair {de:.8}");
    assert!((de - 2.0425).abs() < 0.0001);
}

#[test]
fn audit_format_controls() {
    let bytes = std::fs::read(
        captured()
            .into_iter()
            .find(|p| p.file_name().unwrap() == "builtins-t1i0-lcms.profile.icc")
            .unwrap(),
    )
    .unwrap();
    let profile = Profile::new_icc(&bytes).unwrap();
    let l = Profile::new_icc(&serialize(unsafe {
        ffi::cmsCreateLab4Profile(ffi::cmsD50_xyY())
    }))
    .unwrap();
    let samples = cube();
    let native = reference(
        &bytes,
        &samples,
        Intent::RelativeColorimetric,
        false,
        0,
        None,
    );
    let t = Transform::<[f32; 3], [f32; 3]>::new(
        &profile,
        PixelFormat::RGB_FLT,
        &l,
        PixelFormat::Lab_FLT,
        Intent::RelativeColorimetric,
    )
    .unwrap();
    let mut rgb = vec![[0.; 3]; samples.len()];
    t.transform_pixels(&samples, &mut rgb);
    let xyz = |a: Vec<[f32; 3]>| a.into_iter().map(lab_xyz).collect::<Vec<_>>();
    report("RGB vs RGBA float", &xyz(rgb), &xyz(native.clone()));
    let t = Transform::<[u16; 3], [u16; 3]>::new(
        &profile,
        PixelFormat::RGB_16,
        &l,
        PixelFormat::Lab_16,
        Intent::RelativeColorimetric,
    )
    .unwrap();
    let input: Vec<_> = samples
        .iter()
        .map(|p| p.map(|x| (x * 65535.).round() as u16))
        .collect();
    let mut output = vec![[0u16; 3]; samples.len()];
    t.transform_pixels(&input, &mut output);
    let decoded: Vec<_> = output
        .iter()
        .map(|p| decode_lab(&p.map(|x| x as f32 / 65535.)))
        .collect();
    report("16-bit vs float", &xyz(decoded), &xyz(native));
    let p = ColorProfile::new_from_slice(&bytes).unwrap();
    let outliers = [[-0.1, 0.2, 1.2], [1.1, 1.2, 1.3], [0.1, -0.1, 0.2]];
    let expected = xyz(reference(
        &bytes,
        &outliers,
        Intent::RelativeColorimetric,
        false,
        0,
        None,
    ));
    for extended in [false, true] {
        let actual = convert(
            &p,
            &pcs(),
            &outliers,
            RenderingIntent::RelativeColorimetric,
            extended,
        )
        .unwrap();
        report(&format!("outliers extended={extended}"), &actual, &expected);
        println!("outliers actual={actual:?} reference={expected:?}");
    }
}
