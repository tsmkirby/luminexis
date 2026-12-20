// SPDX-License-Identifier: GPL-3.0-or-later

use lx_lensfun::Database;
use lx_op_lens::{
    Corrections, ImageMetadata, Interpolator, LensType, Lensfun, LensfunParams, Mode, Pipe, Roi,
};
use std::{env, fs, path::PathBuf, process::Command};

fn i32_word(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend(value.to_le_bytes());
}

fn f32_word(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend(value.to_le_bytes());
}

fn fixed(bytes: &mut Vec<u8>, value: &str, size: usize) {
    assert!(value.len() < size);
    bytes.extend(value.as_bytes());
    bytes.resize(bytes.len() + size - value.len(), 0);
}

fn params_bytes(bytes: &mut Vec<u8>, params: &LensfunParams) {
    let start = bytes.len();
    i32_word(bytes, 1);
    i32_word(bytes, params.corrections.bits() as i32);
    i32_word(bytes, i32::from(params.mode == Mode::Distort));
    for value in [
        params.scale,
        params.crop,
        params.focal,
        params.aperture,
        params.distance,
    ] {
        f32_word(bytes, value);
    }
    i32_word(bytes, params.target as i32);
    fixed(bytes, &params.camera, 128);
    fixed(bytes, &params.lens, 128);
    i32_word(bytes, i32::from(params.tca_override.is_some()));
    for value in params.tca_override.unwrap_or([1.0, 1.0]) {
        f32_word(bytes, value);
    }
    for value in [1.0; 5] {
        f32_word(bytes, value);
    }
    i32_word(bytes, 0);
    f32_word(bytes, 1.0);
    i32_word(bytes, 1);
    for value in [0.0, 0.5, 0.5, 0.0, 0.0] {
        f32_word(bytes, value);
    }
    assert_eq!(bytes.len() - start, 356);
}

fn roi_bytes(bytes: &mut Vec<u8>, roi: Roi) {
    for value in [roi.x, roi.y, roi.width, roi.height] {
        i32_word(bytes, value);
    }
    f32_word(bytes, roi.scale);
}

