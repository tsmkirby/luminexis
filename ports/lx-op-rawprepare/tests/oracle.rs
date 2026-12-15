//! Fixture oracle for `lx-op-rawprepare`.
//!
//! Gate 1 drives `commit_params` from the fixture's own inputs and compares every
//! committed field against the captured `commit_data_hex`, bit for bit.
//!
//! Gate 2 takes the *captured* committed data as `process` input (gate 1 already proves
//! the port reproduces it) and compares every output pixel the stored input supports, at
//! tolerance 0.
//!
//! Geometry. A capture that records a `window` stores a margin-padded buffer with stride
//! `width + 2 * in_margin`; the output window's first sample sits at `in_margin + csx`,
//! `in_margin + csy`. The harness hands `process` the buffer past that padding and states
//! `csx/csy` as the read origin, which is exactly `pin = roi_in->width * (j + csy) + csx + i`
//! (rawprepare.c:348). Synthetic captures store the module's own input plane with no
//! padding, so the origin starts at the buffer.
//!
//! Coverage. `readable_rows` stops at the last row whose whole width is present, so the
//! comparison covers exactly the rows the port reported. Some image captures store fewer
//! samples than their window needs — `canon_r6` holds 512 padded rows for the 458 + 54 it
//! would have to read — and those trailing rows cannot be recomputed from the capture.
//! The replay reports the count instead of inventing samples. `synthetic__crop-max`
//! commits but has a negative output width, so it has no pixel window at all; its fixture
//! note says to run the pixel stage only when the ROI is valid.

use lx_op_rawprepare::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

const FIXTURES: &str = "C:/Dev/LUMINEXIS/ports/fixtures/rawprepare";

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

fn u16s(p: &Path) -> Vec<u16> {
    std::fs::read(p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
        .collect()
}

fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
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

/// Levels from the case name: `<a>m<b>m<c>m<d>`, optionally followed by `w<n>`. The
/// synthetic captures record no levels in `params`, so the name is the only statement of
/// what was applied.
fn tag_levels(name: &str) -> (Option<[u16; 4]>, Option<u16>) {
    let segs: Vec<&str> = name.split('_').collect();
    let mut black = None;
    let mut white = None;
    for (k, seg) in segs.iter().enumerate() {
        let body = seg.strip_prefix('b').unwrap_or(seg);
        let parts: Vec<&str> = body.split('m').collect();
        if parts.len() == 4
            && parts.iter().all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit()))
        {
            black = Some([
                parts[0].parse().unwrap_or(0),
                parts[1].parse().unwrap_or(0),
                parts[2].parse().unwrap_or(0),
                parts[3].parse().unwrap_or(0),
            ]);
            if let Some(w) = segs.get(k + 1).and_then(|s| s.strip_prefix('w')) {
                white = w.parse().ok();
            }
            break;
        }
    }
    (black, white)
}

/// The positive gain-map set the captures declare: one 2x2-point map per sensor phase,
/// spacing and origin 0.25, spanning the presented buffer
/// (`docs/ports/rawprepare-fixtures.json`, case `gainmap-boundary`).
const MAP_BLOCKS: [[f32; 4]; 4] = [
    [1.0, 2.0, 3.0, 4.0],
    [2.0, 3.0, 4.0, 5.0],
    [3.0, 4.0, 5.0, 6.0],
    [4.0, 5.0, 6.0, 7.0],
];

fn positive_maps(sensor: [u32; 2]) -> GainMaps<'static> {
    let phases = [[0u32, 0u32], [0, 1], [1, 0], [1, 1]];
    core::array::from_fn(|f| GainMap {
        width: 2,
        height: 2,
        values: &MAP_BLOCKS[f],
        meta: GainMapMeta::for_phase(sensor, phases[f], [2, 2], [0.25, 0.25], [0.25, 0.25]),
    })
}

struct Case {
    v: Value,
}

impl Case {
    fn sensor(&self) -> [u32; 2] {
        [
            self.v["input"]["width"].as_f64().unwrap_or(0.0) as u32,
            self.v["input"]["height"].as_f64().unwrap_or(0.0) as u32,
        ]
    }
}

