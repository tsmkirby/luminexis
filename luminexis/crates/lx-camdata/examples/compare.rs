// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare native decisions against the separate offscreen capture executable.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use lx_camdata::profiles::{
    ExifColorSpace, IccState, ImageProfile, InputProfile, ProfileKind, RasterProfile,
};
use lx_camdata::white_balance::PresetSource;
use lx_camdata::{
    CameraData, DngCalibration, Matrix3, Matrix4, NoiseSource, canon_libraw_matrix, rawspeed_matrix,
};
use lx_rawspeed::{
    decoders,
    io::Buffer,
    tiff::{TiffRoot, TiffTag},
};

#[derive(Default)]
struct Gate {
    counts: BTreeMap<&'static str, (usize, usize)>,
}

impl Gate {
    fn check<T: std::fmt::Debug + PartialEq>(
        &mut self,
        field: &'static str,
        path: &str,
        expected: T,
        actual: T,
    ) {
        let counts = self.counts.entry(field).or_default();
        counts.0 += 1;
        if expected == actual {
            counts.1 += 1;
        } else {
            eprintln!("{path}: {field}: expected {expected:?}, got {actual:?}");
        }
    }
}

fn bits32<const N: usize>(fields: &[&str]) -> [u32; N] {
    std::array::from_fn(|i| u32::from_str_radix(fields[i], 16).unwrap())
}

fn bits64<const N: usize>(fields: &[&str]) -> [u64; N] {
    std::array::from_fn(|i| u64::from_str_radix(fields[i], 16).unwrap())
}

#[derive(Default)]
struct Decoded {
    matrix: Option<Matrix4>,
    rawspeed: Option<lx_rawspeed::common::ImageMetadata>,
}

fn decode(
    data: &CameraData,
    path: &str,
    bytes: &[u8],
    model: &str,
) -> Result<Decoded, Box<dyn std::error::Error>> {
    if Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cr3"))
    {
        let metadata = lx_libraw::decoders::cr3::read_metadata(bytes, 0)?;
        return Ok(Decoded {
            matrix: canon_libraw_matrix(model, metadata.canon_model_id()?),
            rawspeed: None,
        });
    }
    let mut decoder = decoders::open(Buffer::new(bytes)?, Some(data.rawspeed()))?;
    let options = &mut decoder.state().options;
    options.fail_on_unknown = true;
    options.interpolate_bad_pixels = false;
    options.apply_crop = false;
    options.fuji_rotate = false;
    decoder.check_support(data.rawspeed())?;
    decoder.decode_raw()?;
    decoder.decode_metadata(data.rawspeed())?;
    let rawspeed = decoder.state().image.metadata.clone();
    Ok(Decoded {
        matrix: Some(rawspeed_matrix(&rawspeed.color_matrix)),
        rawspeed: Some(rawspeed),
    })
}

fn embedded(bytes: &[u8]) -> Option<Matrix3> {
    let root = TiffRoot::parse(Buffer::new(bytes).ok()?).ok()?;
    let ifd = root.ifd.sub_ifds().first()?;
    ifd.entry(TiffTag(50706)).ok()?;
    DngCalibration::from_ifd(ifd).embedded_matrix()
}

