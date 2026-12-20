use std::{hint::black_box, path::PathBuf, process::Command, time::Instant};

use lx_lensfun::*;

#[repr(align(16))]
struct Aligned<T>(T);

fn run_oracle(args: &[&str]) -> Vec<u8> {
    let env = |name| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")));
    let dll_dir = env("LENSFUN_DLL_DIR");
    let path = std::env::join_paths(
        std::iter::once(dll_dir.clone()).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )),
    )
    .unwrap();
    let process = Command::new(env("LENSFUN_MODIFIER_ORACLE"))
        .args(args)
        .env("PATH", path)
        .output()
        .unwrap();
    let diagnostic = String::from_utf8_lossy(&process.stderr);
    assert!(process.status.success(), "{diagnostic}");
    let reported = diagnostic
        .lines()
        .next()
        .unwrap()
        .strip_prefix("Oracle DLL: ")
        .unwrap();
    assert_eq!(
        std::fs::canonicalize(reported).unwrap(),
        std::fs::canonicalize(dll_dir.join("liblensfun.dll")).unwrap()
    );
    eprint!("{diagnostic}");
    process.stdout
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    let (words, trailing) = bytes.as_chunks::<4>();
    assert!(trailing.is_empty(), "incomplete final oracle record");
    words.iter().copied().map(u32::from_le_bytes)
}

fn calibrations(
    distortion_model: DistortionModel,
    tca_model: TcaModel,
    offset: f32,
) -> (DistortionCalibration, TcaCalibration) {
    (
        DistortionCalibration {
            model: distortion_model,
            focal: 35.0,
            terms: [-0.065, 0.023, 0.038],
        },
        TcaCalibration {
            model: tca_model,
            focal: 35.0,
            terms: [1.005, 0.99, offset, -offset, 0.002, -0.003],
        },
    )
}

