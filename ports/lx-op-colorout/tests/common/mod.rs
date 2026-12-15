//! Shared fixture plumbing for the `lx-op-colorout` oracle tests.

#![allow(dead_code)]

use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/colorout")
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
    if let Some(s) = v.as_str() {
        return match s {
            "NaN" => f32::NAN,
            "+Inf" => f32::INFINITY,
            "-Inf" => f32::NEG_INFINITY,
            "-0" => -0.0,
            other => other.parse().unwrap(),
        };
    }
    v.as_f64().unwrap() as f32
}

pub fn bits_of(v: &Value) -> u32 {
    if let Some(bits) = v.get("bits").and_then(|b| b.as_str()) {
        return u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap();
    }
    if let Some(s) = v.as_str() {
        return match s {
            "NaN" => 0x7fc0_0000,
            "+Inf" => 0x7f80_0000,
            "-Inf" => 0xff80_0000,
            "-0" => 0x8000_0000,
            other => (other.parse::<f64>().unwrap() as f32).to_bits(),
        };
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

/// The `cmatrix` the bridge replica reports, re-aligned to the real struct.
///
/// `p434_colorout_piece_t` in `tools/module_oracle/c/dtbridge.c` declares `float cmatrix[4][4]`
/// without the `alignas(64)` that `dt_colormatrix_t` carries (`DT:63`), so its `cmatrix`,
/// `xform` and `unbounded_coeffs` all land 56 bytes (14 floats) short of the real ones. What that
/// does to the capture is measurable and reproduced here:
///
/// * the recorded `cmatrix` is zero except `[3][2]` and `[3][3]`, which are the **first two**
///   entries of the real inverse (`cmatrix[0]`, `cmatrix[1]`);
/// * the recorded `unbounded_coeffs` are the real inverse's flat entries **4..=12**, not the fit
///   triples at all.
///
/// So the fit cannot be read from the fixture; it is verified through the pixels instead, where a
/// channel value at or above 1 takes `dt_iop_eval_exp` with those coefficients.
pub fn recorded_inverse_head(v: &Value) -> (u32, u32) {
    (bits_of(&v["piece"]["cmatrix"][3][2]), bits_of(&v["piece"]["cmatrix"][3][3]))
}

/// The nine recorded entries that are really the inverse's flat 4..=12.
pub fn recorded_inverse_mid(v: &Value) -> Vec<u32> {
    let mut out = Vec::new();
    for k in 0..3 {
        for j in 0..3 {
            out.push(bits_of(&v["piece"]["unbounded_coeffs"][k][j]));
        }
    }
    out
}
