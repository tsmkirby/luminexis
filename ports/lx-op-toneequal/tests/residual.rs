//! How does the zero-feathering residual depend on the OpenMP team size?
//!
//! `feathering = 0` makes the committed regulariser `+inf` (`TE:1603-1605`), and the dossier lists
//! that as a hazard to be measured rather than inferred (`docs/ports/toneequal.md`, hazard 5).
//!
//! The capture stores one output for one thread count. The EIGF path is compiled from darktable's
//! own sources with its own `DT_OMP_FOR`, so the team size is a free variable here and this probe
//! reports the residual per size. It exists to answer one question for the result file: is the
//! residual a fixed set of lanes, or does it move with the thread count (i.e. is the oracle's own
//! value thread-dependent at this parameter set)?

use std::path::Path;

fn f32s(p: &Path) -> Vec<f32> {
    let b = std::fs::read(p).unwrap();
    b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

fn case() -> (lx_op_toneequal::Data, Vec<f32>, Vec<f32>, usize, usize) {
    let dir = Path::new("C:/Dev/LUMINEXIS/ports/fixtures/toneequal");
    let path = dir.join("bad-feathering-zero.json");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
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
    let mut d = lx_op_toneequal::commit_params(&params);
    let w = v["input_desc"]["width"].as_u64().unwrap() as usize;
    let h = v["input_desc"]["height"].as_u64().unwrap() as usize;
    lx_op_toneequal::modify_roi_in(
        &mut d,
        (w as i64, h as i64),
        &lx_op_toneequal::Roi::new(0, 0, w as i64, h as i64, 1.0),
    );
    (d, f32s(&path.with_extension("in.f32")), f32s(&path.with_extension("out.f32")), w, h)
}

#[test]
fn the_zero_feathering_residual_per_lane() {
    let (d, input, want, w, h) = case();
    let roi = lx_op_toneequal::Roi::new(0, 0, w as i64, h as i64, 1.0);
    let mut got = vec![0.0f32; input.len()];
    lx_op_toneequal::process(&d, &input, &mut got, &roi).expect("process");
    let mut lanes: Vec<(usize, usize, f32, f32)> = Vec::new();
    for k in 0..got.len() {
        if got[k].to_bits() != want[k].to_bits() {
            lanes.push((k / 4, k % 4, got[k], want[k]));
        }
    }
    println!(
        "{} of {} lanes differ; OMP_NUM_THREADS={:?}",
        lanes.len(),
        got.len(),
        std::env::var("OMP_NUM_THREADS").ok()
    );
    for (px, ch, g, e) in &lanes {
        let inv = input[px * 4 + ch];
        println!(
            "  pixel {px} (row {}, col {}) ch{ch}: in {inv:e} actual {g:e} expected {e:e} \
             | relative {:.3e}",
            px / w,
            px % w,
            ((g - e) / e.max(1e-30)).abs()
        );
    }
    assert!(d.feathering.is_infinite(), "1/0 is +inf");
}
