//! Pixel oracle against `ports/fixtures/colorin`.
//!
//! Corpus taps are `pre:demosaic`, so exposure's scene-referred black and scale
//! sit between the file and colorin. Fast path and proper also multiply by the
//! late D65/as-shot correction; blue mapping does not.

use lx_op_colorin::{
    bogus_d65, commit, scene_exposure_scale, CommitRequest, MatrixSource, Normalize, Piece, ProfileKind,
    INVALID_MATRIX,
};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/colorin")
}

fn quote_hex(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 64);
    let mut i = 0;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i] as char;
        if c == '"' {
            in_str = !in_str;
            out.push(c);
            i += 1;
            continue;
        }
        if !in_str && c == '0' && i + 1 < b.len() && b[i + 1] == b'x' {
            let start = i;
            i += 2;
            while i < b.len() && b[i].is_ascii_hexdigit() {
                i += 1;
            }
            out.push('"');
            out.push_str(&s[start..i]);
            out.push('"');
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn load_json(name: &str) -> Value {
    let text = fs::read_to_string(fixtures().join(name)).unwrap();
    serde_json::from_str(&quote_hex(&text)).unwrap()
}

fn f32s(path: &std::path::Path) -> Vec<f32> {
    let b = fs::read(path).unwrap();
    b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()
}

fn commit_tail(v: &Value) -> Vec<u8> {
    let hex = v["commit_data_hex"].as_str().unwrap();
    let tail = hex.split('|').next_back().unwrap();
    (0..tail.len()).step_by(2).map(|i| u8::from_str_radix(&tail[i..i + 2], 16).unwrap()).collect()
}

fn f32_at(tail: &[u8], off: usize) -> f32 {
    f32::from_le_bytes(tail[off..off + 4].try_into().unwrap())
}

fn matrix4(tail: &[u8], off: usize) -> [f32; 16] {
    let mut m = [0.0; 16];
    for i in 0..16 {
        m[i] = f32_at(tail, off + i * 4);
    }
    m
}

fn coeff_bits(v: &Value, side: &str) -> [u32; 4] {
    let arr = &v[side]["temperature_coeffs"];
    let mut o = [0; 4];
    for i in 0..4 {
        let s = arr[i]["bits"].as_str().unwrap();
        o[i] = u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap();
    }
    o
}

fn as_shot(v: &Value) -> [f64; 4] {
    let bits = coeff_bits(v, "input");
    let mut a = [0.0; 4];
    for i in 0..4 {
        a[i] = f32::from_bits(bits[i]) as f64;
    }
    a
}

fn compare(got: &[f32], exp: &[f32]) -> (usize, u32) {
    let n = got.len().min(exp.len());
    let mut miss = 0;
    let mut max_ulp = 0u32;
    for i in 0..n {
        if got[i].to_bits() != exp[i].to_bits() {
            miss += 1;
            let u = got[i].to_bits().abs_diff(exp[i].to_bits());
            max_ulp = max_ulp.max(u);
        }
    }
    (miss, max_ulp)
}

fn colorin_input(captured: &[f32], margin: usize, out_w: usize, out_h: usize, expose: bool) -> Vec<f32> {
    let in_w = out_w + 2 * margin;
    let (black, scale) = scene_exposure_scale();
    let mut px = vec![0.0; out_w * out_h * 4];
    for y in 0..out_h {
        for x in 0..out_w {
            let s = ((y + margin) * in_w + (x + margin)) * 4;
            let d = (y * out_w + x) * 4;
            for c in 0..4 {
                let v = captured[s + c];
                px[d + c] = if expose { (v - black) * scale } else { v };
            }
        }
    }
    px
}

fn run_case(name: &str, piece: &Piece, expose: bool, corr: [f32; 4]) {
    let dir = fixtures();
    let stem = name.trim_end_matches(".json");
    let v = load_json(name);
    let margin = v["in_margin"].as_u64().unwrap_or(0) as usize;
    let captured = f32s(&dir.join(format!("{stem}.in.f32")));
    let expected = f32s(&dir.join(format!("{stem}.out.f32")));
    let input = if margin == 0 {
        let (black, scale) = scene_exposure_scale();
        captured.iter().map(|&v| if expose { (v - black) * scale } else { v }).collect()
    } else {
        let w = v["window"]["w"].as_u64().unwrap() as usize;
        let h = v["window"]["h"].as_u64().unwrap() as usize;
        colorin_input(&captured, margin, w, h, expose)
    };
    let mut out = vec![0.0; input.len()];
    assert!(piece.process(&input, &mut out, corr), "{stem} matrix path");
    let (miss, ulp) = compare(&out, &expected);
    if miss != 0 {
        let mut worst = 0.0f32;
        let mut at = 0;
        for i in (0..out.len()).step_by(4) {
            for c in 0..3 {
                let d = (out[i + c] - expected[i + c]).abs();
                if d > worst {
                    worst = d;
                    at = i;
                }
            }
        }
        eprintln!(
            "{stem} worst {worst} px {} in {:?} got {:?} exp {:?}",
            at / 4,
            &input[at..at + 4],
            &out[at..at + 4],
            &expected[at..at + 4]
        );
    }
    assert_eq!(miss, 0, "{stem} pixels differ ({miss}, max ulp {ulp})");
}

fn xyz_from_ints(v: [i32; 9], den: f32) -> [f32; 9] {
    let mut m = [0.0; 9];
    for i in 0..9 {
        m[i] = v[i] as f32 / den;
    }
    m
}

fn linear_piece(m: [f32; 9], blue: bool) -> Piece {
    commit(&CommitRequest {
        source: MatrixSource::XyzToCam(m),
        work: ProfileKind::LinRec2020,
        normalize: Normalize::Off,
        blue_mapping: blue,
        matrix_correction_supported: true,
    })
}

#[test]
fn nikon_pixels() {
    let m = xyz_from_ints([13389, -6049, -1441, -4544, 12757, 1969, 229, 498, 7390], 10000.0);
    let v = load_json("nikon_z_9__nikon-z9-matrix-fastpath.json");
    let d65 = bogus_d65(&m);
    let shot = as_shot(&v);
    let mut corr = [0.0; 4];
    for k in 0..4 {
        corr[k] = (d65[k] / shot[k]) as f32;
    }
    let out_bits = coeff_bits(&v, "output");
    for k in 0..3 {
        assert_eq!(
            (d65[k] as f32).to_bits(),
            out_bits[k],
            "nikon D65 float cast channel {k}: {:08x} != {:08x}",
            (d65[k] as f32).to_bits(),
            out_bits[k]
        );
    }
    run_case("nikon_z_9__nikon-z9-matrix-fastpath.json", &linear_piece(m, false), true, corr);
}

#[test]
fn leica_pixels() {
    let m = xyz_from_ints([3301, -1140, -248, -2167, 5905, 226, -383, 1230, 2608], 4096.0);
    let v = load_json("leica_m10__leica-dng-matrix-fastpath.json");
    let d65 = bogus_d65(&m);
    let shot = as_shot(&v);
    let mut corr = [0.0; 4];
    for k in 0..4 {
        corr[k] = (d65[k] / shot[k]) as f32;
    }
    run_case("leica_m10__leica-dng-matrix-fastpath.json", &linear_piece(m, false), true, corr);
}

#[test]
fn canon_pixels_committed_matrix() {
    // Blue mapping ignores late correction. Exposure still applies.
    // The matrix is the one colorin committed (the DLL derivation disagrees; see gate1).
    let v = load_json("canon_r6__canon-cr3-blue-mapping.json");
    let tail = commit_tail(&v);
    let mut piece = linear_piece(
        xyz_from_ints([8293, -1611, -1132, -4759, 12711, 2275, -1013, 2415, 5509], 10000.0),
        true,
    );
    piece.cmatrix = matrix4(&tail, 16);
    run_case("canon_r6__canon-cr3-blue-mapping.json", &piece, true, [1.0; 4]);
}

#[test]
fn synthetic_fastpath_extremes() {
    let m = [1.2f32, -0.1, 0.02, 0.03, 0.9, 0.04, -0.02, 0.1, 1.1];
    run_case(
        "synthetic__matrix-fastpath-extremes_late0_norm0.json",
        &linear_piece(m, false),
        false,
        [1.0; 4],
    );
}

#[test]
fn synthetic_blue_mapping() {
    let m = [1.2f32, -0.1, 0.02, 0.03, 0.9, 0.04, -0.02, 0.1, 1.1];
    run_case(
        "synthetic__blue-mapping-gamut_late0_norm0.json",
        &linear_piece(m, true),
        false,
        [1.0; 4],
    );
}

#[test]
fn lab_input_is_a_copy() {
    let piece = commit(&CommitRequest {
        source: MatrixSource::Builtin(ProfileKind::Lab),
        work: ProfileKind::LinRec2020,
        normalize: Normalize::Off,
        blue_mapping: true,
        matrix_correction_supported: true,
    });
    assert!(!piece.matrix_valid);
    assert_eq!(piece.cmatrix[0].to_bits(), INVALID_MATRIX.to_bits());
    run_case("synthetic__lab-input_late0_norm0.json", &piece, false, [1.0; 4]);
    run_case("synthetic__legacy-versions_late0_norm0.json", &piece, false, [1.0; 4]);
}

#[test]
fn srgb_proper_and_normalize() {
    for (file, norm) in [
        ("synthetic__proper-nonlinear-lut_late0_norm0.json", Normalize::Off),
        ("synthetic__proper-nonlinear-lut_late0_norm1.json", Normalize::Srgb),
        ("synthetic__proper-nonlinear-lut_late0_norm4.json", Normalize::LinRec2020),
        ("synthetic__normalize-modes_late0_norm0.json", Normalize::Off),
        ("synthetic__normalize-modes_late0_norm1.json", Normalize::Srgb),
        ("synthetic__normalize-modes_late0_norm2.json", Normalize::AdobeRgb),
        ("synthetic__normalize-modes_late0_norm3.json", Normalize::LinRec709),
        ("synthetic__normalize-modes_late0_norm4.json", Normalize::LinRec2020),
        ("synthetic__profile-params-enums_late0_norm0.json", Normalize::Off),
        ("leica_m10__blue-mapping-cpu-cl-thresholds.json", Normalize::Off),
    ] {
        let piece = commit(&CommitRequest {
            source: MatrixSource::Builtin(ProfileKind::Srgb),
            work: ProfileKind::LinRec2020,
            normalize: norm,
            blue_mapping: file.contains("normalize-modes")
                || file.contains("thresholds")
                || file.contains("profile-params"),
            matrix_correction_supported: true,
        });
        let v = load_json(file);
        let tail = commit_tail(&v);
        let exp = matrix4(&tail, 16);
        for i in 0..9 {
            let r = i / 3;
            let c = i % 3;
            assert_eq!(
                piece.cmatrix[r * 4 + c].to_bits(),
                exp[r * 4 + c].to_bits(),
                "{file} cmatrix [{r}][{c}]"
            );
        }
        let expose = file.starts_with("leica");
        run_case(file, &piece, expose, [1.0; 4]);
    }
}

#[test]
fn invalid_icc_is_linear_rec709() {
    let piece = commit(&CommitRequest {
        source: MatrixSource::Builtin(ProfileKind::LinRec709),
        work: ProfileKind::LinRec2020,
        normalize: Normalize::Off,
        blue_mapping: false,
        matrix_correction_supported: true,
    });
    let v = load_json("synthetic__invalid-icc-linear-rec709-fallback_late0_norm0.json");
    let tail = commit_tail(&v);
    let exp = matrix4(&tail, 16);
    for i in 0..9 {
        let r = i / 3;
        let c = i % 3;
        assert_eq!(piece.cmatrix[r * 4 + c].to_bits(), exp[r * 4 + c].to_bits(), "rec709 [{r}][{c}]");
    }
    run_case(
        "synthetic__invalid-icc-linear-rec709-fallback_late0_norm0.json",
        &piece,
        false,
        [1.0; 4],
    );
}

#[test]
fn full_frame_timing() {
    // Table B is full-res M10, 5976×3984. Time the fast path on that count.
    let m = xyz_from_ints([3301, -1140, -248, -2167, 5905, 226, -383, 1230, 2608], 4096.0);
    let piece = linear_piece(m, false);
    let n = 5976usize * 3984 * 4;
    let input = vec![0.2f32; n];
    let mut output = vec![0.0f32; n];
    let corr = [1.2f32, 1.0, 0.8, 1.0];
    let mut time = |threads: &str| {
        std::env::set_var("LX_THREADS", threads);
        let t0 = std::time::Instant::now();
        piece.process(&input, &mut output, corr);
        t0.elapsed().as_secs_f64() * 1000.0
    };
    let one = time("1");
    let many = time("0");
    eprintln!("colorin fastpath full-res M10: 1 thread {one:.1} ms, pool {many:.1} ms");
}
