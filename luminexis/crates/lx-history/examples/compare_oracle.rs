//! Compare the isolated oracle capture. Run with `--resolved-camera` to verify
//! history assembly across the boundary for camera defaults still owned by WP3.
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    time::{Duration, Instant},
};

use lx_history::{
    ChromaticAdaptation, History, ImageMetadata, Instance, LoadOptions, ModuleDefaults, read_xmp,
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
                if history.defaults(&id).unwrap() != oracle {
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

fn metadata(block: &[Vec<String>], resolved: bool) -> ImageMetadata {
    let d = block.iter().find(|line| line[0] == "D").unwrap();
    let x = block.iter().find(|line| line[0] == "X").unwrap();
    let y = block.iter().find(|line| line[0] == "Y").unwrap();
    let defaults = |op: &str| {
        module_defaults(
            block
                .iter()
                .find(|line| line[0] == "M" && line[1] == op && line[4] == "0")
                .unwrap(),
        )
    };
    let raw = defaults("rawprepare");
    let profile = defaults("colorin");
    let int = |data: &[u8], i| i32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    let cat = defaults("channelmixerrgb");
    let float = |data: &[u8], i| f32::from_bits(int(data, i) as u32);
    let wb = hex(&y[8]);
    let daylight = hex(&y[9]);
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
        camera_white_balance: Some(std::array::from_fn(|i| float(&wb, 4 * i))),
        daylight_multipliers: (y[7] == "1").then(|| {
            std::array::from_fn(|i| {
                f64::from_le_bytes(daylight[i * 8..i * 8 + 8].try_into().unwrap())
            })
        }),
        // Decode metadata classification at the boundary. The oracle's module
        // choice is used here for decisions not yet exported by the RAW decoder.
        embedded_d65_matrix: int(&profile.params, 0) == 10,
        embedded_gain_maps: int(&raw.params, 28) == 1,
        normalized_raw: d[1] == "1" && !raw.enabled,
        input_profile_type: Some(int(&profile.params, 0)).filter(|value| matches!(value, 2 | 9)),
        camera_basecurve: false,
        white_balance: None,
        chromatic_adaptation: resolved.then(|| ChromaticAdaptation {
            illuminant: int(&cat.params, 120),
            adaptation: int(&cat.params, 132),
            x: float(&cat.params, 136),
            y: float(&cat.params, 140),
            temperature: float(&cat.params, 144),
        }),
    }
}

fn process_image(block: &[Vec<String>], comparison: &mut Comparison, resolved: bool) {
    if block.iter().any(|line| line[0] == "E") {
        comparison.rejects += 1;
        if !block.iter().any(|line| line[0] == "O") {
            return;
        }
    }
    comparison.images += 1;
    comparison.exact_current_image = true;
    let path = Path::new(&block[0][1]);
    let splits: Vec<_> = block
        .iter()
        .enumerate()
        .filter_map(|(i, line)| (line[0] == "A").then_some(i))
        .collect();
    let load = &block[..splits.first().copied().unwrap_or(block.len())];
    let image = metadata(load, resolved);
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
    let resolved = std::env::args().any(|arg| arg == "--resolved-camera");
    let reader = BufReader::new(File::open(path).unwrap());
    let mut comparison = Comparison::default();
    let mut block = Vec::new();
    for line in reader.lines() {
        let line = line.unwrap();
        if line.starts_with("S\t") && !block.is_empty() {
            process_image(&block, &mut comparison, resolved);
            block.clear();
        }
        if !block.is_empty() || line.starts_with("S\t") {
            block.push(line.split('\t').map(str::to_owned).collect());
        }
    }
    if !block.is_empty() {
        process_image(&block, &mut comparison, resolved);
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
    if !comparison.mismatches.is_empty()
        || !comparison.default_mismatches.is_empty()
        || comparison.rejects > 0
    {
        std::process::exit(1);
    }
}
