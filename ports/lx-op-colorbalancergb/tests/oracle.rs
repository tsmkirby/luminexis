use lx_op_colorbalancergb::{process, Params, SaturationFormula, WorkProfile};
use std::{fs, path::Path};

fn fixtures_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/colorbalancergb")
}

#[test]
fn oracle_cases_max_abs_error_le_1e_5() {
    let root = fixtures_dir();
    let root = root.as_path();
    assert!(
        root.is_dir(),
        "colorbalancergb oracle fixtures are not present yet; export *.in.f32/*.out.f32/*.json"
    );
    let mut cases = 0usize;
    let mut failures: Vec<String> = Vec::new();
    let mut names: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect();
    names.sort();
    for p in names {
        let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
        let json = fs::read_to_string(&p).unwrap();
        let (w, h) = dimensions(&json);
        let input = read_f32(&root.join(format!("{stem}.in.f32")));
        let expected = read_f32(&root.join(format!("{stem}.out.f32")));
        assert_eq!(input.len(), w * h * 4, "{stem}: input length");
        assert_eq!(expected.len(), w * h * 4, "{stem}: output length");
        let params = params_from_json(&json);
        let profile = profile_from_json(&json);
        let got = process(&input, w, h, &params, &profile);
        assert_eq!(got.len(), expected.len());
        let mut max = 0.0f32;
        let mut max_rgb = 0.0f32;
        let mut max_a = 0.0f32;
        let mut at = 0usize;
        let mut sum = 0.0f64;
        let mut n_gt = 0usize;
        let mut rgb_n = 0usize;
        for (i, (a, b)) in got.iter().zip(expected.iter()).enumerate() {
            let d = (a - b).abs();
            if d > max {
                max = d;
                at = i;
            }
            if i % 4 == 3 {
                max_a = max_a.max(d);
            } else {
                max_rgb = max_rgb.max(d);
                sum += d as f64;
                rgb_n += 1;
                if d > 1.0e-5 {
                    n_gt += 1;
                }
            }
        }
        let px = at / 4;
        let ch = at % 4;
        let base = px * 4;
        println!(
            "{stem}: max {max:.6e} at px {px} ch {ch} in {:?} exp {:?} got {:?} mean {mean:.3e} n>1e-5 {n_gt}/{rgb_n}",
            &input[base..base + 4],
            &expected[base..base + 4],
            &got[base..base + 4],
            mean = sum / rgb_n as f64
        );
        if max > 1.0e-5 {
            failures.push(format!(
                "{stem}: max abs error {max} (rgb {max_rgb}, alpha {max_a}) at index {at}"
            ));
        }
        cases += 1;
    }
    assert!(cases > 0, "fixture directory has no *.json cases");
    assert!(
        failures.is_empty(),
        "tolerance 1e-5 exceeded:\n{}",
        failures.join("\n")
    );
}

fn read_f32(p: &Path) -> Vec<f32> {
    let b = fs::read(p).unwrap();
    assert_eq!(b.len() % 4, 0, "{}", p.display());
    b.chunks_exact(4)
        .map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .collect()
}

fn dimensions(s: &str) -> (usize, usize) {
    (
        json_f64(s, "w").unwrap() as usize,
        json_f64(s, "h").unwrap() as usize,
    )
}

fn json_f64(s: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    let mut from = 0;
    while let Some(rel) = s[from..].find(&needle) {
        let idx = from + rel;
        let after = &s[idx + needle.len()..];
        let trimmed = after.trim_start();
        if trimmed.starts_with(':') {
            return parse_leading_f64(trimmed[1..].trim_start());
        }
        from = idx + needle.len();
    }
    None
}

fn parse_leading_f64(s: &str) -> Option<f64> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut i = 0;
    if bytes[0] == b'+' || bytes[0] == b'-' {
        i = 1;
    }
    let mut saw = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        saw = true;
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            saw = true;
            i += 1;
        }
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
            j += 1;
        }
        let exp_digits = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_digits {
            i = j;
        }
    }
    if !saw {
        return None;
    }
    s[..i].parse().ok()
}