fn photo(gate: &mut Gate, data: &CameraData, rows: &[Vec<&str>]) {
    let path = rows[0][1];
    let row = |name| rows.iter().find(|row| row[0] == name);
    let Some(identity) = row("identity") else {
        eprintln!("{path}: darktable import/history rejected");
        gate.check("oracle import", path, true, false);
        return;
    };
    let profile = row("profile").unwrap();
    let decoded = profile[3] == "0";
    let bytes = std::fs::read(path).unwrap();
    let native = decode(data, path, &bytes, identity[2]).unwrap_or_else(|err| {
        eprintln!("{path}: native decoder: {err}");
        Decoded::default()
    });
    let camera = match &native.rawspeed {
        Some(metadata) => data.identify_rawspeed(identity[1], identity[2], metadata),
        None => data.identify(identity[1], identity[2]),
    };
    gate.check(
        "identity",
        path,
        &identity[3..6],
        &[
            camera.maker.as_ref(),
            camera.model.as_ref(),
            camera.alias.as_ref(),
        ][..],
    );
    let standard = native.matrix;
    gate.check("decoder outcome", path, decoded, standard.is_some());
    if decoded {
        let oracle = bits32::<12>(&row("standard").unwrap()[1..]);
        gate.check(
            "standard matrix",
            path,
            Some(oracle),
            standard.map(|m| m.map(f32::to_bits)),
        );
    }
    let embedded = embedded(&bytes);
    let oracle_embedded = row("embedded").map(|r| bits32::<9>(&r[1..]));
    if embedded.is_some() || oracle_embedded.is_some() {
        gate.check(
            "embedded DNG matrix",
            path,
            oracle_embedded,
            embedded.map(|m| m.map(f32::to_bits)),
        );
    }
    let input = ImageProfile {
        raster: if profile[10] == "1" {
            RasterProfile::Icc
        } else {
            RasterProfile::None
        },
        exif: match profile[9] {
            "1" => ExifColorSpace::Srgb,
            "2" => ExifColorSpace::AdobeRgb,
            _ => ExifColorSpace::Unspecified,
        },
        four_bayer: profile[4] == "1",
        monochrome: profile[5] == "1",
        ldr: profile[6] == "1",
        raw: profile[7] == "1",
        hdr: profile[8] == "1",
        standard_matrix: standard,
        embedded_matrix: embedded,
    };
    gate.check(
        "colorin default",
        path,
        profile[1].parse::<i32>().unwrap(),
        input.default_kind() as i32,
    );
    let embedded_icc = if profile[10] == "1" {
        IccState::Available
    } else {
        IccState::Missing
    };
    let effective = match input.resolve(&camera, input.default_kind(), embedded_icc, false) {
        InputProfile::Builtin(kind)
        | InputProfile::CameraMatrix(kind, _)
        | InputProfile::Measured(kind, _) => kind,
        InputProfile::EmbeddedIcc => ProfileKind::EmbeddedIcc,
        InputProfile::File => ProfileKind::File,
        InputProfile::Bypass => ProfileKind::Lab,
    };
    gate.check(
        "colorin effective",
        path,
        row("effective").map(|r| r[1].parse::<i32>().unwrap()),
        Some(effective as i32),
    );

    let wb = data.white_balance();
    let first = wb.first(&camera);
    gate.check(
        "first WB match",
        path,
        row("first").map(|r| (r[1], r[2].parse::<i32>().unwrap(), bits64::<4>(&r[5..]))),
        first.map(|p| (p.name.as_str(), p.tuning, p.channels.map(f64::to_bits))),
    );
    let mut last = "";
    for row in rows.iter().filter(|r| r[0] == "wb") {
        let tuning = row[2].parse().unwrap();
        let lower = row[3].parse().unwrap();
        let upper = row[4].parse().unwrap();
        let expected = if lower == upper {
            PresetSource::Exact
        } else {
            PresetSource::Interpolated { lower, upper }
        };
        let matched = wb.resolve(&camera, row[1], tuning);
        gate.check("WB match", path, Some(expected), matched.map(|p| p.source));
        gate.check(
            "WB coefficients",
            path,
            Some(bits64::<4>(&row[5..])),
            matched.map(|p| p.channels.map(f64::to_bits)),
        );
        gate.check(
            "WB applied coefficients",
            path,
            Some(bits32::<4>(&row[9..])),
            matched.map(|p| p.coefficients().map(f32::to_bits)),
        );
        if last != row[1] {
            gate.check(
                "WB tuning outside range",
                path,
                None,
                wb.resolve(&camera, row[1], i32::MAX),
            );
            last = row[1];
        }
    }
    gate.check(
        "unknown WB",
        path,
        None,
        wb.resolve(&camera, "__unlisted__", 0),
    );

    for row in rows.iter().filter(|r| r[0] == "reverse-wb") {
        let expected = (!row[1].is_empty()).then(|| {
            let tuning = row[2].parse().unwrap();
            let lower = row[3].parse().unwrap();
            let upper = row[4].parse().unwrap();
            let source = if lower == upper {
                PresetSource::Exact
            } else {
                PresetSource::Interpolated { lower, upper }
            };
            lx_camdata::white_balance::RecognizedPreset {
                name: row[1],
                tuning,
                source,
            }
        });
        let coefficients = bits32::<4>(&row[5..]).map(f32::from_bits);
        gate.check(
            "WB reverse match",
            path,
            expected,
            wb.match_coefficients(&camera, coefficients),
        );
    }
    for row in rows.iter().filter(|r| r[0] == "noise") {
        check_noise(gate, data, path, &camera, row);
    }
}

