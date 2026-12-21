//! Compare complete history and default bytes from decoded image metadata.
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    time::{Duration, Instant},
};

use lx_history::{
    DngGainMap, History, ImageMetadata, Instance, LoadOptions, ModuleDefaults, RawBuffer, read_xmp,
};

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[derive(Default)]
struct Comparison {
    images: usize,
    snapshots: usize,
    exact_snapshots: usize,
    rejects: usize,
    defaults_count: usize,
    daylight_count: usize,
    mismatches: BTreeMap<String, usize>,
    default_mismatches: BTreeMap<String, usize>,
    rust_times: BTreeMap<String, Vec<Duration>>,
    dt_times: BTreeMap<String, Vec<Duration>>,
    exact_images: usize,
    exact_current_image: bool,
}

impl Comparison {
    fn mismatch(&mut self, key: String) {
        self.exact_current_image = false;
        *self.mismatches.entry(key).or_default() += 1;
    }

    fn compare(
        &mut self,
        block: &[Vec<String>],
        action: &str,
        history: &History,
        check_defaults: bool,
    ) {
        self.snapshots += 1;
        let previous_errors: usize = self.mismatches.values().sum();
        let o = block.iter().find(|line| line[0] == "O").unwrap();
        if o[1].parse::<i32>().unwrap() != history.order().version() as i32 {
            self.mismatch("order version".into());
        }
        let order: Vec<_> = block.iter().filter(|line| line[0] == "I").collect();
        if order.len() != history.order().entries().len()
            || order
                .iter()
                .zip(history.order().entries())
                .any(|(line, id)| {
                    line[1] != id.operation
                        || line[2].parse::<i32>().unwrap() != id.priority
                        || line[3].parse::<i32>().ok() != history.order().position(id)
                })
        {
            self.mismatch("order entries".into());
        }
        let rows: Vec<_> = block.iter().filter(|line| line[0] == "H").collect();
        if o[2].parse::<usize>().unwrap() != history.active_rows().len()
            || rows.len() != history.rows().len()
        {
            self.mismatch("history length or cursor".into());
        }
        for (line, row) in rows.iter().zip(history.rows()) {
            let op = &line[1];
            if op != &row.instance.operation
                || line[2].parse::<i32>().unwrap() != row.version
                || line[3].parse::<i32>().unwrap() != row.instance.priority
                || line[4].parse::<i32>().unwrap() != row.iop_order
                || (line[5] == "1") != row.enabled
            {
                self.mismatch(format!("row identity/order/enabled {op}"));
                continue;
            }
            if hex(&line[6]) != row.params {
                self.mismatch(format!("params {op}"));
            }
            if hex(&line[7]) != row.blend {
                self.mismatch(format!("blend {op}"));
            }
            if hex(&line[8]) != row.instance_name.as_bytes() || (line[9] == "1") != row.hand_edited
            {
                self.mismatch(format!("instance name {op}"));
            }
        }
        if action == "load" {
            let applied = block.iter().any(|line| line[0] == "Q" && line[1] == "1");
            let inferred: Vec<_> = rows
                .iter()
                .filter_map(|line| {
                    let name = String::from_utf8(hex(&line[8])).unwrap();
                    (!applied && name.starts_with("_builtin_")).then_some((
                        line[1].as_str(),
                        name,
                        line[3].parse::<i32>().unwrap(),
                    ))
                })
                .collect();
            let actual: Vec<_> = history
                .preset_decisions()
                .iter()
                .map(|decision| {
                    (
                        decision.operation.as_str(),
                        decision.name.clone(),
                        decision.priority,
                    )
                })
                .collect();
            if inferred != actual {
                self.mismatch("preset decisions inferred from instance name".into());
            }
        }
        if check_defaults {
            for line in block.iter().filter(|line| line[0] == "M") {
                self.defaults_count += 1;
                let id = Instance::new(&line[1], line[4].parse().unwrap());
                let oracle = module_defaults(line);
                let native = history.defaults(&id).unwrap();
                if native != oracle {
                    if std::env::var_os("P701_DIFF").is_some() {
                        let differences: Vec<_> = native
                            .params
                            .chunks(4)
                            .zip(oracle.params.chunks(4))
                            .enumerate()
                            .filter(|(_, (a, b))| a != b)
                            .map(|(i, (a, b))| (i * 4, format!("{a:02x?}"), format!("{b:02x?}")))
                            .collect();
                        eprintln!("{} {} {differences:?}", block[0][1], id.operation);
                    }
                    *self
                        .default_mismatches
                        .entry(id.operation.clone())
                        .or_default() += 1;
                }
            }
        }
        if self.mismatches.values().sum::<usize>() == previous_errors {
            self.exact_snapshots += 1;
        }
        if let Some(t) = block.iter().find(|line| line[0] == "T") {
            self.dt_times
                .entry(action.into())
                .or_default()
                .push(Duration::from_micros(t[1].parse().unwrap()));
        }
    }
}

