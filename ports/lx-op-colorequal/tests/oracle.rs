use lx_op_colorequal::{commit_params, process, Data, Params, WORK_REC2020};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/colorequal")
}

fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

fn params(v: &Value) -> Params {
    let node = |prefix: &str| {
        let names = ["red", "orange", "yellow", "green", "cyan", "blue", "lavender", "magenta"];
        let mut a = [0.0f32; 8];
        for (i, n) in names.iter().enumerate() {
            a[i] = fnum(&v[format!("{prefix}_{n}")]);
        }
        a
    };
    Params {
        threshold: fnum(&v["threshold"]),
        smoothing_hue: fnum(&v["smoothing_hue"]),
        contrast: fnum(&v["contrast"]),
        white_level: fnum(&v["white_level"]),
        chroma_size: fnum(&v["chroma_size"]),
        param_size: fnum(&v["param_size"]),
        use_filter: fnum(&v["use_filter"]) as i32,
        saturation: node("sat"),
        hue: node("hue"),
        brightness: node("bright"),
        hue_shift: fnum(&v["hue_shift"]),
    }
}

fn bits(x: f32) -> String { format!("0x{:08x}", x.to_bits()) }

fn diff_f32(name: &str, a: f32, b: f32, out: &mut Vec<String>) {
    if a.to_bits() != b.to_bits() {
        out.push(format!("{name}: actual={} {} expected={} {}", bits(a), a, bits(b), b));
    }
}

fn read_f32(p: &Path) -> Vec<f32> {
    let b = fs::read(p).unwrap();
    assert_eq!(b.len() % 4, 0);
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn meta_paths() -> Vec<PathBuf> {
    let mut metas = fs::read_dir(fixtures_dir()).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect::<Vec<_>>();
    metas.sort();
    metas
}

/// Pipe scale for these Fit sizes, captured on the same images (`sharpen` roi_scale,
/// iscale = 1). Colorequal's JSON does not record it.
fn roi_scale(image: &str, fit: i64) -> f32 {
    match (image, fit) {
        ("leica_m10", 512) => f32::from_bits(0x3daf76eb),
        ("nikon_z6_2", 512) => f32::from_bits(0x3daceb10),
        ("leica_m10", 128) => f32::from_bits(0x3caf76eb),
        ("nikon_z6_2", 128) => f32::from_bits(0x3caceb10),
        other => panic!("no captured roi_scale for {other:?}"),
    }
}

fn ordered(x: f32) -> u32 {
    let b = x.to_bits();
    if b & 0x8000_0000 != 0 { !b } else { b | 0x8000_0000 }
}

fn check_scalars(actual: &Data, v: &Value, out: &mut Vec<String>) {
    let c = &v["commit_data"];
    let inited = c["lut_inited"].as_i64().unwrap() != 0;
    if actual.lut_inited != inited {
        out.push(format!("lut_inited: actual={} expected={inited}", actual.lut_inited));
    }
    diff_f32("white_level", actual.white_level, fnum(&c["white_level"]), out);
    diff_f32("chroma_size", actual.chroma_size, fnum(&c["chroma_size"]), out);
    diff_f32("chroma_feathering", actual.chroma_feathering, fnum(&c["chroma_feathering"]), out);
    diff_f32("param_size", actual.param_size, fnum(&c["param_size"]), out);
    diff_f32("param_feathering", actual.param_feathering, fnum(&c["param_feathering"]), out);
    let filt = c["use_filter"].as_i64().unwrap() != 0;
    if actual.use_filter != filt {
        out.push(format!("use_filter: actual={} expected={filt}", actual.use_filter));
    }
    diff_f32("hue_shift", actual.hue_shift, fnum(&c["hue_shift"]), out);
    diff_f32("threshold", actual.threshold, fnum(&c["threshold"]), out);
    diff_f32("max_brightness", actual.max_brightness, fnum(&c["max_brightness"]), out);
    diff_f32("contrast", actual.contrast, fnum(&c["contrast"]), out);
}

fn check_luts(actual: &Data, lut_path: &Path, out: &mut Vec<String>) {
    let lut = read_f32(lut_path);
    assert_eq!(lut.len(), 512 * 3, "{}", lut_path.display());
    let planes = [&actual.lut_saturation, &actual.lut_hue, &actual.lut_brightness];
    let names = ["saturation", "hue", "brightness"];
    for (p, (plane, name)) in planes.iter().zip(names).enumerate() {
        let mut n = 0;
        let mut first = None;
        for i in 0..512 {
            let e = lut[p * 512 + i];
            if plane[i].to_bits() != e.to_bits() {
                n += 1;
                if first.is_none() {
                    first = Some(format!("[{i}] actual={} {} expected={} {}",
                        bits(plane[i]), plane[i], bits(e), e));
                }
            }
        }
        if n != 0 {
            out.push(format!("LUT_{name}: {n} diffs, first {}", first.unwrap()));
        }
    }
}

#[test]
fn gate1_commit_data_is_bit_exact() {
    let mut mismatches = Vec::new();
    let mut rows = 0;
    for meta in meta_paths() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        // Scratch commit: no work profile, so the gamut LUT is not built.
        let actual = commit_params(&params(&v["params"]), None);
        let mut diffs = Vec::new();
        check_scalars(&actual, &v, &mut diffs);
        let lut_path = meta.with_extension("lut.f32");
        check_luts(&actual, &lut_path, &mut diffs);
        rows += 1;
        eprintln!("{stem}: {} field/lut diffs", diffs.len());
        if !diffs.is_empty() {
            mismatches.push(format!("{stem}:\n  {}", diffs.join("\n  ")));
        }
    }
    eprintln!("gate 1: {rows} fixtures");
    assert!(mismatches.is_empty(), "commit_data mismatches:\n{}", mismatches.join("\n"));
}

