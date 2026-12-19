include!("../tests/oracle.rs");

fn main() {
    use lx_op_filmicrgb::pixels::{process, Ctx};
    use std::time::Instant;
    let args: Vec<_> = std::env::args().collect();
    let stem = args
        .get(1)
        .map(String::as_str)
        .unwrap_or("leica_m10__enable_highlight_reconstruction-1_full");
    let meta = PathBuf::from(FIXTURES).join(format!("{stem}.json"));
    let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
    let mut data = commit_params(&params(&v["params"]));
    if args.iter().any(|arg| arg == "--no-recon") {
        data.enable_highlight_reconstruction = 0;
    }
    let input = read_f32(&meta.with_extension("in.f32"));
    let w = v["w"].as_u64().unwrap() as usize;
    let h = v["h"].as_u64().unwrap() as usize;
    let work = work_profile(&v["working_profile_enum"]);
    let export = out_profile(&v["output_profile_enum"]);
    let (buf_w, buf_h) = match v.get("full_buffer_wh").and_then(Value::as_array) {
        Some(a) => (a[0].as_u64().unwrap() as u32, a[1].as_u64().unwrap() as u32),
        None => (w as u32, h as u32),
    };
    let ctx = Ctx {
        roi_width: w,
        roi_height: h,
        roi_scale: num_or(&v, "roi_scale", 1.0),
        iscale: num_or(&v, "iscale", 1.0),
        buf_w,
        buf_h,
        fast_pipe: v.get("fast_pipe").and_then(Value::as_bool).unwrap_or(false),
        work: work.as_ref(),
        export: export.as_ref(),
    };
    println!(
        "fixture={stem} size={w}x{h} workers={} reconstruction={} LX_THREADS={:?}",
        lx_op_filmicrgb::kernel_threads(),
        data.enable_highlight_reconstruction,
        std::env::var("LX_THREADS").ok()
    );
    for run in 0..6 {
        let mut output = input.clone();
        let start = Instant::now();
        process(&data, &ctx, &input, w * h, &mut output);
        println!("run {run}: {:.3} ms", start.elapsed().as_secs_f64() * 1e3);
    }
}
