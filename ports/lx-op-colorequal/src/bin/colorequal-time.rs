//! Single-threaded `process` times for the default colorequal (guided filter on).
//!
//! The pixel buffer is the Leica q02 fixture repeated to the target size, so the
//! cost is the real loop at that resolution. `roi_scale` is `fit / full width`,
//! which is what the s4 fixtures store (`512/5976` = `0x3daf76eb`).

use std::time::Instant;

use lx_op_colorequal::{commit_params, process, Params, WORK_REC2020};

fn params() -> Params {
    Params {
        threshold: 0.1,
        smoothing_hue: 1.0,
        contrast: 0.0,
        white_level: 1.0,
        chroma_size: 1.5,
        param_size: 1.0,
        use_filter: 1,
        saturation: [1.0; 8],
        hue: [0.0; 8],
        brightness: [1.0; 8],
        hue_shift: 0.0,
    }
}

fn tile(seed: &[f32], w: i32, h: i32) -> Vec<f32> {
    let sw = 512usize;
    let n = (w as usize) * (h as usize);
    let mut out = vec![0.0f32; n * 4];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let sx = x % sw;
            let sy = y % 341;
            let s = (sy * sw + sx) * 4;
            let d = (y * w as usize + x) * 4;
            out[d..d + 4].copy_from_slice(&seed[s..s + 4]);
        }
    }
    out
}

fn median_ms(samples: &mut [f64]) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[samples.len() / 2]
}

fn time_one(label: &str, w: i32, h: i32, scale: f32, seed: &[f32], runs: usize) {
    let data = commit_params(&params(), Some(&WORK_REC2020));
    let input = tile(seed, w, h);
    let mut output = vec![0.0f32; input.len()];
    assert!(process(&data, Some(&WORK_REC2020), &input, &mut output, w, h, scale, false));
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let t = Instant::now();
        assert!(process(&data, Some(&WORK_REC2020), &input, &mut output, w, h, scale, false));
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let med = median_ms(&mut samples);
    println!("{label}\t{w}x{h}\tscale={scale:.6}\tmedian={med:.1} ms\truns={samples:?}");
}

fn main() {
    let seed = std::fs::read(r"C:\Dev\LUMINEXIS\ports\fixtures\colorequal\leica_m10__q02_defaults_nofilter.in.f32")
        .expect("fixture");
    let seed: Vec<f32> = seed.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let leica_full = (5976, 3984);
    let nikon_full = (6064, 4040);
    // P4-08 preview was 1600×1069. Nikon's 3:2 fit at width 1600 is 1600×1066.
    time_one("leica fit1600", 1600, 1069, 1600.0 / leica_full.0 as f32, &seed, 5);
    time_one("nikon fit1600", 1600, 1066, 1600.0 / nikon_full.0 as f32, &seed, 5);
    time_one("leica full", leica_full.0, leica_full.1, 1.0, &seed, 3);
    time_one("nikon full", nikon_full.0, nikon_full.1, 1.0, &seed, 3);
}
