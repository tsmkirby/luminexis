use lx_libraw::decoders::minolta::Mrw;
use lx_libraw::decoders::nikon::{Nikon, Sensor};
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || args[1] != "sensor" || args[5] != "0" {
        return Err("usage: sensor sensor input output workers 0".into());
    }
    let data = fs::read(&args[2])?;
    let workers: usize = args[4].to_str().ok_or("invalid worker count")?.parse()?;
    let start = Instant::now();
    let (decoder, width, height, open_seconds, unpack_seconds, pixels) =
        if data.starts_with(b"\0MRM") {
            let mrw = Mrw::open(&data)?;
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(mrw.unpack()?);
            (
                mrw.decoder.libraw_name(),
                mrw.width,
                mrw.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else {
            let nikon = Nikon::open(&data)?;
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = nikon.unpack_with_workers(workers)?;
            (
                nikon.decoder.libraw_name(),
                nikon.width,
                nikon.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        };

    let mut out = BufWriter::new(File::create(&args[3])?);
    writeln!(out, "Sensor {decoder} {width} {height}")?;
    match pixels {
        Sensor::Mosaic(pixels) => {
            writeln!(out, "pixels.u16x1 {}", pixels.len() * 2)?;
            write_samples(&mut out, pixels)?;
        }
        Sensor::Color4(pixels) => {
            writeln!(out, "pixels.u16x4 {}", pixels.len() * 8)?;
            write_samples(&mut out, pixels.into_iter().flatten())?;
        }
    }
    writeln!(out)?;
    out.flush()?;
    println!("{open_seconds:.9} {unpack_seconds:.9}");
    Ok(())
}

fn write_samples(
    out: &mut impl Write,
    samples: impl IntoIterator<Item = u16>,
) -> std::io::Result<()> {
    for sample in samples {
        out.write_all(&sample.to_le_bytes())?;
    }
    Ok(())
}
