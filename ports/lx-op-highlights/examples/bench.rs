use lx_op_highlights::opposed::OpposedCache;
use lx_op_highlights::{mode, process, Ctx, Data, Params, Roi};
use std::time::{Duration, Instant};

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let source = root.join("ports/fixtures/highlights/canon_r6__corpus-canon-r6.in.f32");
    let bytes = std::fs::read(&source).expect("read Canon R6 corpus fixture");
    let samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()) * 65535.0).collect();
    assert!(!samples.is_empty());

    let (w, h) = (6000usize, 4000usize);
    let roi = Roi::new(0, 0, w as i64, h as i64);
    let mut input = vec![0.0; w * h];
    for (i, value) in input.iter_mut().enumerate() { *value = samples[i % samples.len()]; }
    assert!(input.iter().any(|v| *v > 0.987), "scaled corpus input did not clip");
    let ctx = Ctx::mosaic(0x94949494);

    for (name, selected_mode) in [("clip",mode::CLIP),("opposed",mode::OPPOSED),("lch",mode::LCH),
        ("inpaint",mode::INPAINT),("segments",mode::SEGMENTS),("laplacian",mode::LAPLACIAN)] {
        let params = Params { mode: selected_mode, recovery: 5, strength: 0.8, iterations: 30, scales: 6, ..Params::default() };
        let d = Data { params };
        for (pool, setting) in [("pooled",None), ("LX_THREADS=1",Some("1"))] {
            match setting { Some(v) => std::env::set_var("LX_THREADS",v), None => std::env::remove_var("LX_THREADS") }
            let run = || {
                let mut output = vec![0.0; w*h];
                let start = Instant::now();
                process(&d,&ctx,&mut OpposedCache::cold(),&roi,&input,&roi,&mut output).unwrap();
                let elapsed = start.elapsed();
                std::hint::black_box(output);
                elapsed
            };
            let _ = run();
            let mut times: Vec<Duration> = (0..5).map(|_| run()).collect();
            times.sort_unstable();
            println!("{name:10} {pool:12} p50={:.3}s min={:.3}s",times[2].as_secs_f64(),times[0].as_secs_f64());
        }
    }
    std::env::remove_var("LX_THREADS");
}