fn check_noise(
    gate: &mut Gate,
    data: &CameraData,
    path: &str,
    camera: &lx_camdata::CameraIdentity<'_>,
    row: &[&str],
) {
    let iso: i32 = row[1].parse().unwrap();
    let noise = data.noise(camera, iso as f32, None);
    let source = match noise.source {
        NoiseSource::Generic => "generic".to_owned(),
        NoiseSource::Exact(name) => name.to_owned(),
        NoiseSource::Interpolated { lower, upper } => format!("{lower}:{upper}"),
    };
    gate.check("noise profile", path, row[2], source.as_str());
    gate.check(
        "noise coefficients",
        path,
        bits32::<6>(&row[3..]),
        std::array::from_fn(|i| {
            if i < 3 {
                noise.coefficients.a[i].to_bits()
            } else {
                noise.coefficients.b[i - 3].to_bits()
            }
        }),
    );
}

fn edges(data: &CameraData, capture: &str) -> Gate {
    let mut gate = Gate::default();
    let rows: Vec<Vec<_>> = capture
        .lines()
        .filter_map(|line| line.strip_prefix("CAM\t"))
        .map(|line| line.split('\t').collect())
        .collect();
    let (measured, camera_rows): (Vec<_>, Vec<_>) =
        rows.into_iter().partition(|row| row[0] == "measured");
    for row in measured {
        let kind = match row[1] {
            "12" => ProfileKind::EnhancedMatrix,
            "13" => ProfileKind::VendorMatrix,
            "14" => ProfileKind::AlternateMatrix,
            other => panic!("unexpected measured profile ID {other}"),
        };
        gate.check(
            "measured profile lookup",
            row[2],
            row[3] == "1",
            lx_camdata::profiles::measured_profile(row[2], kind).is_some(),
        );
    }
    assert_eq!(camera_rows.len() % 3, 0);
    let mut cases = Vec::new();
    for group in camera_rows.chunks_exact(3) {
        let [identity, wb, noise] = [&group[0], &group[1], &group[2]];
        assert_eq!(identity[0], "lookup");
        let camera = data.identify(identity[1], identity[2]);
        gate.check(
            "identity edge",
            identity[2],
            &identity[3..6],
            &[
                camera.maker.as_ref(),
                camera.model.as_ref(),
                camera.alias.as_ref(),
            ][..],
        );
        let preset = data.white_balance().first(&camera);
        let expected = (wb[0] == "first").then(|| (wb[1], bits64::<4>(&wb[5..])));
        gate.check(
            "first WB edge",
            identity[2],
            expected,
            preset.map(|p| (p.name.as_str(), p.channels.map(f64::to_bits))),
        );
        check_noise(&mut gate, data, identity[2], &camera, noise);
        cases.push((identity[1], identity[2], noise[1].parse::<f32>().unwrap()));
    }
    assert!(!cases.is_empty());
    for _ in 0..5 {
        let start = Instant::now();
        let mut checksum = 0u64;
        for _ in 0..1000 {
            for &(maker, model, iso) in &cases {
                let camera = data.identify(std::hint::black_box(maker), model);
                let wb = data
                    .white_balance()
                    .first(&camera)
                    .map_or(0.0, |preset| preset.channels[0] as f32);
                let noise = data.noise(&camera, iso, None);
                checksum += std::hint::black_box(
                    u64::from(noise.coefficients.a[0].to_bits())
                        + u64::from(wb.to_bits())
                        + u64::from(camera.alias.bytes().next().unwrap_or(0)),
                );
            }
        }
        println!(
            "BENCH\t{}\t{}\t{checksum}",
            cases.len() * 1000,
            start.elapsed().as_micros()
        );
    }
    gate
}

fn main() {
    let start = Instant::now();
    let mut args = std::env::args_os().skip(1);
    let capture = std::fs::read_to_string(args.next().expect("capture TSV path")).unwrap();
    let data = CameraData::bundled();
    if args.next().is_some_and(|arg| arg == "--edges") {
        finish(edges(data, &capture));
        return;
    }
    let mut rows: Vec<Vec<&str>> = Vec::new();
    let mut gate = Gate::default();
    for line in capture
        .lines()
        .filter_map(|line| line.strip_prefix("CAM\t"))
    {
        if line.starts_with("photo\t") && !rows.is_empty() {
            photo(&mut gate, data, &rows);
            rows.clear();
        }
        rows.push(line.split('\t').collect());
    }
    assert!(!rows.is_empty(), "no oracle photo records");
    photo(&mut gate, data, &rows);
    eprintln!(
        "native corpus seconds: {:.3}",
        start.elapsed().as_secs_f64()
    );
    finish(gate);
}

fn finish(gate: Gate) {
    let mut failed = 0;
    for (field, (total, passed)) in gate.counts {
        println!("{field}\t{passed}\t{total}");
        failed += total - passed;
    }
    if failed != 0 {
        std::process::exit(1);
    }
}
