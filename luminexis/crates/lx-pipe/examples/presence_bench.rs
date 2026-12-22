//! Matched synthetic inputs for tools/module_oracle/p534_capture.py --bench-size.

use std::time::Instant;

use lx_pipe::gpu::{Core, GpuPipe};

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [module, size] = args.as_slice() else {
        panic!("usage: presence_bench atrous|bilat|hazeremoval fit|full");
    };
    let (width, height) = match size.as_str() {
        "fit" => (1169, 782),
        "full" => (6016, 4016),
        _ => panic!("unknown size {size}"),
    };
    let scale = width as f32 / 6016.0;
    let input: Vec<_> = (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                let (x, y) = (x % 64, y % 64);
                let detail = (x * y) % 13;
                if module == "hazeremoval" {
                    [
                        (16 + x + detail) as f32 / 128.0,
                        (12 + y + x % 7) as f32 / 128.0,
                        (18 + (x + y) % 31) as f32 / 128.0,
                        0.0,
                    ]
                } else {
                    [
                        12.0 + x as f32 / 2.0 + y as f32 / 8.0 + detail as f32 / 4.0,
                        x as f32 / 4.0 - 4.0,
                        y as f32 / 4.0 - 6.0,
                        0.0,
                    ]
                }
            })
        })
        .collect();
    let mut pipe = GpuPipe::with_core(Core::headless_vulkan().unwrap()).unwrap();
    let mut texture = lx_op_atrous::Params::default();
    texture.y[0] = [0.5, 0.604, 0.66, 0.5, 0.5, 0.5];
    let frame = lx_op_atrous::Frame {
        width: width as usize,
        height: height as usize,
        full_width: 6016,
        full_height: 4016,
        scale,
        input_scale: 1.0,
    };
    let clarity = lx_op_bilat::Params {
        mode: lx_op_bilat::Mode::LocalLaplacian,
        sigma_r: 0.5,
        sigma_s: 0.5,
        detail: 0.6,
        midtone: 0.35,
    };
    let haze = lx_op_hazeremoval::Params {
        strength: 0.64,
        distance: 0.5,
        compatibility_mode: false,
        adaptive: true,
    };
    // One warmup and five timings, including upload on the cold-input runs and
    // readback on every run. A process times only a single module and size.
    for resident in [false, true] {
        let mut timings = Vec::new();
        for sample in 0..6 {
            if !resident {
                pipe.clear_presence_inputs();
            }
            let start = Instant::now();
            let result = match module.as_str() {
                "atrous" => pipe.develop_atrous(&input, &texture, frame),
                "bilat" => pipe.develop_clarity(&input, [width, height], &clarity, scale),
                "hazeremoval" => pipe.develop_hazeremoval(&input, [width, height], haze, scale),
                _ => panic!("unknown module {module}"),
            }
            .expect("Presence compute");
            let elapsed = start.elapsed();
            assert_eq!(result.len(), input.len());
            std::hint::black_box(&result);
            if sample != 0 {
                timings.push(elapsed.as_secs_f64() * 1e3);
            }
        }
        timings.sort_by(f64::total_cmp);
        eprintln!(
            "{module} {size} {width}x{height} resident={resident}: {:.3} ms {timings:?}",
            timings[2]
        );
    }
}
