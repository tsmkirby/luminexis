use super::{
    Format, JpegSubsampling, Metadata, MetadataMode, OutputProfile, Result, Samples, Settings,
    TiffCompression, TiffDepth, check_cancelled,
    exif::{Exif, INTEROP, Ifd, Value as ExifValue},
    iptc::Iptc,
};
use flate2::{Compression as ZlibLevel, write::ZlibEncoder};
use lx_core::ImageF32;
use lx_jpeg::{DctMethod, EncodeOptions, JfifHeader, Marker, encode_rgb_rows};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    sync::atomic::AtomicBool,
};
use tiff::{
    Directory,
    encoder::{
        Compression, DeflateLevel, DirectoryEncoder, Rational, TiffEncoder, TiffKind, TiffValue,
        colortype::{self, ColorType},
        compression::{CompressionAlgorithm, Deflate, Lzw},
    },
    tags::{CompressionMethod, Predictor, ResolutionUnit, Tag, Type},
};

/// Deflate level for PNG image data. darktable's PNG slider defaults to 5 and
/// its TIFF level to 6; level 6 keeps our files at darktable's size while the
/// blocks are spread over every thread.
const PNG_LEVEL: u32 = 6;

pub(super) fn write(
    file: &mut File,
    samples: Samples<'_>,
    icc: &[u8],
    settings: &Settings,
    metadata: &Metadata,
    source: &Path,
    output: &Path,
    cancelled: &AtomicBool,
) -> Result<()> {
    let mut writer = BufWriter::new(file);
    let (w, h) = samples.size();
    let xmp = metadata.xmp(settings, source);
    let (camera_exif, iptc) = if settings.metadata == MetadataMode::All {
        (
            Exif::from_source(source, settings, metadata, w, h),
            Iptc::from_source(source),
        )
    } else {
        (None, None)
    };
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
                .map(|exif| exif.packet_within(false, super::exif::JPEG_EXIF_BUDGET))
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
            check_cancelled(cancelled)?;
            let profile = std::env::var_os("LX_PIPE_STAGE_MS").is_some();
            let start = std::time::Instant::now();
            let width = w as usize;
            let jpeg = encode_rgb_rows(
                width,
                h as usize,
                &options,
                &|row, rgb| match samples {
                    Samples::Float(image) => pack_pixels(&image.data[row * width * 4..], rgb, u8_sample),
                    Samples::Rgb8 { data, .. } => rgb.copy_from_slice(&data[row * width * 3..][..rgb.len()]),
                },
                &|strips, job| lx_par::par_index(strips, 1, job),
            )?;
            let encoded = std::time::Instant::now();
            if let Some(iptc) = &iptc {
                iptc.write_jpeg(&mut writer, &jpeg)?;
            } else {
                writer.write_all(&jpeg)?;
            }
            if profile {
                writer.flush()?;
                eprintln!("lx-export JPEG encode={:?} write_flush={:?}",
                    encoded - start, encoded.elapsed());
            }
        }
        Format::Png { sixteen_bit } => {
            let image = samples.float()?;
            let mut info = png::Info::with_size(image.w, image.h);
            info.color_type = png::ColorType::Rgb;
            info.bit_depth = if sixteen_bit {
                png::BitDepth::Sixteen
            } else {
                png::BitDepth::Eight
            };
            let mut encoder = png::Encoder::with_info(&mut writer, info)?;
            // The pixels never reach libpng's own deflate: `png_data` filters the
            // rows and compresses them across the pool, then writes the IDAT
            // chunks itself. The setting below is only the level the reader is
            // told about, and the two are the same number.
            encoder.set_compression(png::Compression::Default);
            encoder.set_filter(png::FilterType::Sub);
            encoder.set_adaptive_filter(png::AdaptiveFilterType::NonAdaptive);
            let mut encoder = encoder.write_header()?;
            let exif = camera_exif
                .map(|exif| exif.packet(false))
                .or_else(|| metadata.exif(settings.metadata));
            if let Some(exif) = exif {
                encoder.write_chunk(png::chunk::ChunkType(*b"eXIf"), &exif)?;
            }
            if let Some(iptc) = &iptc {
                let mut packet =
                    ZlibEncoder::new(b"Raw profile type iptc\0\0".to_vec(), ZlibLevel::best());
                packet.write_all(iptc.png_text().as_bytes())?;
                encoder.write_chunk(png::chunk::ChunkType(*b"zTXt"), &packet.finish()?)?;
            }
            encoder.write_chunk(png::chunk::ChunkType(*b"iCCP"), &png_icc(icc)?)?;
            if let Some(xmp) = xmp {
                encoder.write_text_chunk(&png::text_metadata::ITXtChunk::new(
                    "XML:com.adobe.xmp",
                    xmp,
                ))?;
            }
            let cicp = match settings.profile {
                OutputProfile::Srgb => Some([1, 13, 0, 1]),
                OutputProfile::Rec2020 => Some([9, 8, 0, 1]),
                OutputProfile::DisplayP3 => Some([12, 13, 0, 1]),
                _ => None,
            };
            if let Some(cicp) = cicp {
                encoder.write_chunk(png::chunk::ChunkType(*b"cICP"), &cicp)?;
            }
            check_cancelled(cancelled)?;
            let packed = std::time::Instant::now();
            let bytes = if sixteen_bit {
                pack_rgb16_be(image)
            } else {
                pack_rgb8(image)
            };
            let packed_at = std::time::Instant::now();
            // darktable 5.6.2 leaves libpng at compression level 5 with per-row
            // Sub filtering. We compress the same filtered bytes, but split the
            // deflate stream across the pool the way `pigz` does, so the file
            // size stays darktable's while the time is shared by every thread.
            let filtered = super::png_data::filter_rows(
                &bytes,
                image.w as usize,
                image.h as usize,
                if sixteen_bit { 6 } else { 3 },
            );
            let filtered_at = std::time::Instant::now();
            let stream = super::png_data::zlib_stream(&filtered, PNG_LEVEL, cancelled)?;
            drop(filtered);
            drop(bytes);
            let deflated_at = std::time::Instant::now();
            for chunk in super::png_data::idat_chunks(&stream) {
                encoder.write_chunk(png::chunk::IDAT, chunk)?;
            }
            encoder.finish()?;
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!(
                    "lx-export PNG pack={:?} filter={:?} deflate={:?} write={:?} ({} bytes)",
                    packed_at - packed,
                    filtered_at - packed_at,
                    deflated_at - filtered_at,
                    deflated_at.elapsed(),
                    stream.len()
                );
            }
        }
        Format::Tiff { depth, compression } => {
            let image = samples.float()?;
            let compression = match compression {
                TiffCompression::None => Compression::Uncompressed,
                // darktable's default TIFF compression is deflate *with the
                // horizontal predictor* (tiff.c: compress == 2), and the
                // predictor is most of its size advantage on 16-bit rows.
                // libtiff runs zlib at the configured level; we keep level 6,
                // which is darktable's default, because level 9 is 5% larger
                // on predicted 16-bit rows and more than twice as slow.
                TiffCompression::Deflate => Compression::Deflate(DeflateLevel::Balanced),
                TiffCompression::Lzw => Compression::Lzw,
            };
            // The horizontal predictor only applies to integer samples. darktable
            // writes the floating-point predictor for 32-bit float TIFF, which
            // this encoder does not implement, so float stays unpredicted.
            let predictor = matches!(compression, Compression::Deflate(_))
                && !matches!(depth, TiffDepth::Float);
            let mut encoder = TiffEncoder::new(&mut writer)?;
            let (photo, gps) = if let Some(exif) = &camera_exif {
                let mut photo_ifd = exif.photo.clone();
                if !exif.interop.is_empty() {
                    let mut directory = encoder.extra_directory()?;
                    write_exif_ifd(&mut directory, &exif.interop, false)?;
                    photo_ifd.insert(
                        INTEROP,
                        ExifValue {
                            kind: 4,
                            bytes: directory
                                .finish_with_offsets()?
                                .offset
                                .to_ne_bytes()
                                .to_vec(),
                        },
                    );
                }
                let mut directory = encoder.extra_directory()?;
                write_exif_ifd(
                    &mut directory,
                    &photo_ifd,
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
                ($color:ty, $convert:expr, $sample_size:expr) => {{
                    let mut directory = encoder.image_directory()?;
                    let dir = &mut directory;
                    // darktable writes one row per strip (TIFFDefaultStripSize
                    // with no rows-per-strip hint). Wider strips give deflate
                    // more context: at 1 MiB a 16-bit row pair costs 1.8% less
                    // and an 8-bit one 2.7% less, which is what closes the
                    // compressed-TIFF size gap against libtiff.
                    let strip_rows = ((1024 * 1024) / (u64::from(image.w) * 3 * $sample_size))
                        .max(1)
                        .min(u64::from(image.h))
                        as u32;
                    tiff_image_tags::<$color, _, _>(dir, image, compression, predictor)?;
                    write_raw_tiff_tag(dir, Tag::IccProfile, Type::UNDEFINED, icc)?;
                    dir.write_tag(Tag::NewSubfileType, 0u32)?;
                    dir.write_tag(Tag::PlanarConfiguration, 1u16)?;
                    if let Ok(width) = u16::try_from(image.w) {
                        dir.write_tag(Tag::ImageWidth, width)?;
                    }
                    if let Ok(height) = u16::try_from(image.h) {
                        dir.write_tag(Tag::ImageLength, height)?;
                    }
                    dir.write_tag(Tag::RowsPerStrip, strip_rows as u16)?;
                    if settings.metadata == MetadataMode::All {
                        dir.write_tag(Tag::Orientation, 1u16)?;
                        let absolute = std::path::absolute(output)?;
                        let name = absolute.to_string_lossy();
                        #[cfg(windows)]
                        let name = name.replace('\\', "/");
                        let mut name = name.as_bytes().to_vec();
                        name.push(0);
                        write_raw_tiff_tag(dir, Tag::Unknown(269), Type::ASCII, &name)?;
                    }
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
                    if let Some(iptc) = &iptc {
                        // Exiv2 stores the IIM byte stream padded to a TIFF LONG boundary.
                        write_raw_tiff_tag(
                            dir,
                            Tag::Unknown(33723),
                            Type::LONG,
                            &iptc.tiff_data(),
                        )?;
                    }
                    if let Some(exif) = &camera_exif {
                        let mut image = exif.image.clone();
                        for tag in [
                            0x00fe, 0x0100, 0x0101, 0x0102, 0x0103, 0x0106, 0x0111, 0x0112, 0x0115,
                            0x0116, 0x0117, 0x011a, 0x011b, 0x011c, 0x0128, 0x0214, 0x8769, 0x8825,
                            0x02bc, 700, 33723,
                        ] {
                            image.remove(&tag);
                        }
                        image.retain(|tag, _| !super::exif::describes_tiff_pixels(*tag));
                        write_exif_ifd(dir, &image, false)?;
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
                    check_cancelled(cancelled)?;
                    let rgb = pack_tiff(image, $convert);
                    let row = image.w as usize * 3;
                    write_tiff_strips::<$color, _, _>(
                        dir, &rgb, row, strip_rows as usize * row, compression, predictor, cancelled,
                    )?;
                    directory.finish()?;
                }};
            }
            match depth {
                TiffDepth::Eight => write_tiff!(colortype::RGB8, u8_sample, 1),
                TiffDepth::Sixteen => write_tiff!(colortype::RGB16, u16_sample, 2),
                TiffDepth::Float => write_tiff!(colortype::RGB32Float, |sample| sample, 4),
            }
        }
    }
    writer.flush()?;
    Ok(())
}