#[test]
fn gate1_committed_data_matches_every_fixture() {
    let mut compared = 0usize;
    let mut probes = 0usize;
    let mut unstated = 0usize;
    for p in fixtures() {
        let v = load(&p);
        if v.get("probe").is_some() {
            probes += 1;
            continue;
        }
        let name = stem(&p);
        let Some(pr) = v.get("params") else {
            unstated += 1;
            continue;
        };
        if pr.get("left").is_none() {
            // Image captures record only `flat_field`; the crop and levels `commit_params`
            // consumes are absent, so its inputs are unknowable from the fixture.
            unstated += 1;
            continue;
        }
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let b = hex(hexs);
        assert!(b.len() >= 56, "{name}: short commit_data");
        compared += 1;

        let (tb, tw) = tag_levels(&name);
        let mut black = tb.unwrap_or([0; 4]);
        if tb.is_none() {
            if let Some(a) = v["raw"]["raw_black_level_separate"].as_array() {
                for i in 0..4 {
                    black[i] = a[i].as_f64().unwrap_or(0.0) as u16;
                }
            }
        }
        let white = tw
            .or_else(|| pr["raw_white_point"].as_f64().map(|x| x as u16))
            .or_else(|| v["raw"]["raw_white_point"].as_f64().map(|x| x as u16))
            .unwrap_or(u16::MAX);
        let params = Params {
            crop: [0usize, 1, 2, 3]
                .map(|i| pr[["left", "top", "right", "bottom"][i]].as_f64().unwrap_or(0.0) as u32),
            black,
            white,
            flat_field: pr["flat_field"].as_f64().unwrap_or(0.0) as i32,
        };
        let sensor = [
            v["input"]["width"].as_f64().unwrap_or(0.0) as u32,
            v["input"]["height"].as_f64().unwrap_or(0.0) as u32,
        ];
        let maps = if params.flat_field == FLAT_FIELD_EMBEDDED {
            Some(positive_maps(sensor))
        } else {
            None
        };
        let map_ref: &[GainMap<'_>] = match &maps {
            Some(m) => m.as_slice(),
            None => &[],
        };
        let d = commit_params(&params, filters(&v["input"]), false, sensor, map_ref);

        for i in 0..4 {
            assert_eq!(d.crop[i], u32at(&b, i * 4), "{name}: crop[{i}]");
        }
        for i in 0..4 {
            assert_eq!(
                d.sub[i].to_bits(),
                f32at(&b, 16 + i * 4).to_bits(),
                "{name}: sub[{i}] expected {} got {}",
                f32at(&b, 16 + i * 4),
                d.sub[i]
            );
        }
        for i in 0..4 {
            assert_eq!(
                d.div[i].to_bits(),
                f32at(&b, 32 + i * 4).to_bits(),
                "{name}: div[{i}] expected {} got {}",
                f32at(&b, 32 + i * 4),
                d.div[i]
            );
        }
        assert_eq!(d.black, u16at(&b, 48), "{name}: raw_black_level");
        assert_eq!(d.white, u16at(&b, 50), "{name}: raw_white_point");
        assert_eq!(d.apply_gainmaps, u32at(&b, 52) != 0, "{name}: apply_gainmaps");

        if name.starts_with("synthetic__gainmap-rejected-metadata") {
            // Proven capture defect, recorded so the gate cannot be misread as evidence
            // that rejection was exercised. `_check_gain_maps` must reject every one of
            // these seven mutations (see the unit test), yet all seven captures store
            // `apply_gainmaps = 1` with the *positive* grid and their pixels equal the
            // positive map result bit for bit. `dtb_set_gainmaps`' variant switches
            // (tools/module_oracle/c/dtbridge.c:1255) therefore never reached the image
            // the module read, and variant 1 has no case at all. Rejection itself is
            // covered by `gain_map_acceptance_matches_check_gain_maps`; here the gate only
            // pins what was captured.
            assert_eq!(
                u32at(&b, 52),
                1,
                "{name}: capture recorded no applied map; the defect note is stale"
            );
        }
    }
    // 31 fixtures = 1 decode-status probe + 7 image captures whose `params` omit the crop
    // and levels + 23 comparable captures.
    assert_eq!(compared, 23, "gate 1 fixture set changed");
    assert_eq!(probes, 1, "decode-status probe count changed");
    assert_eq!(unstated, 7, "image captures without stated inputs changed");
    println!("gate 1: exact {compared}/{compared} (1 probe and 7 unstated image captures excluded)");
}

/// The committed data the capture recorded, as `process` input.
fn captured_data(b: &[u8]) -> Data {
    Data {
        crop: [0, 1, 2, 3].map(|i| u32at(b, i * 4)),
        sub: [0, 1, 2, 3].map(|i| f32at(b, 16 + i * 4)),
        div: [0, 1, 2, 3].map(|i| f32at(b, 32 + i * 4)),
        black: u16at(b, 48),
        white: u16at(b, 50),
        apply_gainmaps: u32at(b, 52) != 0,
    }
}

struct Replay {
    width: usize,
    height: usize,
    in_stride: usize,
    /// `csx/csy` plus the capture's margin: where `pin` starts in the stored buffer.
    read_origin: [usize; 2],
    /// `csx/csy` alone: the rounded crop in the sensor frame, which the gain-map
    /// coordinates are normalized by.
    crop_origin: [usize; 2],
    /// Columns per row the stored buffer can answer for.
    ///
    /// `process` reads `in[in_stride * (j + csy) + csx + i]` at a fixed stride. A window
    /// capture stores only `width + 2 * in_margin` samples per row, so once `csx + i`
    /// reaches `in_stride` the read leaves the stored row and lands in the next row's
    /// padding, while darktable read the true neighbour in the full-width sensor row.
    /// `cols = in_stride - csx` is therefore the widest run of columns the capture can
    /// reconstruct; the rest is a capture bound, not a port difference.
    cols: usize,
}

