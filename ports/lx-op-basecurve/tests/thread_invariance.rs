//! The worker schedule may change, but every fixture's f32 output must stay exact.

use lx_op_basecurve::{commit_params, process, rec2020_profile, Node, Params, MAXNODES};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/basecurve")
}

fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

fn params(v: &Value) -> Params {
    let mut p = Params::default();
    for ch in 0..3 {
        p.basecurve_nodes[ch] = v[format!("basecurve_nodes[{ch}]")].as_i64().unwrap_or(0) as i32;
        p.basecurve_type[ch] = v[format!("basecurve_type[{ch}]")].as_i64().unwrap_or(0) as i32;
        for k in 0..MAXNODES {
            p.basecurve[ch][k] = Node {
                x: v.get(format!("basecurve[{ch}][{k}].x")).map(fnum).unwrap_or(0.0),
                y: v.get(format!("basecurve[{ch}][{k}].y")).map(fnum).unwrap_or(0.0),
            };
        }
    }
    p.exposure_fusion = v["exposure_fusion"].as_i64().unwrap() as i32;
    p.exposure_stops = fnum(&v["exposure_stops"]);
    p.exposure_bias = fnum(&v["exposure_bias"]);
    p.preserve_colors = v["preserve_colors"].as_i64().unwrap() as i32;
    p
}

fn read_f32(p: &Path) -> Vec<f32> {
    fs::read(p).unwrap().chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

fn fixtures() -> Vec<(String, PathBuf)> {
    let mut out = fs::read_dir(fixtures_dir()).unwrap().map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().to_string(), p)).collect::<Vec<_>>();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn every_fixture_is_bit_invariant_between_serial_and_pooled() {
    let fixtures = fixtures();
    assert_eq!(fixtures.len(), 74);
    let profile = rec2020_profile();

    // Keep both modes in this one test: LX_THREADS is process-wide, and the
    // serial override is checked at every lx-par call even after pool creation.
    for (stem, meta) in fixtures {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let d = commit_params(&params(&v["params"]));
        let w = v["w"].as_u64().unwrap() as usize;
        let h = v["h"].as_u64().unwrap() as usize;
        let input = read_f32(&meta.with_extension("in.f32"));
        let mut serial = vec![0.0f32; input.len()];
        let mut pooled = vec![0.0f32; input.len()];

        std::env::set_var("LX_THREADS", "1");
        process(
            &d,
            &input,
            w,
            h,
            fnum(&v["roi_scale"]),
            fnum(&v["iscale"]),
            Some(&profile),
            &mut serial,
        );
        std::env::remove_var("LX_THREADS");
        process(
            &d,
            &input,
            w,
            h,
            fnum(&v["roi_scale"]),
            fnum(&v["iscale"]),
            Some(&profile),
            &mut pooled,
        );

        let serial_bits: Vec<u32> = serial.iter().map(|x| x.to_bits()).collect();
        let pooled_bits: Vec<u32> = pooled.iter().map(|x| x.to_bits()).collect();
        assert_eq!(serial_bits, pooled_bits, "thread-dependent output in {stem}");
    }
    std::env::remove_var("LX_THREADS");
}
