//! Time of the preview walk on a repeated camera picture.
//! `mixer_speed <width> <height> <scale> [rounds] [whole | flat]`: `whole` takes the
//! original walk, `flat` gives the upper half one colour like a clipped sky.
use lx_op_colorequal::{commit_single_thread_reference, process_in, process_preview, Params, Work, WORK_REC2020};
use std::time::Instant;

fn main() {
    let arg = |i: usize| std::env::args().nth(i);
    let (w, h): (usize, usize) = (arg(1).unwrap().parse().unwrap(), arg(2).unwrap().parse().unwrap());
    let scale: f32 = arg(3).unwrap().parse().unwrap();
    let rounds: usize = arg(4).map_or(9, |v| v.parse().unwrap());
    let whole = arg(5).as_deref() == Some("whole");
    let flat = if arg(5).as_deref() == Some("flat") { h / 2 } else { 0 };
    let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/colorequal/leica_m10__q01_defaults_filter.in.f32")).unwrap();
    let seed: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let mut input = vec![0f32; w * h * 4];
    for (k, pixel) in input.chunks_exact_mut(4).enumerate() {
        pixel.copy_from_slice(&seed[4 * ((k / w % 341) * 512 + k % w % 512)..][..4]);
        if k / w < flat { pixel[..3].copy_from_slice(&[1.02, 0.99, 0.97]); }
    }
    let mut p = Params {
        threshold: 0.024, smoothing_hue: 1., contrast: 0., white_level: 1., chroma_size: 1.5, param_size: 1.,
        use_filter: 1, saturation: [1.; 8], hue: [0.; 8], brightness: [1.; 8], hue_shift: 0.,
    };
    p.saturation[0] = 1.4;
    p.brightness[5] = 0.7;
    let data = commit_single_thread_reference(&p, Some(&WORK_REC2020));
    let (mut work, mut out) = (Work::default(), vec![0f32; input.len()]);
    let mut times = Vec::new();
    for _ in 0..rounds + 1 {
        let start = Instant::now();
        let run = if whole { process_in } else { process_preview };
        assert!(run(&data, Some(&WORK_REC2020), &input, &mut out, w as i32, h as i32, scale, false, &mut work));
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    times.remove(0);
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let threads = std::env::var("LX_THREADS").unwrap_or_default();
    println!("{w}x{h} scale {scale} threads {threads}: median {median:.1} ms, best {:.1}, {:.1} ns per pixel and thread",
        times[0], median * 1e6 / (w * h) as f64 * threads.parse().unwrap_or(1.));
}
