//! Every filmic fixture must be bit-identical between serial and pooled execution.
//! The fixture helpers are shared with the oracle gate.

#[path = "oracle.rs"]
mod oracle;

use lx_op_filmicrgb::{
    commit_params,
    pixels::{process, Ctx},
};
use serde_json::Value;
use std::fs;

fn render(threads: Option<&str>) -> Vec<(String, Vec<u32>)> {
    match threads {
        Some(value) => std::env::set_var("LX_THREADS", value),
        None => std::env::remove_var("LX_THREADS"),
    }

    oracle::meta_paths()
        .into_iter()
        .map(|meta| {
            let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
            let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
            let data = commit_params(&oracle::params(&v["params"]));
            let input = oracle::read_f32(&meta.with_extension("in.f32"));
            let w = v["w"].as_u64().unwrap() as usize;
            let h = v["h"].as_u64().unwrap() as usize;
            let work = oracle::work_profile(&v["working_profile_enum"]);
            let export = oracle::out_profile(&v["output_profile_enum"]);
            let (buf_w, buf_h) = match v.get("full_buffer_wh").and_then(Value::as_array) {
                Some(a) => (a[0].as_u64().unwrap() as u32, a[1].as_u64().unwrap() as u32),
                None => (w as u32, h as u32),
            };
            let ctx = Ctx {
                roi_width: w,
                roi_height: h,
                roi_scale: oracle::num_or(&v, "roi_scale", 1.0),
                iscale: oracle::num_or(&v, "iscale", 1.0),
                buf_w,
                buf_h,
                fast_pipe: v.get("fast_pipe").and_then(Value::as_bool).unwrap_or(false),
                work: work.as_ref(),
                export: export.as_ref(),
            };
            let mut output = input.clone();
            process(&data, &ctx, &input, w * h, &mut output);
            (stem, output.into_iter().map(f32::to_bits).collect())
        })
        .collect()
}

#[test]
fn all_fixture_outputs_are_thread_invariant() {
    let serial = render(Some("1"));
    let pooled = render(None);
    assert_eq!(serial.len(), 197);
    assert_eq!(pooled.len(), serial.len());
    for ((serial_name, serial_bits), (pooled_name, pooled_bits)) in serial.iter().zip(&pooled) {
        assert_eq!(serial_name, pooled_name);
        assert_eq!(
            serial_bits, pooled_bits,
            "thread-dependent output in {serial_name}"
        );
    }
    std::env::remove_var("LX_THREADS");
}
