use lx_pipe::{
    gpu::{Core, GpuPipe, Stage},
    raw_input::open,
    raw_prefix::render_stock,
    sharpening::{Output, Sharpening},
};
use sha2::{Digest, Sha256};
use std::{env, path::Path, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [raw, route, backend] = args.as_slice() else {
        return Err("expected RAW, fit|full, and cpu|gpu".into());
    };
    if lx_par::threads() != 32 {
        return Err("expected 32 workers".into());
    }
    let source = open(Path::new(raw), 32)?;
    let history = source.history(Default::default())?;
    let fit = (route == "fit").then_some([1169, 782]);
    let [left, top, right, bottom] = source.input.crop;
    let width = source.input.width - left - right;
    let height = source.input.height - top - bottom;
    let scale = fit.map_or(1.0, |[w, h]| {
        (w as f64 / width as f64)
            .min(h as f64 / height as f64)
            .min(1.0) as f32
    });
    let input = render_stock(&source, &history, fit)?;
    let input_hash = Sha256::digest(bytemuck::cast_slice(&input.data));
    let controls = Sharpening::default();
    println!(
        "P859_SHARPEN_INPUT\t{}\t{}\t{:08x}\t{input_hash:x}",
        input.w,
        input.h,
        scale.to_bits()
    );
    println!("P859_SHARPEN_SETTINGS\t{controls:?}");

    if backend == "cpu" {
        let mut frame = controls.render_rec2020(&input, scale, Output::Image);
        let expected = Sha256::digest(bytemuck::cast_slice(&frame.data));
        if expected == input_hash || frame.data.iter().any(|value| !value.is_finite()) {
            return Err("CPU sharpening must produce a finite changed picture".into());
        }
        for _ in 0..7 {
            let start = Instant::now();
            frame = controls.render_rec2020_into(&input, scale, Output::Image, frame.data);
            let elapsed = start.elapsed().as_nanos();
            if Sha256::digest(bytemuck::cast_slice(&frame.data)) != expected {
                return Err("CPU sharpening output changed across samples".into());
            }
            println!("P859_SHARPEN_NS\t{elapsed}");
        }
        println!("P859_SHARPEN_OUTPUT\t{expected:x}\tlinear-rec2020-f32");
    } else if backend == "gpu" {
        let setup = Instant::now();
        let core = Core::headless_vulkan()?;
        let mut pipe = GpuPipe::with_core(core.clone())?;
        let setup = setup.elapsed();
        println!("P859_SHARPEN_ADAPTER\t{}", pipe.adapter_line());
        let started = Instant::now();
        pipe.upload_mapped_image(&input)?;
        core.queue.submit(std::iter::empty());
        core.wait();
        let upload = started.elapsed();

        let inactive = Sharpening {
            amount: 0.0,
            ..controls
        };
        pipe.run_mapped_sharpening(inactive, scale, Output::Image)?;
        let unchanged = Sha256::digest(pipe.read_display()?);
        let first_active = Instant::now();
        pipe.run_mapped_sharpening(controls, scale, Output::Image)?;
        let warmup = first_active.elapsed();
        let expected = Sha256::digest(pipe.read_display()?);
        if expected == unchanged {
            return Err("Vulkan sharpening did not change the display buffer".into());
        }
        let mut reads = Vec::new();
        for _ in 0..7 {
            let report = pipe.run_mapped_sharpening(controls, scale, Output::Image)?;
            let elapsed = report
                .stage_gpu
                .iter()
                .find(|(stage, _)| *stage == Stage::Sharpen)
                .ok_or("Vulkan sharpening did not return a timestamp")?
                .1;
            let read = Instant::now();
            let frame = pipe.read_display()?;
            reads.push(read.elapsed().as_nanos());
            if Sha256::digest(frame) != expected {
                return Err("Vulkan sharpening output changed across samples".into());
            }
            println!("P859_SHARPEN_NS\t{}", elapsed.as_nanos());
        }
        println!(
            "P859_SHARPEN_TRANSFERS\t{}\t{}\t{}\t{:?}",
            setup.as_nanos(),
            upload.as_nanos(),
            warmup.as_nanos(),
            reads
        );
        println!("P859_SHARPEN_OUTPUT\t{expected:x}\tdisplay");
    } else {
        return Err("unknown sharpening backend".into());
    }
    Ok(())
}
