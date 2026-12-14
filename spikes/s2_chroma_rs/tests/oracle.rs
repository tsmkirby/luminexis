use chroma_core::{colour, harmony, histogram, lut, wheel::Wheel};
use std::{fs, path::PathBuf};
fn fixture(name: &str) -> Vec<f32> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(format!("{name}.f32"));
    let b = fs::read(p)
        .unwrap_or_else(|e| panic!("missing oracle fixture {}: {e}; run export_oracle.py", name));
    assert_eq!(b.len() % 4, 0);
    b.chunks_exact(4)
        .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
        .collect()
}
fn maxerr(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}
#[test]
fn colour_transforms_match_python_oracle() {
    let rgb = fixture("colour_srgb");
    let lin = fixture("colour_linear");
    let xyz = fixture("colour_xyz");
    let lab = fixture("colour_oklab");
    let mut a = Vec::new();
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for p in rgb.chunks_exact(3) {
        let v = [p[0], p[1], p[2]];
        a.extend(colour::srgb_decode(v));
        x.extend(colour::linear_to_xyz(colour::srgb_decode(v)));
        y.extend(colour::srgb_to_oklab(v));
    }
    assert!(
        maxerr(&a, &lin) <= 1e-5,
        "linear max error {}",
        maxerr(&a, &lin)
    );
    assert!(
        maxerr(&x, &xyz) <= 1e-5,
        "XYZ max error {}",
        maxerr(&x, &xyz)
    );
    assert!(
        maxerr(&y, &lab) <= 1e-5,
        "OKLab max error {}",
        maxerr(&y, &lab)
    );
}
#[test]
fn wheel_matches_oracle() {
    let wheel = Wheel::new();
    let inp = fixture("wheel_input");
    let expected = fixture("wheel_oklab");
    let round = fixture("wheel_roundtrip");
    let mut got = Vec::new();
    let mut back = Vec::new();
    for &x in &inp {
        let h = wheel.wheel_to_oklab(x as f64);
        got.push(h as f32);
        back.push(wheel.oklab_to_wheel(h) as f32)
    }
    assert!(maxerr(&got, &expected) <= 1e-5, "wheel max error {} (tightened from 0.01: the histogram bins react to 1e-4 degrees)", maxerr(&got, &expected));
    assert!(maxerr(&back, &round) <= 0.01);
}
#[test]
fn histogram_and_fit_match_oracle() {
    let wheel = Wheel::new();
    for name in ["astronaut", "synthetic_random", "synthetic_bands"] {
        let f = fixture(&format!("{name}_xyz"));
        let xyz = f
            .chunks_exact(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>();
        let expected = fixture(&format!("{name}_hist"));
        let got = histogram::normalized_wheel(&xyz, &wheel);
        let l1: f64 = got
            .iter()
            .zip(expected)
            .map(|(a, b)| (*a - b as f64).abs())
            .sum();
        assert!(l1 <= 1e-6, "{name} histogram L1 {l1}");
        if name == "astronaut" {
            let fits = harmony::fit(&got);
            let exp = fixture("astronaut_fits");
            let names = [
                "analogous",
                "complementary",
                "split_complementary",
                "square",
                "tetradic",
                "triadic",
            ];
            for i in 0..6 {
                let row = i * 2;
                let t = harmony::NAMES.iter().position(|x| *x == names[i]).unwrap();
                assert!(
                    (fits[t].0 - exp[row] as f64).abs() <= 0.05,
                    "{} score",
                    names[i]
                );
                assert!(
                    (fits[t].1 - exp[row + 1] as f64).abs() <= 0.5,
                    "{} rotation",
                    names[i]
                );
            }
        }
    }
}
#[test]
fn lut_apply_matches_oracle() {
    for key in [
        "look_neg_agfa_ultra_color_100",
        "look_neg_agfa_ultra_color_100_2",
    ] {
        let lf = fixture(&format!("{key}_lut"));
        assert_eq!(lf.len(), 17 * 17 * 17 * 3);
        let mut cube = [[[[0.0f32; 3]; 17]; 17]; 17];
        let mut n = 0;
        for r in 0..17 {
            for g in 0..17 {
                for b in 0..17 {
                    cube[r][g][b] = [lf[n], lf[n + 1], lf[n + 2]];
                    n += 3;
                }
            }
        }
        let src = fixture("lut_test_image");
        for s in ["1.0", "0.5"] {
            let expected = fixture(&format!("{key}_s{s}"));
            let mut got = Vec::with_capacity(src.len());
            for p in src.chunks_exact(3) {
                got.extend(lut::apply(
                    [p[0], p[1], p[2]],
                    lut::trilinear([p[0], p[1], p[2]], &cube),
                    s.parse().unwrap(),
                    true,
                ));
            }
            assert!(
                maxerr(&got, &expected) <= 1.0 / 255.0,
                "{key} strength {s}, error {}",
                maxerr(&got, &expected)
            );
        }
    }
}














/// Fit scores and rotations checked on their own (same tolerances: score 0.05, rotation 0.5 degrees), for all three
/// images, so the downstream result is measured even while the stricter histogram L1 check still fails.
#[test]
fn fits_match_oracle_independently() {
    let wheel = Wheel::new();
    let names = ["analogous", "complementary", "split_complementary", "square", "tetradic", "triadic"];
    let mut worst = (0.0f64, 0.0f64);
    for name in ["astronaut", "synthetic_random", "synthetic_bands"] {
        let xyz = fixture(&format!("{name}_xyz")).chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>();
        let got = harmony::fit(&histogram::normalized_wheel(&xyz, &wheel));
        let exp = fixture(&format!("{name}_fits"));
        for (i, n) in names.iter().enumerate() {
            let t = harmony::NAMES.iter().position(|x| x == n).unwrap();
            let ds = (got[t].0 - exp[2 * i] as f64).abs();
            let dr = ((got[t].1 - exp[2 * i + 1] as f64 + 180.0).rem_euclid(360.0) - 180.0).abs();
            worst = (worst.0.max(ds), worst.1.max(dr));
            assert!(ds <= 0.05, "{name} {n} score diff {ds}");
            assert!(dr <= 0.5, "{name} {n} rotation diff {dr}");
        }
    }
    println!("worst fit score diff {:.5}, worst rotation diff {:.3} deg", worst.0, worst.1);
}