fn module_defaults(line: &[String]) -> ModuleDefaults {
    ModuleDefaults {
        enabled: line[5] == "1",
        hide_enable_button: line[6] == "1",
        params: hex(&line[8]),
        blend: hex(&line[9]),
    }
}

fn float_words<const N: usize>(value: &str) -> [f32; N] {
    let bytes = hex(value);
    assert_eq!(bytes.len(), N * 4);
    std::array::from_fn(|i| f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()))
}

fn metadata(block: &[Vec<String>]) -> ImageMetadata {
    use lx_camdata::profiles::{ExifColorSpace, RasterProfile};

    let d = block.iter().find(|line| line[0] == "D").unwrap();
    let x = block.iter().find(|line| line[0] == "X").unwrap();
    let y = block.iter().find(|line| line[0] == "Y").unwrap();
    let c = block.iter().find(|line| line[0] == "C").unwrap();
    let standard_matrix = float_words::<12>(&c[9]);
    let embedded_matrix = float_words::<9>(&c[10]);
    let gain_maps = block
        .iter()
        .filter(|line| line[0] == "G")
        .map(|line| {
            let word = |i: usize| line[i].parse::<u32>().unwrap();
            let bytes = hex(&line[12]);
            let double = |i: usize| f64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap());
            DngGainMap {
                plane: word(1),
                planes: word(2),
                map_planes: word(3),
                row_pitch: word(4),
                col_pitch: word(5),
                points: [word(6), word(7)],
                region: [word(8), word(9), word(10), word(11)],
                spacing: [double(0), double(1)],
                origin: [double(2), double(3)],
            }
        })
        .collect();
    ImageMetadata {
        raw_prepare: d[1] == "1",
        raw: d[2] == "1",
        mono_sraw: d[3] == "1",
        monochrome: d[4] == "1",
        filters: d[5].parse().unwrap(),
        four_bayer: d[6] == "1",
        crop_ltrb: std::array::from_fn(|i| d[7 + i].parse().unwrap()),
        sensor_black_levels: std::array::from_fn(|i| d[11 + i].parse().unwrap()),
        sensor_white_point: d[15].parse().unwrap(),
        fuji_rotation: d[16].parse().unwrap(),
        orientation: d[17].parse().unwrap(),
        monochrome_sensor: d[18] == "1",
        model: x[1].clone(),
        make: x[2].clone(),
        camera_alias: x[3].clone(),
        camera_make: x[4].clone(),
        lens: x[5].clone(),
        camera_model: x.get(13).unwrap_or(&x[3]).clone(),
        iso: x[6].parse().unwrap(),
        exposure: x[7].parse().unwrap(),
        aperture: x[8].parse().unwrap(),
        focal_length: x[9].parse().unwrap(),
        hdr: x[10] == "1",
        matrix_correction: x[11] == "1",
        monochrome_for_presets: x[12] == "1",
        exif_crop_factor: y[1].parse().unwrap(),
        exposure_bias: y[2].parse().unwrap(),
        highlight_preservation_ev: y.get(10).map_or(0.0, |value| value.parse().unwrap()),
        focus_distance: y.get(11).map_or(0.0, |value| value.parse().unwrap()),
        embedded_lens_correction: y.get(12).is_some_and(|value| value == "1"),
        lens_match: None,
        user_crop_tlbr: Some(std::array::from_fn(|i| y[3 + i].parse().unwrap())),
        camera_white_balance: Some(float_words(&y[8])),
        standard_camera_matrix: standard_matrix[0].is_finite().then_some(standard_matrix),
        embedded_camera_matrix: embedded_matrix[0].is_finite().then_some(embedded_matrix),
        raw_buffer: Some(RawBuffer {
            width: c[6].parse().unwrap(),
            height: c[7].parse().unwrap(),
            channels: c[1].parse().unwrap(),
            floating_point: c[2] == "1",
            hdr_flag: c[8] == "1",
            gain_maps,
        }),
        ldr: c[4] == "1",
        exif_colorspace: match c[3].as_str() {
            "1" => ExifColorSpace::Srgb,
            "2" => ExifColorSpace::AdobeRgb,
            _ => ExifColorSpace::Unspecified,
        },
        raster_profile: if c[5] == "1" {
            RasterProfile::Icc
        } else {
            RasterProfile::None
        },
        ..ImageMetadata::default()
    }
}

