use lx_libraw::decoders::{
    canon::Canon, cr3::Cr3, dng::Dng, fuji::Raf, legacy_raw::LegacyRaw, minolta::Mrw, nikon::Nikon,
    olympus::Orf, panasonic::Rw2, pentax::Pef, phase_one::Iiq, samsung::Srw, sony::Sony, x3f::X3f,
};
use lx_libraw::processing::{BayerCfa, ProcessMode};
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
    let (opened, unpacked, (image, cfa, histogram)) = if data.get(4..12) == Some(b"ftypcrx ") {
        let cr3 = Cr3::open(&data, 0)?;
        let opened = Instant::now();
        let raw = cr3.unpack(workers)?;
        let unpacked = Instant::now();
        let (image, histogram) = match mode {
            ProcessMode::Srgb => raw.process_srgb(workers)?,
            ProcessMode::CameraAhd => raw.process_ahd_camera_space(workers)?,
            ProcessMode::CameraHalfSize => raw.process_half_size_camera_space(workers)?,
        };
        let filters = if matches!(mode, ProcessMode::CameraHalfSize) {
            0
        } else {
            raw.darktable_filters()
        };
        (
            opened,
            unpacked,
            (image, BayerCfa { colors: 3, filters }, histogram),
        )
    } else if data.starts_with(b"FOVb") {
        let x3f = X3f::open(&data)?;
        let opened = Instant::now();
        let raw = x3f.unpack()?;
        let unpacked = Instant::now();
        let (image, histogram) = match mode {
            ProcessMode::Srgb => x3f.process_srgb(&raw, workers)?,
            _ => raw.process_camera_space(x3f.black, workers)?,
        };
        (
            opened,
            unpacked,
            (
                image,
                BayerCfa {
                    colors: 3,
                    filters: 0,
                },
                histogram,
            ),
        )
    } else if matches!(data.get(..4), Some(b"IIU\0" | b"MM\0U")) {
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
    } else if data.starts_with(b"FUJIFILM") {
        let raf = Raf::open(&data)?;
        let opened = Instant::now();
        let mosaic = raf.unpack_with_workers(workers)?;
        let unpacked = Instant::now();
        (opened, unpacked, raf.process(&mosaic, mode, workers)?)
    } else if data.starts_with(b"\0MRM") {
        let mrw = Mrw::open(&data)?;
        let opened = Instant::now();
        let mosaic = mrw.unpack()?;
        let unpacked = Instant::now();
        (opened, unpacked, mrw.process(&mosaic, mode, workers)?)
    } else if let Ok(iiq) = Iiq::open(&data) {
        let opened = Instant::now();
        let mosaic = iiq.unpack_with_workers(workers)?;
        let unpacked = Instant::now();
        (opened, unpacked, iiq.process(mosaic, mode, workers)?)
    } else if data.get(6..14) == Some(b"HEAPCCDR")
        || data.get(8..12) == Some(b"CR\x02\0")
        || !matches!(data.get(..4), Some(b"II*\0" | b"MM\0*"))
    {
        let canon = Canon::open(&data)?;
        let processing = canon.processing()?;
        let opened = Instant::now();
        let sensor = canon.unpack()?;
        let unpacked = Instant::now();
        (opened, unpacked, processing.process(sensor, mode, workers)?)
    } else {
        match Dng::open(&data) {
            Ok(dng) => {
                let opened = Instant::now();
                let mosaic = dng.unpack()?;
                let unpacked = Instant::now();
                (opened, unpacked, dng.process(&mosaic, mode, workers)?)
            }
            Err(Error::UnsupportedFormat) => match Pef::open(&data) {
                Ok(pef) => {
                    let opened = Instant::now();
                    let mosaic = pef.unpack()?;
                    let unpacked = Instant::now();
                    (opened, unpacked, pef.process(&mosaic, mode, workers)?)
                }
                Err(Error::UnsupportedFormat) => match Nikon::open(&data) {
                    Ok(nikon) => {
                        let opened = Instant::now();
                        let sensor = nikon.unpack_with_workers(workers)?;
                        let unpacked = Instant::now();
                        (opened, unpacked, nikon.process(sensor, mode, workers)?)
                    }
                    Err(Error::UnsupportedFormat) => match Srw::open(&data) {
                        Ok(srw) => {
                            let opened = Instant::now();
                            let mosaic = srw.unpack()?;
                            let unpacked = Instant::now();
                            (opened, unpacked, srw.process(&mosaic, mode, workers)?)
                        }
                        Err(Error::UnsupportedFormat) => match Sony::open(&data) {
                            Ok(sony) => {
                                let opened = Instant::now();
                                let sensor = sony.unpack_with_workers(workers)?;
                                let unpacked = Instant::now();
                                (opened, unpacked, sony.process(sensor, mode, workers)?)
                            }
                            Err(Error::UnsupportedFormat) => {
                                let raw = LegacyRaw::open(&data)?;
                                let processing = raw.processing()?;
                                let opened = Instant::now();
                                let mosaic = raw.unpack()?;
                                let unpacked = Instant::now();
                                (
                                    opened,
                                    unpacked,
                                    processing.process(&mosaic, mode, workers)?,
                                )
                            }
                            Err(error) => return Err(error.into()),
                        },
                        Err(error) => return Err(error.into()),
                    },
                    Err(error) => return Err(error.into()),
                },
                Err(error) => return Err(error.into()),
            },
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
