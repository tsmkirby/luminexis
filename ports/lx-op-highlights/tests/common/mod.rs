//! Shared fixture plumbing for the `lx-op-highlights` oracle tests.
//!
//! One loader for the captures (their JSON carries bare `0x…` tokens), one `Case` that
//! answers the geometry questions, and one `Ctx` builder. Both gate files use it; neither
//! reaches past it into the fixtures.

#![allow(dead_code)]

use lx_op_highlights::{Ctx, Params};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const FIXTURES: &str = "C:/Dev/LUMINEXIS/ports/fixtures/highlights";
pub const TEMPERATURE: &str = "C:/Dev/LUMINEXIS/ports/fixtures/temperature";

/// Quote bare `0x…` tokens outside strings, leaving string contents alone.
pub fn load(path: &Path) -> Value {
    let s = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 64);
    let mut i = 0usize;
    let mut in_str = false;
    let mut last_sig: Option<u8> = None;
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
            last_sig = Some(b'"');
            i += 1;
            continue;
        }
        if s[i..].starts_with("0x") && matches!(last_sig, Some(b':') | Some(b'[') | Some(b',')) {
            let start = i;
            i += 2;
            while i < b.len() && (b[i] as char).is_ascii_hexdigit() {
                i += 1;
            }
            out.push('"');
            out.push_str(&s[start..i]);
            out.push('"');
            last_sig = Some(b'"');
            continue;
        }
        out.push(c as char);
        if !matches!(c, b' ' | b'\n' | b'\r' | b'\t') {
            last_sig = Some(c);
        }
        i += 1;
    }
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn fixture_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(FIXTURES)
        .unwrap_or_else(|e| panic!("{FIXTURES}: {e}"))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    v.sort();
    v
}

pub fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().to_string()
}

/// The stored `f32` buffer, little-endian. A trailing partial word is ignored rather than
/// panicking, so a truncated capture fails in the test that compares lengths, not in the loader.
pub fn f32s(p: &Path) -> Vec<f32> {
    let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    bytes
        .chunks(4)
        .filter(|c| c.len() == 4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}
pub fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

pub fn f32at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

pub fn i32at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

pub fn filters(v: &Value) -> u32 {
    match &v["filters"] {
        Value::String(s) => u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or(0),
        Value::Number(n) => n.as_u64().unwrap_or(0) as u32,
        _ => 0,
    }
}

pub fn lane4(v: &Value) -> [f32; 4] {
    let a = v.as_array().cloned().unwrap_or_default();
    core::array::from_fn(|i| a.get(i).map(|x| x["v"].as_f64().unwrap_or(0.0) as f32).unwrap_or(0.0))
}

/// One captured fixture.
pub struct Case {
    pub name: String,
    pub path: PathBuf,
    pub v: Value,
    pub bytes: Vec<u8>,
}

impl Case {
    pub fn image(&self) -> &str {
        self.v["image"].as_str().unwrap_or("")
    }
    pub fn synthetic(&self) -> bool {
        self.window().is_none()
    }
    pub fn width(&self) -> i64 {
        self.v["input"]["width"].as_f64().unwrap_or(0.0) as i64
    }
    pub fn height(&self) -> i64 {
        self.v["input"]["height"].as_f64().unwrap_or(0.0) as i64
    }
    pub fn margin(&self) -> i64 {
        self.v["in_margin"].as_f64().unwrap_or(0.0) as i64
    }
    pub fn window(&self) -> Option<(i64, i64, i64, i64)> {
        let w = &self.v["window"];
        w["w"].as_i64()?;
        Some((w["x"].as_i64()?, w["y"].as_i64()?, w["w"].as_i64()?, w["h"].as_i64()?))
    }
    pub fn xtrans(&self) -> [[u8; 6]; 6] {
        let flat: Vec<u8> = self.v["input"]["xtrans"]
            .as_array()
            .map(|a| a.iter().map(|x| x.as_u64().unwrap_or(0) as u8).collect())
            .unwrap_or_default();
        core::array::from_fn(|r| core::array::from_fn(|c| *flat.get(r * 6 + c).unwrap_or(&0)))
    }
    pub fn params(&self) -> Params {
        Params::from_bytes(&self.bytes).expect("48-byte params")
    }
    pub fn ctx(&self) -> Ctx {
        let inp = &self.v["input"];
        let mut c = Ctx::mosaic(filters(inp));
        c.xtrans = self.xtrans();
        c.temperature_enabled = inp["temperature_enabled"].as_f64().unwrap_or(0.0) != 0.0;
        c.temperature_coeffs = lane4(&inp["temperature_coeffs"]);
        c.processed_maximum = lane4(&inp["processed_maximum"]);
        c.piece_hash = 0;
        if let Some((d65, as_shot, late)) = chroma_for(self.image()) {
            c.d65 = d65;
            c.as_shot = as_shot;
            c.late_correction = late;
        } else {
            // Absent from the fixture set: the pipeline state is recorded as a gap, and the
            // test that needs it says so rather than assuming a value.
            c.late_correction = false;
            c.d65 = [1.0; 4];
            c.as_shot = [1.0; 4];
        }
        c
    }
}

/// The `dev->chroma` block the matching temperature probe recorded, when there is one.
///
/// `highlights` captures do not store `dev->chroma`, and opposed's reference needs its
/// D65/as-shot ratio whenever late correction is on. The temperature module probes the
/// same images and records that state, so it is read from there - not synthesised.
pub fn chroma_for(image: &str) -> Option<([f64; 4], [f64; 4], bool)> {
    if image.is_empty() {
        return None;
    }
    let mut names: Vec<String> = std::fs::read_dir(TEMPERATURE)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with(image) && n.contains("__reload_") && n.ends_with(".json"))
        .collect();
    names.sort();
    for n in names {
        let v = load(&Path::new(TEMPERATURE).join(&n));
        let ch = &v["chroma"];
        let Some(late) = ch["late_correction"].as_f64() else { continue };
        let arr = |k: &str| -> [f64; 4] {
            let a = ch[k].as_array().cloned().unwrap_or_default();
            core::array::from_fn(|i| a.get(i).map(|x| x["v"].as_f64().unwrap_or(1.0)).unwrap_or(1.0))
        };
        return Some((arr("D65coeffs"), arr("as_shot"), late != 0.0));
    }
    None
}

pub fn cases() -> Vec<Case> {
    fixture_files()
        .into_iter()
        .filter_map(|p| {
            let v = load(&p);
            if v.get("probe").is_some() {
                return None;
            }
            let bytes = hex(v["commit_data_hex"].as_str()?);
            Some(Case { name: stem(&p), path: p, v, bytes })
        })
        .collect()
}

/// The ordered-integer distance between two `f32` values, so the ULP count is meaningful
/// across a sign change.
pub fn ulp_delta(a: f32, b: f32) -> i64 {
    let key = |x: f32| -> i64 {
        let i = x.to_bits() as i32 as i64;
        if i < 0 {
            i64::MIN / 2 - i
        } else {
            i
        }
    };
    key(b) - key(a)
}
