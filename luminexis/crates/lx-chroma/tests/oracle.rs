use std::{env, fs, path::{Path, PathBuf}};

use lx_chroma::{Analysis, AnalysisError, analyse_rgb, analyse_rgba, analysis, colour, rules, wheel};
use serde::Deserialize;

const WHEEL_TOLERANCE: f64 = 1e-5;
const HISTOGRAM_TOLERANCE: f64 = 1e-6;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn load<T: serde::de::DeserializeOwned>(name: &str) -> T {
    let path = fixtures().join(name);
    let data = fs::read(&path)
        .unwrap_or_else(|err| panic!("{}: {err}. Run tools/chroma_oracle/export.py.", path.display()));
    serde_json::from_slice(&data).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn close(name: &str, actual: f64, expected: f64, tol: f64) {
    let error = (actual - expected).abs();
    assert!(error <= tol, "{name}: {actual} vs {expected}, error {error:.9e}, tolerance {tol:.9e}");
}

fn triple(name: &str, actual: [f32; 3], expected: [f32; 3], tol: f64) {
    for (got, want) in actual.into_iter().zip(expected) {
        close(name, f64::from(got), f64::from(want), tol);
    }
}

#[derive(Deserialize)]
struct WheelFixture {
    wheel_to_oklab: Vec<[f64; 2]>,
    oklab_to_wheel: Vec<[f64; 2]>,
    roundtrip: Vec<[f64; 2]>,
    angular_diff: Vec<[f64; 3]>,
    names: Vec<(f64, String)>,
    channels: Vec<(f64, String)>,
}

#[test]
fn wheel_matches_python() {
    let fixture: WheelFixture = load("wheel.json");
    let mut worst = 0.0_f64;
    for (name, samples, map) in [
        ("wheel to OKLab", fixture.wheel_to_oklab, wheel::wheel_to_oklab as fn(f64) -> f64),
        ("OKLab to wheel", fixture.oklab_to_wheel, wheel::oklab_to_wheel),
        ("wheel round trip", fixture.roundtrip, |w| wheel::oklab_to_wheel(wheel::wheel_to_oklab(w))),
    ] {
        let (error, input) = samples.into_iter().map(|[input, expected]| {
            (wheel::ang_diff(map(input), expected).abs(), input)
        }).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        println!("{name}: maximum {error:.9e} degrees at {input:.12}");
        worst = worst.max(error);
    }
    assert!(worst <= WHEEL_TOLERANCE, "maximum wheel residual {worst:.9e} degrees");
    for [a, b, expected] in fixture.angular_diff {
        close("angular difference", wheel::ang_diff(a, b), expected, 1e-12);
    }
    for (input, expected) in fixture.names {
        assert_eq!(wheel::wheel_name(input), expected);
    }
    for (input, expected) in fixture.channels {
        assert_eq!(analysis::hue_channel(input), expected, "channel at {input}");
    }
}

#[derive(Deserialize)]
struct CoreFixture {
    decode: Vec<[f64; 2]>,
    encode: Vec<[f64; 2]>,
    vectors: Vec<CoreVector>,
    srgb_matrix: [[f64; 3]; 3],
    rec2020_matrix: [[f64; 3]; 3],
    lstar_to_y: Vec<[f64; 2]>,
    ev_between: Vec<[f64; 3]>,
    oklab_hue_to_hsv: Vec<[f64; 4]>,
    circular: Vec<(Vec<f64>, Vec<f64>, f64, f64)>,
}

#[derive(Deserialize)]
struct CoreVector {
    rgb: [f32; 3],
    xyz: [f32; 3],
    lab: [f32; 3],
    inverse_xyz: [f32; 3],
    inverse_rgb: [f32; 3],
    cielab: [f32; 3],
    cielab_d50: [f32; 3],
    lstar: f32,
    lch: [f32; 3],
    linear_srgb: [f32; 3],
    srgb_xyz: [f32; 3],
    inverse_srgb: [f32; 3],
}

#[test]
fn core_matches_python() {
    let fixture: CoreFixture = load("core.json");
    for [input, result] in fixture.decode {
        close("decode", f64::from(colour::srgb_decode(input as f32)), result, 4e-7);
        if input == 0.0 {
            assert_eq!(colour::srgb_decode(input as f32).is_sign_negative(), input.is_sign_negative());
        }
    }
    for [input, result] in fixture.encode {
        close("encode", f64::from(colour::srgb_encode(input as f32)), result, 4e-7);
    }
    for (p, expected) in [
        ([[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]], fixture.srgb_matrix),
        ([[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]], fixture.rec2020_matrix),
    ] {
        let actual = colour::rgb_to_xyz_matrix(p, colour::D65);
        for (actual, expected) in actual.into_iter().flatten().zip(expected.into_iter().flatten()) {
            close("primary matrix", actual, expected, 2e-13);
        }
    }
    for v in fixture.vectors {
        triple("Rec.2020 to XYZ", colour::linear_rec2020_to_xyz(v.rgb), v.xyz, 1e-6);
        triple("XYZ to OKLab", colour::xyz_to_oklab(v.xyz), v.lab, 1e-6);
        triple("Rec.2020 to OKLab", colour::linear_rec2020_to_oklab(v.rgb), v.lab, 1e-6);
        triple("OKLab to XYZ", colour::oklab_to_xyz(v.lab.map(f64::from)), v.inverse_xyz, 5e-7);
        triple("XYZ to Rec.2020", colour::xyz_to_linear_rec2020(v.inverse_xyz), v.inverse_rgb, 1e-6);
        triple("OKLab to Rec.2020", colour::oklab_to_linear_rec2020(v.lab.map(f64::from)), v.inverse_rgb, 1e-6);
        triple("CIELab D65", colour::xyz_to_cielab(v.xyz, colour::D65), v.cielab, 8e-5);
        triple("CIELab D50", colour::xyz_to_cielab(v.xyz, [0.9642, 1.0, 0.8249]), v.cielab_d50, 8e-5);
        close("CIE L*", f64::from(colour::y_to_lstar(v.xyz[1])), f64::from(v.lstar), 2e-5);
        let [l, c, h] = colour::lab_to_lch(v.lab);
        close("OKLCh lightness", f64::from(l), f64::from(v.lch[0]), 1e-7);
        close("OKLCh chroma", f64::from(c), f64::from(v.lch[1]), 1e-7);
        close("OKLCh hue", wheel::ang_diff(f64::from(h), f64::from(v.lch[2])), 0.0, 1e-5);
        triple("linear sRGB to XYZ", colour::linear_srgb_to_xyz(v.linear_srgb), v.srgb_xyz, 1e-6);
        triple("XYZ to linear sRGB", colour::xyz_to_linear_srgb(v.srgb_xyz), v.inverse_srgb, 1e-6);
    }
    for [lstar, expected] in fixture.lstar_to_y {
        close("L* to Y", rules::lstar_to_y(lstar), expected, 2e-15);
    }
    for [a, b, expected] in fixture.ev_between {
        close("EV distance", rules::ev_between(a, b), expected, 2e-14);
    }
    for [h, l, c, expected] in fixture.oklab_hue_to_hsv {
        close("HSV helper", wheel::ang_diff(rules::oklab_hue_to_hsv(h, l, c), expected), 0.0, 1e-4);
    }
    for (h, w, expected_h, expected_r) in fixture.circular {
        let (h, r) = colour::circular_mean_deg(h.into_iter().zip(w));
        close("circular hue", wheel::ang_diff(h.unwrap(), expected_h), 0.0, 2e-13);
        close("circular strength", r, expected_r, 2e-15);
    }
}

#[derive(Deserialize)]
struct Manifest {
    images: Vec<String>,
}

#[derive(Deserialize)]
struct ImageFixture {
    width: usize,
    height: usize,
    rgb: Vec<[f32; 3]>,
    xyz: Vec<[f32; 3]>,
    analysis: Analysis,
    cast_direction: String,
}

fn l1<T: Copy + Into<f64>>(got: &[T], expected: &[T], normalise: bool) -> f64 {
    assert_eq!(got.len(), expected.len());
    let (a, b) = if normalise {
        (got.iter().copied().map(Into::into).sum::<f64>().max(f64::MIN_POSITIVE),
         expected.iter().copied().map(Into::into).sum::<f64>().max(f64::MIN_POSITIVE))
    } else {
        (1.0, 1.0)
    };
    got.iter().zip(expected).map(|(&x, &y)| (x.into() / a - y.into() / b).abs()).sum()
}

fn compare_histograms(actual: &Analysis, expected: &Analysis) -> [f64; 3] {
    [
        l1(&actual.hue_hist, &expected.hue_hist, true),
        l1(&actual.wheel_hist, &expected.wheel_hist, true),
        l1(&actual.probe_weights, &expected.probe_weights, false),
    ]
}

#[test]
fn preview_histograms_match_python() {
    let manifest: Manifest = load("manifest.json");
    assert_eq!(manifest.images.len(), 8);
    let mut failures = Vec::new();
    for name in manifest.images {
        let fixture: ImageFixture = load(&name);
        let actual_rgb = analyse_rgb(&fixture.rgb).unwrap();
        let actual_xyz = analysis::analyse_xyz(fixture.xyz.iter().copied()).unwrap();
        let expected = &fixture.analysis;
        for (input, actual) in [("Rec.2020", actual_rgb), ("XYZ", actual_xyz)] {
            let [hue, wheel, probe] = compare_histograms(&actual, expected);
            println!("{name} {input}: hue L1 {hue:.9e}, wheel L1 {wheel:.9e}, probe L1 {probe:.9e}");
            if [hue, wheel, probe].into_iter().any(|v| v > HISTOGRAM_TOLERANCE) {
                failures.push(format!("{name} {input} histogram L1"));
            }
            if actual.chroma_hist != expected.chroma_hist {
                failures.push(format!("{name} {input} chroma bins"));
            }
            if actual.wheel_hist_count != expected.wheel_hist_count {
                failures.push(format!("{name} {input} wheel counts"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join(", "));
}

#[test]
fn preview_cloud_and_metrics_match_python() {
    let manifest: Manifest = load("manifest.json");
    for name in manifest.images {
        let f: ImageFixture = load(&name);
        assert_eq!(f.rgb.len(), f.width * f.height);
        assert_eq!(f.xyz.len(), f.rgb.len());
        let rgba: Vec<_> = f.rgb.iter().map(|&[r, g, b]| [r, g, b, 0.0]).collect();
        let actual = analyse_rgba(&rgba).unwrap();
        let expected = &f.analysis;
        assert_eq!(actual, analyse_rgb(&f.rgb).unwrap());
        assert_eq!(actual.cloud.len(), expected.cloud.len(), "{name} chromatic gate");
        let mut worst_wheel = 0.0_f64;
        for (point, reference) in actual.cloud.iter().zip(&expected.cloud) {
            assert_eq!(point.pixel_index, reference.pixel_index, "{name} row-major cloud index");
            close(&name, f64::from(point.weight), f64::from(reference.weight), 1e-6);
            close(&name, f64::from(point.chroma), f64::from(reference.chroma), 1e-6);
            close(&name, f64::from(point.lightness), f64::from(reference.lightness), 1e-6);
            // Compare measured OKLab hue before amplification by the wheel's blue fold.
            let h = wheel::wheel_to_oklab(point.wheel_hue);
            let want = wheel::wheel_to_oklab(reference.wheel_hue);
            close(&name, wheel::ang_diff(h, want), 0.0, 0.002);
            worst_wheel = worst_wheel.max(wheel::ang_diff(point.wheel_hue, reference.wheel_hue).abs());
        }
        println!("{name}: cloud wheel maximum {worst_wheel:.9e} degrees (includes RGB conversion)");
        for (got, want) in [
            (actual.chroma_mean, expected.chroma_mean),
            (actual.chroma_p50, expected.chroma_p50),
            (actual.chroma_p90, expected.chroma_p90),
            (actual.chromatic_fraction, expected.chromatic_fraction),
            (actual.hue_concentration, expected.hue_concentration),
            (actual.out_of_srgb_fraction, expected.out_of_srgb_fraction),
        ] {
            close(&name, got, want, 1e-6);
        }
        match (actual.hue_mean_deg, expected.hue_mean_deg) {
            (Some(a), Some(b)) => close(&name, wheel::ang_diff(a, b), 0.0, 0.002),
            (None, None) => (),
            other => panic!("{name} circular mean: {other:?}"),
        }
        for (got, want) in actual.hue_channels.iter().zip(&expected.hue_channels) {
            close(&name, got.fraction, want.fraction, 1e-6);
            close(&name, got.chroma_mean, want.chroma_mean, 1e-6);
            close(&name, got.chroma_p90, want.chroma_p90, 1e-6);
            close(&name, got.lightness_mean, want.lightness_mean, 1e-6);
        }
        for (got, want) in actual.tint.iter().zip(&expected.tint).chain([(&actual.cast, &expected.cast)]) {
            close(&name, got.a, want.a, 1e-6);
            close(&name, got.b, want.b, 1e-6);
            close(&name, got.chroma, want.chroma, 1e-6);
            close(&name, got.fraction, want.fraction, 1e-6);
            if want.chroma >= 0.006 {
                close(&name, wheel::ang_diff(got.hue, want.hue), 0.0, 0.002);
            }
        }
        for (got, want) in actual.cast_by_band.into_iter().flatten().zip(expected.cast_by_band.into_iter().flatten()) {
            close(&name, got, want, 1e-6);
        }
        assert_eq!(analysis::cast_direction(actual.cast.a, actual.cast.b), f.cast_direction, "{name}");
    }
}

#[test]
fn preview_validation() {
    let empty = analyse_rgb(&[]).unwrap();
    assert!(empty.cloud.is_empty());
    assert_eq!(empty.hue_mean_deg, None);
    assert_eq!(empty.probe_weights, vec![0.0; 360]);
    assert_eq!(analyse_rgb(&[[0.0; 3], [f32::NAN, 0.5, 0.0]]),
               Err(AnalysisError { pixel_index: 1 }));
    assert_eq!(analyse_rgba(&[[0.5, 0.5, 0.5, f32::NAN]]).unwrap(),
               analyse_rgb(&[[0.5; 3]]).unwrap());
}

fn read_f32(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    assert_eq!(bytes.len() % 4, 0, "{}", path.display());
    bytes.chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect()
}

#[test]
#[ignore = "reads the archived S2 fixtures, set LX_CHROMA_S2_FIXTURES before running"]
fn archived_s2_probe_histograms() {
    let root = PathBuf::from(env::var_os("LX_CHROMA_S2_FIXTURES").expect("LX_CHROMA_S2_FIXTURES"));
    let mut worst = 0.0_f64;
    for name in ["astronaut", "synthetic_random", "synthetic_bands"] {
        let xyz = read_f32(&root.join(format!("{name}_xyz.f32")));
        assert_eq!(xyz.len() % 3, 0);
        let actual = analysis::analyse_xyz(xyz.chunks_exact(3).map(|v| [v[0], v[1], v[2]])).unwrap();
        let expected: Vec<_> = read_f32(&root.join(format!("{name}_hist.f32")))
            .into_iter().map(f64::from).collect();
        let error = l1(&actual.probe_weights, &expected, false);
        println!("S2 {name}: probe histogram L1 {error:.9e}");
        worst = worst.max(error);
    }
    assert!(worst <= HISTOGRAM_TOLERANCE, "S2 maximum histogram L1 {worst:.9e}");
}

#[test]
#[ignore = "reads the archived S2 fixtures, set LX_CHROMA_S2_FIXTURES before running"]
fn archived_s2_wheel() {
    let root = PathBuf::from(env::var_os("LX_CHROMA_S2_FIXTURES").expect("LX_CHROMA_S2_FIXTURES"));
    let w = read_f32(&root.join("wheel_input.f32"));
    let h = read_f32(&root.join("wheel_oklab.f32"));
    let lch = read_f32(&root.join("colour_oklch.f32"));
    let mapped = read_f32(&root.join("colour_wheel.f32"));
    assert_eq!(w.len(), h.len());
    assert_eq!(lch.len(), mapped.len() * 3);
    let mut forward = 0.0_f64;
    let mut inverse = 0.0_f64;
    // S2 rounded the expected values to f32 before storing them.
    for (input, expected) in w.into_iter().zip(h) {
        let actual = wheel::wheel_to_oklab(f64::from(input)) as f32;
        forward = forward.max(wheel::ang_diff(f64::from(actual), f64::from(expected)).abs());
    }
    for (input, expected) in lch.chunks_exact(3).zip(mapped) {
        let actual = wheel::oklab_to_wheel(f64::from(input[2])) as f32;
        inverse = inverse.max(wheel::ang_diff(f64::from(actual), f64::from(expected)).abs());
    }
    println!("S2 wheel forward {forward:.9e}, inverse {inverse:.9e} degrees");
    assert!(forward <= WHEEL_TOLERANCE && inverse <= WHEEL_TOLERANCE);
}
