//! Fixture oracle for `lx-op-temperature`.
//!
//! Gate 1 drives `commit_params` from the fixture's own parameters and compares the four
//! committed coefficients and the preset against the captured `commit_data_hex`, bit for
//! bit. (The port's `commit_params` only copies already-solved coefficients, so this gate
//! pins the copy and the preset round trip; the WB *solve* lives in `reload_defaults`,
//! whose 15 `reload_*` probes no capture exercises — see the crate docs.)
//!
//! Gate 2 runs the captured committed coefficients over the captured input and compares
//! every output lane at tolerance 0.
//!
//! Geometry. `process` is pointwise with `width = roi_out->width` and `roi_in->width ==
//! roi_out->width`, so a `window` capture must have been produced by running the module
//! over the whole margin-padded buffer and then cropping the window out. The replay does
//! the same: run over the full padded plane, then read back the `in_margin`-offset window.

use lx_op_temperature::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

const FIXTURES: &str = "C:/Dev/LUMINEXIS/ports/fixtures/temperature";

/// Fixture JSON carries bare `0x…` tokens outside strings. Quote them, leaving string
/// contents (and already-quoted `"0x…"` fields) alone.
fn load(path: &Path) -> Value {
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

fn fixtures() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(FIXTURES)
        .unwrap_or_else(|e| panic!("{FIXTURES}: {e}"))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    v.sort();
    v
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().to_string()
}

fn sibling(p: &Path, ext: &str) -> PathBuf {
    p.with_file_name(format!("{}{}", stem(p), ext))
}

