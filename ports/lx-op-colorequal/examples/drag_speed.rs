//! Time of one Mixer drag step at Fit size: plain, and with the kept work.
use lx_op_colorequal::{commit_single_thread_reference, process_preview, process_in, process_kept, Params, Work, WORK_REC2020};
use std::time::Instant;

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn main() {
    let arg = |i: usize, default: usize| std::env::args().nth(i).map_or(default, |v| v.parse().unwrap());
    let (w, h, steps) = (arg(1, 1169), arg(2, 782), arg(3, 60));
    let mut seed = 7u32;
    let input: Vec<f32> = (0..w * h).flat_map(|k| {
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let noise = 0.02 * (seed as f32 / u32::MAX as f32);
        let (x, y) = ((k % w) as f32 / w as f32, (k / w) as f32 / h as f32);
        [0.05 + 0.6 * x + noise, 0.1 + 0.3 * y, 0.5 - 0.4 * x * y + noise, 1.0]
    }).collect();
    let mut params = Params {
        threshold: 0.1, smoothing_hue: 1.0, contrast: 0.0, white_level: 1.0, chroma_size: 1.5, param_size: 1.0,
        use_filter: 1, saturation: [1.0; 8], hue: [0.0; 8], brightness: [1.0; 8], hue_shift: 0.0,
    };
    let profile = Some(&WORK_REC2020);
    let scale = w as f32 / 6032.0;
    let mut output = vec![0.0f32; input.len()];
    for (name, keep) in [("whole step", 0), ("strips step", 2), ("drag step", 1)] {
        let (mut kept, mut work) = (None, Work::default());
        let (mut commits, mut runs) = (Vec::new(), Vec::new());
        for step in 0..steps {
            params.brightness[5] = 0.7 + 0.005 * step as f32;
            let start = Instant::now();
            let data = commit_single_thread_reference(&params, profile);
            commits.push(start.elapsed().as_secs_f64() * 1e3);
            let start = Instant::now();
            if keep == 1 {
                process_kept(&data, profile, &input, &mut output, w as i32, h as i32, scale, false, &mut kept, &mut work);
            } else if keep == 2 {
                process_preview(&data, profile, &input, &mut output, w as i32, h as i32, scale, false, &mut work);
            } else {
                process_in(&data, profile, &input, &mut output, w as i32, h as i32, scale, false, &mut work);
            }
            runs.push(start.elapsed().as_secs_f64() * 1e3);
        }
        println!("{name} {w}x{h}: commit {:.2} ms, process {:.2} ms", median(commits), median(runs));
    }
}
