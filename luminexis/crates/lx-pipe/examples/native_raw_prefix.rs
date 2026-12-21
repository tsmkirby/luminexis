//! Print packed CPU stage hashes for comparison with the single-thread oracle.
use std::path::Path;

use lx_pipe::{raw_input, raw_prefix};
use sha2::{Digest, Sha256};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let workers = args
        .next()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|&value| value != 0)
        .ok_or("usage: native_raw_prefix WORKERS PATH [PATH ...]")?;
    let mut paths = args.peekable();
    let bias_only = paths.peek().is_some_and(|arg| arg == "--bias-only");
    if bias_only {
        paths.next();
    }
    for path in paths {
        if let Err(error) = run(&path, workers, bias_only) {
            println!("error\t{path}\t{error}");
        }
    }
    Ok(())
}

fn run(path: &str, workers: usize, bias_only: bool) -> Result<(), String> {
    let source = raw_input::open(Path::new(path), workers).map_err(|error| error.to_string())?;
    if bias_only {
        let result = source.export_highlight_bias(0.75);
        println!("export-bias\t{path}\t{:08x}", result.to_bits());
        return Ok(());
    }
    let history = source
        .history(Default::default())
        .map_err(|error| error.to_string())?;
    let frame = raw_prefix::process(&source, &history, |operation, stage| {
        print_stage(
            path,
            operation,
            stage.width,
            stage.height,
            stage.channels,
            &stage.pixels,
        );
    })?;
    for (size, bounds, input) in [
        ("fit", Some([1600, 1600]), frame.clone()),
        ("full", None, frame),
    ] {
        let mut result = raw_prefix::camera_rgb_stages(
            &source,
            &history,
            input,
            bounds,
            lx_op_finalscale::Interpolator::FRESH_CONFIG,
            |stage| {
                print_stage(
                    path,
                    &format!("{size}-highlights"),
                    stage.width,
                    stage.height,
                    stage.channels,
                    &stage.pixels,
                )
            },
            |roi, pixels| {
                if size == "fit" {
                    print_rgb(path, "fit-unscaled", roi.width as usize, pixels);
                }
            },
        )?;
        print_stage(
            path,
            &format!("{size}-demosaic"),
            result.roi.width as u32,
            result.roi.height as u32,
            4,
            &result.pixels,
        );
        print_rgb(path, size, result.roi.width as usize, &result.pixels);
        raw_prefix::expose(&source, &history, &mut result, |instance, data, stage| {
            let key = format!("{size}-{}-{}", instance.operation, instance.priority);
            let (black, scale) = lx_op_exposure::black_scale(data);
            println!(
                "exposure\t{path}\t{key}\t{:08x}\t{:08x}\t{:08x}\t{:08x}\t{:08x}",
                data.exposure.to_bits(),
                black.to_bits(),
                scale.to_bits(),
                source.metadata.exposure_bias.to_bits(),
                source.metadata.highlight_preservation_ev.to_bits()
            );
            print_stage(
                path,
                &key,
                stage.roi.width as u32,
                stage.roi.height as u32,
                4,
                &stage.pixels,
            );
            print_rgb(path, &key, stage.roi.width as usize, &stage.pixels);
        })?;
        let lab = raw_prefix::colorin_lab(&source, &history, &result)?;
        print_stage(
            path,
            &format!("{size}-colorin"),
            result.roi.width as u32,
            result.roi.height as u32,
            4,
            &lab,
        );
        let adapted = raw_prefix::camera_adaptation(&source, &history, &lab, |working| {
            print_stage(
                path,
                &format!("{size}-lab-to-working"),
                result.roi.width as u32,
                result.roi.height as u32,
                4,
                working,
            );
        })?;
        print_stage(
            path,
            &format!("{size}-channelmixerrgb"),
            result.roi.width as u32,
            result.roi.height as u32,
            4,
            &adapted,
        );
        drop(lab);
        drop(result.pixels);
        raw_prefix::stock_output(&history, &adapted, size == "full", |operation, pixels| {
            print_stage(
                path,
                &format!("{size}-{operation}"),
                result.roi.width as u32,
                result.roi.height as u32,
                4,
                pixels,
            );
        })?;
    }
    Ok(())
}

fn print_rgb(path: &str, stage: &str, width: usize, pixels: &[f32]) {
    let mut rgb_hash = Sha256::new();
    let mut rgb_row = Vec::with_capacity(width * 3);
    for row in pixels.chunks_exact(width * 4) {
        rgb_row.clear();
        for pixel in row.chunks_exact(4) {
            rgb_row.extend_from_slice(&pixel[..3]);
        }
        rgb_hash.update(bytemuck::cast_slice(&rgb_row));
    }
    println!("rgb\t{path}\t{stage}\t{:x}", rgb_hash.finalize());
}

fn print_stage(
    path: &str,
    operation: &str,
    width: u32,
    height: u32,
    channels: usize,
    pixels: &[f32],
) {
    let hash = Sha256::digest(bytemuck::cast_slice(pixels));
    println!("stage\t{path}\t{operation}\t{width}\t{height}\t{channels}\t{hash:x}");
}
