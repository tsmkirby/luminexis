use std::hint::black_box;
use std::time::Instant;

use lx_pipe::gpu::{GpuPipe, Stage};
use lx_pipe::sharpening::{Output, Sharpening};

fn median_ms(mut render: impl FnMut() -> Vec<f32>) -> f64 {
    black_box(render());
    let mut times = [0.0; 3];
    for time in &mut times {
        let start = Instant::now();
        black_box(render());
        *time = start.elapsed().as_secs_f64() * 1000.0;
    }
    times.sort_by(f64::total_cmp);
    times[1]
}

fn main() {
    let mut pipe = GpuPipe::new().unwrap();
    let (w, h) = (5976, 3984);
    let source: Vec<f32> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let grain = ((x * 17 + y * 11 + x * y) % 127) as f32 / 126.0;
            let luma = if x < w / 2 {
                10.0 + 5.0 * grain
            } else {
                65.0 + 8.0 * grain
            };
            [luma, 8.0, -9.0, 1.0]
        })
        .collect();
    println!("{w}x{h} synthetic Lab, upload and readback included");
    for (detail, masking) in [(0.0, 0.0), (50.0, 65.0), (100.0, 0.0)] {
        let p = Sharpening {
            amount: 50.0,
            radius: 2.0,
            detail,
            masking,
        };
        let cpu = median_ms(|| p.render(&source, w, h, 1.0, Output::Image, None));
        let gpu = median_ms(|| {
            pipe.eval_sharpening(&source, w as u32, h as u32, p, 1.0, Output::Image, None)
                .unwrap()
        });
        println!("detail={detail:.0} masking={masking:.0} CPU={cpu:.2} ms GPU path={gpu:.2} ms");
    }

    pipe.upload_rgba(&source, w as u32, h as u32).unwrap();
    let usm = lx_op_sharpen::Params::default();
    let disabled = lx_op_sharpen::Params { amount: 0.0, ..usm };
    pipe.set_sharpen(&usm, 1.0, 1.0);
    pipe.run().unwrap();
    let mut resident = [0.0; 3];
    for sample in &mut resident {
        pipe.set_sharpen(&disabled, 1.0, 1.0);
        pipe.set_sharpen(&usm, 1.0, 1.0);
        let report = pipe.run().unwrap();
        let Some((_, gpu)) = report
            .stage_gpu
            .iter()
            .find(|(stage, _)| *stage == Stage::Sharpen)
        else {
            println!("resident native USM GPU timestamp unavailable");
            return;
        };
        *sample = gpu.as_secs_f64() * 1000.0;
    }
    resident.sort_by(f64::total_cmp);
    println!("resident native USM GPU timestamp = {:.2} ms", resident[1]);

    for (detail, masking) in [(0.0, 0.0), (50.0, 65.0), (100.0, 0.0)] {
        let controls = Sharpening {
            amount: 50.0,
            radius: 2.0,
            detail,
            masking,
        };
        pipe.set_sharpening(Some(controls), 1.0, Output::Image)
            .unwrap();
        pipe.run().unwrap();
        let mut samples = Vec::new();
        for _ in 0..3 {
            pipe.set_sharpening(None, 1.0, Output::Image).unwrap();
            pipe.set_sharpening(Some(controls), 1.0, Output::Image)
                .unwrap();
            let report = pipe.run().unwrap();
            samples.push(
                report
                    .stage_gpu
                    .iter()
                    .find(|(stage, _)| *stage == Stage::Sharpen)
                    .unwrap()
                    .1
                    .as_secs_f64()
                    * 1000.0,
            );
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "resident detail={detail:.0} masking={masking:.0} = {:.2} ms ({samples:?})",
            samples[1]
        );
    }
}
