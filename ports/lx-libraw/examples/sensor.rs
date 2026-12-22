use lx_libraw::decoders::canon::Canon;
use lx_libraw::decoders::dng::{lossy_jpeg::LossyDng, Compression, Dng, LinearDng};
use lx_libraw::decoders::fuji::Raf;
use lx_libraw::decoders::legacy_raw::{Imacon, KodakColor, LegacyRaw, SinarFourShot};
use lx_libraw::decoders::minolta::Mrw;
use lx_libraw::decoders::nikon::Nikon;
use lx_libraw::decoders::olympus::Orf;
use lx_libraw::decoders::panasonic::Rw2;
use lx_libraw::decoders::pentax::Pef;
use lx_libraw::decoders::phase_one::Iiq;
use lx_libraw::decoders::samsung::Srw;
use lx_libraw::decoders::sony::Sony;
use lx_libraw::decoders::vintage::Vintage;
use lx_libraw::decoders::Sensor;
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || args[1] != "sensor" {
        return Err("usage: sensor sensor input output workers shot_select".into());
    }
    let data = fs::read(&args[2])?;
    let workers: usize = args[4].to_str().ok_or("invalid worker count")?.parse()?;
    let shot: u32 = args[5].to_str().ok_or("invalid shot index")?.parse()?;
    let start = Instant::now();
    let sinar_shot = if shot != 0 && !data.starts_with(b"CI") {
        Some(SinarFourShot::open(&data)?)
    } else {
        None
    };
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
        } else if data.starts_with(b"FUJIFILM") {
            let raf = Raf::open(&data)?;
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(raf.unpack_with_workers(workers)?);
            (
                raf.decoder.libraw_name(),
                raf.width,
                raf.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if data.starts_with(b"IIU\0") || data.starts_with(b"MM\0U") {
            let rw2 = Rw2::open(&data)?;
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(rw2.unpack_with_workers(workers)?);
            (
                rw2.decoder.libraw_name(),
                rw2.width,
                rw2.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if matches!(data.get(..4), Some(b"IIRO" | b"MMOR" | b"IIRS" | b"MMSR")) {
            let orf = Orf::open(&data)?;
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(orf.unpack()?);
            (
                orf.decoder.libraw_name(),
                orf.width,
                orf.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Some(vintage) = Vintage::identify(&data, shot)? {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let (name, width, height) = (vintage.decoder_name(), vintage.width, vintage.height);
            let pixels = Sensor::Mosaic(vintage.unpack()?);
            (
                name,
                width,
                height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(nikon) = Nikon::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = match nikon.unpack_with_workers(workers) {
                Ok(pixels) => pixels,
                Err(lx_libraw::Error::UnsupportedFormat) => {
                    let mut out = BufWriter::new(File::create(&args[3])?);
                    writeln!(out, "Sensor unpack status -2")?;
                    out.flush()?;
                    println!("{open_seconds:.9} {:.9}", start.elapsed().as_secs_f64());
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
            };
            (
                nikon.decoder.libraw_name(),
                nikon.width,
                nikon.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(pef) = Pef::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(pef.unpack()?);
            (
                pef.decoder.libraw_name(),
                pef.width,
                pef.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(iiq) = Iiq::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(iiq.unpack_with_workers(workers)?);
            (
                iiq.decoder_name(),
                iiq.width,
                iiq.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(srw) = Srw::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(srw.unpack()?);
            (
                srw.decoder_name(),
                srw.width,
                srw.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Some(sinar) = sinar_shot.or_else(|| SinarFourShot::open(&data).ok()) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = sinar.unpack(shot)?;
            (
                sinar.decoder_name(),
                sinar.width,
                sinar.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(kodak) = KodakColor::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Color4(kodak.unpack()?);
            (
                kodak.decoder_name(),
                kodak.width,
                kodak.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(legacy) = LegacyRaw::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let (name, width, height) = (legacy.decoder_name(), legacy.width, legacy.height);
            let pixels = Sensor::Mosaic(legacy.unpack()?);
            (
                name,
                width,
                height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(imacon) = Imacon::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = imacon.unpack()?;
            (
                imacon.decoder_name(),
                imacon.width,
                imacon.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(dng) = Dng::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Mosaic(dng.unpack()?);
            let name = match dng.compression {
                Compression::Packed => "packed_dng_load_raw()",
                Compression::LosslessJpeg => "lossless_dng_load_raw()",
            };
            (
                name,
                dng.width,
                dng.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(dng) = LinearDng::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let (width, height) = dng.dimensions();
            let pixels = Sensor::Color4(dng.unpack()?);
            (
                "packed_dng_load_raw()",
                width,
                height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if let Ok(dng) = LossyDng::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = Sensor::Color4(dng.unpack()?);
            (
                "lossy_dng_load_raw()",
                dng.width,
                dng.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else if data.get(4..12) == Some(b"ftypcrx ") {
            let media = lx_libraw::open_crx_media(&data, shot)?;
            let open_seconds = start.elapsed().as_secs_f64();
            if shot >= media.raw_count {
                let mut out = BufWriter::new(File::create(&args[3])?);
                writeln!(out, "Sensor unpack status -3")?;
                out.flush()?;
                println!("{open_seconds:.9} 0");
                return Ok(());
            }
            let start = Instant::now();
            let mosaic = media.unpack(workers)?;
            (
                "crxLoadRaw()",
                mosaic.width,
                mosaic.height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                Sensor::Mosaic(mosaic.pixels),
            )
        } else if let Ok(canon) = Canon::open(&data) {
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let (name, width, height) = (canon.decoder_name(), canon.width, canon.height);
            let pixels = canon.unpack()?;
            (
                name,
                width,
                height,
                open_seconds,
                start.elapsed().as_secs_f64(),
                pixels,
            )
        } else {
            let sony = match Sony::open(&data) {
                Ok(sony) => sony,
                Err(lx_libraw::Error::UnsupportedFormat) => {
                    let mut out = BufWriter::new(File::create(&args[3])?);
                    writeln!(out, "Sensor open status -2")?;
                    out.flush()?;
                    println!("{:.9} 0", start.elapsed().as_secs_f64());
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
            };
            let open_seconds = start.elapsed().as_secs_f64();
            let start = Instant::now();
            let pixels = sony.unpack_with_workers(workers)?;
            (
                sony.decoder.libraw_name(),
                sony.width,
                sony.height,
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
