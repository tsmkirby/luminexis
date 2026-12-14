use lx_op_rgbcurve::{process, Autoscale, CurveType, Node, Params, PreserveColors, WorkProfile, MAX_NODES};
use std::{fs, path::PathBuf};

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

