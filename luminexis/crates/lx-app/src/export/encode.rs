use super::{
    Format, JpegSubsampling, Metadata, Result, Settings, TiffCompression, TiffDepth,
    check_cancelled,
    exif::{Exif, Ifd},
};
use lx_core::ImageF32;
use lx_jpeg::{DctMethod, EncodeOptions, JfifHeader, Marker, encode_rgb};
use std::{
    borrow::Cow,
    fmt::Write as _,
    fs::File,
    io::{BufWriter, Write},
    sync::atomic::AtomicBool,
};
use tiff::{
    Directory,
    encoder::{
        Compression, DeflateLevel, DirectoryEncoder, Rational, TiffEncoder, TiffKind, colortype,
    },
    tags::{ResolutionUnit, Tag, Type},
};

pub(super) fn write(
    file: &mut File,
    image: &ImageF32,
    icc: &[u8],
    settings: &Settings,
    metadata: &Metadata,
    camera_exif: Option<Exif>,
    cancelled: &AtomicBool,
) -> Result<()> {
    let mut writer = BufWriter::new(file);
    let xmp = metadata.xmp(settings);
    match settings.format {
        Format::Jpeg {
            quality,
            subsampling,
        } => {
            if quality > 100 {
                return Err("JPEG quality must be between 0 and 100".into());
            }
            const EXIF_ID: &[u8] = b"Exif\0\0";
            const XMP_ID: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
            let exif = camera_exif
                .map(|exif| exif.packet(false))
                .or_else(|| metadata.exif(settings.metadata))
                .map(|data| [EXIF_ID, &data].concat());
            let xmp = xmp.map(|data| [XMP_ID, data.as_bytes()].concat());
            let mut markers = Vec::with_capacity(2);
            // darktable's metadata rewrite places EXIF and XMP after JFIF and before ICC.
            for (kind, packet) in [("EXIF", &exif), ("XMP", &xmp)] {
                if let Some(payload) = packet {
                    if payload.len() > 65_533 {
                        return Err(format!("{kind} packet is too large for JPEG").into());
                    }
                    markers.push(Marker {
                        code: 0xe1,
                        payload,
                    });
                }
            }
            let options = EncodeOptions {
                markers: &markers,
                icc_profile: icc,
                ..jpeg_options(quality, subsampling, settings.ppi as u16)
            };
            let mut rgb = Vec::with_capacity(image.data.len() / 4 * 3);
            for row in image.data.chunks_exact(image.w as usize * 4) {
                check_cancelled(cancelled)?;
                rgb.extend(samples(row).map(u8_sample));
            }
            let jpeg = encode_rgb(&rgb, image.w as usize, image.h as usize, &options)?;
            writer.write_all(&jpeg)?;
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
            let camera_exif = camera_exif.map(|exif| exif.packet(true));
            if camera_exif.is_none() {
                info.exif_metadata = metadata.exif(settings.metadata).map(Cow::Owned);
            }
            let ppm = (f64::from(settings.ppi) / 0.0254).round() as u32;
            info.pixel_dims = Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            });
            let mut encoder = png::Encoder::with_info(&mut writer, info)?;
            if let Some(camera_exif) = camera_exif {
                encoder
                    .add_ztxt_chunk("Raw profile type exif".into(), png_exif_text(&camera_exif))?;
            }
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
            let (photo, gps) = if let Some(exif) = &camera_exif {
                let mut directory = encoder.extra_directory()?;
                write_exif_ifd(
                    &mut directory,
                    &exif.photo,
                    compression == Compression::Uncompressed,
                )?;
                let photo = directory.finish_with_offsets()?.offset;
                let gps = if exif.gps.is_empty() {
                    None
                } else {
                    let mut directory = encoder.extra_directory()?;
                    write_exif_ifd(&mut directory, &exif.gps, false)?;
                    Some(directory.finish_with_offsets()?.offset)
                };
                (Some(photo), gps)
            } else {
                (None, None)
            };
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
                    if let Some(exif) = &camera_exif {
                        write_exif_ifd(dir, &exif.image, false)?;
                        if let Some(photo) = photo {
                            dir.write_tag(Tag::ExifDirectory, photo)?;
                        }
                        if let Some(gps) = gps {
                            dir.write_tag(Tag::GpsDirectory, gps)?;
                        }
                    } else {
                        for (tag, text) in metadata.ascii_tags(settings.metadata) {
                            dir.write_tag(Tag::from_u16_exhaustive(tag), text)?;
                        }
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

// The Windows oracle uses Exiv2 0.27.7 and stores EXIF in a legacy zTXt chunk.
fn png_exif_text(exif: &[u8]) -> String {
    let mut text = format!("\nexif\n{:8}", exif.len() + 6);
    let bytes = b"Exif\0\0".iter().chain(exif);
    for (index, byte) in bytes.enumerate() {
        if index % 36 == 0 {
            text.push('\n');
        }
        let _ = write!(text, "{byte:02x}");
    }
    text.push('\n');
    text
}

fn write_exif_ifd<W: Write + std::io::Seek, K: TiffKind>(
    encoder: &mut DirectoryEncoder<'_, W, K>,
    ifd: &Ifd,
    remove_dimensions: bool,
) -> Result<()> {
    let mut directory = Directory::empty();
    for (&tag, value) in ifd {
        if remove_dimensions && matches!(tag, 0xa002 | 0xa003) {
            continue;
        }
        if let Some(kind) = Type::from_u16(value.kind) {
            let entry = encoder.write_entry_bytes(kind, &value.bytes)?;
            directory.extend([(Tag::from_u16_exhaustive(tag), entry)]);
        }
    }
    encoder.extend_from(&directory);
    Ok(())
}

// Match darktable 5.6.2 src/imageio/format/jpeg.c, including its quality cutoffs.
fn jpeg_options(quality: u8, subsampling: JpegSubsampling, ppi: u16) -> EncodeOptions<'static> {
    let luma = match subsampling {
        JpegSubsampling::Auto if quality > 92 => [1, 1],
        JpegSubsampling::Auto if quality > 90 => [2, 1],
        JpegSubsampling::Auto | JpegSubsampling::S420 => [2, 2],
        JpegSubsampling::S444 => [1, 1],
        JpegSubsampling::S440 => [1, 2],
        JpegSubsampling::S422 => [2, 1],
    };
    EncodeOptions {
        quality: i32::from(quality),
        sampling: Some([luma, [1, 1], [1, 1], [1, 1]]),
        dct_method: match quality {
            0..=49 => DctMethod::Ifast,
            96..=100 => DctMethod::Float,
            _ => DctMethod::Islow,
        },
        smoothing: match quality {
            0..=39 => 60,
            40..=59 => 40,
            60..=79 => 20,
            _ => 0,
        },
        optimize_huffman: true,
        jfif: Some(Some(JfifHeader {
            density_unit: 1,
            density: [ppi; 2],
            ..JfifHeader::default()
        })),
        ..EncodeOptions::default()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn darktable_jpeg_quality_cutoffs_and_sampling_overrides() {
        use DctMethod::{Float, Ifast, Islow};
        use JpegSubsampling::{Auto, S420, S422, S440, S444};

        for (quality, dct, smoothing, luma) in [
            (0, Ifast, 60, [2, 2]),
            (39, Ifast, 60, [2, 2]),
            (40, Ifast, 40, [2, 2]),
            (49, Ifast, 40, [2, 2]),
            (50, Islow, 40, [2, 2]),
            (59, Islow, 40, [2, 2]),
            (60, Islow, 20, [2, 2]),
            (79, Islow, 20, [2, 2]),
            (80, Islow, 0, [2, 2]),
            (90, Islow, 0, [2, 2]),
            (91, Islow, 0, [2, 1]),
            (92, Islow, 0, [2, 1]),
            (93, Islow, 0, [1, 1]),
            (95, Islow, 0, [1, 1]),
            (96, Float, 0, [1, 1]),
            (100, Float, 0, [1, 1]),
        ] {
            let options = jpeg_options(quality, Auto, 300);
            assert_eq!(options.quality, i32::from(quality));
            assert_eq!(options.dct_method, dct);
            assert_eq!(options.smoothing, smoothing);
            assert_eq!(options.sampling, Some([luma, [1, 1], [1, 1], [1, 1]]));
            assert!(options.optimize_huffman && options.force_baseline);
            assert!(matches!(
                options.progression,
                lx_jpeg::Progression::Sequential
            ));
        }
        for (mode, luma) in [
            (S444, [1, 1]),
            (S440, [1, 2]),
            (S422, [2, 1]),
            (S420, [2, 2]),
        ] {
            for quality in [20, 100] {
                assert_eq!(
                    jpeg_options(quality, mode, 300).sampling,
                    Some([luma, [1, 1], [1, 1], [1, 1]])
                );
            }
        }
    }
}