fn expected_reject(name: &str) -> Option<&'static str> {
    Some(match name {
        "Sigma_-_DP0_Quattro.X3F"
        | "Sigma_-_DP1_-_3_2.X3F"
        | "Nikon_-_Z_8_-_8bit_8bit_compressed_(3x2).NEF"
        | "Canon_-_Canon_PowerShot_ELPH_180_-_CHDK_ver._1.5.0.CRW"
        | "Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF"
        | "Fujifilm_-_X-T30_III_-_14bit_compressed_(3_2).RAF"
        | "Hasselblad_-_Lunar_-_12bit_(3_2).ARW" => "image load status 3",
        "Leaf_-_Aptus_22_-_16bit_(4_3).mos"
        | "Leaf_-_Credo_40_-_IIQ_Sv2_(4_3).IIQ"
        | "Phase_One_-_IQ180_-_IIQ_Sv2_(4_3).IIQ"
        | "Sony_-_ILCE-7M5_-_14bit_(3_2).ARW"
        | "Sony_-_ILME-FX2_-_4_3.ARW" => "image load status 5",
        _ => return None,
    })
}

fn process_image(block: &[Vec<String>], comparison: &mut Comparison) {
    comparison.images += 1;
    comparison.exact_current_image = true;
    let path = Path::new(&block[0][1]);
    let expected = expected_reject(path.file_name().and_then(|name| name.to_str()).unwrap());
    let actual = block
        .iter()
        .find(|line| line[0] == "E")
        .map(|row| row[1].as_str());
    if expected != actual {
        comparison.mismatch(format!(
            "unexpected decoder result for {}: {actual:?}",
            path.display()
        ));
    }
    if actual.is_some() {
        comparison.rejects += 1;
        if !block.iter().any(|line| line == &["R", "0", "0", "0", "0"]) {
            comparison.mismatch("decoder reject full mipmap".into());
        }
        if !block.iter().any(|line| line[0] == "O") {
            comparison.mismatch("decoder reject missing fallback history".into());
            return;
        }
    }
    let splits: Vec<_> = block
        .iter()
        .enumerate()
        .filter_map(|(i, line)| (line[0] == "A").then_some(i))
        .collect();
    let load = &block[..splits.first().copied().unwrap_or(block.len())];
    let image = metadata(load);
    let y = load.iter().find(|line| line[0] == "Y").unwrap();
    let daylight = lx_camdata::daylight_multipliers(
        image.standard_camera_matrix,
        image.embedded_camera_matrix,
    );
    if daylight.is_some() != (y[7] == "1") {
        comparison.mismatch("D65 multiplier availability".into());
    }
    if let Some(native) = daylight {
        let expected = hex(&y[9]);
        // The C embedded-matrix branch initializes only three of its four rows.
        let lanes = if image.embedded_camera_matrix.is_some() {
            3
        } else {
            4
        };
        comparison.daylight_count += lanes;
        if !native[..lanes]
            .iter()
            .zip(expected.as_chunks::<8>().0)
            .all(|(lane, bytes)| lane.to_le_bytes() == *bytes)
        {
            comparison.mismatch("D65 multiplier bytes".into());
        }
    }
    let options = LoadOptions::default();
    let imported = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.starts_with("edit-"))
        .map(|_| {
            let xml = std::fs::read_to_string(path.with_extension("jpg.xmp")).unwrap();
            read_xmp(&xml).unwrap()
        });
    let now = Instant::now();
    let mut history = match imported {
        Some(imported) => History::load_import(image, options, imported),
        None => History::load(image, options),
    }
    .unwrap();
    comparison
        .rust_times
        .entry("load".into())
        .or_default()
        .push(now.elapsed());
    comparison.compare(load, "load", &history, true);
    for (i, &start) in splits.iter().enumerate() {
        let action = block[start][1].as_str();
        let now = Instant::now();
        match action {
            "add" => history.add_module("sharpen"),
            "disable" => history.set_enabled("sharpen", false),
            "write" => history.set_param("sharpen", "amount", 1.375),
            _ => panic!("unknown action {action}"),
        }
        .unwrap();
        comparison
            .rust_times
            .entry(action.into())
            .or_default()
            .push(now.elapsed());
        let end = splits.get(i + 1).copied().unwrap_or(block.len());
        comparison.compare(&block[start..end], action, &history, false);
    }
    if comparison.exact_current_image {
        comparison.exact_images += 1;
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("capture TSV path");
    let raster_only = std::env::args().nth(2).is_some_and(|arg| {
        assert_eq!(arg, "--raster-only");
        true
    });
    let reader = BufReader::new(File::open(path).unwrap());
    let mut comparison = Comparison::default();
    let mut block = Vec::new();
    for line in reader.lines() {
        let line = line.unwrap();
        if line.starts_with("S\t") && !block.is_empty() {
            process_image(&block, &mut comparison);
            block.clear();
        }
        if !block.is_empty() || line.starts_with("S\t") {
            block.push(line.split('\t').map(str::to_owned).collect());
        }
    }
    if !block.is_empty() {
        process_image(&block, &mut comparison);
    }
    println!(
        "exact images {}/{}; exact snapshots {}/{}; rejects {}; defaults inspected {}",
        comparison.exact_images,
        comparison.images,
        comparison.exact_snapshots,
        comparison.snapshots,
        comparison.rejects,
        comparison.defaults_count
    );
    println!("snapshot mismatches: {:?}", comparison.mismatches);
    println!("default mismatches: {:?}", comparison.default_mismatches);
    println!(
        "D65 multiplier lanes inspected: {}",
        comparison.daylight_count
    );
    for (action, rust) in &mut comparison.rust_times {
        let Some(dt) = comparison.dt_times.get_mut(action) else {
            continue;
        };
        rust.sort_unstable();
        dt.sort_unstable();
        println!(
            "{action} median (n={}): Rust {:.3} us, darktable {:.3} us",
            rust.len(),
            rust[rust.len() / 2].as_secs_f64() * 1e6,
            dt[dt.len() / 2].as_secs_f64() * 1e6
        );
    }
    let expected_counts = if raster_only {
        (6, 24, 559, 0)
    } else {
        (124, 496, 11_533, 12)
    };
    if !comparison.mismatches.is_empty()
        || !comparison.default_mismatches.is_empty()
        || (
            comparison.images,
            comparison.snapshots,
            comparison.defaults_count,
            comparison.rejects,
        ) != expected_counts
    {
        std::process::exit(1);
    }
}