#[test]
#[ignore = "requires LENSFUN_MODIFIER_ORACLE and LENSFUN_DLL_DIR"]
fn coordinate_modifiers_match_shipped_dll() {
    let bytes = run_oracle(&[]);
    let mut oracle = words(&bytes);
    let mut coords = Aligned([[0.0; 2]; 19 * 17 + 1]);
    let mut subpixels = Aligned([[[0.0; 2]; 3]; 19 * 17 + 1]);
    for width in [1, 2, 3, 4, 5, 8, 9, 19] {
        for height in [1, 2, 3, 17] {
            for distortion in [
                DistortionModel::None,
                DistortionModel::Poly3,
                DistortionModel::Poly5,
                DistortionModel::PtLens,
            ] {
                for tca in [TcaModel::None, TcaModel::Linear, TcaModel::Poly3] {
                    for reverse in [false, true] {
                        for scale in [1.0, 0.91, 0.0] {
                            for offset in [0.0, 0.027] {
                                let lens = Lens {
                                    crop_factor: 1.25,
                                    aspect_ratio: 4.0 / 3.0,
                                    center_x: offset,
                                    center_y: -offset,
                                    ..Lens::default()
                                };
                                let mut modifier =
                                    Modifier::new(Some(&lens), 1.72, width as i32, height as i32);
                                let (d, t) = calibrations(distortion, tca, offset);
                                let mut compare = |value, label: &str, element, alignment| {
                                    assert_eq!(Some(value), oracle.next(),
                                        "{label} {width}x{height}, {distortion:?}, {tca:?}, reverse={reverse}, scale={scale}, offset={offset}, buffer offset={alignment}, element={element}");
                                };
                                compare(
                                    u32::from(modifier.add_distortion(d, reverse)),
                                    "distortion registration",
                                    0,
                                    0,
                                );
                                compare(
                                    u32::from(modifier.add_tca(t, reverse)),
                                    "TCA registration",
                                    0,
                                    0,
                                );
                                compare(modifier.auto_scale(reverse).to_bits(), "auto scale", 0, 0);
                                if scale != 1.0 {
                                    compare(
                                        u32::from(modifier.add_scale(scale, reverse)),
                                        "scale registration",
                                        0,
                                        0,
                                    );
                                }
                                for alignment in [0, 1] {
                                    let origin = [0.19, -0.25];
                                    let coords =
                                        &mut coords.0[alignment..alignment + width * height];
                                    let subpixels =
                                        &mut subpixels.0[alignment..alignment + width * height];
                                    assert_eq!(coords.as_ptr().addr() % 16, alignment * 8);
                                    assert_eq!(subpixels.as_ptr().addr() % 16, alignment * 8);
                                    let applied = modifier
                                        .apply_geometry_distortion(origin, width, height, coords)
                                        .unwrap();
                                    compare(u32::from(applied), "geometry status", 0, alignment);
                                    if applied {
                                        for (element, value) in
                                            coords.as_flattened().iter().enumerate()
                                        {
                                            compare(
                                                value.to_bits(),
                                                "geometry",
                                                element,
                                                alignment,
                                            );
                                        }
                                    }
                                    let applied = modifier
                                        .apply_subpixel_distortion(origin, width, height, subpixels)
                                        .unwrap();
                                    compare(u32::from(applied), "subpixel status", 0, alignment);
                                    if applied {
                                        for (element, value) in subpixels
                                            .as_flattened()
                                            .as_flattened()
                                            .iter()
                                            .enumerate()
                                        {
                                            compare(
                                                value.to_bits(),
                                                "subpixel",
                                                element,
                                                alignment,
                                            );
                                        }
                                    }
                                    let applied = modifier
                                        .apply_subpixel_geometry_distortion(
                                            origin, width, height, subpixels,
                                        )
                                        .unwrap();
                                    compare(u32::from(applied), "combined status", 0, alignment);
                                    if applied {
                                        for (element, value) in subpixels
                                            .as_flattened()
                                            .as_flattened()
                                            .iter()
                                            .enumerate()
                                        {
                                            compare(
                                                value.to_bits(),
                                                "combined",
                                                element,
                                                alignment,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(oracle.next(), None);
    eprintln!("Compared {} coordinate-modifier words", bytes.len() / 4);
}

#[test]
fn coordinate_modifier_is_thread_invariant() {
    let lens = Lens {
        crop_factor: 1.25,
        aspect_ratio: 1.5,
        ..Lens::default()
    };
    let mut modifier = Modifier::new(Some(&lens), 1.72, 19, 17);
    let (d, t) = calibrations(DistortionModel::PtLens, TcaModel::Poly3, 0.027);
    modifier.add_distortion(d, true);
    modifier.add_tca(t, true);
    let call = || {
        let mut pixels = Aligned([[[0.0; 2]; 3]; 19 * 17]);
        modifier
            .apply_subpixel_geometry_distortion([0.19, -0.25], 19, 17, &mut pixels.0)
            .unwrap();
        pixels
            .0
            .map(|point| point.map(|channel| channel.map(f32::to_bits)))
    };
    let serial = call();
    std::thread::scope(|scope| {
        let work: Vec<_> = (0..8).map(|_| scope.spawn(call)).collect();
        for worker in work {
            assert_eq!(worker.join().unwrap(), serial);
        }
    });
}

#[test]
#[ignore = "release-only timing with the shipped DLL oracle"]
fn coordinate_timings() {
    let reference = run_oracle(&["--bench"]);
    eprintln!("DLL\n{}", String::from_utf8(reference).unwrap());
    let width = 1920;
    let height = 1080;
    let lens = Lens {
        crop_factor: 1.25,
        aspect_ratio: 1.5,
        ..Lens::default()
    };
    let mut modifier = Modifier::new(Some(&lens), 1.72, width as i32, height as i32);
    let (d, t) = calibrations(DistortionModel::PtLens, TcaModel::Poly3, 0.027);
    modifier.add_distortion(d, false);
    modifier.add_tca(t, false);

    let mut coords = vec![[[0.0; 2]; 2]; width * height / 2 + 1];
    let mut subpixels = vec![[[[0.0; 2]; 3]; 2]; width * height / 2 + 1];
    let coords = coords.as_mut_slice().as_flattened_mut();
    let subpixels = subpixels.as_mut_slice().as_flattened_mut();
    let align = |address: usize| usize::from(!address.is_multiple_of(16));
    let coords_offset = align(coords.as_ptr().addr());
    let coords = &mut coords[coords_offset..];
    let subpixels_offset = align(subpixels.as_ptr().addr());
    let subpixels = &mut subpixels[subpixels_offset..];
    assert_eq!(coords.as_ptr().addr() % 16, 0);
    assert_eq!(subpixels.as_ptr().addr() % 16, 0);

    fn bench(label: &str, iterations: usize, mut apply: impl FnMut()) {
        apply();
        let start = Instant::now();
        for _ in 0..iterations {
            apply();
        }
        eprintln!(
            "{label} {:.1} ns/call",
            start.elapsed().as_nanos() as f64 / iterations as f64
        );
    }
    eprintln!("Rust");
    for (label, rows, iterations) in [("row", 1, 2000), ("frame", height, 20)] {
        bench(&format!("geometry {label}"), iterations, || {
            modifier
                .apply_geometry_distortion([0.0, 0.0], width, rows, black_box(coords))
                .unwrap();
        });
        bench(&format!("subpixel {label}"), iterations, || {
            modifier
                .apply_subpixel_distortion([0.0, 0.0], width, rows, black_box(subpixels))
                .unwrap();
        });
        bench(&format!("combined {label}"), iterations, || {
            modifier
                .apply_subpixel_geometry_distortion([0.0, 0.0], width, rows, black_box(subpixels))
                .unwrap();
        });
    }

    modifier.add_vignetting(
        VignettingCalibration {
            model: VignettingModel::Pa,
            focal: 35.0,
            aperture: 2.8,
            distance: 0.8,
            terms: [-0.34, 0.067, -0.03],
        },
        PixelFormat::F32,
        false,
    );
    use ComponentRole::*;
    let roles = ComponentRoles::new([Red, Green, Blue, Unknown]);
    let color = subpixels.as_flattened_mut().as_flattened_mut();
    for (label, rows, iterations) in [("row", 1, 2000), ("frame", height, 20)] {
        color.fill(0.21);
        bench(&format!("F32 RGBA color {label}"), iterations, || {
            modifier
                .apply_color_modification(
                    [0.0, 0.0],
                    width,
                    rows,
                    roles,
                    width * 4,
                    PixelsMut::F32(black_box(color)),
                )
                .unwrap();
        });
    }
}

#[test]
#[ignore = "requires LENSFUN_MODIFIER_ORACLE and LENSFUN_DLL_DIR"]
fn geometry_matches_shipped_dll() {
    use LensType::*;
    let projections = [
        Unknown,
        Rectilinear,
        Fisheye,
        Panoramic,
        Equirectangular,
        Orthographic,
        Stereographic,
        Equisolid,
        Thoby,
    ];
    let bytes = run_oracle(&["--geometry"]);
    let mut oracle = words(&bytes);
    let mut coords = Aligned([[0.0; 2]; 11 * 7]);
    for from in projections {
        for to in projections {
            for focal in [1.25, 7.2, 17.0, 180.0] {
                for reverse in [false, true] {
                    for mode in 0..4 {
                        let mut lens = Lens {
                            lens_type: from,
                            crop_factor: 1.25,
                            aspect_ratio: 4.0 / 3.0,
                            ..Lens::default()
                        };
                        let mut modifier = Modifier::new(Some(&lens), 1.72, 11, 7);
                        if mode != 0 {
                            lens.add_distortion(DistortionCalibration {
                                model: DistortionModel::PtLens,
                                focal,
                                terms: [-0.065, 0.023, 0.038],
                            });
                        }
                        if mode == 2 {
                            lens.add_real_focal(RealFocalCalibration {
                                focal,
                                real_focal: focal * 1.11,
                            });
                        }
                        if mode == 3 {
                            lens.add_fov(FovCalibration {
                                focal,
                                field_of_view: 96.4,
                            });
                        }
                        let active = modifier.initialize(
                            &lens,
                            ModifierSettings {
                                format: PixelFormat::F32,
                                focal,
                                aperture: 2.8,
                                distance: 1.0,
                                scale: 1.0,
                                target: to,
                                flags: ModifyFlags::GEOMETRY | ModifyFlags::DISTORTION,
                                reverse,
                            },
                        );
                        assert_eq!(Some(active.bits()), oracle.next());
                        let applies = modifier
                            .apply_geometry_distortion([0.0, 0.0], 11, 7, &mut coords.0)
                            .unwrap();
                        assert_eq!(Some(u32::from(applies)), oracle.next());
                        if applies {
                            for (element, value) in coords.0.as_flattened().iter().enumerate() {
                                let expected = oracle.next().unwrap();
                                assert_eq!(value.to_bits(), expected, "{from:?} to {to:?} {focal}mm reverse={reverse} mode={mode} element={element}, expected {} got {value}", f32::from_bits(expected));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(oracle.next(), None);
    eprintln!("Compared {} projection words", bytes.len() / 4);
}

#[test]
#[ignore = "requires LENSFUN_MODIFIER_ORACLE and LENSFUN_DLL_DIR"]
fn colors_match_shipped_dll() {
    use ComponentRole::*;

    let bytes = run_oracle(&["--color"]);
    let mut oracle = words(&bytes);
    let roles = [
        ComponentRoles::new([]),
        ComponentRoles::new([Intensity]),
        ComponentRoles::new([Unknown]),
        ComponentRoles::new([Red]),
        ComponentRoles::new([Green]),
        ComponentRoles::new([Blue]),
        ComponentRoles::new([Red, Green, Blue]),
        ComponentRoles::new([Red, Green, Blue, Unknown]),
        ComponentRoles::new([Red, Green, Blue, Intensity]),
        ComponentRoles::new([Red, Next, Green]),
        ComponentRoles::new([Green, Next, Blue]),
        ComponentRoles::new([Unknown, Next, Intensity]),
        ComponentRoles::new([Red, Green, Next, Blue, Unknown, Next, Intensity, Green]),
    ];
    macro_rules! exercise {
        ($format:ident, $ty:ty, $input:expr, $bits:expr) => {
            for width in [1, 3, 4, 5, 8, 9, 19] {
                for height in [1, 3] {
                    for reverse in [false, true] {
                        for vignette in 0..3 {
                            let lens = Lens { crop_factor: 1.25, aspect_ratio: 4.0 / 3.0, center_x: 0.013, center_y: -0.045, ..Lens::default() };
                            let mut modifier = Modifier::new(Some(&lens), 1.72, 21, 13);
                            let calibration = VignettingCalibration {
                                model: if vignette == 0 { VignettingModel::None } else { VignettingModel::Pa },
                                focal: 35.0, aperture: 2.8, distance: 0.8,
                                terms: [if vignette == 2 { -1.37 } else { -0.34 }, 0.067, -0.03],
                            };
                            assert_eq!(Some(u32::from(modifier.add_vignetting(calibration, PixelFormat::$format, reverse))), oracle.next());
                            let mut pixels = Aligned([0 as $ty; (19 * 4 + 8) * 3 + 1]);
                            for role in roles {
                                for offset in [0, 1] {
                                    let stride = width * 4 + if offset == 0 { 8 } else { 2 };
                                    let pixels = &mut pixels.0[offset..offset + stride * height];
                                    for (i, value) in pixels.iter_mut().enumerate() {
                                        *value = $input(i);
                                    }
                                    let status = modifier.apply_color_modification(
                                        [1.5, 0.25], width, height, role, stride, PixelsMut::$format(pixels),
                                    ).unwrap();
                                    assert_eq!(Some(u32::from(status)), oracle.next());
                                    for (i, value) in pixels.iter().copied().enumerate() {
                                        for bits in $bits(value) {
                                            assert_eq!(Some(bits), oracle.next(),
                                                "{} {width}x{height} reverse={reverse} model={vignette} role={:x} offset={offset} element={i}, value={value}",
                                                stringify!($format), role.bits());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        };
    }
    let integer = |i: usize| (i as u32 + 17).wrapping_mul(141650963);
    exercise!(U8, u8, |i| integer(i) as u8, |value| [u32::from(value)]);
    exercise!(U16, u16, |i| integer(i) as u16, |value| [u32::from(value)]);
    exercise!(U32, u32, integer, |value| [value]);
    exercise!(
        F32,
        f32,
        |i: usize| (i as i32 % 9 - 2) as f32 / 7.0,
        |value: f32| [value.to_bits()]
    );
    exercise!(
        F64,
        f64,
        |i: usize| (i as i32 % 9 - 2) as f64 / 7.0,
        |value: f64| {
            let bits = value.to_bits();
            [bits as u32, (bits >> 32) as u32]
        }
    );
    assert_eq!(oracle.next(), None);
    eprintln!("Compared {} color-modifier words", bytes.len() / 4);
}
