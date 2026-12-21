use lx_libraw::decoders::cr3::{read_metadata, Preview, ThumbnailError};
use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Write};

fn field(out: &mut impl Write, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    writeln!(out, "{name} {}", bytes.len())?;
    out.write_all(bytes)?;
    out.write_all(b"\n")
}

fn preview(out: &mut impl Write, index: i32, view: Option<Preview<'_>>) -> std::io::Result<()> {
    match view
        .ok_or(ThumbnailError::NoThumbnail)
        .and_then(Preview::unpack)
    {
        Ok(view) => {
            writeln!(
                out,
                "preview.{index}.0.{}.{}.{}.{} {}",
                view.format as u8,
                view.width,
                view.height,
                view.colors,
                view.bytes.len()
            )?;
            out.write_all(&view.bytes)?;
            out.write_all(b"\n")
        }
        Err(error) => write!(out, "preview.{index}.{} 0\n\n", error as i8),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 6 || args[1] != "cr3-previews" {
        return Err("usage: cr3_previews cr3-previews input output workers shot_select".into());
    }
    let shot = args[5].to_str().ok_or("invalid shot select")?.parse()?;
    let file = fs::read(&args[2])?;
    let metadata = read_metadata(&file, shot)?;
    let mut out = BufWriter::new(File::create(&args[3])?);
    writeln!(out, "CR3 previews 1")?;
    let size = metadata.xmp.map_or(0, |xmp| xmp.len() + 1);
    writeln!(out, "metadata.xmp {size}")?;
    if let Some(xmp) = metadata.xmp {
        out.write_all(xmp)?;
        out.write_all(b"\0")?;
    }
    out.write_all(b"\n")?;
    let gps = metadata.parsed_gps()?;
    for (name, values) in [
        ("gps.latitude", gps.latitude),
        ("gps.longitude", gps.longitude),
        ("gps.gpstimestamp", gps.timestamp),
    ] {
        field(&mut out, name, &values.map(f32::to_le_bytes).concat())?;
    }
    field(&mut out, "gps.altitude", &gps.altitude.to_le_bytes())?;
    for (name, value) in [
        ("gps.altref", gps.altitude_ref),
        ("gps.latref", gps.latitude_ref),
        ("gps.longref", gps.longitude_ref),
        ("gps.gpsstatus", gps.status),
        ("gps.gpsparsed", u8::from(gps.parsed)),
    ] {
        field(&mut out, name, &[value])?;
    }
    let model = u64::from(metadata.canon_model_id()?.unwrap_or(0));
    field(&mut out, "canon.model_id", &model.to_le_bytes())?;
    let exposure = metadata.exif_exposure()?;
    for (name, value) in [
        ("exposure.iso", exposure.iso),
        ("exposure.shutter", exposure.shutter),
        ("exposure.aperture", exposure.aperture),
        ("exposure.focal_length", exposure.focal_length),
    ] {
        field(&mut out, name, &value.to_le_bytes())?;
    }
    for (index, item) in metadata.previews.iter().enumerate() {
        write!(
            out,
            "item.{index}.{}.{}.{}.{} 0\n\n",
            item.offset,
            item.bytes.len(),
            item.width,
            item.height
        )?;
    }
    preview(&mut out, -1, metadata.default_preview)?;
    for (index, item) in metadata.previews.into_iter().enumerate() {
        preview(&mut out, index as i32, Some(item))?;
    }
    out.flush()?;
    Ok(())
}