fn replay_geometry(c: &Case) -> Option<Replay> {
    let v = &c.v;
    let m = v["in_margin"].as_f64().unwrap_or(0.0) as usize;
    let (width, height, stride) = match v.get("window").filter(|w| w["w"].as_i64().is_some()) {
        Some(w) => {
            let width = w["w"].as_u64()? as usize;
            let height = w["h"].as_u64()? as usize;
            (width, height, width + 2 * m)
        }
        None => {
            let w = v["output"]["width"].as_i64()?;
            if w < 0 {
                // Extreme-crop probe: commit only, no valid pixel window.
                return None;
            }
            (
                w as usize,
                v["output"]["height"].as_u64()? as usize,
                v["input"]["width"].as_u64()? as usize,
            )
        }
    };
    if width == 0 || stride == 0 {
        return None;
    }
    let b = hex(v["commit_data_hex"].as_str()?);
    let crop_origin = [u32at(&b, 0) as usize, u32at(&b, 4) as usize];
    let read_origin = [m + crop_origin[0], m + crop_origin[1]];
    let cols = width.min(stride.saturating_sub(read_origin[0]));
    if cols == 0 {
        return None;
    }
    Some(Replay { width, height, in_stride: stride, read_origin, crop_origin, cols })
}

#[test]
fn gate2_pixels_match_every_captured_window() {
    let mut cases = 0usize;
    let mut whole = 0usize;
    let mut report = String::new();
    for p in fixtures() {
        let v = load(&p);
        if v.get("probe").is_some() {
            continue;
        }
        let name = stem(&p);
        let outp = sibling(&p, ".out.f32");
        let inpf = sibling(&p, ".in.f32");
        let inpu = sibling(&p, ".in.u16");
        if !outp.exists() || (!inpf.exists() && !inpu.exists()) {
            continue;
        }
        let c = Case { v: v.clone() };
        let Some(g) = replay_geometry(&c) else { continue };
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let d = captured_data(&hex(&hexs));
        let want = f32s(&outp);
        let in_filters = filters(&v["input"]);
        let in_channels = v["input"]["channels"].as_u64().unwrap_or(1) as usize;
        // `process` needs a CFA word *and* one channel to take a mosaic branch.
        let mosaic = in_filters != 0 && in_channels == 1;
        let per_px = if mosaic { 1 } else { in_channels.max(1) };

        let sensor = c.sensor();
        let maps = if d.apply_gainmaps { Some(positive_maps(sensor)) } else { None };
        let ctx = match &maps {
            Some(m) => Ctx::with_maps([sensor[0] as f32, sensor[1] as f32], m),
            None => Ctx::plain(),
        };
        // `_BL` adds the *unrounded* crop, and the gain map normalizes by the *rounded*
        // crop in the sensor frame; only `read_origin` carries the capture's own margin.
        let call = Call {
            crop_origin: g.crop_origin,
            site_crop: g.crop_origin,
            ..Call::new(g.width, g.height, g.in_stride, g.read_origin)
        };
        let mut got = vec![0.0f32; want.len()];

        let rows = if inpu.exists() {
            let all = u16s(&inpu);
            process(&d, in_filters, in_channels, Src::U16(&all), &call, &ctx, &mut got)
        } else {
            let all = f32s(&inpf);
            process(&d, in_filters, in_channels, Src::F32(&all), &call, &ctx, &mut got)
        };
        assert!(rows > 0, "{name}: processed no rows");

        // `readable_rows` guarantees every processed row is wholly present in the file, so
        // every processed row is comparable. Within a row only `cols` columns are
        // reconstructable (see `Replay::cols`).
        let mut compared = 0usize;
        let mut bad = Vec::new();
        for j in 0..rows {
            for i in 0..g.cols {
                for c in 0..per_px {
                    let k = (j * g.width + i) * per_px + c;
                    compared += 1;
                    if got[k].to_bits() != want[k].to_bits() && bad.len() < 8 {
                        bad.push(format!(
                            "(row {j}, col {i}, c{c}) expected {:?} got {:?}",
                            want[k], got[k]
                        ));
                    }
                }
            }
        }
        assert!(compared > 0, "{name}: nothing compared");
        assert!(bad.is_empty(), "{name}: mismatches {:#?}", bad);

        let full = g.width * g.height * per_px;
        let verdict = if compared == full { "whole" } else { "partial" };
        report.push_str(&format!(
            "  {name}: {verdict}, {compared}/{full} samples, cols x rows {g_cols}x{rows} of {}x{}, filters {in_filters:#010x}\n",
            g.width, g.height, g_cols = g.cols
        ));
        if compared == full {
            whole += 1;
        }
        cases += 1;
    }
    // 31 fixtures = 1 decode-status probe + 1 extreme-crop probe with a negative width.
    // All three `process` branches are reached: the real-image captures are mosaic
    // `uint16`, the synthetic mosaics are the float branch, and `pre-downsampled-rgb` has
    // four channels so it takes the interleaved branch.
    assert_eq!(cases, 29, "gate 2 fixture set changed");
    println!("gate 2: {cases} fixtures exact at tolerance 0; {whole} over the whole window");
    print!("{report}");
}
