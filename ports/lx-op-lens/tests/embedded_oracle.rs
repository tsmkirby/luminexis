// SPDX-License-Identifier: GPL-3.0-or-later

use lx_op_lens::embedded::{extract_embedded, EmbeddedCorrection, ExifPass};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn raw_files(directory: &Path, files: &mut Vec<PathBuf>) {
    for item in fs::read_dir(directory).unwrap() {
        let item = item.unwrap();
        if item.file_type().unwrap().is_dir() {
            raw_files(&item.path(), files);
        } else if item
            .path()
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|extension| {
                include_str!("../cref/raw_extensions.txt")
                    .split_ascii_whitespace()
                    .any(|suffix| extension.eq_ignore_ascii_case(&suffix[1..]))
            })
        {
            files.push(item.path());
        }
    }
}

fn corpus_files() -> Vec<PathBuf> {
    if let Some(manifest) = env::var_os("LENS_CORPUS_LIST") {
        return fs::read_to_string(manifest)
            .unwrap()
            .lines()
            .map(PathBuf::from)
            .collect();
    }
    let mut files = Vec::new();
    for key in ["LENS_CORPUS", "LENS_EXTENDED_CORPUS"] {
        raw_files(&PathBuf::from(env::var_os(key).unwrap()), &mut files);
    }
    files.sort();
    files
}

