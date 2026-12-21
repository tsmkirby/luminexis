use lx_libraw::decoders::{dng::Dng, olympus::Orf, panasonic::Rw2, pentax::Pef};
use lx_libraw::processing::ProcessMode;
use lx_libraw::Error;
use std::io::{self, BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [mode, input, output, workers, shot]: [_; 5] = std::env::args_os()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "expected processing mode, input, output, workers and shot")?;
    let mode = match mode.to_str() {
        Some("process-srgb") => ProcessMode::Srgb,
        Some("process-ahd") => ProcessMode::CameraAhd,
        Some("process-half") => ProcessMode::CameraHalfSize,
        _ => return Err("invalid processing mode".into()),
    };
    if shot != "0" {
        return Err("expected the default shot".into());
    }
    let workers = workers.to_str().ok_or("invalid worker count")?.parse()?;
    let data = std::fs::read(input)?;
    let start = Instant::now();
    let (opened, unpacked, (image, cfa, histogram)) =
        if matches!(data.get(..4), Some(b"IIU\0" | b"MM\0U")) {
            let rw2 = Rw2::open(&data)?;
            let opened = Instant::now();
            let mosaic = rw2.unpack_with_workers(workers)?;
            let unpacked = Instant::now();
            (opened, unpacked, rw2.process(&mosaic, mode, workers)?)
        } else if matches!(data.get(..4), Some(b"IIRO" | b"MMOR" | b"IIRS" | b"MMSR")) {
            let orf = Orf::open(&data)?;
            let opened = Instant::now();
            let mosaic = orf.unpack()?;
            let unpacked = Instant::now();
            (opened, unpacked, orf.process(&mosaic, mode, workers)?)
        } else {
            match Dng::open(&data) {
                Ok(dng) => {
                    let opened = Instant::now();
                    let mosaic = dng.unpack()?;
                    let unpacked = Instant::now();
                    (opened, unpacked, dng.process(&mosaic, mode, workers)?)
                }
                Err(Error::UnsupportedFormat) => {
                    let pef = Pef::open(&data)?;
                    let opened = Instant::now();
                    let mosaic = pef.unpack()?;
                    let unpacked = Instant::now();
                    (opened, unpacked, pef.process(&mosaic, mode, workers)?)
                }
                Err(error) => return Err(error.into()),
            }
        };
    let processed = Instant::now();
    eprintln!(
        "{:.9} {:.9} {:.9}",
        (opened - start).as_secs_f64(),
        (unpacked - opened).as_secs_f64(),
        (processed - unpacked).as_secs_f64()
    );

    let output: Box<dyn Write> = if output == "-" {
        Box::new(io::stdout().lock())
    } else {
        Box::new(std::fs::File::create(output)?)
    };
    let mut out = BufWriter::new(output);
    writeln!(out, "LibRaw process 1")?;
    for name in ["open", "unpack", "process"] {
        writeln!(out, "status.{name} 4")?;
        out.write_all(&[0; 4])?;
        writeln!(out)?;
    }
    writeln!(out, "result.shape 16")?;
    out.write_all(
        [
            image.width as u32,
            image.height as u32,
            cfa.colors as u32,
            cfa.filters,
        ]
        .map(u32::to_le_bytes)
        .as_flattened(),
    )?;
    writeln!(out, "\nresult.pixels {}", image.pixels.len() * 8)?;
    let mut row = Vec::with_capacity(image.width * 8);
    for pixels in image.pixels.chunks_exact(image.width) {
        row.clear();
        row.extend(
            pixels
                .iter()
                .flatten()
                .flat_map(|sample| sample.to_le_bytes()),
        );
        out.write_all(&row)?;
    }
    writeln!(
        out,
        "\nresult.histogram {}",
        histogram.iter().map(|bins| bins.len() * 4).sum::<usize>()
    )?;
    for value in histogram.into_iter().flatten() {
        out.write_all(&value.to_le_bytes())?;
    }
    writeln!(out)?;
    Ok(out.flush()?)
}