fn png_icc(icc: &[u8]) -> Result<Vec<u8>> {
    let description = lx_cms::Profile::from_bytes(icc)?.description_ascii()?;
    // PNG keywords permit Latin-1 but exclude controls and repeated spaces.
    let mut keyword = Vec::with_capacity(81);
    for word in description.split(|byte| !matches!(byte, 33..=126 | 161..=255)) {
        if word.is_empty() {
            continue;
        }
        if !keyword.is_empty() && keyword.len() < 79 {
            keyword.push(b' ');
        }
        keyword.extend(word.iter().take(79 - keyword.len()));
        if keyword.len() == 79 {
            break;
        }
    }
    if keyword.last() == Some(&b' ') {
        keyword.pop();
    }
    if keyword.is_empty() {
        keyword.extend_from_slice(b"icc");
    }
    keyword.extend_from_slice(&[0, 0]);
    let mut compressed = ZlibEncoder::new(keyword, ZlibLevel::default());
    compressed.write_all(icc)?;
    Ok(compressed.finish()?)
}

/// The tags that `ImageEncoder` writes before the pixels, in its order.
fn tiff_image_tags<C: ColorType, W: Write + std::io::Seek, K: TiffKind>(
    dir: &mut DirectoryEncoder<'_, W, K>,
    image: &ImageF32,
    compression: Compression,
    predictor: bool,
) -> Result<()> {
    let method = match compression {
        Compression::Deflate(_) => CompressionMethod::Deflate,
        Compression::Lzw => CompressionMethod::LZW,
        _ => CompressionMethod::None,
    };
    let predictor = if predictor { Predictor::Horizontal } else { Predictor::None };
    dir.write_tag(Tag::ImageWidth, image.w)?;
    dir.write_tag(Tag::ImageLength, image.h)?;
    dir.write_tag(Tag::Compression, method.to_u16())?;
    dir.write_tag(Tag::Predictor, predictor.to_u16())?;
    dir.write_tag(Tag::PhotometricInterpretation, C::TIFF_VALUE.to_u16())?;
    dir.write_tag(Tag::SamplesPerPixel, C::BITS_PER_SAMPLE.len() as u16)?;
    // Replaced by the caller. A tag of this size is written to the file at
    // once, so leaving it out would move everything after it.
    for tag in [Tag::XResolution, Tag::YResolution] {
        dir.write_tag(tag, Rational { n: 1, d: 1 })?;
    }
    Ok(())
}

