//! Shared fixture plumbing for the `lx-op-flip` oracle tests.
//!
//! The captures are JSON with bare `0x…` tokens in some string fields and `{"v": …, "bits": "0x…"}`
//! pairs elsewhere; the loader quotes the bare tokens so the file parses, and the helpers below read
//! either shape. No test reaches past this module into the fixtures.

#![allow(dead_code)]

use serde_json::Value;
use std::path::{Path, PathBuf};

/// `ports/fixtures/flip`, resolved from the crate directory so a test run from anywhere works.
pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/flip")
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

pub fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

/// The `f32` a capture's `{"v": …, "bits": "0x…"}` pair names, taken from the bits so a negative zero
/// and a NaN payload survive.
pub fn as_f32(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(|b| b.as_str()) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

/// A `dt_iop_roi_t` as the captures record it (`x`, `y`, `w`, `h`, `scale`).
pub fn roi(v: &Value) -> lx_op_flip::Roi {
    lx_op_flip::Roi::with_scale(
        v["x"].as_i64().unwrap() as i32,
        v["y"].as_i64().unwrap() as i32,
        v["w"].as_i64().unwrap() as i32,
        v["h"].as_i64().unwrap() as i32,
        as_f32(&v["scale"]),
    )
}

/// A `[[x, y], …]` point array as f32 pairs, stopping at the capture's `"... N more pairs"` sentinel.
pub fn bit_pairs(v: &Value) -> Vec<f32> {
    let mut out = Vec::new();
    for pair in v.as_array().cloned().unwrap_or_default() {
        let Some(pair) = pair.as_array() else { break };
        if pair.len() < 2 {
            break;
        }
        out.push(as_f32(&pair[0]));
        out.push(as_f32(&pair[1]));
    }
    out
}

pub fn f32s(p: &Path) -> Vec<f32> {
    let b = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    b.chunks(4)
        .filter(|c| c.len() == 4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub fn bytes(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Every `.json` in the fixture directory, sorted, so a test can sweep the corpus.
pub fn json_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(fixtures())
        .unwrap_or_else(|e| panic!("{:?}: {e}", fixtures()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    v.sort();
    v
}

pub fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().to_string()
}

/// The orientation a `flip` case name encodes: `…-o<N>y_…`, which is how the tile captures record
/// the `requested_orientation` the piece was committed with (their JSON does not re-emit it).
pub fn orientation_from_case(case: &str) -> i32 {
    for part in case.split(['-', '_']) {
        if let Some(rest) = part.strip_prefix('o') {
            if let Some(num) = rest.strip_suffix('y') {
                if let Ok(v) = num.parse::<i32>() {
                    return v;
                }
            }
        }
    }
    panic!("no orientation in case name {case:?}");
}

/// Every fixture whose JSON carries a `process` block, i.e. a captured pixel case.
pub fn cases() -> Vec<(String, Value)> {
    json_files()
        .into_iter()
        .filter_map(|p| {
            let v = load(&p);
            v.get("process")?;
            Some((stem(&p), v))
        })
        .collect()
}