fn params_from_json(s: &str) -> Params {
    let mut p = Params::default();
    let set = |cur: &mut f32, key: &str| {
        if let Some(v) = json_f64(s, key) {
            *cur = v as f32;
        }
    };
    set(&mut p.shadows_Y, "shadows_Y");
    set(&mut p.shadows_C, "shadows_C");
    set(&mut p.shadows_H, "shadows_H");
    set(&mut p.midtones_Y, "midtones_Y");
    set(&mut p.midtones_C, "midtones_C");
    set(&mut p.midtones_H, "midtones_H");
    set(&mut p.highlights_Y, "highlights_Y");
    set(&mut p.highlights_C, "highlights_C");
    set(&mut p.highlights_H, "highlights_H");
    set(&mut p.global_Y, "global_Y");
    set(&mut p.global_C, "global_C");
    set(&mut p.global_H, "global_H");
    set(&mut p.shadows_weight, "shadows_weight");
    set(&mut p.white_fulcrum, "white_fulcrum");
    set(&mut p.highlights_weight, "highlights_weight");
    set(&mut p.chroma_shadows, "chroma_shadows");
    set(&mut p.chroma_highlights, "chroma_highlights");
    set(&mut p.chroma_global, "chroma_global");
    set(&mut p.chroma_midtones, "chroma_midtones");
    set(&mut p.saturation_global, "saturation_global");
    set(&mut p.saturation_highlights, "saturation_highlights");
    set(&mut p.saturation_midtones, "saturation_midtones");
    set(&mut p.saturation_shadows, "saturation_shadows");
    set(&mut p.hue_angle, "hue_angle");
    set(&mut p.brilliance_global, "brilliance_global");
    set(&mut p.brilliance_highlights, "brilliance_highlights");
    set(&mut p.brilliance_midtones, "brilliance_midtones");
    set(&mut p.brilliance_shadows, "brilliance_shadows");
    set(&mut p.mask_grey_fulcrum, "mask_grey_fulcrum");
    set(&mut p.vibrance, "vibrance");
    set(&mut p.grey_fulcrum, "grey_fulcrum");
    set(&mut p.contrast, "contrast");
    if let Some(v) = json_f64(s, "saturation_formula") {
        p.saturation_formula = if (v as f32) < 0.5 {
            SaturationFormula::JzAzBz
        } else {
            SaturationFormula::DtUcs
        };
    }
    p
}

fn matrix9(s: &str, key: &str) -> Option<[[f32; 3]; 3]> {
    let needle = format!("\"{key}\"");
    let start = s.find(&needle)?;
    let tail = &s[start + needle.len()..];
    let mut nums = Vec::new();
    let mut token = String::new();
    let mut started = false;
    for c in tail.chars() {
        if c == '[' {
            started = true;
        }
        if !started {
            continue;
        }
        if c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E') {
            token.push(c);
        } else if !token.is_empty() {
            nums.push(token.parse::<f32>().expect("matrix number"));
            token.clear();
            if nums.len() == 9 {
                break;
            }
        }
    }
    if nums.len() < 9 {
        return None;
    }
    let a = &nums[..9];
    Some([[a[0], a[1], a[2]], [a[3], a[4], a[5]], [a[6], a[7], a[8]]])
}

fn profile_from_json(s: &str) -> WorkProfile {
    if let (Some(matrix_in), Some(matrix_out)) = (matrix9(s, "matrix_in"), matrix9(s, "matrix_out"))
    {
        return WorkProfile {
            matrix_in,
            matrix_out,
        };
    }
    let named = s.contains("Rec.2020") || s.contains("REC2020") || s.contains("rec2020");
    assert!(
        named,
        "fixture JSON has no matrix_in/matrix_out and does not name linear Rec.2020"
    );
    WorkProfile::linear_rec2020()
}

fn p462_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/colorbalancergb/p462")
}

