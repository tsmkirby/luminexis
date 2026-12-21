use super::{Format, Metadata, Result, Settings, TiffCompression, TiffDepth, check_cancelled};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::jpeg::{JpegEncoder, PixelDensity},
};
use lx_core::ImageF32;
use std::{
    borrow::Cow,
    fs::File,
    io::{self, BufWriter, Write},
    sync::atomic::AtomicBool,
};
use tiff::{
    encoder::{Compression, DeflateLevel, Rational, TiffEncoder, colortype},
    tags::{ResolutionUnit, Tag},
};

pub(super) fn write(
    file: &mut File,
    image: &ImageF32,
    icc: &[u8],
    settings: &Settings,
    metadata: &Metadata,
    cancelled: &AtomicBool,
) -> Result<()> {
    let mut writer = BufWriter::new(file);
    let xmp = metadata.xmp(settings);
    match settings.format {
        Format::Jpeg { quality } => {
            if quality > 100 {
                return Err("JPEG quality must be between 0 and 100".into());
            }
            let exif = metadata.exif(settings.metadata);
            if exif.as_ref().is_some_and(|data| data.len() > 65_527) {
                return Err("EXIF packet is too large for JPEG".into());
            }
            let mut packet = Vec::new();
            if let Some(xmp) = &xmp {
                const NS: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
                let length = u16::try_from(NS.len() + xmp.len() + 2)
                    .map_err(|_| "XMP packet is too large for JPEG")?;
                packet.extend_from_slice(&[0xff, 0xe1]);
                packet.extend_from_slice(&length.to_be_bytes());
                packet.extend_from_slice(NS);
                packet.extend_from_slice(xmp.as_bytes());
            }
            let mut rgb = Vec::with_capacity(image.data.len() / 4 * 3);
            for row in image.data.chunks_exact(image.w as usize * 4) {
                check_cancelled(cancelled)?;
                rgb.extend(samples(row).map(u8_sample));
            }
            let output = JpegXmp {
                writer: &mut writer,
                packet: &packet,
                header: [0; 20],
                count: 0,
            };
            encode_jpeg(
                output,
                &rgb,
                (image.w, image.h),
                quality,
                settings.ppi as u16,
                icc,
                exif,
            )?;
        }
        Format::Png { sixteen_bit } => {
            let mut info = png::Info::with_size(image.w, image.h);
            info.color_type = png::ColorType::Rgb;
            info.bit_depth = if sixteen_bit {
                png::BitDepth::Sixteen
            } else {
                png::BitDepth::Eight
            };
            info.icc_profile = Some(Cow::Borrowed(icc));
            info.exif_metadata = metadata.exif(settings.metadata).map(Cow::Owned);
            let ppm = (f64::from(settings.ppi) / 0.0254).round() as u32;
            info.pixel_dims = Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            });
            let mut encoder = png::Encoder::with_info(&mut writer, info)?;
            if let Some(xmp) = xmp {
                encoder.add_itxt_chunk("XML:com.adobe.xmp".into(), xmp)?;
            }
            let mut png = encoder.write_header()?;
            let mut stream = png.stream_writer()?;
            let mut bytes = Vec::with_capacity(image.w as usize * if sixteen_bit { 6 } else { 3 });
            for row in image.data.chunks_exact(image.w as usize * 4) {
                check_cancelled(cancelled)?;
                bytes.clear();
                if sixteen_bit {
                    bytes.extend(samples(row).flat_map(|sample| u16_sample(sample).to_be_bytes()));
                } else {
                    bytes.extend(samples(row).map(u8_sample));
                }
                stream.write_all(&bytes)?;
            }
            stream.finish()?;
            png.finish()?;
        }
        Format::Tiff { depth, compression } => {
            let compression = match compression {
                TiffCompression::None => Compression::Uncompressed,
                TiffCompression::Deflate => Compression::Deflate(DeflateLevel::Balanced),
                TiffCompression::Lzw => Compression::Lzw,
            };
            let mut encoder = TiffEncoder::new(&mut writer)?.with_compression(compression);
            macro_rules! write_tiff {
                ($color:ty, $convert:expr) => {{
                    let mut tiff = encoder.new_image::<$color>(image.w, image.h)?;
                    let dir = tiff.encoder();
                    dir.write_tag(Tag::IccProfile, icc)?;
                    dir.write_tag(Tag::Orientation, 1u16)?;
                    dir.write_tag(Tag::ResolutionUnit, ResolutionUnit::Inch.to_u16())?;
                    dir.write_tag(
                        Tag::XResolution,
                        Rational {
                            n: settings.ppi,
                            d: 1,
                        },
                    )?;
                    dir.write_tag(
                        Tag::YResolution,
                        Rational {
                            n: settings.ppi,
                            d: 1,
                        },
                    )?;
                    if let Some(xmp) = &xmp {
                        dir.write_tag(Tag::Unknown(700), xmp.as_bytes())?;
                    }
                    for (tag, text) in metadata.ascii_tags(settings.metadata) {
                        dir.write_tag(Tag::from_u16_exhaustive(tag), text)?;
                    }
                    // The TIFF encoder activates compression in write_data.
                    let mut rgb = Vec::with_capacity(image.data.len() / 4 * 3);
                    for row in image.data.chunks_exact(image.w as usize * 4) {
                        check_cancelled(cancelled)?;
                        rgb.extend(samples(row).map($convert));
                    }
                    tiff.write_data(&rgb)?;
                }};
            }
            match depth {
                TiffDepth::Eight => write_tiff!(colortype::RGB8, u8_sample),
                TiffDepth::Sixteen => write_tiff!(colortype::RGB16, u16_sample),
                TiffDepth::Float => write_tiff!(colortype::RGB32Float, |sample| sample),
            }
        }
    }
    writer.flush()?;
    Ok(())
}

