//! Full residual table over every captured demosaic fixture.
//!
//! Not a gate; the gates are in `tests/`. This is the measurement behind
//! `docs/tasks/P4-30-result.md`.
//!
//! `cargo run --release --example measure`

use lx_op_demosaic_rcd::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

const FIXTURES: &str = "C:/Dev/LUMINEXIS/ports/fixtures/demosaic";

fn load(path: &Path) -> Value {
    let s = std::fs::read_to_string(path).unwrap();
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 64);
    let mut i = 0;
    let mut in_str = false;
    let mut last: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c as char);
            if c == b'\\' && i + 1 < b.len() {
                out.push(b[i + 1] as char);
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            in_str = true;
            out.push('"');
            last = Some(b'"');
            i += 1;
            continue;
        }
        if s[i..].starts_with("0x") && matches!(last, Some(b':') | Some(b'[') | Some(b',')) {
            let start = i;
            i += 2;
            while i < b.len() && (b[i] as char).is_ascii_hexdigit() {
                i += 1;
            }
            out.push('"');
            out.push_str(&s[start..i]);
            out.push('"');
            last = Some(b'"');
            continue;
        }
        out.push(c as char);
        if !matches!(c, b' ' | b'\n' | b'\r' | b'\t') {
            last = Some(c);
        }
        i += 1;
    }
    serde_json::from_str(&out).unwrap()
}

fn f32s(p: &Path) -> Vec<f32> {
    let b = std::fs::read(p).unwrap();
    b.chunks(4).filter(|c| c.len() == 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn filters(v: &Value) -> u32 {
    match &v["filters"] {
        Value::String(s) => u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or(0),
        Value::Number(n) => n.as_u64().unwrap_or(0) as u32,
        _ => 0,
    }
}

fn lane4(v: &Value) -> [f32; 4] {
    let a = v.as_array().cloned().unwrap_or_default();
    core::array::from_fn(|i| a.get(i).map(|x| x["v"].as_f64().unwrap_or(0.0) as f32).unwrap_or(0.0))
}

fn ulp(a: f32, b: f32) -> i64 {
    let key = |x: f32| -> i64 {
        let i = x.to_bits() as i32 as i64;
        if i < 0 {
            i64::MIN / 2 - i
        } else {
            i
        }
    };
    (key(b) - key(a)).abs()
}

fn params_of(v: &Value) -> Params {
    let mut p = Params::default();
    let pr = &v["params"];
    let g = |k: &str| pr[k].as_f64();
    if let Some(x) = g("green_eq") {
        p.green_eq = x as i32;
    }
    if let Some(x) = g("median_thrs") {
        p.median_thrs = x as f32;
    }
    if let Some(x) = g("color_smoothing") {
        p.color_smoothing = x as i32;
    }
    if let Some(x) = g("demosaicing_method") {
        p.demosaicing_method = x as i32;
    }
    if let Some(x) = g("lmmse_refine") {
        p.lmmse_refine = x as i32;
    }
    if let Some(x) = g("dual_thrs") {
        p.dual_thrs = x as f32;
    }
    if let Some(x) = g("cs_radius") {
        p.cs_radius = x as f32;
    }
    if let Some(x) = g("cs_thrs") {
        p.cs_thrs = x as f32;
    }
    if let Some(x) = g("cs_boost") {
        p.cs_boost = x as f32;
    }
    if let Some(x) = g("cs_iter") {
        p.cs_iter = x as i32;
    }
    if let Some(x) = g("cs_center") {
        p.cs_center = x as f32;
    }
    if let Some(x) = g("cs_enabled") {
        p.cs_enabled = x != 0.0;
    }
    p
}

fn main() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(FIXTURES)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    println!(
        "{:<58} {:>8} {:>8} {:>11} {:>11} {:>9}  {}",
        "fixture", "lanes", "differ", "max abs", "max rel", "max ulp", "note"
    );
    for p in files {
        let v = load(&p);
        let name = p.file_stem().unwrap().to_string_lossy().to_string();
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let _ = hexs;
        let par = params_of(&v);
        let (data, _) = commit_params(&par, &CommitCtx::bayer(filters(&v["input"])));
        let in_path = p.with_extension("in.f32");
        let out_path = p.with_extension("out.f32");
        if !in_path.exists() {
            continue;
        }
        let input = f32s(&in_path);
        let want = f32s(&out_path);
        let (in_w, in_h, off, win_w) = if let Some(w) = v.get("window") {
            let m = v["in_margin"].as_f64().unwrap_or(0.0) as i64;
            let ww = w["w"].as_i64().unwrap();
            let hh = w["h"].as_i64().unwrap();
            ((ww + 2 * m) as usize, (hh + 2 * m) as usize, m as usize, Some(ww as usize))
        } else {
            let w = v["input"]["width"].as_i64().unwrap() as usize;
            let h = v["input"]["height"].as_i64().unwrap() as usize;
            (w, h, 0usize, None)
        };
        let f = filters(&v["input"]);
        let ctx = Ctx { processed_maximum: lane4(&v["input"]["processed_maximum"]), ..Ctx::full(f) };
        let roi = Roi::new(0, 0, in_w as i64, in_h as i64);
        let mut got = vec![0f32; in_w * in_h * 4];
        let note = match process(&data, &ctx, &ImgFacts::default(), &roi, &input, &roi, &mut got) {
            Ok(_) => String::new(),
            Err(e) => format!("{e}"),
        };
        let mut n = 0usize;
        let mut diff = 0usize;
        let mut maxabs = 0f32;
        let mut maxrel = 0f32;
        let mut maxu = 0i64;
        for k in 0..want.len() {
            let a = want[k];
            let b = if let Some(ww) = win_w {
                let (px, lane) = (k / 4, k % 4);
                let (py, pxx) = (px / ww, px % ww);
                got[((py + off) * in_w + pxx + off) * 4 + lane]
            } else {
                got[k]
            };
            n += 1;
            if a.to_bits() != b.to_bits() {
                diff += 1;
                maxabs = maxabs.max((a - b).abs());
                if a != 0.0 {
                    maxrel = maxrel.max(((a - b) / a).abs());
                }
                maxu = maxu.max(ulp(a, b));
            }
        }
        println!("{name:<58} {n:>8} {diff:>8} {maxabs:>11.3e} {maxrel:>11.3e} {maxu:>9}  {note}");
    }
}
