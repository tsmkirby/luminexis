use lx_libraw::decoders::dng::uncompressed_float::FloatDng;
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || (args[1] != "dng-float" && args[1] != "dng-float-int") || args[5] != "0" {
        return Err("usage: dng_float (dng-float|dng-float-int) input output workers 0".into());
    }
    let input = std::fs::read(&args[2])?;
    let start = Instant::now();
    let dng = FloatDng::open(&input)?;
    let open = start.elapsed().as_secs_f64();
    let start = Instant::now();
    let header = |out: &mut BufWriter<std::fs::File>, kind: &str, bytes| {
        writeln!(
            out,
            "Sensor {} {} {}\npixels.{kind}x{} {bytes}",
            dng.decoder_name(),
            dng.width,
            dng.height,
            dng.channels
        )
    };
    let mut out;
    let unpack;
    if args[1] == "dng-float-int" {
        let raster = dng.unpack_integer()?;
        unpack = start.elapsed().as_secs_f64();
        out = BufWriter::new(std::fs::File::create(&args[3])?);
        header(&mut out, "u16", raster.samples.len() * 2)?;
        for value in raster.samples {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out)?;
        for (field, bits) in [
            ("color.fmaximum", raster.float_maximum.to_bits()),
            ("color.maximum", raster.maximum),
            ("color.fnorm", raster.normalization.to_bits()),
            ("sizes.raw_pitch", (dng.width * dng.channels * 2) as u32),
        ] {
            writeln!(out, "{field} 4")?;
            out.write_all(&bits.to_le_bytes())?;
            writeln!(out)?;
        }
    } else {
        let raster = dng.unpack()?;
        unpack = start.elapsed().as_secs_f64();
        out = BufWriter::new(std::fs::File::create(&args[3])?);
        header(&mut out, "f32", raster.samples.len() * 4)?;
        for value in raster.samples {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out, "\ncolor.fmaximum 4")?;
        out.write_all(&raster.maximum.to_le_bytes())?;
        writeln!(out)?;
    }
    out.flush()?;
    println!("{open:.9} {unpack:.9}");
    Ok(())
}
