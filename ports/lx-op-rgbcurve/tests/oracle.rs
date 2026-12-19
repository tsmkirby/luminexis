use lx_op_rgbcurve::{process, Autoscale, CurveType, Node, Params, PreserveColors, WorkProfile, MAX_NODES};
use std::{fs, path::PathBuf};
use std::path::Path;

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\rgbcurve";

#[test]
fn fixture_cases_match_darktable() {
    let dir = PathBuf::from(FIXTURES);
    let mut cases = fs::read_dir(dir).expect("fixture directory").map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json")).collect::<Vec<_>>();
    cases.sort();
    let mut failed: Vec<String> = Vec::new();
    for meta in cases {
        let stem = meta.file_stem().unwrap().to_string_lossy();
        let json = fs::read_to_string(&meta).unwrap();
        let w = num(&json, "w") as usize;
        let h = num(&json, "h") as usize;
        let params = params(&json);
        let input = read_f32(meta.with_file_name(format!("{stem}.in.f32")));
        let expected = read_f32(meta.with_file_name(format!("{stem}.out.f32")));
        let actual = process(&input, w, h, &params, &WorkProfile::default());
        assert_eq!(actual.len(), expected.len());
        let mut max = 0.0f32;
        let mut sum = 0.0f64;
        let mut n = 0usize;
        for (i, (a,b)) in actual.iter().zip(&expected).enumerate() {
            if i % 4 == 3 { continue; }
            let e = (a-b).abs(); max = max.max(e); sum += e as f64; n += 1;
        }
        eprintln!("{} max={:.9e} mean={:.9e}", stem, max, sum/n as f64);
        if max > 1.0e-5 { failed.push(format!("{stem} max {max:.3e}")); }
    }
    assert!(failed.is_empty(), "cases over 1e-5: {failed:?}");
}

fn params(s: &str) -> Params {
    let mut p = Params::default();
    for ch in 0..3 { p.curve_num_nodes[ch] = num(s, &format!("curve_num_nodes[{ch}]")) as i32;
        p.curve_type[ch] = match num(s, &format!("curve_type[{ch}]")) { 0=>CurveType::CubicSpline, 1=>CurveType::Centripetal, 2=>CurveType::MonotoneHermite /* darktable curve_tools.h: CUBIC_SPLINE 0, CATMULL_ROM 1, MONOTONE_HERMITE 2 (the fixture README mislabels them) */, _=>panic!("curve type") };
        for i in 0..MAX_NODES { p.curve_nodes[ch][i] = Node{x:float(s,&format!("curve_nodes[{ch}][{i}].x")), y:float(s,&format!("curve_nodes[{ch}][{i}].y"))}; }
    }
    p.curve_autoscale = match num(s,"curve_autoscale") {0=>Autoscale::AutomaticRgb,1=>Autoscale::ManualRgb,_=>panic!("autoscale")};
    p.compensate_middle_grey = num(s,"compensate_middle_grey") != 0;
    p.preserve_colors = match num(s,"preserve_colors") {0=>PreserveColors::None,1=>PreserveColors::Luminance,2=>PreserveColors::Max,3=>PreserveColors::Average,4=>PreserveColors::Sum,5=>PreserveColors::Norm,6=>PreserveColors::Power,_=>panic!("preserve")};
    p
}
fn value<'a>(s: &'a str, key: &str) -> &'a str {
    let needle=format!("\"{key}\""); let i=s.find(&needle).expect(key)+needle.len();
    let t=&s[i..]; &t[t.find(':').unwrap()+1..]
}
fn num(s:&str,key:&str)->u64 { value(s,key).trim_start().chars().take_while(|c|c.is_ascii_digit()).collect::<String>().parse().unwrap() }
fn float(s:&str,key:&str)->f32 { value(s,key).trim_start().split(|c:char| !(c.is_ascii_digit()||c=='-'||c=='+'||c=='.'||c=='e'||c=='E')).next().unwrap().parse().unwrap() }
fn read_f32(path: PathBuf) -> Vec<f32> {
    let b=fs::read(path).unwrap(); assert_eq!(b.len()%4,0);
    b.chunks_exact(4).map(|x|f32::from_le_bytes([x[0],x[1],x[2],x[3]])).collect()
}