#[test]
fn p462_gate1_committed_piece_tolerance_zero() {
    let root = p462_dir();
    let mut cases = Vec::new();
    for entry in fs::read_dir(&root).expect("p462 fixtures") {
        let path = entry.unwrap().path();
        if path.is_dir() {
            cases.push(path);
        }
    }
    cases.sort();
    assert!(!cases.is_empty(), "p462 fixture directory has no cases");
    let mut failures = Vec::new();
    for case in &cases {
        let name = case.file_name().unwrap().to_string_lossy();
        let params = params_from_blob(&fs::read(case.join("params.bin")).unwrap());
        let piece = fs::read(case.join("piece.bin")).unwrap();
        // The normalized p460 snapshot stores the LUT at 216 and the work profile
        // immediately after it (type, matrix_in, matrix_out).
        assert_eq!(piece.len(), 2500, "{name}: unexpected snapshot size");
        let profile = WorkProfile {
            matrix_in: matrix9_at(&piece, 2268, 16),
            matrix_out: matrix9_at(&piece, 2332, 16),
        };
        let committed = lx_op_colorbalancergb::commit_params(&params, &profile);
        let mut actual = Vec::new();
        let mut expected = Vec::new();
        // C piece fields represented by Committed, in the captured struct layout.
        for (start, values) in [
            (0, committed.global.as_slice()),
            (16, committed.shadows.as_slice()),
            (32, committed.highlights.as_slice()),
            (48, committed.midtones.as_slice()),
            (64, std::slice::from_ref(&committed.midtones_y)),
            (68, std::slice::from_ref(&committed.chroma_global)),
            (72, committed.chroma.as_slice()),
            (88, std::slice::from_ref(&committed.vibrance)),
            (92, std::slice::from_ref(&committed.contrast)),
            (96, std::slice::from_ref(&committed.saturation_global)),
            (100, committed.saturation.as_slice()),
            (116, std::slice::from_ref(&committed.brilliance_global)),
            (120, committed.brilliance.as_slice()),
            (136, std::slice::from_ref(&committed.hue_angle)),
            (140, std::slice::from_ref(&committed.shadows_weight)),
            (144, std::slice::from_ref(&committed.highlights_weight)),
            (148, std::slice::from_ref(&committed.midtones_weight)),
            (152, std::slice::from_ref(&committed.mask_grey_fulcrum)),
            (156, std::slice::from_ref(&committed.white_fulcrum)),
            (160, std::slice::from_ref(&committed.grey_fulcrum)),
        ] {
            for (i, value) in values.iter().enumerate() {
                actual.push(*value);
                expected.push(f32::from_le_bytes(
                    piece[start + i * 4..start + i * 4 + 4].try_into().unwrap(),
                ));
            }
        }
        for (i, value) in committed.gamut_lut.iter().enumerate() {
            actual.push(*value);
            let at = 216 + i * 4;
            expected.push(f32::from_le_bytes(piece[at..at + 4].try_into().unwrap()));
        }
        let expected_formula = i32::from_le_bytes(piece[200..204].try_into().unwrap());
        assert_eq!(
            committed.saturation_formula as i32, expected_formula,
            "{name}: committed formula enum"
        );
        let residual = residual(&actual, &expected);
        println!(
            "p462 gate1 {name}: max_abs={:.9e} differing_lanes={} worst_lane={}",
            residual.max_abs, residual.differing, residual.worst
        );
        if residual.differing != 0 {
            failures.push(format!("{name}: {residual:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "p462 committed-data tolerance 0 exceeded:\n{}",
        failures.join("\n")
    );
}

#[test]
fn p462_gate2_pixels_tolerance_zero() {
    let root = p462_dir();
    let mut cases = Vec::new();
    for entry in fs::read_dir(&root).expect("p462 fixtures") {
        let path = entry.unwrap().path();
        if path.is_dir() {
            cases.push(path);
        }
    }
    cases.sort();
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy().into_owned();
        let capture = fs::read_to_string(case.join("capture.txt")).unwrap();
        // OpenCL has separate device arithmetic/alpha semantics. The isolated special
        // values do not define portable hue-to-bin behavior in the C oracle.
        if capture.contains("backend=opencl") || name == "special-inputs" {
            continue;
        }
        let input = read_f32(&case.join("in.f32"));
        let expected = read_f32(&case.join("out.f32"));
        let (w, h) = capture_dimensions(&capture);
        assert_eq!(input.len(), w * h * 4, "{name}: input size");
        let params = params_from_blob(&fs::read(case.join("params.bin")).unwrap());
        let piece = fs::read(case.join("piece.bin")).unwrap();
        let profile = WorkProfile {
            matrix_in: matrix9_at(&piece, 2268, 16),
            matrix_out: matrix9_at(&piece, 2332, 16),
        };
        let got = process(&input, w, h, &params, &profile);
        let residual = residual(&got, &expected);
        println!(
            "p462 gate2 {name}: max_abs={:.9e} differing_lanes={} worst_lane={}",
            residual.max_abs, residual.differing, residual.worst
        );
        if residual.differing != 0 {
            failures.push(format!("{name}: {residual:?}"));
        }
        compared += 1;
    }
    assert!(compared > 0, "no CPU p462 pixel cases were compared");
    assert!(
        failures.is_empty(),
        "p462 pixel tolerance 0 exceeded:\n{}",
        failures.join("\n")
    );
}

#[derive(Debug)]
struct Residual {
    max_abs: f32,
    differing: usize,
    worst: usize,
}

fn residual(actual: &[f32], expected: &[f32]) -> Residual {
    assert_eq!(actual.len(), expected.len());
    let mut result = Residual {
        max_abs: 0.0,
        differing: 0,
        worst: 0,
    };
    for (i, (a, b)) in actual.iter().zip(expected).enumerate() {
        if a.to_bits() == b.to_bits() {
            continue;
        }
        result.differing += 1;
        let d = (a - b).abs();
        if result.differing == 1 || d > result.max_abs || d.is_nan() {
            result.max_abs = d;
            result.worst = i;
        }
    }
    result
}

#[test]
fn zero_tolerance_residual_compares_bits() {
    let nan = f32::from_bits(0x7fc0_0001);
    let matching = [f32::INFINITY, f32::NEG_INFINITY, nan, -0.0];
    let same = residual(&matching, &matching);
    assert_eq!(same.differing, 0);
    assert_eq!(same.max_abs, 0.0);

    let signed_zero = residual(&[1.0, -0.0], &[1.0, 0.0]);
    assert_eq!(signed_zero.differing, 1);
    assert_eq!(signed_zero.max_abs, 0.0);
    assert_eq!(signed_zero.worst, 1);

    let different_nan = residual(&[nan], &[f32::from_bits(0x7fc0_0002)]);
    assert_eq!(different_nan.differing, 1);
    assert!(different_nan.max_abs.is_nan());

    let different_inf = residual(&[f32::INFINITY], &[f32::NEG_INFINITY]);
    assert_eq!(different_inf.differing, 1);
    assert!(different_inf.max_abs.is_infinite());
}

fn params_from_blob(bytes: &[u8]) -> Params {
    assert_eq!(bytes.len(), 132);
    let f = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    Params {
        shadows_Y: f(0),
        shadows_C: f(1),
        shadows_H: f(2),
        midtones_Y: f(3),
        midtones_C: f(4),
        midtones_H: f(5),
        highlights_Y: f(6),
        highlights_C: f(7),
        highlights_H: f(8),
        global_Y: f(9),
        global_C: f(10),
        global_H: f(11),
        shadows_weight: f(12),
        white_fulcrum: f(13),
        highlights_weight: f(14),
        chroma_shadows: f(15),
        chroma_highlights: f(16),
        chroma_global: f(17),
        chroma_midtones: f(18),
        saturation_global: f(19),
        saturation_highlights: f(20),
        saturation_midtones: f(21),
        saturation_shadows: f(22),
        hue_angle: f(23),
        brilliance_global: f(24),
        brilliance_highlights: f(25),
        brilliance_midtones: f(26),
        brilliance_shadows: f(27),
        mask_grey_fulcrum: f(28),
        vibrance: f(29),
        grey_fulcrum: f(30),
        contrast: f(31),
        saturation_formula: if i32::from_le_bytes(bytes[128..132].try_into().unwrap()) == 0 {
            SaturationFormula::JzAzBz
        } else {
            SaturationFormula::DtUcs
        },
    }
}

fn matrix9_at(bytes: &[u8], offset: usize, row_stride: usize) -> [[f32; 3]; 3] {
    let mut m = [[0.0; 3]; 3];
    for row in 0..3 {
        for col in 0..3 {
            let at = offset + row * row_stride + col * 4;
            m[row][col] = f32::from_le_bytes(
                bytes[at..at + 4].try_into().unwrap(),
            );
        }
    }
    m
}

fn capture_dimensions(s: &str) -> (usize, usize) {
    let value = |key: &str| -> usize {
        s.lines()
            .find_map(|line| {
                line.trim_start_matches('+')
                    .trim()
                    .strip_prefix(&format!("{key}="))
            })
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    };
    (value("width"), value("height"))
}