// Replace this backend with lx-jpeg when its encoder is available. The caller
// supplies packed, quantized RGB and keeps publication and cancellation here.
fn encode_jpeg(
    output: impl Write,
    rgb: &[u8],
    dimensions: (u32, u32),
    quality: u8,
    ppi: u16,
    icc: &[u8],
    exif: Option<Vec<u8>>,
) -> Result<()> {
    let mut jpeg = JpegEncoder::new_with_quality(output, quality);
    jpeg.set_pixel_density(PixelDensity::dpi(ppi));
    jpeg.set_icc_profile(icc.to_vec())?;
    if let Some(exif) = exif {
        jpeg.set_exif_metadata(exif)?;
    }
    jpeg.encode(rgb, dimensions.0, dimensions.1, ExtendedColorType::Rgb8)?;
    Ok(())
}

fn samples(rgba: &[f32]) -> impl Iterator<Item = f32> + '_ {
    rgba.chunks_exact(4)
        .flat_map(|pixel| pixel[..3].iter().copied())
}

fn u8_sample(sample: f32) -> u8 {
    (sample * 255.0).clamp(0.0, 255.0).round() as u8
}
fn u16_sample(sample: f32) -> u16 {
    (sample * 65535.0).clamp(0.0, 65535.0).round() as u16
}

// image emits SOI followed by an 18-byte JFIF APP0 segment. Keep JFIF first
// and insert the XMP APP1 packet before the encoder writes its other markers.
struct JpegXmp<'a, W> {
    writer: W,
    packet: &'a [u8],
    header: [u8; 20],
    count: usize,
}

impl<W: Write> Write for JpegXmp<'_, W> {
    fn write(&mut self, mut bytes: &[u8]) -> io::Result<usize> {
        let length = bytes.len();
        if self.count < self.header.len() {
            let copy = bytes.len().min(self.header.len() - self.count);
            self.header[self.count..self.count + copy].copy_from_slice(&bytes[..copy]);
            self.count += copy;
            bytes = &bytes[copy..];
            if self.count == self.header.len() {
                if !self.header.starts_with(b"\xff\xd8\xff\xe0\x00\x10JFIF\0") {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Unexpected JPEG encoder header",
                    ));
                }
                self.writer.write_all(&self.header)?;
                self.writer.write_all(self.packet)?;
            }
        }
        self.writer.write_all(bytes)?;
        Ok(length)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}
