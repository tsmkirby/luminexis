use lx_op_sigmoid::{commit_params, process, Data, Params};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\sigmoid";

fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

fn params(v: &Value) -> Params {
    Params {
        middle_grey_contrast: fnum(&v["middle_grey_contrast"]),
        contrast_skewness: fnum(&v["contrast_skewness"]),
        display_white_target: fnum(&v["display_white_target"]),
        display_black_target: fnum(&v["display_black_target"]),
        color_processing: fnum(&v["color_processing"]) as i32,
        hue_preservation: fnum(&v["hue_preservation"]),
        red_inset: fnum(&v["red_inset"]),
        red_rotation: fnum(&v["red_rotation"]),
        green_inset: fnum(&v["green_inset"]),
        green_rotation: fnum(&v["green_rotation"]),
        blue_inset: fnum(&v["blue_inset"]),
        blue_rotation: fnum(&v["blue_rotation"]),
        purity: fnum(&v["purity"]),
        base_primaries: fnum(&v["base_primaries"]) as i32,
    }
}

/// `v` is the data object itself: a sweep row's `data`, or a pixel fixture's `commit_data`.
fn expected_data(v: &Value) -> Data {
    Data {
        white_target: fnum(&v["white_target"]),
        black_target: fnum(&v["black_target"]),
        paper_exposure: fnum(&v["paper_exposure"]),
        film_fog: fnum(&v["film_fog"]),
        film_power: fnum(&v["film_power"]),
        paper_power: fnum(&v["paper_power"]),
        color_processing: fnum(&v["color_processing"]) as i32,
        hue_preservation: fnum(&v["hue_preservation"]),
        inset: [fnum(&v["inset"][0]), fnum(&v["inset"][1]), fnum(&v["inset"][2])],
        rotation: [fnum(&v["rotation"][0]), fnum(&v["rotation"][1]), fnum(&v["rotation"][2])],
        purity: fnum(&v["purity"]),
        base_primaries: fnum(&v["base_primaries"]) as i32,
    }
}

fn bits(x: f32) -> String { format!("0x{:08x}", x.to_bits()) }

/// First gate. Loads `{"cases":[...]}` and compares every row.
#[test]
fn commit_data_sweep_is_bit_exact() {
    let root = PathBuf::from(FIXTURES);
    let doc: Value = serde_json::from_slice(&fs::read(root.join("commit_data_sweep.json")).unwrap()).unwrap();
    let rows = doc["cases"].as_array().expect("commit_data_sweep.json cases");
    let mut mismatches = Vec::new();
    for row in rows {
        let name = row["case"].as_str().unwrap();
        let actual = commit_params(&params(&row["params"]));
        let expected = expected_data(&row["data"]);
        let fields = [
            ("white_target", actual.white_target, expected.white_target),
            ("black_target", actual.black_target, expected.black_target),
            ("paper_exposure", actual.paper_exposure, expected.paper_exposure),
            ("film_fog", actual.film_fog, expected.film_fog),
            ("film_power", actual.film_power, expected.film_power),
            ("paper_power", actual.paper_power, expected.paper_power),
            ("hue_preservation", actual.hue_preservation, expected.hue_preservation),
            ("purity", actual.purity, expected.purity),
        ];
        let mut n = 0;
        for (field, a, b) in fields {
            if a.to_bits() != b.to_bits() {
                n += 1;
                mismatches.push(format!("{name}.{field}: actual={} {} expected={} {}",
                    bits(a), a, bits(b), b));
            }
        }
        if actual.color_processing != expected.color_processing {
            mismatches.push(format!("{name}.color_processing"));
            n += 1;
        }
        if actual.base_primaries != expected.base_primaries {
            mismatches.push(format!("{name}.base_primaries"));
            n += 1;
        }
        for c in 0..3 {
            if actual.inset[c].to_bits() != expected.inset[c].to_bits() {
                mismatches.push(format!("{name}.inset[{c}]"));
                n += 1;
            }
            if actual.rotation[c].to_bits() != expected.rotation[c].to_bits() {
                mismatches.push(format!("{name}.rotation[{c}]"));
                n += 1;
            }
        }
        eprintln!("{name}: {n} field diffs");
    }
    assert!(mismatches.is_empty(), "commit sweep mismatches:\n{}", mismatches.join("\n"));
}

fn ordered(x: f32) -> u32 {
    let b = x.to_bits();
    if b & 0x8000_0000 != 0 { !b } else { b | 0x8000_0000 }
}

fn read_f32(p: &Path) -> Vec<f32> {
    let b = fs::read(p).unwrap();
    assert_eq!(b.len() % 4, 0);
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Second gate. Pixel fixtures store the committed struct under `commit_data`.
/// Channels 0–2 must be bit-exact. Alpha is checked as well and reported separately.
#[test]
fn pixel_oracle_all_cases_after_commit_gate() {
    let dir = PathBuf::from(FIXTURES);
    let mut metas = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json")
            && p.file_name().unwrap() != "commit_data_sweep.json")
        .collect::<Vec<_>>();
    metas.sort();
    let mut failures = Vec::new();
    for meta in metas {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let data = expected_data(&v["commit_data"]);
        let input = read_f32(&dir.join(format!("{stem}.in.f32")));
        let expected = read_f32(&dir.join(format!("{stem}.out.f32")));
        let pixels = v["w"].as_u64().unwrap() as usize * v["h"].as_u64().unwrap() as usize;
        assert_eq!(input.len(), pixels * 4, "{stem} input");
        assert_eq!(expected.len(), input.len(), "{stem} output");
        let mut actual = vec![0.0; input.len()];
        process(&data, &input, pixels, &mut actual);
        let (mut max_abs, mut max_ulp, mut worst) = (0.0f32, 0u32, 0usize);
        let mut alpha_ulp = 0u32;
        for (i, (&a, &b)) in actual.iter().zip(&expected).enumerate() {
            let u = ordered(a).abs_diff(ordered(b));
            if i % 4 == 3 {
                alpha_ulp = alpha_ulp.max(u);
                continue;
            }
            let e = (a - b).abs();
            if e > max_abs || (e == max_abs && u > max_ulp) {
                max_abs = e;
                worst = i;
            }
            max_ulp = max_ulp.max(u);
        }
        eprintln!("{stem}: max_abs={max_abs:.9e} max_ulp={max_ulp} worst_pixel={} channel={} expected={} actual={} alpha_ulp={alpha_ulp}",
            worst / 4, worst % 4, expected[worst], actual[worst]);
        if max_ulp != 0 || alpha_ulp != 0 {
            failures.push(format!("{stem}: max_abs={max_abs:.9e} max_ulp={max_ulp} worst pixel {} channel {} alpha_ulp={alpha_ulp}",
                worst / 4, worst % 4));
        }
    }
    assert!(failures.is_empty(), "pixel oracle mismatches:\n{}", failures.join("\n"));
}
