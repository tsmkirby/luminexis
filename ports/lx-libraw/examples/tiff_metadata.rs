use lx_libraw::decoders::{cr3::Cr3, minolta::Mrw};
use lx_libraw::metadata::TiffMetadata;
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || args[1] != "tiff-metadata" || args[5] != "0" {
        return Err("usage: tiff_metadata tiff-metadata input output workers 0".into());
    }
    let input = std::fs::read(&args[2])?;
    let metadata = if input.starts_with(b"\0MRM") {
        Mrw::open(&input)?.standard_tiff_metadata()?
    } else if input.get(4..12) == Some(b"ftypcrx ") {
        Cr3::open(&input, 0)?.metadata.standard_tiff_metadata()?
    } else {
        TiffMetadata::read(&input)?
    };
    let gps = metadata.gps;
    let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
    writeln!(out, "TIFF metadata 1")?;
    writeln!(out, "exif.colorspace 1")?;
    out.write_all(&[metadata.exif_color_space as u8])?;
    writeln!(out)?;
    for (name, values) in [
        ("latitude", gps.latitude.as_slice()),
        ("longitude", gps.longitude.as_slice()),
        ("timestamp", gps.timestamp.as_slice()),
        ("altitude", std::slice::from_ref(&gps.altitude)),
    ] {
        writeln!(out, "gps.{name} {}", values.len() * 4)?;
        for value in values {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out)?;
    }
    writeln!(out, "gps.flags 5")?;
    out.write_all(&[
        gps.altitude_ref,
        gps.latitude_ref,
        gps.longitude_ref,
        gps.status,
        u8::from(gps.parsed),
    ])?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}