fn f32s(p: &Path) -> Vec<f32> {
    std::fs::read(p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
        .collect()
}

fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn f32at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn filters(v: &Value) -> u32 {
    match &v["filters"] {
        Value::String(s) => u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or(0),
        Value::Number(n) => n.as_u64().unwrap_or(0) as u32,
        _ => 0,
    }
}

/// Captured committed data, as `process` input.
fn captured(b: &[u8]) -> Data {
    Data {
        coeffs: [0, 1, 2, 3].map(|i| f32at(b, i * 4)),
        preset: u32at(b, 16) as i32,
    }
}

#[test]
fn gate1_committed_data_matches_every_fixture() {
    let mut compared = 0usize;
    let mut probes = 0usize;
    let mut no_params = 0usize;
    for p in fixtures() {
        let v = load(&p);
        if v.get("probe").is_some() {
            probes += 1;
            continue;
        }
        let Some(pr) = v.get("params") else {
            no_params += 1;
            continue;
        };
        if pr.get("red").is_none() {
            no_params += 1;
            continue;
        }
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let b = hex(hexs);
        assert!(b.len() >= 20, "{}: short commit_data", stem(&p));
        compared += 1;

        let params = Params {
            red: pr["red"].as_f64().unwrap_or(1.0) as f32,
            green: pr["green"].as_f64().unwrap_or(1.0) as f32,
            blue: pr["blue"].as_f64().unwrap_or(1.0) as f32,
            various: pr["various"].as_f64().unwrap_or(1.0) as f32,
            preset: pr["preset"].as_f64().unwrap_or(0.0) as i32,
        };
        let d = commit_params(&params, true, false);
        let name = stem(&p);
        for i in 0..4 {
            assert_eq!(
                d.coeffs[i].to_bits(),
                f32at(&b, i * 4).to_bits(),
                "{name}: coeffs[{i}] expected {} got {}",
                f32at(&b, i * 4),
                d.coeffs[i]
            );
        }
        assert_eq!(d.preset, u32at(&b, 16) as i32, "{name}: preset");
    }
    // 46 fixtures = 16 reload_* probes + 9 image captures whose `params` are empty on the
    // reload path + 21 synthetic captures that record red/green/blue/various/preset.
    assert_eq!(compared, 21, "gate 1 fixture set changed");
    assert_eq!(probes, 16, "reload probe count changed");
    assert_eq!(no_params, 9, "image captures without stated params changed");
    println!("gate 1: exact {compared}/{compared} (16 reload probes and 9 image captures excluded)");
}

#[test]
fn gate2_pixels_match_every_captured_window() {
    let mut cases = 0usize;
    let mut whole = 0usize;
    let mut report = String::new();
    // Which `process` branches the captures actually reach. Recorded because the fixture
    // set pins the Bayer branch only: no capture carries `filters == 9`, so the X-Trans
    // kernel is exercised solely by its own unit and thread-invariance tests, and no
    // capture is filterless, so the interleaved four-lane kernel is likewise
    // unit-tested only. `rgb-four-channel` looks like a four-lane case but its
    // `filters` is `0x000000b4`, so darktable ran the mosaic branch — and the oracle
    // confirms the port matches that, byte for byte.
    let mut bayer = 0usize;
    for p in fixtures() {
        let v = load(&p);
        if v.get("probe").is_some() {
            continue;
        }
        let name = stem(&p);
        let inp = sibling(&p, ".in.f32");
        let outp = sibling(&p, ".out.f32");
        if !inp.exists() || !outp.exists() {
            continue;
        }
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let d = captured(&hex(hexs));
        let want = f32s(&outp);
        let src = f32s(&inp);
        let filters = filters(&v["input"]);
        match branch(filters) {
            Branch::Bayer => bayer += 1,
            other => report.push_str(&format!("  {name}: {other:?} branch\n")),
        }
        let m = v["in_margin"].as_f64().unwrap_or(0.0) as usize;

        // The module ran over the whole padded plane; the capture cropped the window.
        let (out_w, out_h, run_w, run_h, ox, oy) =
            match v.get("window").filter(|w| w["w"].as_i64().is_some()) {
                Some(w) => {
                    let ww = w["w"].as_u64().unwrap() as usize;
                    let wh = w["h"].as_u64().unwrap() as usize;
                    let rw = ww + 2 * m;
                    let rh = wh + 2 * m;
                    (ww, wh, rw, rh, m, m)
                }
                None => {
                    let ow = v["output"]["width"].as_u64().unwrap() as usize;
                    let oh = v["output"]["height"].as_u64().unwrap() as usize;
                    if ow == 0 || oh == 0 {
                        continue;
                    }
                    // No padding: the module ran on the plane itself. The captured input
                    // may be wider than the window (an interleaved buffer read as one
                    // mosaic plane), so state the run width as the capture's own.
                    (ow, oh, ow, oh, 0, 0)
                }
            };
        if run_w == 0 || run_h == 0 {
            continue;
        }
        let per_px = match branch(filters) {
            Branch::FourChannel => 4,
            _ => 1,
        };

        let mut got = vec![0.0f32; run_w * run_h * per_px];
        let site_map = [0u8; 36];
        process(&d, filters, &site_map, run_w, &src, &mut got);

        let mut compared = 0usize;
        let mut bad = Vec::new();
        for j in 0..out_h {
            for i in 0..out_w {
                for c in 0..per_px {
                    let k = ((j + oy) * run_w + (i + ox)) * per_px + c;
                    let w = (j * out_w + i) * per_px + c;
                    if k >= got.len() || w >= want.len() {
                        continue;
                    }
                    compared += 1;
                    if got[k].to_bits() != want[w].to_bits() && bad.len() < 8 {
                        bad.push(format!(
                            "(row {j}, col {i}, lane {c}) expected {:?} got {:?}",
                            want[w], got[k]
                        ));
                    }
                }
            }
        }
        assert!(compared > 0, "{name}: nothing compared");
        assert!(bad.is_empty(), "{name}: mismatches {:#?}", bad);
        let full = out_w * out_h * per_px;
        let verdict = if compared == full { "whole" } else { "partial" };
        report.push_str(&format!(
            "  {name}: {verdict} {compared}/{full} lanes, {out_w}x{out_h} px, filters {filters:#010x}\n"
        ));
        if want.len() > full {
            // `rgb-four-channel` declares four channels but carries `filters 0x000000b4`,
            // so darktable took the mosaic branch and wrote only `out_w * out_h` lanes;
            // the rest of the output file is unwritten zeroes and is not comparable. The
            // replay matches the lanes the module actually wrote.
            report.push_str(&format!(
                "    (output file holds {} floats; {} trailing are unwritten capture padding)\n",
                want.len(),
                want.len() - full
            ));
        }
        if compared == full {
            whole += 1;
        }
        cases += 1;
    }
    // 46 fixtures = 16 reload_* probes (no pixel buffer) + 30 captures with an input and
    // an output plane: 21 synthetic and 9 real-image windows. All 30 carry a nonzero
    // `filters` word, so every one exercises the Bayer branch.
    assert_eq!(cases, 30, "gate 2 fixture set changed");
    assert_eq!(bayer, 30, "captures no longer all reach the Bayer branch");
    println!("gate 2: {cases}/{cases} exact at tolerance 0; {whole} over the whole window");
    println!("  branch coverage: Bayer {bayer}, X-Trans 0, four-lane 0 (unit-tested only)");
    print!("{report}");
}
