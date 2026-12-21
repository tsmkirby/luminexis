use lx_libraw::decoders::dng::uncompressed_float::FloatDng;
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || args[1] != "dng-float" || args[5] != "0" {
        return Err("usage: dng_float dng-float input output workers 0".into());
    }
    let input = std::fs::read(&args[2])?;
    let start = Instant::now();
    let dng = FloatDng::open(&input)?;
    let open = start.elapsed().as_secs_f64();
    let start = Instant::now();
    let raster = dng.unpack()?;
    let unpack = start.elapsed().as_secs_f64();
    let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
    writeln!(
        out,
        "Sensor uncompressed_fp_dng_load_raw() {} {}",
        dng.width, dng.height
    )?;
    writeln!(
        out,
        "pixels.f32x{} {}",
        dng.channels,
        raster.samples.len() * 4
    )?;
    for value in raster.samples {
        out.write_all(&value.to_le_bytes())?;
    }
    writeln!(out, "\ncolor.fmaximum 4")?;
    out.write_all(&raster.maximum.to_le_bytes())?;
    writeln!(out)?;
    out.flush()?;
    println!("{open:.9} {unpack:.9}");
    Ok(())
}
