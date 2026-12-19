//! Time the captured full-resolution fixtures, pooled and serial, with fusion
//! disabled and enabled. Each configuration gets one warm-up and five samples.

use lx_op_basecurve::{commit_params, kernel_threads, process, rec2020_profile, Node, Params, MAXNODES};
use serde_json::Value;
use std::{fs, path::Path, time::Instant};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\basecurve";
const RUNS: usize = 5;

fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

fn params(v: &Value) -> Params {
    let mut p = Params::default();
    for ch in 0..3 {
        p.basecurve_nodes[ch] = v[format!("basecurve_nodes[{ch}]")].as_i64().unwrap_or(0) as i32;
        p.basecurve_type[ch] = v[format!("basecurve_type[{ch}]")].as_i64().unwrap_or(0) as i32;
        for k in 0..MAXNODES {
            p.basecurve[ch][k] = Node {
                x: v.get(format!("basecurve[{ch}][{k}].x")).map(fnum).unwrap_or(0.0),
                y: v.get(format!("basecurve[{ch}][{k}].y")).map(fnum).unwrap_or(0.0),
            };
        }
    }
    p.exposure_fusion = v["exposure_fusion"].as_i64().unwrap() as i32;
    p.exposure_stops = fnum(&v["exposure_stops"]);
    p.exposure_bias = fnum(&v["exposure_bias"]);
    p.preserve_colors = v["preserve_colors"].as_i64().unwrap() as i32;
    p
}

fn read_f32(path: &Path) -> Vec<f32> {
    fs::read(path)
        .unwrap()
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

fn time_case(stem: &str, meta: &Value, fusion: i32, threads: Option<&str>) {
    match threads {
        Some(value) => std::env::set_var("LX_THREADS", value),
        None => std::env::remove_var("LX_THREADS"),
    }
    let dir = Path::new(FIXTURES);
    let w = meta["w"].as_u64().unwrap() as usize;
    let h = meta["h"].as_u64().unwrap() as usize;
    let input = read_f32(&dir.join(format!("{stem}.in.f32")));
    let mut output = vec![0.0f32; input.len()];
    let mut p = params(&meta["params"]);
    p.exposure_fusion = fusion;
    let d = commit_params(&p);
    let profile = rec2020_profile();
    let scale = fnum(&meta["roi_scale"]);
    let iscale = fnum(&meta["iscale"]);

    process(&d, &input, w, h, scale, iscale, Some(&profile), &mut output);
    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let start = Instant::now();
        process(&d, &input, w, h, scale, iscale, Some(&profile), &mut output);
        samples.push(start.elapsed().as_secs_f64() * 1e3);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "{stem} {w}x{h} fusion={fusion} threads={} p50={:.2} ms min={:.2} ms",
        kernel_threads(), samples[RUNS / 2], samples[0]
    );
}

fn main() {
    let dir = Path::new(FIXTURES);
    let mut fixtures = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|x| x.to_str()) == Some("json"))
        .filter_map(|path| {
            let stem = path.file_stem()?.to_string_lossy().to_string();
            stem.ends_with("_full").then_some((stem, path))
        })
        .collect::<Vec<_>>();
    fixtures.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!fixtures.is_empty(), "no full-resolution basecurve fixtures found");

    for (stem, path) in fixtures {
        let meta: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        for fusion in [0, 1] {
            time_case(&stem, &meta, fusion, None);
            time_case(&stem, &meta, fusion, Some("1"));
        }
    }
    std::env::remove_var("LX_THREADS");
}