const P463: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\rgbcurve\p463";

#[test]
fn p463_gate1_committed_luts_tolerance_zero() {
    let root = Path::new(P463);
    let mut cases: Vec<_> = fs::read_dir(root).expect("p463 fixtures")
        .map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    cases.sort();
    assert!(!cases.is_empty(), "p463 fixture directory has no cases");
    let mut failures = Vec::new();
    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = fs::read(case.join("piece.bin")).unwrap();
        let (start, profile) = profile_from_piece(&bytes);
        let params = params_from_blob(&fs::read(case.join("params.bin")).unwrap());
        let got = lx_op_rgbcurve::commit_curves_with_profile(&params, profile.as_ref());
        let mut actual = Vec::new();
        let mut expected = Vec::new();
        for ch in 0..3 {
            actual.extend_from_slice(&got[ch].exp);
            for i in 0..3 {
                expected.push(read_f32_at(&bytes, start + ch * 12 + i * 4));
            }
        }
        let mut at = start + 52;
        for ch in 0..3 {
            let count = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            at += 4 + count * 8;
            assert!(at + 131_072 <= bytes.len(), "{name}: truncated channel {ch} LUT");
            for i in 0..65_536 {
                actual.push(got[ch].table[i]);
                let code = u16::from_le_bytes(bytes[at + i * 2..at + i * 2 + 2].try_into().unwrap());
                expected.push(code as f32 * (1.0 / 65536.0));
            }
            at += 131_072;
        }
        let res = residual(&actual, &expected);
        println!("p463 gate1 {name}: max_abs={:.9e} differing_lanes={} worst_lane={}", res.max_abs, res.differing, res.worst);
        if res.differing != 0 { failures.push(format!("{name}: {res:?}")); }
    }
    assert!(failures.is_empty(), "p463 committed-data tolerance 0 exceeded:\n{}", failures.join("\n"));
}

#[test]
fn p463_gate2_cpu_pixels_tolerance_zero() {
    let root = Path::new(P463);
    let mut cases: Vec<_> = fs::read_dir(root).expect("p463 fixtures")
        .map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    cases.sort();
    let mut failures = Vec::new();
    let mut compared = 0;
    let mut skipped = Vec::new();
    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy().into_owned();
        let capture = fs::read_to_string(case.join("capture.txt")).unwrap();
        if capture.contains("backend=opencl") || name == "special-inputs" {
            skipped.push(format!("{name} (OpenCL or non-finite diagnostic)"));
            continue;
        }
        let bytes = fs::read(case.join("piece.bin")).unwrap();
        let (_start, profile) = profile_from_piece(&bytes);
        let input = read_f32(case.join("in.f32"));
        let expected = read_f32(case.join("out.f32"));
        let (w, h) = capture_dimensions(&capture);
        assert_eq!(input.len(), w * h * 4, "{name}: input size");
        let params = params_from_blob(&fs::read(case.join("params.bin")).unwrap());
        let got = lx_op_rgbcurve::process_with_profile(&input, w, h, &params, profile.as_ref());
        let res = residual(&got, &expected);
        println!("p463 gate2 {name}: max_abs={:.9e} differing_lanes={} worst_lane={}", res.max_abs, res.differing, res.worst);
        if res.differing != 0 { failures.push(format!("{name}: {res:?}")); }
        compared += 1;
    }
    println!("p463 gate2 skipped: {}", skipped.join(", "));
    assert!(compared > 0, "no CPU p463 pixel cases were compared");
    assert!(failures.is_empty(), "p463 pixel tolerance 0 exceeded:\n{}", failures.join("\n"));
}

#[derive(Debug)]
struct P463Residual { max_abs: f32, differing: usize, worst: usize }

fn residual(actual: &[f32], expected: &[f32]) -> P463Residual {
    assert_eq!(actual.len(), expected.len());
    let mut r = P463Residual { max_abs: 0.0, differing: 0, worst: 0 };
    for (i, (a, b)) in actual.iter().zip(expected).enumerate() {
        if a.to_bits() == b.to_bits() { continue; }
        r.differing += 1;
        let d = (a - b).abs();
        if r.differing == 1 || d > r.max_abs || d.is_nan() { r.max_abs = d; r.worst = i; }
    }
    r
}

