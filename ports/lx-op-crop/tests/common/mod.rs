//! Shared fixture plumbing for the `lx-op-crop` oracle tests.

#![allow(dead_code)]

use lx_op_crop::{Data, Pipe, Roi};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/crop")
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

pub fn as_f32(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(|b| b.as_str()) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

pub fn bits_of(x: f32) -> u32 {
    x.to_bits()
}

/// A `{"v": …, "bits": "0x…"}` pair's bit pattern, so a signed zero and a NaN payload survive.
pub fn bits_of_json(v: &Value) -> u32 {
    if let Some(bits) = v.get("bits").and_then(|b| b.as_str()) {
        return u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap();
    }
    (v.as_f64().unwrap() as f32).to_bits()
}

pub fn roi(v: &Value) -> Roi {
    Roi {
        x: v["x"].as_i64().unwrap() as i32,
        y: v["y"].as_i64().unwrap() as i32,
        width: v["w"].as_i64().unwrap() as i32,
        height: v["h"].as_i64().unwrap() as i32,
        scale: as_f32(&v["scale"]),
    }
}

/// The committed piece a capture records (`{"aspect": …, "cx": …, …}`).
pub fn piece(v: &Value) -> Data {
    Data {
        aspect: as_f32(&v["aspect"]),
        cx: as_f32(&v["cx"]),
        cy: as_f32(&v["cy"]),
        cw: as_f32(&v["cw"]),
        ch: as_f32(&v["ch"]),
        ratio_n: v["ratio_n"].as_i64().unwrap() as i32,
        ratio_d: v["ratio_d"].as_i64().unwrap() as i32,
    }
}

pub fn pipe(bits: i32) -> Pipe {
    Pipe::from_bits(bits)
}

pub fn f32s(p: &Path) -> Vec<f32> {
    let b = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    b.chunks(4)
        .filter(|c| c.len() == 4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub fn bit_vec(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// A `[[x, y], …]` point array as f32 pairs, stopping at the capture's `"... N more pairs"` sentinel.
pub fn bit_pairs(v: &Value) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for pair in v.as_array().cloned().unwrap_or_default() {
        let Some(pair) = pair.as_array() else { break };
        if pair.len() < 2 {
            break;
        }
        out.push((as_f32(&pair[0]), as_f32(&pair[1])));
    }
    out
}

/// A v1/v2 params blob for the box a capture names, as `[cx, cy, cw, ch]` f32 followed by the ratio.
///
/// The v2 shape appends the 32-bit `aligned` flag (`CROP:196-198`); the v3 shape does not.
pub fn params_bytes(box_text: &str, ratio_n: i32, ratio_d: i32, version: i32) -> Vec<u8> {
    let body = box_text.trim_start_matches('[').trim_end_matches(']');
    let v: Vec<f32> = body.split(',').map(|s| s.trim().parse().unwrap()).collect();
    let p = lx_op_crop::Params {
        cx: v[0],
        cy: v[1],
        cw: v[2],
        ch: v[3],
        ratio_n,
        ratio_d,
    };
    let mut b = p.to_bytes().to_vec();
    if version == 2 {
        b.extend_from_slice(&0i32.to_le_bytes());
    }
    b
}

/// The five image geometries the capture states by name (`p_wh` plus the stored orientation), which
/// are the only ones a row's migration can be scored against.
pub fn stated_geometry(context: &str) -> Option<(i32, i32, i32)> {
    match context {
        "landscape no swap" => Some((6016, 4016, 0)),
        "portrait with swap" => Some((6016, 4016, 6)),
        "stored -1" => Some((6016, 4016, -1)),
        "square" => Some((4000, 4000, 0)),
        "width or height <=4" => Some((4, 3, 0)),
        _ => None,
    }
}
