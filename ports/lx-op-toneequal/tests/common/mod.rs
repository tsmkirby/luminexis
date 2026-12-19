//! Shared fixture plumbing for `lx-op-toneequal`.
//!
//! The captures store, per case:
//!
//! - `commit_data_hex`: two runs of little-endian words separated by `|`. The first is the eight
//!   radial-basis `factors` (32 bytes at offset 0); the second is the eleven committed slots (44
//!   bytes at `0x4e244`). Each JSON states that layout in its `commit_data.layout`.
//! - `<case>.lut.f32`: the 80,001-entry correction LUT.
//! - `<case>.in.f32` / `<case>.out.f32`: the RGBA input and output.
//! - `roi_scale`, `full_buffer_wh`, and for the seam case `tile` and `seam_runs`.
//!
//! `Params::from_bytes` is deliberately not used for the fixture's parameters: the JSON's
//! `params` block holds the *requested* values, and gate 1 exists to rebuild `commit_params` from
//! them.

#![allow(dead_code)]

use lx_op_toneequal::{Params, Roi};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const FIXTURES: &str = "C:/Dev/LUMINEXIS/ports/fixtures/toneequal";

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

pub fn load(path: &Path) -> Value {
    let s = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The stored `f32` buffer, little-endian.
pub fn f32s(p: &Path) -> Vec<f32> {
    let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    assert_eq!(bytes.len() % 4, 0, "{} is not whole floats", p.display());
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

pub fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
        .collect()
}

pub fn f32at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

pub fn i32at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// The committed `factors` from `commit_data_hex`'s first run.
pub fn captured_factors(v: &Value) -> [f32; 8] {
    let (head, _) = v["commit_data_hex"]
        .as_str()
        .expect("commit_data_hex")
        .split_once('|')
        .unwrap();
    let b = hex(head);
    assert_eq!(b.len(), 32, "the factors run is 32 bytes");
    core::array::from_fn(|i| f32at(&b, i * 4))
}

/// The eleven committed slots from `commit_data_hex`'s second run:
/// `(blending, feathering, contrast_boost, exposure_boost, quantization, smoothing, scale,
/// radius, iterations, method, details)`.
pub fn captured_slots(v: &Value) -> [u32; 11] {
    let (_, tail) = v["commit_data_hex"]
        .as_str()
        .expect("commit_data_hex")
        .split_once('|')
        .unwrap();
    let b = hex(tail);
    assert_eq!(b.len(), 44, "the slots run is 44 bytes");
    core::array::from_fn(|i| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
}

/// The requested parameters, with the introspection default for anything the case omits.
pub fn params_of(v: &Value) -> Params {
    let p = &v["params"];
    let f = |name: &str, default: f32| -> f32 {
        p.get(name)
            .and_then(Value::as_f64)
            .map(|x| x as f32)
            .unwrap_or(default)
    };
    let i = |name: &str, default: i32| -> i32 {
        p.get(name)
            .and_then(Value::as_i64)
            .map(|x| x as i32)
            .unwrap_or(default)
    };
    let d = Params::default();
    Params {
        noise: f("noise", d.noise),
        ultra_deep_blacks: f("ultra_deep_blacks", d.ultra_deep_blacks),
        deep_blacks: f("deep_blacks", d.deep_blacks),
        blacks: f("blacks", d.blacks),
        shadows: f("shadows", d.shadows),
        midtones: f("midtones", d.midtones),
        highlights: f("highlights", d.highlights),
        whites: f("whites", d.whites),
        speculars: f("speculars", d.speculars),
        blending: f("blending", d.blending),
        // The JSON spells `smoothing` as a decimal (`1.4142135`) that rounds to the DLL's
        // `0x3fb504f3`; where a case does not override it, use the default's exact bits so the
        // comparison is against the same value the module had.
        smoothing: match p.get("smoothing").and_then(Value::as_f64) {
            Some(x) => x as f32,
            None => d.smoothing,
        },
        feathering: f("feathering", d.feathering),
        quantization: f("quantization", d.quantization),
        contrast_boost: f("contrast_boost", d.contrast_boost),
        exposure_boost: f("exposure_boost", d.exposure_boost),
        details: i("details", d.details),
        method: i("method", d.method),
        iterations: i("iterations", d.iterations),
    }
}

pub fn width(v: &Value) -> usize {
    v["input_desc"]["width"].as_u64().unwrap() as usize
}

pub fn height(v: &Value) -> usize {
    v["input_desc"]["height"].as_u64().unwrap() as usize
}

pub fn roi_scale(v: &Value) -> f32 {
    v["roi_scale"].as_f64().map(|x| x as f32).unwrap_or(1.0)
}

pub fn roi(v: &Value) -> Roi {
    Roi::new(0, 0, width(v) as i64, height(v) as i64, roi_scale(v))
}

/// The ordered-integer distance between two `f32` values, so an ULP count is meaningful across a
/// sign change and across zero.
pub fn ulp_delta(a: f32, b: f32) -> i64 {
    fn key(x: f32) -> i64 {
        let i = x.to_bits() as i32 as i64;
        if i < 0 { i64::MIN / 2 - i } else { i }
    }
    key(b) - key(a)
}

/// Bit equality under the sign of a NaN too, for a message that can be pasted into a report.
pub fn bits(x: f32) -> String {
    format!("0x{:08x}", x.to_bits())
}
