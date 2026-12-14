use lx_op_colorbalancergb::{process, Params, SaturationFormula, WorkProfile};
use std::{fs, path::Path};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\colorbalancergb";

#[test]
fn oracle_cases_max_abs_error_le_1e_5() {
    let root = Path::new(FIXTURES);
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
    assert!(failures.is_empty(), "tolerance 1e-5 exceeded:\n{}", failures.join("\n"));
}

fn read_f32(p: &Path) -> Vec<f32> {
    let b = fs::read(p).unwrap();
    assert_eq!(b.len() % 4, 0, "{}", p.display());
    b.chunks_exact(4)
        .map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .collect()
}

fn dimensions(s: &str) -> (usize, usize) {
    (json_f64(s, "w").unwrap() as usize, json_f64(s, "h").unwrap() as usize)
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
    if let (Some(matrix_in), Some(matrix_out)) = (matrix9(s, "matrix_in"), matrix9(s, "matrix_out")) {
        return WorkProfile { matrix_in, matrix_out };
    }
    let named = s.contains("Rec.2020") || s.contains("REC2020") || s.contains("rec2020");
    assert!(
        named,
        "fixture JSON has no matrix_in/matrix_out and does not name linear Rec.2020"
    );
    WorkProfile::linear_rec2020()
}