fn read_f32_at(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn profile_from_piece(bytes: &[u8]) -> (usize, Option<WorkProfile>) {
    assert!(bytes.len() >= 536);
    let profile_type = i32::from_le_bytes(bytes[532..536].try_into().unwrap());
    if profile_type < 0 { return (536, None); }
    let mut at = 536;
    let mut matrix_in = [[0.0; 3]; 3];
    let mut matrix_out = [[0.0; 3]; 3];
    for m in [&mut matrix_in, &mut matrix_out] {
        for row in m.iter_mut() {
            for v in row.iter_mut() { *v = read_f32_at(bytes, at); at += 4; }
            at += 4; // darktable serializes each row as four floats.
        }
        at += 16; // the fourth matrix row is not used by the Rust profile.
    }
    let nonlinear = i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) != 0; at += 4;
    let lutsize = i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize; at += 4;
    assert!(lutsize <= 65_536, "invalid serialized profile LUT size {lutsize}");
    let mut unbounded = [[0.0; 3]; 3];
    for m in [&mut unbounded] { for row in m.iter_mut() { for v in row.iter_mut() { *v = read_f32_at(bytes, at); at += 4; } } }
    let mut output_unbounded = [[0.0; 3]; 3];
    for row in &mut output_unbounded { for v in row { *v = read_f32_at(bytes, at); at += 4; } }
    let mut output_luts: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::new());
    let mut input_luts: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::new());
    for ch in 0..3 {
        let first = read_f32_at(bytes, at);
        let n = if first < 0.0 { 1 } else { lutsize };
        input_luts[ch] = (0..n).map(|i| read_f32_at(bytes, at + i * 4)).collect(); at += n * 4;
        let first = read_f32_at(bytes, at);
        let n = if first < 0.0 { 1 } else { lutsize };
        output_luts[ch] = (0..n).map(|i| read_f32_at(bytes, at + i * 4)).collect(); at += n * 4;
    }
    let profile = WorkProfile {
        luminance: matrix_in[1], matrix_in, matrix_out,
        input_trc: nonlinear.then_some(input_luts), trc_unbounded: unbounded,
        output_trc: nonlinear.then_some(output_luts), output_trc_unbounded: output_unbounded,
    };
    (at, Some(profile))
}

fn params_from_blob(bytes: &[u8]) -> Params {
    assert_eq!(bytes.len(), 516);
    let f = |i: usize| read_f32_at(bytes, i * 4);
    let i = |offset: usize| i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let mut p = Params::default();
    for ch in 0..3 {
        for n in 0..MAX_NODES { p.curve_nodes[ch][n] = Node { x: f(ch * 40 + n * 2), y: f(ch * 40 + n * 2 + 1) }; }
        p.curve_num_nodes[ch] = i(480 + ch * 4);
        p.curve_type[ch] = match i(492 + ch * 4) { 0 => CurveType::CubicSpline, 1 => CurveType::Centripetal, 2 => CurveType::MonotoneHermite, x => panic!("curve type {x}") };
    }
    p.curve_autoscale = match i(504) { 0 => Autoscale::AutomaticRgb, 1 => Autoscale::ManualRgb, x => panic!("autoscale {x}") };
    p.compensate_middle_grey = i(508) != 0;
    p.preserve_colors = match i(512) { 0 => PreserveColors::None, 1 => PreserveColors::Luminance, 2 => PreserveColors::Max, 3 => PreserveColors::Average, 4 => PreserveColors::Sum, 5 => PreserveColors::Norm, 6 => PreserveColors::Power, x => panic!("preserve {x}") };
    p
}

fn capture_dimensions(s: &str) -> (usize, usize) {
    let value = |key: &str| -> usize { s.lines().find_map(|line| line.strip_prefix(&format!("{key}=")))
        .unwrap().parse().unwrap() };
    (value("width"), value("height"))
}

