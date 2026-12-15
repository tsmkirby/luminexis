//! Shared fixture plumbing for the `lx-op-finalscale` and `lx-op-colorout` oracle tests.

#![allow(dead_code)]

use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn dir(module: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures").join(module)
}

/// Quote bare `0x…` tokens that sit in value position, leaving string contents alone.
fn quote_hex(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 64);
    let mut i = 0usize;
    let mut in_str = false;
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
            i += 1;
            continue;
        }
        if s[i..].starts_with("0x") {
            let start = i;
            i += 2;
            while i < b.len() && (b[i] as char).is_ascii_hexdigit() {
                i += 1;
            }
            out.push('"');
            out.push_str(&s[start..i]);
            out.push('"');
            continue;
        }
        out.push(c as char);
        i += 1;
    }
    out
}

pub fn load(path: &Path) -> Value {
    let s = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&quote_hex(&s)).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn f32_of(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(|b| b.as_str()) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

pub fn bits_of(v: &Value) -> u32 {
    if let Some(bits) = v.get("bits").and_then(|b| b.as_str()) {
        return u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap();
    }
    (v.as_f64().unwrap() as f32).to_bits()
}

pub fn f32s(path: &Path) -> Vec<f32> {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(b.len() % 4, 0, "{}: not a float buffer", path.display());
    // Four bytes per f32, which is the file's own layout.
    #[allow(clippy::chunks_exact_to_as_chunks)]
    b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()
}

pub fn bit_eq(a: &[f32], b: &[f32]) -> Option<usize> {
    if a.len() != b.len() {
        return Some(0);
    }
    a.iter().zip(b.iter()).position(|(x, y)| x.to_bits() != y.to_bits())
}

/// The interpolator a fixture ran with: `resolved` when the case recorded it, else the
/// `interpolator` field (which is what the OpenCL halves carry).
pub fn interp_name(v: &Value) -> Option<String> {
    v["resolved"]["name"]
        .as_str()
        .or_else(|| v["interpolator"].as_str())
        .map(|s| s.to_string())
}
