//! Full-resolution timing for `lx-op-gamma`, printed for `docs/tasks/P4-40-result.md`.
//!
//! `docs/bench/BASELINE.md` table B has no row for gamma: it covers exposure, sharpen, colorbalancergb,
//! colorequal, sigmoid, colorin, demosaic, highlights and channelmixerrgb. Gamma is a hidden module on
//! the display path, so darktable's own `-d perf` figure for it is not in the table and there is no
//! "best" to compare against. This test prints the two thread modes so the number in the result file is
//! reproducible rather than quoted.
//!
//! The geometry is the full-res Leica M10 frame table B uses (5976x3984), which is also the buffer a
//! preview render hands the display encoder at scale 1.

#![allow(clippy::chunks_exact_to_as_chunks)]

use lx_op_gamma::{display, process, ChannelDisplay, Ctx, Roi};

const W: usize = 5976;
const H: usize = 3984;

#[test]
fn full_resolution_timing() {
    // A ramp that crosses every value class, so the branch predictor is not flattered by a constant.
    let mut input = vec![0.0f32; W * H * 4];
    for (k, p) in input.chunks_exact_mut(4).enumerate() {        let t = (k % 4096) as f32 / 4096.0;
        p[0] = t;
        p[1] = 1.0 - t;
        p[2] = 0.003_130_8;
        p[3] = 1.0;
    }
    let roi = Roi::new(W as i32, H as i32);
    let mut output = vec![0u8; W * H * 4];

    println!("gamma, full resolution {W}x{H} RGBA -> BGR bytes (ms; median of 5 per mode per branch)");
    println!("{:>26} {:>12} {:>12} {:>8}", "branch", "1 thread", "pool", "ratio");

    let cases = [
        ("bytes", 0i32, ChannelDisplay::Monochrome, 0.3f32),
        ("mask", display::MASK, ChannelDisplay::Monochrome, 0.3),
        (
            "channel monochrome",
            display::CHANNEL | display::OUTPUT | display::channel::R,
            ChannelDisplay::Monochrome,
            0.3,
        ),
        (
            "channel false colour",
            display::CHANNEL | display::OUTPUT | display::channel::B,
            ChannelDisplay::FalseColor,
            0.3,
        ),
        (
            "channel HSL hue",
            display::CHANNEL | display::OUTPUT | display::channel::HSL_H,
            ChannelDisplay::FalseColor,
            0.3,
        ),
        (
            "channel Jz hue",
            display::CHANNEL | display::OUTPUT | display::channel::JZ_HZ,
            ChannelDisplay::FalseColor,
            0.3,
        ),
    ];
    for (name, flags, pref, mix) in cases {
        let c = Ctx { mask_display: flags, channel_display: pref, mask_mix: mix };
        let mut time = |threads: &str| -> f64 {
            std::env::set_var("LX_THREADS", threads);
            let mut times = Vec::with_capacity(5);
            for _ in 0..5 {
                let t0 = std::time::Instant::now();
                process(&input, &roi, 4, &mut output, &roi, &c).unwrap();
                times.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(|a, b| a.partial_cmp(b).unwrap());
            times[times.len() / 2]
        };
        let one = time("1");
        let many = time("0");
        println!("{name:>26} {one:>12.1} {many:>12.1} {:>8.2}", one / many);
    }

    std::env::remove_var("LX_THREADS");
}