fn metadata_words(record: Option<EmbeddedCorrection>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut i32 = |value: i32| bytes.extend(value.to_le_bytes());
    match record {
        None => i32(0),
        Some(EmbeddedCorrection::Sony(sony)) => {
            i32(1);
            i32(sony.count as i32);
            for value in [sony.distortion, sony.red, sony.blue, sony.vignetting]
                .into_iter()
                .flatten()
            {
                bytes.extend(value.to_le_bytes());
            }
        }
        Some(EmbeddedCorrection::Fujifilm(fuji)) => {
            i32(2);
            i32(fuji.count as i32);
            for value in [fuji.crop_factor].into_iter().chain(
                [
                    fuji.knots,
                    fuji.distortion,
                    fuji.red,
                    fuji.blue,
                    fuji.vignetting,
                ]
                .into_iter()
                .flatten(),
            ) {
                bytes.extend(value.to_le_bytes());
            }
        }
        Some(EmbeddedCorrection::Dng(dng)) => {
            i32(3);
            i32(dng.planes as i32);
            for value in dng
                .warp
                .into_iter()
                .flatten()
                .chain(dng.warp_center)
                .chain(dng.vignetting)
                .chain(dng.vignette_center)
            {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(i32::from(dng.has_warp).to_le_bytes());
            bytes.extend(i32::from(dng.has_vignette).to_le_bytes());
        }
        Some(EmbeddedCorrection::Olympus(olympus)) => {
            i32(4);
            i32(i32::from(olympus.has_distortion));
            for value in olympus.distortion {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(i32::from(olympus.has_ca).to_le_bytes());
            for value in olympus.ca {
                bytes.extend(value.to_le_bytes());
            }
        }
    }
    bytes
}

#[test]
#[ignore = "requires the shipped darktable EXIF oracle and RAWs; run cref/build_shipped.py --test"]
fn embedded_corpus_words() {
    let executable = PathBuf::from(env::var_os("LENS_METADATA_ORACLE").unwrap());
    let dll = PathBuf::from(env::var_os("LENS_DARKTABLE_DLL").unwrap());
    let out_file = executable.parent().unwrap().join("metadata-corpus.bin");
    let files = corpus_files();
    assert!(!files.is_empty());
    let status = Command::new(&executable)
        .args([&dll, &out_file])
        .args(&files)
        .status()
        .unwrap();
    assert!(status.success(), "shipped EXIF runner exited with {status}");
    let shipped = fs::read(out_file).unwrap();
    assert_eq!(shipped.len(), files.len() * 232);
    let mut matches = 0;
    let mut bytes_compared = 0;
    for (file, expected) in files.iter().zip(shipped.as_chunks::<232>().0.iter()) {
        let actual = extract_embedded(file, ExifPass::Additional)
            .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let words = metadata_words(actual);
        assert_eq!(
            &words[..4],
            &expected[..4],
            "{} correction type",
            file.display()
        );
        let mismatch = words.iter().zip(expected).position(|(a, b)| a != b);
        assert_eq!(mismatch, None, "{} correction data", file.display());
        if words.len() > 4 {
            matches += 1;
            println!(
                "{}: correction type {} ({} bytes)",
                file.file_name().unwrap().to_string_lossy(),
                words[0],
                words.len()
            );
        }
        bytes_compared += words.len();
    }
    assert!(matches > 0);
    println!(
        "{bytes_compared} EXIF bytes across {} RAWs ({matches} correction records)",
        files.len()
    );
}

#[test]
#[ignore = "requires the shipped darktable objects and RAWs; run cref/build_shipped.py --test"]
fn embedded_process_words() {
    use lx_op_lens::embedded::{
        DngCorrection, MetadataLens, MetadataParams, MetadataVersion, OlympusCorrection,
    };
    use lx_op_lens::{Corrections, Interpolator, Pipe, Roi};

    let executable = PathBuf::from(env::var_os("LENS_ORACLE").unwrap());
    let temp = executable.parent().unwrap();
    let db = PathBuf::from(env::var_os("LENS_DATABASE").unwrap());
    let mut metadata: Vec<_> = corpus_files()
        .iter()
        .filter_map(|file| extract_embedded(file, ExifPass::Additional).unwrap())
        .collect();
    metadata.push(EmbeddedCorrection::Dng(DngCorrection {
        planes: 3,
        has_warp: true,
        has_vignette: true,
        warp: [
            [1.03, 0.21, -0.039, 0.015, 0.004, 0.01],
            [1.02, 0.19, -0.035, 0.01, 0.001, 0.0],
            [1.01, 0.17, -0.032, 0.005, -0.004, -0.01],
        ],
        vignetting: [-0.13, -0.12, 0.021, 0.033, -0.012],
        warp_center: [0.49, 0.51],
        vignette_center: [0.51, 0.52],
    }));
    metadata.push(EmbeddedCorrection::Olympus(OlympusCorrection {
        has_distortion: true,
        distortion: [-0.035, -0.01, 0.001, 1.08],
        has_ca: true,
        ca: [0.008, 0.013, -0.003, -0.001, -0.015, 0.002],
    }));
    let mut request = Vec::new();
    let mut result: Vec<Vec<(&str, Vec<u8>)>> = Vec::new();
    put_i(&mut request, (metadata.len() * 64) as i32);
    for record in metadata {
        for version in [MetadataVersion::V1, MetadataVersion::V2] {
            for interpolation in Interpolator::ALL {
                for bits in 0..8 {
                    let variant = (bits + interpolation.id() as usize) % 4;
                    let params = MetadataParams {
                        corrections: Corrections::from_bits(bits as u32),
                        version,
                        distortion: 0.79,
                        vignetting: 1.14,
                        tca_red: 0.87,
                        tca_blue: 1.06,
                        legacy_scale: if variant < 2 { 1.03 } else { 0.0 },
                        scale: if variant == 3 { 3.0 } else { 1.07 },
                    };
                    // The shipped copy-only mask path is a contiguous copy of the output extent.
                    let roi_in = Roi::new(3, 4, 37, 30, 0.75);
                    let roi_out = Roi::new(6, 8, 31, 23, 0.75);
                    let pipe = Pipe {
                        dimensions: [67, 55],
                        interpolation,
                        monochrome: variant == 2,
                        mask_display: if variant == 1 { 128 } else { 1 },
                    };
                    let params_start = request.len();
                    put_i(&mut request, 0);
                    put_i(&mut request, bits as i32);
                    request.resize(params_start + 304, 0);
                    for value in [
                        params.distortion,
                        params.vignetting,
                        params.tca_red,
                        params.tca_blue,
                        params.legacy_scale,
                    ] {
                        put_f(&mut request, value);
                    }
                    put_i(&mut request, i32::from(version == MetadataVersion::V2));
                    put_f(&mut request, params.scale);
                    put_i(&mut request, 1);
                    request.resize(params_start + 356, 0);
                    for value in [
                        i32::from(pipe.monochrome),
                        pipe.mask_display as i32,
                        pipe.interpolation.id(),
                        4,
                        pipe.dimensions[0],
                        pipe.dimensions[1],
                    ] {
                        put_i(&mut request, value);
                    }
                    put_roi(&mut request, roi_in);
                    put_roi(&mut request, roi_out);
                    let start = request.len();
                    request.extend(metadata_words(Some(record.clone())));
                    request.resize(start + 232, 0);
                    let pixel_in: Vec<_> = (0..4 * roi_in.samples())
                        .map(|i| ((i * 103 + i / 11 * 61) % 223) as f32 / 128.0 - 0.125)
                        .collect();
                    let mask_in: Vec<_> = (0..roi_in.samples()).map(|i| pixel_in[i * 4]).collect();
                    for value in pixel_in.iter().chain(&mask_in) {
                        put_f(&mut request, *value);
                    }

                    let mut lens = MetadataLens::default();
                    lens.commit(Some(&record), params, pipe.dimensions, pipe.monochrome);
                    let mut coeff = Vec::new();
                    put_i(&mut coeff, lens.available_corrections().bits() as i32);
                    let coeffs = lens.coefficients();
                    let dist = coeffs.distortion_knots;
                    let vig = coeffs.vignette_knots;
                    let [red, green, blue] = coeffs.rgb;
                    let vignette = coeffs.vignette;
                    put_i(&mut coeff, dist.len() as i32);
                    for value in dist
                        .iter()
                        .chain(vig)
                        .chain(red)
                        .chain(green)
                        .chain(blue)
                        .chain(vignette)
                    {
                        put_f(&mut coeff, *value);
                    }
                    let mut geometry = Vec::new();
                    let tiling = MetadataLens::tiling();
                    put_f(&mut geometry, tiling.factor);
                    put_f(&mut geometry, tiling.max_buffer);
                    put_i(&mut geometry, tiling.overlap);
                    put_i(&mut geometry, tiling.alignment);
                    put_roi(&mut geometry, lens.modify_roi_in(pipe, roi_out));
                    let points = [[0.0, 0.0], [3.25, 8.5], [12.5, 9.25], [63.75, 39.5]];
                    let mut forward = points;
                    let mut backward = points;
                    put_i(
                        &mut geometry,
                        i32::from(lens.distort_transform(pipe, &mut forward)),
                    );
                    for value in forward.into_iter().flatten() {
                        put_f(&mut geometry, value);
                    }
                    put_i(
                        &mut geometry,
                        i32::from(lens.distort_backtransform(pipe, &mut backward)),
                    );
                    for value in backward.into_iter().flatten() {
                        put_f(&mut geometry, value);
                    }
                    let mut pix = vec![-99.0; pixel_in.len()];
                    let mut mask = vec![-99.0; roi_out.samples()];
                    lens.process(pipe, &pixel_in, roi_in, &mut pix, roi_out)
                        .unwrap();
                    lens.distort_mask(pipe, &mask_in, roi_in, &mut mask, roi_out)
                        .unwrap();
                    result.push(vec![
                        ("coefficients", coeff),
                        ("geometry", geometry),
                        (
                            "pixels",
                            pix.into_iter().flat_map(f32::to_le_bytes).collect(),
                        ),
                        (
                            "mask",
                            mask.into_iter().flat_map(f32::to_le_bytes).collect(),
                        ),
                    ]);
                }
            }
        }
    }
    let input = temp.join("metadata-process-in.bin");
    let output = temp.join("metadata-process-out.bin");
    fs::write(&input, request).unwrap();
    let status = Command::new(&executable)
        .args([&db, &input, &output])
        .status()
        .unwrap();
    assert!(status.success(), "shipped lens runner exited with {status}");
    let shipped = fs::read(output).unwrap();
    let mut remaining = shipped.as_slice();
    let mut mismatches = 0;
    for (index, case) in result.iter().enumerate() {
        for (section, words) in case {
            let (shipped, tail) = remaining.split_at(words.len());
            remaining = tail;
            let mut differences = words
                .as_chunks::<4>()
                .0
                .iter()
                .zip(shipped.as_chunks::<4>().0.iter())
                .enumerate()
                .filter(|(_, (a, b))| a != b);
            if let Some((first, (a, b))) = differences.next() {
                let count = differences.count() + 1;
                let word = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().unwrap());
                if mismatches < 1000 || section == &"coefficients" || section == &"geometry" {
                    eprintln!(
                        "case {index}, {section}: {count} differences, first {first} {:?} / {:?}",
                        f32::from_bits(word(a)),
                        f32::from_bits(word(b))
                    );
                }
                mismatches += count;
            }
        }
    }
    assert!(remaining.is_empty());
    assert_eq!(
        mismatches,
        0,
        "{} compared words in {} metadata cases",
        shipped.len() / 4,
        result.len()
    );
    println!(
        "{} compared words in {} metadata cases",
        shipped.len() / 4,
        result.len()
    );
}

fn put_i(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend(value.to_le_bytes());
}

fn put_f(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend(value.to_le_bytes());
}

fn put_roi(bytes: &mut Vec<u8>, roi: lx_op_lens::Roi) {
    for value in [roi.x, roi.y, roi.width, roi.height] {
        put_i(bytes, value);
    }
    put_f(bytes, roi.scale);
}

#[test]
#[ignore = "requires the shipped darktable object; run cref/build_shipped.py --test"]
fn legacy_words() {
    use lx_op_lens::{legacy_params, LensParams, MigrationError, PARAM_BYTES};

    let oracle = PathBuf::from(env::var_os("LENS_ORACLE").unwrap());
    let db = PathBuf::from(env::var_os("LENS_DATABASE").unwrap());
    let in_file = oracle.parent().unwrap().join("legacy-in.bin");
    let out_file = oracle.parent().unwrap().join("legacy-out.bin");
    let mut input = Vec::new();
    let mut expected = Vec::new();
    let cases = 12 * 13;
    put_i(&mut input, cases);
    for version in 0..12 {
        for sample in 0..13 {
            let mut data: Vec<u8> = (0..PARAM_BYTES)
                .map(|i| ((i * 103 + i / 11 * 61 + 37 * sample as usize) % 255 + 1) as u8)
                .collect();
            let assign = |data: &mut [u8], offset, value: i32| {
                data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            };
            if version < 6 {
                let text = if version == 2 { 52 } else { 128 };
                data[32 + sample as usize] = 0;
                data[32 + text + (sample * 3) as usize] = 0;
                assign(&mut data, 0, sample * 7);
                assign(&mut data, 28, sample - 2);
                if version >= 4 {
                    assign(&mut data, 300, sample % 3);
                }
            } else {
                data[36 + sample as usize] = 0;
                data[164 + (sample * 3) as usize] = 0;
                assign(&mut data, 0, sample % 3);
                assign(&mut data, 312, sample % 3);
                assign(&mut data, 324, (sample + 1) % 2);
            }
            put_i(&mut input, version);
            input.extend(&data);
            match legacy_params(version, &data) {
                Ok(migration) => {
                    put_i(&mut expected, migration.status);
                    put_i(&mut expected, PARAM_BYTES as i32);
                    put_i(&mut expected, migration.version);
                    expected.extend(migration.bytes);
                    assert_eq!(
                        LensParams::from_bytes(&migration.bytes).unwrap().to_bytes(),
                        migration.bytes
                    );
                }
                Err(MigrationError::UnsupportedVersion) => {
                    for value in [1, 0, 0] {
                        put_i(&mut expected, value);
                    }
                }
                Err(error) => panic!("unexpected migration failure {error:?}"),
            }
        }
    }
    fs::write(&in_file, input).unwrap();
    let status = Command::new(oracle)
        .args([&db, &in_file, &out_file])
        .arg("--legacy")
        .status()
        .unwrap();
    assert!(status.success());
    let shipped = fs::read(out_file).unwrap();
    assert_eq!(expected.len(), shipped.len());
    assert_eq!(
        expected.iter().zip(&shipped).position(|(a, b)| a != b),
        None
    );
    println!(
        "{} exact history migration bytes across {cases} cases",
        shipped.len()
    );
}

#[test]
#[ignore = "requires the shipped darktable object; run cref/build_shipped.py --test"]
fn manual_vignette_words() {
    use lx_lensfun::Database;
    use lx_op_lens::embedded::{MetadataLens, SonyCorrection};
    use lx_op_lens::{
        Interpolator, LensCorrection, LensParams, Method, Pipe, Roi, VignetteDisplay,
        VignetteParams,
    };

    let executable = PathBuf::from(env::var_os("LENS_ORACLE").unwrap());
    let temp = executable.parent().unwrap();
    let db_path = PathBuf::from(env::var_os("LENS_DATABASE").unwrap());
    let mut db = Database::default();
    assert!(db.load_directory(&db_path));
    let mut request = Vec::new();
    let mut expected: Vec<Vec<u8>> = Vec::new();
    let mut committed = LensCorrection::default();
    let mut defaults = LensParams::default();
    let n = 3 * 4 * 3 * 3;
    put_i(&mut request, n);
    let embedded = EmbeddedCorrection::Sony(SonyCorrection {
        count: 4,
        distortion: [10, -100, -200, -300, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ..SonyCorrection::default()
    });

    for method in [
        Method::OnlyVignette,
        Method::Lensfun,
        Method::EmbeddedMetadata,
    ] {
        for (interpolation, vignette) in Interpolator::ALL.into_iter().zip([
            VignetteParams {
                strength: 0.75,
                radius: 0.63,
                steepness: 0.87,
            },
            VignetteParams {
                strength: 0.75,
                radius: 0.0,
                steepness: 0.9,
            },
            VignetteParams {
                strength: 1.0,
                radius: 1.0,
                steepness: 1.0,
            },
            VignetteParams {
                strength: 0.0,
                radius: 0.5,
                steepness: 0.63,
            },
        ]) {
            for display in [
                VignetteDisplay {
                    full_pipe: false,
                    mask: true,
                },
                VignetteDisplay {
                    full_pipe: true,
                    mask: true,
                },
                VignetteDisplay::default(),
            ] {
                for mask_display in [0, 1, 128] {
                    let mut params = LensParams {
                        method: method as i32,
                        focal: 24.0,
                        aperture: 4.0,
                        distance: 1000.0,
                        scale: 1.1,
                        metadata_version: 1,
                        has_been_set: 1,
                        vignette,
                        ..LensParams::default()
                    };
                    params.set_camera("Canon EOS 5D Mark II");
                    params.set_lens("Canon EF 24-105mm f/4L IS USM");
                    let pipe = Pipe {
                        dimensions: [59, 39],
                        interpolation,
                        monochrome: false,
                        mask_display,
                    };
                    let roi_in = Roi::new(3, 4, 37, 30, 0.75);
                    let roi_out = Roi::new(6, 8, 31, 23, 0.75);
                    let pixel_in: Vec<_> = (0..4 * roi_in.samples())
                        .map(|i| ((i * 103 + i / 11 * 61) % 223) as f32 / 128.0 - 0.125)
                        .collect();
                    let mask_in: Vec<_> = (0..roi_in.samples()).map(|i| pixel_in[i * 4]).collect();
                    request.extend(params.to_bytes());
                    for field in [
                        0,
                        mask_display as i32
                            | 0x40000
                            | (i32::from(display.full_pipe) << 16)
                            | (i32::from(display.mask) << 17),
                        interpolation.id(),
                        4,
                        pipe.dimensions[0],
                        pipe.dimensions[1],
                    ] {
                        put_i(&mut request, field);
                    }
                    put_roi(&mut request, roi_in);
                    put_roi(&mut request, roi_out);
                    if method == Method::EmbeddedMetadata {
                        let start = request.len();
                        request.extend(metadata_words(Some(embedded.clone())));
                        request.resize(start + 232, 0);
                    }
                    for value in pixel_in.iter().chain(&mask_in) {
                        put_f(&mut request, *value);
                    }
                    let mut result = Vec::new();
                    committed.commit(
                        &db,
                        &params,
                        &mut defaults,
                        Some(&embedded),
                        pipe.dimensions,
                        false,
                    );
                    put_i(
                        &mut result,
                        committed
                            .available_corrections(pipe.dimensions, false)
                            .bits() as i32,
                    );
                    if method == Method::EmbeddedMetadata {
                        let mut lens = MetadataLens::default();
                        lens.commit(Some(&embedded), params.metadata(), pipe.dimensions, false);
                        let coeffs = lens.coefficients();
                        let (k, v, rgb, vig) = (
                            coeffs.distortion_knots,
                            coeffs.vignette_knots,
                            coeffs.rgb,
                            coeffs.vignette,
                        );
                        put_i(&mut result, k.len() as i32);
                        for value in [k, v, rgb[0], rgb[1], rgb[2], vig].into_iter().flatten() {
                            put_f(&mut result, *value);
                        }
                    }
                    let tiling = committed.tiling();
                    put_f(&mut result, tiling.factor);
                    put_f(&mut result, tiling.max_buffer);
                    put_i(&mut result, tiling.overlap);
                    put_i(&mut result, tiling.alignment);
                    put_roi(&mut result, committed.modify_roi_in(pipe, roi_out));
                    let points = [[0.0, 0.0], [3.25, 8.5], [12.5, 9.25], [63.75, 39.5]];
                    let mut forward = points;
                    let mut backward = points;
                    put_i(
                        &mut result,
                        i32::from(committed.distort_transform(pipe, &mut forward)),
                    );
                    for value in forward.into_iter().flatten() {
                        put_f(&mut result, value);
                    }
                    put_i(
                        &mut result,
                        i32::from(committed.distort_backtransform(pipe, &mut backward)),
                    );
                    for value in backward.into_iter().flatten() {
                        put_f(&mut result, value);
                    }
                    let mut pixels = vec![-99.0; pixel_in.len()];
                    let mut mask = vec![-99.0; roi_out.samples()];
                    let display_bits = committed
                        .process(pipe, display, 4, &pixel_in, roi_in, &mut pixels, roi_out)
                        .unwrap();
                    committed
                        .distort_mask(pipe, &mask_in, roi_in, &mut mask, roi_out)
                        .unwrap();
                    put_i(&mut result, display_bits as i32);
                    for value in pixels.into_iter().chain(mask) {
                        put_f(&mut result, value);
                    }
                    expected.push(result);
                }
            }
        }
    }
    assert_eq!(expected.len(), n as usize);
    let input = temp.join("manual-vignette-in.bin");
    let output = temp.join("manual-vignette-out.bin");
    fs::write(&input, request).unwrap();
    let status = Command::new(executable)
        .args([&db_path, &input, &output])
        .status()
        .unwrap();
    assert!(status.success(), "shipped lens runner exited with {status}");
    let shipped = fs::read(output).unwrap();
    let mut remaining = shipped.as_slice();
    let mut mismatches = 0;
    for (index, words) in expected.iter().enumerate() {
        let (shipped, tail) = remaining.split_at(words.len());
        remaining = tail;
        let mut differences = words
            .as_chunks::<4>()
            .0
            .iter()
            .zip(shipped.as_chunks::<4>().0.iter())
            .enumerate()
            .filter(|(_, (a, b))| a != b);
        if let Some((first, (a, b))) = differences.next() {
            let count = differences.count() + 1;
            let word = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().unwrap());
            eprintln!(
                "case {index}: {count} differences, first {first} {:08x} / {:08x}",
                word(a),
                word(b)
            );
            mismatches += count;
        }
    }
    assert!(remaining.is_empty());
    assert_eq!(mismatches, 0, "manual vignette words");
    println!(
        "{} exact manual vignette words across {n} cases",
        shipped.len() / 4
    );
}