#[derive(Clone)]
struct Case {
    params: LensfunParams,
    pipe: Pipe,
    roi_in: Roi,
    roi_out: Roi,
    channels: usize,
    photo: Option<&'static str>,
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for (camera, lens, focal, aperture) in [
        (
            "Canon EOS 5D Mark II",
            "Canon EF 24-105mm f/4L IS USM",
            24.0,
            4.0,
        ),
        (
            "Canon EOS 5D Mark II",
            "Canon EF 24-105mm f/4L IS USM",
            70.0,
            8.0,
        ),
        ("ILCE-7RM5", "FE 50mm f/1.2 GM", 50.0, 1.2),
    ] {
        for mode in [Mode::Correct, Mode::Distort] {
            for interpolation in Interpolator::ALL {
                for (variant, (bits, mask_display, monochrome, channels)) in [
                    (7, 1, false, 4),
                    (7, 128, false, 4),
                    (7, 1, true, 4),
                    (2, 0, false, 3),
                    (1, 1, false, 4),
                    (4, 0, false, 4),
                    (0, 1, false, 4),
                    (7, 0, false, 4),
                    (3, 1, false, 4),
                    (5, 1, false, 4),
                    (6, 1, false, 4),
                ]
                .into_iter()
                .enumerate()
                {
                    let (roi_in, roi_out, dimensions) = if variant == 6 {
                        (
                            Roi::new(0, 0, 33, 27, 1.0),
                            Roi::new(0, 0, 33, 27, 1.0),
                            [33, 27],
                        )
                    } else if variant == 3 {
                        (
                            Roi::new(0, 0, 39, 29, 1.0),
                            Roi::new(0, 0, 39, 29, 1.0),
                            [39, 29],
                        )
                    } else {
                        (
                            Roi::new(3, 4, 37, 30, 0.75),
                            Roi::new(6, 8, 31, 23, 0.75),
                            [67, 55],
                        )
                    };
                    cases.push(Case {
                        params: LensfunParams {
                            camera: camera.into(),
                            lens: lens.into(),
                            focal,
                            aperture,
                            distance: 3.0,
                            mode,
                            scale: if variant == 3 || variant == 4 {
                                1.0
                            } else {
                                1.07
                            },
                            corrections: Corrections::from_bits(bits),
                            tca_override: if variant == 4 {
                                Some([1.003, 0.998])
                            } else {
                                None
                            },
                            target: if variant == 7 {
                                LensType::Panoramic
                            } else {
                                LensType::Rectilinear
                            },
                            ..LensfunParams::default()
                        },
                        pipe: Pipe {
                            dimensions,
                            interpolation,
                            monochrome,
                            mask_display,
                        },
                        roi_in,
                        roi_out,
                        channels,
                        photo: None,
                    });
                }
            }
        }
    }
    for target in [
        LensType::Unknown,
        LensType::Rectilinear,
        LensType::Fisheye,
        LensType::Equirectangular,
        LensType::Orthographic,
        LensType::Stereographic,
        LensType::Equisolid,
        LensType::Thoby,
    ] {
        let mut case = cases[0].clone();
        case.params.target = target;
        case.params.scale = 0.0;
        cases.push(case);
    }
    for (photo, camera, lens, focal, aperture) in [
        ("sony50", "ILCE-7RM5", "FE 50mm f/1.2 GM", 50.0, 1.2),
        (
            "nikon70",
            "Nikon Z 6_2",
            "Nikkor Z 24-200mm f/4-6.3 VR",
            70.0,
            6.0,
        ),
        ("fuji18", "X-T5", "XF18mmF2 R", 18.0, 4.0),
    ] {
        for mode in [Mode::Correct, Mode::Distort] {
            for interpolation in Interpolator::ALL {
                cases.push(Case {
                    params: LensfunParams {
                        camera: camera.into(),
                        lens: lens.into(),
                        focal,
                        aperture,
                        mode,
                        distance: 1000.0,
                        ..LensfunParams::default()
                    },
                    pipe: Pipe {
                        dimensions: [79, 59],
                        interpolation,
                        monochrome: false,
                        mask_display: 1,
                    },
                    roi_in: Roi::new(0, 0, 79, 59, 1.0),
                    roi_out: Roi::new(0, 0, 79, 59, 1.0),
                    channels: 4,
                    photo: Some(photo),
                });
            }
        }
    }
    let mut missing = cases[0].clone();
    missing.params.lens = "missing lens".into();
    cases.push(missing);
    cases
}

fn scene(count: usize, modulus: usize) -> Vec<f32> {
    (0..count)
        .map(|i| ((i * 103 + i / 11 * 61) % modulus) as f32 / 128.0 - 0.125)
        .collect()
}