/// `ImageEncoder::write_data` with the strips compressed across the pool. Each
/// strip is a stream of its own, so the file has the same bytes.
fn write_tiff_strips<C: ColorType, W: Write + std::io::Seek, K: TiffKind>(
    dir: &mut DirectoryEncoder<'_, W, K>,
    samples: &[C::Inner],
    row: usize,
    strip: usize,
    compression: Compression,
    predictor: bool,
    cancelled: &AtomicBool,
) -> Result<()>
where
    C::Inner: Sync,
    [C::Inner]: TiffValue,
{
    let strips: Vec<_> = samples.chunks(strip).collect();
    let mut offsets = Vec::with_capacity(strips.len());
    let mut lengths = Vec::with_capacity(strips.len());
    // A batch bounds the finished strips in memory and lets a cancel through.
    for batch in strips.chunks(4 * lx_par::threads()) {
        check_cancelled(cancelled)?;
        if compression == Compression::Uncompressed {
            for &strip in batch {
                offsets.push(u32::try_from(dir.write_data(strip)?)?);
                lengths.push(u32::try_from(strip.bytes())?);
            }
            continue;
        }
        let packed = lx_par::par_map_index(batch.len(), 1, |index| -> std::io::Result<Vec<u8>> {
            let mut predicted = Vec::new();
            let mut strip = batch[index];
            if predictor {
                predicted.reserve_exact(strip.len());
                for row in strip.chunks_exact(row) {
                    C::horizontal_predict(row, &mut predicted);
                }
                strip = &predicted;
            }
            let mut out = Vec::new();
            match compression {
                Compression::Deflate(level) => Deflate::with_level(level).write_to(&mut out, &strip.data())?,
                _ => Lzw.write_to(&mut out, &strip.data())?,
            };
            Ok(out)
        });
        for bytes in packed {
            let bytes = bytes?;
            offsets.push(u32::try_from(dir.write_data(&bytes[..])?)?);
            lengths.push(u32::try_from(bytes.len())?);
        }
    }
    dir.write_tag(Tag::BitsPerSample, C::BITS_PER_SAMPLE)?;
    let formats: Vec<_> = C::SAMPLE_FORMAT.iter().map(|format| format.to_u16()).collect();
    dir.write_tag(Tag::SampleFormat, &formats[..])?;
    dir.write_tag(Tag::StripOffsets, &offsets[..])?;
    dir.write_tag(Tag::StripByteCounts, &lengths[..])?;
    Ok(())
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

fn write_raw_tiff_tag<W: Write + std::io::Seek, K: TiffKind>(
    encoder: &mut DirectoryEncoder<'_, W, K>,
    tag: Tag,
    kind: Type,
    bytes: &[u8],
) -> Result<()> {
    let entry = encoder.write_entry_bytes(kind, bytes)?;
    let mut directory = Directory::empty();
    directory.extend([(tag, entry)]);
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

pub(super) fn pack_rgb8(image: &ImageF32) -> Vec<u8> {
    pack_tiff(image, u8_sample)
}

pub(super) fn pack_rgb16_be(image: &ImageF32) -> Vec<u8> {
    let pixels = image.w as usize * image.h as usize;
    let mut out = vec![0u8; pixels * 6];
    pack_rows(image, |row, dest| {
        for (pixel, chunk) in row.chunks_exact(4).zip(dest.chunks_exact_mut(6)) {
            chunk[..2].copy_from_slice(&u16_sample(pixel[0]).to_be_bytes());
            chunk[2..4].copy_from_slice(&u16_sample(pixel[1]).to_be_bytes());
            chunk[4..].copy_from_slice(&u16_sample(pixel[2]).to_be_bytes());
        }
    }, &mut out, 6);
    out
}

fn pack_tiff<T: Copy + Send>(image: &ImageF32, convert: impl Fn(f32) -> T + Sync) -> Vec<T> {
    let convert = &convert;
    let pixels = image.w as usize * image.h as usize;
    let mut out = vec![convert(0.0); pixels * 3];
    lx_par::par_bands_mut(&mut out, 3, 4096, |start, band| {
        pack_pixels(&image.data[start * 4..], band, convert);
    });
    out
}

pub(super) fn pack_pixels<T>(pixels: &[f32], out: &mut [T], convert: impl Fn(f32) -> T) {
    for (pixel, sample) in pixels.chunks_exact(4).zip(out.chunks_exact_mut(3)) {
        sample[0] = convert(pixel[0]);
        sample[1] = convert(pixel[1]);
        sample[2] = convert(pixel[2]);
    }
}

fn pack_rows(image: &ImageF32, convert_row: impl Fn(&[f32], &mut [u8]) + Sync, out: &mut [u8], stride: usize) {
    let width = image.w as usize;
    let convert_row = &convert_row;
    lx_par::par_bands_mut(out, width * stride, 2, |start, band| {
        for (row, dest) in image.data[start * width * 4..].chunks_exact(width * 4)
            .zip(band.chunks_exact_mut(width * stride))
        {
            convert_row(row, dest);
        }
    });
}

pub(super) fn u8_sample(sample: f32) -> u8 {
    (sample * 255.0).clamp(0.0, 255.0).round() as u8
}
pub(super) fn u16_sample(sample: f32) -> u16 {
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
