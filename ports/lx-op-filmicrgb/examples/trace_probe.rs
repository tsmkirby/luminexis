include!("../tests/oracle.rs");
fn main() {
    use lx_op_filmicrgb::{
        color::{prepare_matrices, rgb_to_ych},
        pixels::debug_v5_pixel,
    };
    let args: Vec<_> = std::env::args().collect();
    let name = &args[1];
    let pixel: usize = args[2].parse().unwrap();
    let meta = PathBuf::from(FIXTURES).join(format!("{name}.json"));
    let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
    let d = commit_params(&params(&v["params"]));
    let input = read_f32(&meta.with_extension("in.f32"));
    let work = work_profile(&v["working_profile_enum"]);
    let output = out_profile(&v["output_profile_enum"]);
    let px: [f32; 4] = input[pixel * 4..pixel * 4 + 4].try_into().unwrap();
    let black = d.spline.y[0].powf(d.output_power);
    let white = d.spline.y[4].powf(d.output_power);
    let (mix, orig, naive, norm) =
        debug_v5_pixel(&d, work.as_ref(), output.as_ref(), &px, black, white);
    let m = prepare_matrices(work.as_ref(), output.as_ref());
    let final_ych = rgb_to_ych(&mix, &m.input_matrix_trans);
    let mut actual = input.clone();
    let w = v["w"].as_u64().unwrap() as usize;
    let h = v["h"].as_u64().unwrap() as usize;
    let ctx = lx_op_filmicrgb::pixels::Ctx {
        roi_width: w,
        roi_height: h,
        roi_scale: num_or(&v, "roi_scale", 1.),
        iscale: num_or(&v, "iscale", 1.),
        buf_w: v["full_buffer_wh"][0].as_u64().unwrap_or(w as u64) as u32,
        buf_h: v["full_buffer_wh"][1].as_u64().unwrap_or(h as u64) as u32,
        fast_pipe: v["fast_pipe"].as_bool().unwrap_or(false),
        work: work.as_ref(),
        export: output.as_ref(),
    };
    lx_op_filmicrgb::pixels::process(&d, &ctx, &input, w * h, &mut actual);
    let expected = read_f32(&meta.with_extension("out.f32"));
    for k in (0..w * h)
        .filter(|k| (0..3).any(|c| actual[4 * k + c].to_bits() != expected[4 * k + c].to_bits()))
        .take(12)
    {
        println!(
            "pixel {k}: in {:?} exp {:08x?} act {:08x?}",
            &input[4 * k..4 * k + 3],
            expected[4 * k..4 * k + 3]
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>(),
            actual[4 * k..4 * k + 3]
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>()
        );
    }
    let trace = read_f32(&PathBuf::from(format!("cref/{name}.trace.bin")));
    for (stage, p) in [(3, naive), (4, norm), (5, mix), (6, orig), (7, final_ych)] {
        println!(
            "stage {stage} Rust {:?} C {:?}",
            p.map(f32::to_bits),
            trace[stage * 4..stage * 4 + 4]
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>()
        );
    }
}