#[test]
#[ignore = "requires the shipped darktable and Lensfun objects; run cref/build_shipped.py --test"]
fn lensfun_words() {
    let executable = PathBuf::from(env::var_os("LENS_ORACLE").expect("LENS_ORACLE"));
    let db_path = PathBuf::from(env::var_os("LENS_DATABASE").expect("LENS_DATABASE"));
    let mut db = Database::default();
    assert!(db.load_directory(&db_path));
    let temp = executable.parent().unwrap();
    let in_file = temp.join("lensfun-in.bin");
    let out_file = temp.join("lensfun-out.bin");

    let cases = cases();
    let mut request = Vec::new();
    let mut rust = Vec::new();
    let mut sections = Vec::new();
    i32_word(&mut request, cases.len() as i32);
    for (index, case) in cases.iter().enumerate() {
        let Case {
            params,
            pipe,
            roi_in,
            roi_out,
            channels,
            photo,
        } = case;
        let pix_in = if let Some(photo) = photo {
            let crop = fs::read(temp.join(format!("{photo}.f32"))).unwrap();
            assert_eq!(crop.len(), roi_in.samples() * 12);
            crop.as_chunks::<12>()
                .0
                .iter()
                .flat_map(|pixel| {
                    [
                        f32::from_le_bytes(pixel[0..4].try_into().unwrap()),
                        f32::from_le_bytes(pixel[4..8].try_into().unwrap()),
                        f32::from_le_bytes(pixel[8..12].try_into().unwrap()),
                        1.0,
                    ]
                })
                .collect()
        } else {
            scene(roi_in.samples() * channels, 223)
        };
        let mask_in = scene(roi_in.samples(), 166);
        let mut pix_out = vec![-99.0; pix_in.len().max(roi_out.samples() * channels)];
        let mut mask_out = vec![-99.0; roi_out.samples()];
        params_bytes(&mut request, params);
        for value in [
            i32::from(pipe.monochrome),
            pipe.mask_display as i32,
            pipe.interpolation.id(),
            *channels as i32,
            pipe.dimensions[0],
            pipe.dimensions[1],
        ] {
            i32_word(&mut request, value);
        }
        roi_bytes(&mut request, *roi_in);
        roi_bytes(&mut request, *roi_out);
        for pixel in pix_in.iter().chain(&mask_in) {
            f32_word(&mut request, *pixel);
        }

        let mut committed = Lensfun::default();
        committed.commit(&db, params, pipe.monochrome);
        if index + 1 < cases.len() {
            assert!(
                committed.matched_lens().is_some(),
                "case {index}: {}",
                params.lens
            );
            assert!(
                committed.committed_crop() > 0.0,
                "case {index}: {}",
                params.camera
            );
        }
        let start = rust.len();
        i32_word(
            &mut rust,
            committed
                .available_corrections(pipe.dimensions, pipe.monochrome)
                .bits() as i32,
        );
        let tiling = Lensfun::tiling(0.0);
        f32_word(&mut rust, tiling.factor);
        f32_word(&mut rust, tiling.max_buffer);
        i32_word(&mut rust, tiling.overlap);
        i32_word(&mut rust, tiling.alignment);
        roi_bytes(&mut rust, committed.modify_roi_in(*pipe, *roi_out));
        let points = [[0.0, 0.0], [3.25, 8.5], [12.5, 9.25], [63.75, 39.5]];
        let mut forward = points;
        let mut backward = points;
        i32_word(
            &mut rust,
            i32::from(committed.distort_transform(*pipe, &mut forward)),
        );
        for value in forward.into_iter().flatten() {
            f32_word(&mut rust, value);
        }
        i32_word(
            &mut rust,
            i32::from(committed.distort_backtransform(*pipe, &mut backward)),
        );
        for value in backward.into_iter().flatten() {
            f32_word(&mut rust, value);
        }
        sections.push((index, "geometry", start..rust.len()));
        committed
            .process(*pipe, *channels, &pix_in, *roi_in, &mut pix_out, *roi_out)
            .unwrap();
        let start = rust.len();
        for value in pix_out {
            f32_word(&mut rust, value);
        }
        sections.push((index, "pixels", start..rust.len()));
        committed
            .distort_mask(*pipe, &mask_in, *roi_in, &mut mask_out, *roi_out)
            .unwrap();
        let start = rust.len();
        for value in mask_out {
            f32_word(&mut rust, value);
        }
        sections.push((index, "mask", start..rust.len()));
    }
    fs::write(&in_file, request).unwrap();
    let status = Command::new(executable)
        .args([&db_path, &in_file, &out_file])
        .status()
        .unwrap();
    assert!(status.success(), "shipped runner exited with {status}");
    let shipped = fs::read(out_file).unwrap();
    assert_eq!(rust.len(), shipped.len());
    let mut count = 0;
    for (case, name, range) in sections {
        let a = rust[range.clone()].as_chunks::<4>().0.iter();
        let b = shipped[range].as_chunks::<4>().0.iter();
        let mismatches: Vec<_> = a.zip(b).enumerate().filter(|(_, (a, b))| a != b).collect();
        if !mismatches.is_empty() {
            let (word, (a, b)) = mismatches[0];
            let word_value = |v: &[u8]| u32::from_le_bytes(v.try_into().unwrap());
            eprintln!(
                "case {case} {:?} {:?}, {name}: {} mismatches, first word {word}: {:08x} != {:08x}",
                cases[case].pipe.interpolation,
                cases[case].params.mode,
                mismatches.len(),
                word_value(a),
                word_value(b),
            );
            count += mismatches.len();
        }
    }
    assert_eq!(
        count,
        0,
        "{} compared words in {} cases",
        rust.len() / 4,
        cases.len()
    );
    println!("{} compared words in {} cases", rust.len() / 4, cases.len());
}

