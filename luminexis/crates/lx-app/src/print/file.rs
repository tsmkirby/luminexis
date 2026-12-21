use super::{Page, Result};
use flate2::{Compression, write::ZlibEncoder};
use std::{
    io::{Seek, Write},
    path::Path,
};
use tiff::{
    Directory,
    encoder::{Rational, TiffEncoder, colortype},
    tags::{Tag, Type},
};

#[derive(Clone, Copy)]
pub enum FileFormat {
    Tiff,
    Pdf,
}

/// Publish a new file atomically. Existing files, including originals, are protected.
pub fn write_page(page: &Page, format: FileFormat, destination: &Path) -> Result<()> {
    let [w, h] = page.dimensions;
    if w == 0 || h == 0 || page.dpi == 0 || page.pixels.len() != w as usize * h as usize * 3 {
        return Err("Invalid print raster".into());
    }
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    match format {
        FileFormat::Tiff => tiff(page, temp.as_file_mut())?,
        FileFormat::Pdf => pdf(page, temp.as_file_mut())?,
    }
    temp.as_file().sync_all()?;
    temp.persist_noclobber(destination)?;
    Ok(())
}

fn tiff(page: &Page, writer: impl Write + Seek) -> Result<()> {
    let [w, h] = page.dimensions;
    let mut encoder = TiffEncoder::new(writer)?;
    let mut image = encoder.new_image::<colortype::RGB8>(w, h)?;
    let directory = image.encoder();
    directory.write_tag(Tag::ResolutionUnit, 2u16)?;
    for tag in [Tag::XResolution, Tag::YResolution] {
        directory.write_tag(tag, Rational { n: page.dpi, d: 1 })?;
    }
    let entry = directory.write_entry_bytes(Type::UNDEFINED, &page.icc)?;
    let mut tags = Directory::empty();
    tags.extend([(Tag::IccProfile, entry)]);
    directory.extend_from(&tags);
    image.write_data(&page.pixels)?;
    Ok(())
}

fn pdf(page: &Page, mut writer: impl Write + Seek) -> Result<()> {
    let [w, h] = page.dimensions;
    let [pw, ph] = page.millimetres.map(|n| f64::from(n) / 25.4 * 72.0);
    let iw = f64::from(w) / f64::from(page.dpi) * 72.0;
    let ih = f64::from(h) / f64::from(page.dpi) * 72.0;
    writer.write_all(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
    let content = format!("q\n{iw:.8} 0 0 {ih:.8} 0 {:.8} cm\n/Sheet Do\nQ\n", ph - ih);
    let mut zipper = ZlibEncoder::new(Vec::new(), Compression::fast());
    zipper.write_all(&page.pixels)?;
    let compressed = zipper.finish()?;
    let objects = [
        ("<< /Type /Catalog /Pages 2 0 R >>".into(), None),
        ("<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), None),
        (
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.8} {ph:.8}] /Resources << /XObject << /Sheet 4 0 R >> >> /Contents 5 0 R >>"
            ),
            None,
        ),
        (
            format!(
                "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace [/ICCBased 6 0 R] /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>",
                compressed.len()
            ),
            Some(compressed.as_slice()),
        ),
        (
            format!("<< /Length {} >>", content.len()),
            Some(content.as_bytes()),
        ),
        (
            format!(
                "<< /N 3 /Alternate /DeviceRGB /Length {} >>",
                page.icc.len()
            ),
            Some(page.icc.as_slice()),
        ),
    ];
    let mut offsets = Vec::new();
    for (id, (dict, stream)) in objects.into_iter().enumerate() {
        offsets.push(writer.stream_position()?);
        writeln!(writer, "{} 0 obj\n{dict}", id + 1)?;
        if let Some(stream) = stream {
            writer.write_all(b"stream\n")?;
            writer.write_all(stream)?;
            writer.write_all(b"\nendstream\n")?;
        }
        writer.write_all(b"endobj\n")?;
    }
    let start = writer.stream_position()?;
    let count = offsets.len() + 1;
    write!(writer, "xref\n0 {count}\n0000000000 65535 f \n")?;
    for offset in offsets {
        writeln!(writer, "{offset:010} 00000 n ")?;
    }
    write!(
        writer,
        "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    )?;
    Ok(())
}
