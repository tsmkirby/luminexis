//! Shared fixture plumbing for the `lx-op-demosaic-rcd` oracle tests.
//!
//! The captures store bare `0x…` tokens in JSON, which serde will not read as numbers, so
//! [`load`] quotes them before parsing. Nothing here reaches past the fixtures.

#![allow(dead_code)]

use lx_op_demosaic_rcd::{Data, Params};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const FIXTURES: &str = "C:/Dev/LUMINEXIS/ports/fixtures/demosaic";

/// Quote bare `0x…` tokens that follow `:` `[` `,` outside strings, leaving string contents
/// alone.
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

/// The stored `f32` buffer, little-endian. A trailing partial word is ignored so a truncated
/// capture fails in the test that compares lengths, not in the loader.
pub fn f32s(p: &Path) -> Vec<f32> {
    let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    bytes.chunks(4).filter(|c| c.len() == 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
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

pub fn f64at(b: &[u8], o: usize) -> f64 {
    f64::from_le_bytes(b[o..o + 8].try_into().unwrap())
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
    pub fn open(path: &Path, hexs: &str, v: Value) -> Self {
        Self { name: stem(path), path: path.to_path_buf(), v, bytes: hex(hexs) }
    }

    /// The captures store a centre window plus a skirt for real images and the whole frame
    /// for synthetic ones; only the synthetic path has no `window` key.
    pub fn synthetic(&self) -> bool {
        self.v.get("window").is_none()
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

    /// The buffer's top-left corner in *frame* coordinates.
    ///
    /// The capture stores the output window plus `in_margin` pixels of real neighbourhood on
    /// every side, so the buffer starts that many pixels outside the window. A synthetic
    /// whole-frame capture has no window and starts at the frame origin.
    pub fn buffer_origin(&self) -> (i64, i64) {
        match self.window() {
            Some((wx, wy, _, _)) => (wx - self.margin(), wy - self.margin()),
            None => (0, 0),
        }
    }

    /// The params the history carried, from the capture's own `params` block. A capture that
    /// lists only `demosaicing_method` relies on the introspection defaults for the rest.
    pub fn params(&self) -> Params {
        let mut p = Params::default();
        let pr = &self.v["params"];
        if let Some(x) = pr["green_eq"].as_f64() {
            p.green_eq = x as i32;
        }
        if let Some(x) = pr["median_thrs"].as_f64() {
            p.median_thrs = x as f32;
        }
        if let Some(x) = pr["color_smoothing"].as_f64() {
            p.color_smoothing = x as i32;
        }
        if let Some(x) = pr["demosaicing_method"].as_f64() {
            p.demosaicing_method = x as i32;
        }
        if let Some(x) = pr["lmmse_refine"].as_f64() {
            p.lmmse_refine = x as i32;
        }
        if let Some(x) = pr["dual_thrs"].as_f64() {
            p.dual_thrs = x as f32;
        }
        if let Some(x) = pr["cs_radius"].as_f64() {
            p.cs_radius = x as f32;
        }
        if let Some(x) = pr["cs_thrs"].as_f64() {
            p.cs_thrs = x as f32;
        }
        if let Some(x) = pr["cs_boost"].as_f64() {
            p.cs_boost = x as f32;
        }
        if let Some(x) = pr["cs_iter"].as_f64() {
            p.cs_iter = x as i32;
        }
        if let Some(x) = pr["cs_center"].as_f64() {
            p.cs_center = x as f32;
        }
        if let Some(x) = pr["cs_enabled"].as_f64() {
            p.cs_enabled = x != 0.0;
        }
        p
    }

    pub fn data(&self) -> Data {
        Data::from_bytes(&self.bytes).expect("152-byte committed data")
    }

    /// The descriptor's processed maximum, which is RCD's scaler.
    pub fn processed_maximum(&self) -> [f32; 4] {
        lane4(&self.v["input"]["processed_maximum"])
    }
}

pub fn cases() -> Vec<Case> {
    fixture_files()
        .into_iter()
        .filter_map(|p| {
            let v = load(&p);
            let hexs = v["commit_data_hex"].as_str()?.to_string();
            Some(Case::open(&p, &hexs, v))
        })
        .collect()
}

/// The ordered-integer distance between two `f32` values, so the ULP count stays meaningful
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
