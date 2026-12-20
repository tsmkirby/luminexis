//! Capture readers shared by the highlights oracle and GPU parity gates.
#![allow(dead_code)]
use lx_op_highlights::{Ctx, Params};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors()
        .map(|p| p.join("ports/fixtures/highlights"))
        .find(|p| p.is_dir()).expect("highlights fixtures")
}

pub fn chroma_for(image: &str) -> Option<([f64;4], [f64;4], bool)> {
    let dir = fixture_root().with_file_name("temperature");
    let mut paths: Vec<_> = std::fs::read_dir(dir).ok()?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with(image) && name.contains("__reload_") && name.ends_with(".json")
        }).collect();
    paths.sort();
    for path in paths {
        let probe = load(&path);
        let chroma = &probe["chroma"];
        let late = chroma["late_correction"].as_f64()
            .or_else(|| chroma["late_correction"].as_bool().map(|v| if v {1.0} else {0.0}));
        let Some(late) = late else { continue };
        let array = |key: &str| std::array::from_fn(|i| chroma[key][i]["v"].as_f64().unwrap_or(1.0));
        return Some((array("D65coeffs"),array("as_shot"),late != 0.0));
    }
    None
}

pub fn fixture_files() -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(fixture_root()).unwrap()
        .map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    paths.sort();
    paths
}

pub fn stem(path: &Path) -> String { path.file_stem().unwrap().to_str().unwrap().to_owned() }

// Captures use bare hexadecimal CFA words, which are not standard JSON numbers.
pub fn load(path: &Path) -> Value {
    let input = std::fs::read_to_string(path).unwrap();
    let mut chars = input.chars().peekable();
    let mut output = String::new();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if quoted && c == '\\' {
            output.push(c);
            output.push(chars.next().unwrap());
        } else if c == '"' {
            quoted = !quoted;
            output.push(c);
        } else if !quoted && c == '0' && chars.peek() == Some(&'x') {
            chars.next();
            let mut digits = String::new();
            while chars.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                digits.push(chars.next().unwrap());
            }
            output.push_str(&u64::from_str_radix(&digits, 16).unwrap().to_string());
        } else {
            output.push(c);
        }
    }
    let mut value: Value = serde_json::from_str(&output)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    // Oracle gate 1 interprets these flags as numeric C booleans.
    if let Some(flag) = value["process_cl_ready"].as_bool() {
        value["process_cl_ready"] = Value::from(u32::from(flag));
    }
    if let Some(flag) = value["raw"]["rawprepare_supported"].as_bool() {
        value["raw"]["rawprepare_supported"] = Value::from(u32::from(flag));
    }
    value
}

pub fn hex(s: &str) -> Vec<u8> {
    assert_eq!(s.len() % 2, 0);
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i+2], 16).unwrap()).collect()
}

pub fn i32at(b: &[u8], i: usize) -> i32 { i32::from_le_bytes(b[i..i+4].try_into().unwrap()) }
pub fn f32at(b: &[u8], i: usize) -> f32 { f32::from_le_bytes(b[i..i+4].try_into().unwrap()) }
pub fn f32s(path: &Path) -> Vec<f32> {
    let b = std::fs::read(path).unwrap();
    assert_eq!(b.len() % 4, 0);
    b.chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect()
}
pub fn filters(v: &Value) -> u32 { v["filters"].as_u64().unwrap_or(0) as u32 }
fn lanes(v: &Value) -> [f32; 4] {
    std::array::from_fn(|i| f32::from_bits(u32::from_str_radix(v[i]["bits"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap()))
}

pub struct Case { pub path: PathBuf, pub name: String, pub value: Value }
impl Case {
    pub fn image(&self) -> &str { self.value["image"].as_str().unwrap_or("") }
    pub fn synthetic(&self) -> bool { self.value["image"] == "synthetic" }
    pub fn width(&self) -> i64 { self.value["input"]["width"].as_i64().unwrap() }
    pub fn height(&self) -> i64 { self.value["input"]["height"].as_i64().unwrap() }
    pub fn margin(&self) -> i64 { self.value["in_margin"].as_i64().unwrap() }
    pub fn window(&self) -> Option<(i64, i64, i64, i64)> {
        let w = self.value.get("window")?;
        Some((w["x"].as_i64()?, w["y"].as_i64()?, w["w"].as_i64()?, w["h"].as_i64()?))
    }
    pub fn params(&self) -> Params {
        Params::from_bytes(&hex(self.value["commit_data_hex"].as_str().unwrap())).unwrap()
    }
    pub fn ctx(&self) -> Ctx {
        let input = &self.value["input"];
        let mut ctx = Ctx::mosaic(filters(input));
        ctx.xtrans = std::array::from_fn(|y| std::array::from_fn(|x| input["xtrans"][y*6+x].as_u64().unwrap() as u8));
        ctx.temperature_enabled = input["temperature_enabled"].as_i64().unwrap() != 0;
        ctx.temperature_coeffs = lanes(&input["temperature_coeffs"]);
        ctx.processed_maximum = lanes(&input["processed_maximum"]);
        // Reuse the matching temperature probe when it recorded dev->chroma.
        if let Some((d65, as_shot, late)) = chroma_for(self.image()) {
            ctx.d65 = d65;
            ctx.as_shot = as_shot;
            ctx.late_correction = late;
        }
        ctx
    }
}
pub fn cases() -> Vec<Case> {
    fixture_files().into_iter().filter_map(|path| {
        let value = load(&path);
        value.get("commit_data_hex")?;
        Some(Case { name: stem(&path), path, value })
    }).collect()
}

pub fn ulp_delta(a: f32, b: f32) -> i64 {
    let ordered = |v: f32| {
        let bits = v.to_bits();
        if bits & 0x8000_0000 != 0 { i64::from(!bits) } else { i64::from(bits | 0x8000_0000) }
    };
    ordered(a) - ordered(b)
}