#[test]
#[ignore = "requires the shipped darktable and Lensfun objects; run cref/build_shipped.py --test"]
fn lensfun_defaults_words() {
    let executable = PathBuf::from(env::var_os("LENS_ORACLE").expect("LENS_ORACLE"));
    let db_path = PathBuf::from(env::var_os("LENS_DATABASE").expect("LENS_DATABASE"));
    let mut db = Database::default();
    assert!(db.load_directory(&db_path));
    let temp = executable.parent().unwrap();
    let in_file = temp.join("defaults-in.bin");
    let out_file = temp.join("defaults-out.bin");
    let scenes = [
        (
            "Sony",
            "ILCE-7RM5",
            "FE 50mm f/1.2 GM or unknown",
            50.0,
            1.2,
        ),
        (
            "Nikon",
            "Nikon Z 6_2",
            "Nikkor Z 24-200mm f/4-6.3 VR (suffix)",
            70.0,
            6.0,
        ),
        ("Fujifilm", "X-T5", "XF18mmF2 R", 18.0, 4.0),
        ("Canon", "Canon PowerShot G7 X", "(65535)", 9.0, 1.8),
        ("Canon", "Canon PowerShot G7 X", "", 30.0, 2.8),
        ("Unknown", "Unknown model", "unknown", 30.0, 2.8),
    ];
    let mut request = Vec::new();
    let mut rust = Vec::new();
    i32_word(&mut request, (scenes.len() * 2) as i32);
    for (index, (maker, model, lens, focal, aperture)) in scenes.into_iter().enumerate() {
        for mode in [Mode::Correct, Mode::Distort] {
            let image = ImageMetadata {
                maker,
                model,
                lens,
                focal,
                aperture,
                crop: 0.875,
                focus_distance: if index % 2 == 0 { 0.0 } else { 2.5 },
                monochrome: index % 2 != 0,
                processed_size: [6021, 3997],
            };
            fixed(&mut request, image.maker, 64);
            fixed(&mut request, image.model, 64);
            fixed(&mut request, image.lens, 128);
            for value in [
                image.crop,
                image.focal,
                image.aperture,
                image.focus_distance,
            ] {
                f32_word(&mut request, value);
            }
            for value in [
                image.processed_size[0],
                image.processed_size[1],
                i32::from(image.monochrome),
                i32::from(mode == Mode::Distort),
            ] {
                i32_word(&mut request, value);
            }
            let mut params = LensfunParams {
                mode,
                ..LensfunParams::default()
            };
            params.reload_defaults(&db, image);
            fixed(&mut rust, &params.camera, 128);
            fixed(&mut rust, &params.lens, 128);
            for value in [
                params.crop,
                params.scale,
                params.focal,
                params.aperture,
                params.distance,
            ] {
                f32_word(&mut rust, value);
            }
            i32_word(&mut rust, params.target as i32);
            i32_word(&mut rust, params.corrections.bits() as i32);
        }
    }
    fs::write(&in_file, request).unwrap();
    let status = Command::new(executable)
        .args([&db_path, &in_file, &out_file])
        .arg("--defaults")
        .status()
        .unwrap();
    assert!(status.success(), "shipped runner exited with {status}");
    let shipped = fs::read(out_file).unwrap();
    assert_eq!(rust.len(), shipped.len());
    let mismatch = rust.iter().zip(shipped).position(|(&a, b)| a != b);
    assert_eq!(mismatch, None, "defaults differ");
    println!(
        "{} defaults bytes across {} camera/direction cases",
        rust.len(),
        scenes.len() * 2
    );
}