#[test]
fn gate2_pixels_are_bit_exact() {
    let mut failures = Vec::new();
    let mut rows = 0;
    for meta in meta_paths() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let w = v["w"].as_i64().unwrap() as i32;
        let h = v["h"].as_i64().unwrap() as i32;
        let image = v["image"].as_str().unwrap();
        let fit = v["fit"].as_i64().unwrap();
        let scale = roi_scale(image, fit);
        let data = commit_params(&params(&v["params"]), Some(&WORK_REC2020));
        let input = read_f32(&meta.with_extension("in.f32"));
        let expected = read_f32(&meta.with_extension("out.f32"));
        assert_eq!(input.len(), expected.len());
        let mut output = vec![0.0f32; input.len()];
        assert!(process(&data, Some(&WORK_REC2020), &input, &mut output, w, h, scale, false));
        let mut max_ulp = 0u32;
        let mut max_abs = 0.0f32;
        let mut worst = (0usize, 0usize);
        let mut alpha_ulp = 0u32;
        let mut differing_lanes = 0usize;
        let n = (w * h) as usize;
        for k in 0..n {
            for c in 0..4 {
                let a = output[k * 4 + c];
                let e = expected[k * 4 + c];
                if a.to_bits() == e.to_bits() { continue; }
                differing_lanes += 1;
                let u = ordered(a).abs_diff(ordered(e));
                if c == 3 { alpha_ulp = alpha_ulp.max(u); }
                let d = (a - e).abs();
                if u > max_ulp || (u == max_ulp && d > max_abs) {
                    max_ulp = u;
                    max_abs = d;
                    worst = (k, c);
                }
            }

        }
        rows += 1;
        eprintln!("{stem}: max_abs={max_abs:.6e} max_ulp={max_ulp} alpha_ulp={alpha_ulp} differing_lanes={differing_lanes} worst={worst:?}");
        if differing_lanes != 0 {
            let (k, c) = worst;
            failures.push(format!(
                "{stem}: max_abs={max_abs:.6e} max_ulp={max_ulp} alpha_ulp={alpha_ulp} pixel {k} ch {c} expected={} actual={}",
                bits(expected[k * 4 + c]), bits(output[k * 4 + c])
            ));
        }
    }
    eprintln!("gate 2: {rows} fixtures");
    assert!(failures.is_empty(), "pixel mismatches:\n{}", failures.join("\n"));
}

