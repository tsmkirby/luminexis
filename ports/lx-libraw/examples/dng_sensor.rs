use lx_libraw::decoders::dng::{Compression, Dng};
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || args[1] != "dng-sensor" || args[5] != "0" {
        return Err("usage: dng_sensor dng-sensor input output workers 0".into());
    }
    let data = fs::read(&args[2])?;
    let start = Instant::now();
    let dng = Dng::open(&data)?;
    let open_seconds = start.elapsed().as_secs_f64();
    let mut out = BufWriter::new(File::create(&args[3])?);
    let kind = match dng.compression {
        Compression::Packed => "packed",
        Compression::LosslessJpeg => "lossless-jpeg",
    };
    let start = Instant::now();
    let pixels = dng.unpack()?;
    let unpack_seconds = start.elapsed().as_secs_f64();
    writeln!(out, "DNG {kind} {} {}", dng.width, dng.height)?;
    writeln!(out, "pixels.u16x1 {}", pixels.len() * 2)?;
    for sample in pixels {
        out.write_all(&sample.to_le_bytes())?;
    }
    writeln!(out)?;
    out.flush()?;
    println!("{open_seconds:.9} {unpack_seconds:.9}");
    Ok(())
}
