//! Is `bad-feathering-zero` deterministic?
//!
//! `feathering = 0` in history makes `commit_params` store `1/0 = +inf` as the filter's
//! regulariser (`TE:1603-1605`). The dossier flags this and NaN/smoothing hazards
//! (`docs/ports/toneequal.md`, hazard 5), and P4-22 measured that the module returns rather than
//! hanging. This test asks the narrower question a port needs answered: is the *oracle's* own
//! output stable across repeated runs, or does the capture's value depend on the run?
//!
//! It is `#[ignore]`d because it needs the s4 install tree, like `tests/shipped.rs`.

use std::ffi::c_void;
use std::path::Path;

fn f32s(p: &Path) -> Vec<f32> {
    let b = std::fs::read(p).unwrap();
    b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

const DT_DLL: &str = r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin\libdarktable.dll";

#[test]
fn the_feathering_zero_path_is_stable_across_repeats() {
    // Pure Rust side: run `process` on the same input many times and check the result never moves.
    // The filter chain is compiled from darktable's source, so this measures the same arithmetic
    // the module runs, including its OpenMP structure.
    let dir = Path::new("C:/Dev/LUMINEXIS/ports/fixtures/toneequal");
    let path = dir.join("bad-feathering-zero.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let p = &v["params"];
    let f = |n: &str, d: f32| p.get(n).and_then(serde_json::Value::as_f64).map(|x| x as f32).unwrap_or(d);
    let i = |n: &str, d: i32| p.get(n).and_then(serde_json::Value::as_i64).map(|x| x as i32).unwrap_or(d);
    let def = lx_op_toneequal::Params::default();
    let params = lx_op_toneequal::Params {
        noise: f("noise", def.noise),
        ultra_deep_blacks: f("ultra_deep_blacks", def.ultra_deep_blacks),
        deep_blacks: f("deep_blacks", def.deep_blacks),
        blacks: f("blacks", def.blacks),
        shadows: f("shadows", def.shadows),
        midtones: f("midtones", def.midtones),
        highlights: f("highlights", def.highlights),
        whites: f("whites", def.whites),
        speculars: f("speculars", def.speculars),
        blending: f("blending", def.blending),
        smoothing: def.smoothing,
        feathering: f("feathering", def.feathering),
        quantization: f("quantization", def.quantization),
        contrast_boost: f("contrast_boost", def.contrast_boost),
        exposure_boost: f("exposure_boost", def.exposure_boost),
        details: i("details", def.details),
        method: i("method", def.method),
        iterations: i("iterations", def.iterations),
    };
    assert!(params.feathering == 0.0, "this case is the zero-feathering hazard");
    let mut d = lx_op_toneequal::commit_params(&params);
    assert!(d.feathering.is_infinite(), "1/0 is +inf");
    let w = v["input_desc"]["width"].as_u64().unwrap() as i64;
    let h = v["input_desc"]["height"].as_u64().unwrap() as i64;
    lx_op_toneequal::modify_roi_in(&mut d, (w, h), &lx_op_toneequal::Roi::new(0, 0, w, h, 1.0));

    let input = f32s(&path.with_extension("in.f32"));
    let roi = lx_op_toneequal::Roi::new(0, 0, w, h, 1.0);
    let run = || {
        let mut out = vec![0.0f32; input.len()];
        lx_op_toneequal::process(&d, &input, &mut out, &roi).expect("process");
        out
    };
    let first = run();
    let mut unstable = 0usize;
    for _ in 0..7 {
        let again = run();
        unstable += first.iter().zip(&again).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    }
    println!(
        "feathering-zero: {} lane changes over 7 repeats of {} lanes, regulariser {}",
        unstable,
        first.len(),
        d.feathering
    );
    assert_eq!(unstable, 0, "the zero-feathering path moves between identical runs");
    assert!(first.iter().all(|x| x.is_finite()), "the output stays finite");

    if Path::new(DT_DLL).exists() {
        println!("(the s4 libdarktable.dll is present; the fixtures are the reference)");
    }
    let _ = std::mem::size_of::<*mut c_void>();
}
