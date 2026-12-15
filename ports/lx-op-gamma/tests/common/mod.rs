//! Shared fixture plumbing for the `lx-op-gamma` oracle tests.

#![allow(dead_code)]

use lx_op_gamma::{ChannelDisplay, Ctx};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/gamma")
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
    match v {
        Value::Number(n) => n.as_f64().unwrap() as f32,
        Value::String(s) => match s.as_str() {
            "NaN" => f32::NAN,
            "+Inf" => f32::INFINITY,
            "-Inf" => f32::NEG_INFINITY,
            "-0" => -0.0,
            other => other.parse().unwrap_or(0.0),
        },
        _ => 0.0,
    }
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

/// The `darkroom/ui/develop_mask_mix` a row states, clipped the way `dt_conf_get_float` does and with
/// the config's own default substituted for a NaN, which is what `_conf_get_float_fast` does before the
/// clamp (`control/conf.c:235-270`).
pub fn mask_mix(text: &str) -> f32 {
    let v = match text {
        "nan" | "NaN" => 0.3,
        other => other.parse::<f32>().unwrap_or(0.3),
    };
    lx_op_gamma::clip(v)
}

pub fn ctx(flags: i32, pref: &str, mix: f32) -> Ctx {
    Ctx {
        mask_display: flags,
        channel_display: if pref == "false color" {
            ChannelDisplay::FalseColor
        } else {
            // "monochrome" and every unknown value take the monochrome arm.
            ChannelDisplay::Monochrome
        },
        mask_mix: mix,
    }
}
