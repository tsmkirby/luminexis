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
        let result = raw_prefix::camera_rgb(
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
        )?;
        print_stage(
            path,
            &format!("{size}-demosaic"),
            result.roi.width as u32,
            result.roi.height as u32,
            4,
            &result.pixels,
        );
        let mut rgb_hash = Sha256::new();
        let mut rgb_row = Vec::with_capacity(result.roi.width as usize * 3);
        for row in result.pixels.chunks_exact(result.roi.width as usize * 4) {
            rgb_row.clear();
            for pixel in row.chunks_exact(4) {
                rgb_row.extend_from_slice(&pixel[..3]);
            }
            rgb_hash.update(bytemuck::cast_slice(&rgb_row));
        }
        println!("rgb\t{path}\t{size}\t{:x}", rgb_hash.finalize());
    }
    Ok(())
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
