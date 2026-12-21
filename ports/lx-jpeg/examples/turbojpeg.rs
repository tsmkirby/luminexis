//! File adapter for the installed TurboJPEG 3 oracle.
use std::{error::Error, fs};

use lx_jpeg::turbojpeg::{
    compress12, compress16, compress8, decompress12, decompress16, decompress8, decompress_header,
    jpeg_buffer_size, yuv_buffer_size, yuv_plane_height, yuv_plane_size, yuv_plane_width,
    CompressOptions, DecompressOptions, PackedImage, Region, Subsampling, SCALING_FACTORS,
};
use lx_jpeg::{ColorSpace, LosslessSettings, RestartInterval};

const SAMPLING: [Subsampling; 10] = [
    Subsampling::Unknown,
    Subsampling::S444,
    Subsampling::S422,
    Subsampling::S420,
    Subsampling::Gray,
    Subsampling::S440,
    Subsampling::S411,
    Subsampling::S441,
    Subsampling::S410,
    Subsampling::S24,
];

const COLORS: [ColorSpace; 12] = [
    ColorSpace::ExtRgb,
    ColorSpace::Bgr,
    ColorSpace::Rgbx,
    ColorSpace::Bgrx,
    ColorSpace::Xbgr,
    ColorSpace::Xrgb,
    ColorSpace::Gray,
    ColorSpace::Rgba,
    ColorSpace::Bgra,
    ColorSpace::Abgr,
    ColorSpace::Argb,
    ColorSpace::Cmyk,
];

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command] if command == "scales" => {
            for (num, den) in SCALING_FACTORS {
                println!("{num} {den}");
            }
        }
        [command, subsamp, width, height, alignment, stride] if command == "sizes" => {
            let subsamp = SAMPLING[(subsamp.parse::<i32>()? + 1) as usize];
            let (w, h, align, stride) = (
                width.parse()?,
                height.parse()?,
                alignment.parse()?,
                stride.parse()?,
            );
            println!(
                "{} {}",
                jpeg_buffer_size(w, h, subsamp).unwrap_or(0),
                yuv_buffer_size(w, align, h, subsamp).unwrap_or(0)
            );
            for component in 0..4 {
                println!(
                    "{} {} {}",
                    yuv_plane_width(component, w, subsamp).unwrap_or(0),
                    yuv_plane_height(component, h, subsamp).unwrap_or(0),
                    yuv_plane_size(component, w, stride, h, subsamp).unwrap_or(0)
                );
            }
        }
        [command, input, output, width, height, sub, alignment, flags, layout]
            if command == "yuv-compress" =>
        {
            let (width, height, sub, alignment): (u16, u16, i32, i32) = (
                width.parse()?,
                height.parse()?,
                sub.parse()?,
                alignment.parse()?,
            );
            let subsampling = SAMPLING[(sub + 1) as usize];
            let flags: u8 = flags.parse()?;
            let options = CompressOptions {
                quality: Some(89),
                subsampling,
                fast_dct: flags & 2 != 0,
                optimize: flags & 4 != 0,
                progressive: flags & 8 != 0,
                arithmetic: flags & 16 != 0,
                ..CompressOptions::default()
            };
            let samples = fs::read(input)?;
            let jpeg = if layout == "contiguous" {
                lx_jpeg::turbojpeg::compress_from_yuv8(
                    &samples, width, height, alignment, &options,
                )?
            } else {
                let mut rest = samples.as_slice();
                let mut planes = Vec::new();
                for i in 0..if subsampling == Subsampling::Gray {
                    1
                } else {
                    3
                } {
                    let w =
                        yuv_plane_width(i, i32::from(width), subsampling).ok_or("width")? as usize;
                    let h = yuv_plane_height(i, i32::from(height), subsampling).ok_or("height")?
                        as usize;
                    let stride = w + alignment as usize + i as usize;
                    let (samples, next) = rest.split_at(stride * h);
                    rest = next;
                    planes.push(lx_jpeg::RawEncodePlane { samples, stride });
                }
                lx_jpeg::turbojpeg::compress_from_yuv_planes8(&planes, width, height, &options)?
            };
            fs::write(output, jpeg)?;
        }
        [command, input, output, alignment, num, den, layout] if command == "yuv-decompress" => {
            let jpeg = fs::read(input)?;
            let header = decompress_header(&jpeg)?;
            let options = DecompressOptions {
                scale: (num.parse()?, den.parse()?),
                ..DecompressOptions::default()
            };
            let (num, den) = options.scale;
            let scaled = |n| (u32::from(n) * u32::from(num)).div_ceil(u32::from(den)) as i32;
            let (width, height) = (scaled(header.width), scaled(header.height));
            let alignment: i32 = alignment.parse()?;
            let subsampling = header.subsampling;
            if layout == "contiguous" {
                let len =
                    yuv_buffer_size(width, alignment, height, subsampling).ok_or("buffer size")?;
                let mut data = vec![0xa5; len];
                lx_jpeg::turbojpeg::decompress_to_yuv8(&jpeg, &mut data, alignment, &options)?;
                fs::write(output, data)?;
            } else {
                let count = if subsampling == Subsampling::Gray {
                    1
                } else {
                    3
                };
                let mut planes = Vec::new();
                for i in 0..count {
                    let w = yuv_plane_width(i, width, subsampling).ok_or("width")? as usize;
                    let h = yuv_plane_height(i, height, subsampling).ok_or("height")? as usize;
                    let stride = w + alignment as usize + i as usize;
                    planes.push((vec![0xa5; stride * h], stride));
                }
                let mut views: Vec<_> = planes
                    .iter_mut()
                    .map(|(samples, stride)| lx_jpeg::turbojpeg::YuvPlaneMut {
                        samples,
                        stride: *stride,
                    })
                    .collect();
                lx_jpeg::turbojpeg::decompress_to_yuv_planes8(&jpeg, &mut views, &options)?;
                let data: Vec<_> = planes
                    .into_iter()
                    .flat_map(|(samples, _)| samples)
                    .collect();
                fs::write(output, data)?;
            }
        }
        [command, input, output, width, height, format, pitch, sub, alignment, layout, bottom_up]
            if matches!(command.as_str(), "encode-yuv" | "decode-yuv") =>
        {
            use lx_jpeg::turbojpeg::{
                decode_yuv8, decode_yuv_planes8, encode_yuv8, encode_yuv_planes8,
                PackedDestination, YuvPlaneMut,
            };
            let (width, height, sub, alignment): (u16, u16, i32, i32) = (
                width.parse()?,
                height.parse()?,
                sub.parse()?,
                alignment.parse()?,
            );
            let pitch: usize = pitch.parse()?;
            let color = COLORS[format.parse::<usize>()?];
            let subsampling = SAMPLING[(sub + 1) as usize];
            let bottom_up = bottom_up == "1";
            let source = fs::read(input)?;
            let mut extents = Vec::new();
            let separate = layout == "planes";
            for i in 0..if subsampling == Subsampling::Gray {
                1
            } else {
                3
            } {
                let w = yuv_plane_width(i, i32::from(width), subsampling).ok_or("width")? as usize;
                let h =
                    yuv_plane_height(i, i32::from(height), subsampling).ok_or("height")? as usize;
                let stride = if separate {
                    w + alignment as usize + i as usize
                } else {
                    w.div_ceil(alignment as usize) * alignment as usize
                };
                extents.push((stride, stride * h));
            }
            let result = if command == "encode-yuv" {
                let image = PackedImage {
                    samples: &source,
                    width: usize::from(width),
                    height: usize::from(height),
                    pitch,
                    color,
                };
                let options = CompressOptions {
                    subsampling,
                    bottom_up,
                    ..CompressOptions::default()
                };
                let mut destination = vec![0xa5; extents.iter().map(|(_, size)| size).sum()];
                if separate {
                    let mut rest = destination.as_mut_slice();
                    let mut views = Vec::new();
                    for (stride, len) in extents {
                        let (samples, next) = rest.split_at_mut(len);
                        views.push(YuvPlaneMut { samples, stride });
                        rest = next;
                    }
                    encode_yuv_planes8(image, &mut views, &options)?;
                } else {
                    encode_yuv8(image, &mut destination, alignment, &options)?;
                }
                destination
            } else {
                let mut destination = vec![0xa5; pitch * usize::from(height)];
                let output = PackedDestination {
                    samples: &mut destination,
                    pitch,
                    color,
                    bottom_up,
                };
                if separate {
                    let mut rest = source.as_slice();
                    let mut views = Vec::new();
                    for (stride, len) in extents {
                        let (samples, next) = rest.split_at(len);
                        views.push(lx_jpeg::RawEncodePlane { samples, stride });
                        rest = next;
                    }
                    decode_yuv_planes8(&views, [width, height], subsampling, output)?;
                } else {
                    decode_yuv8(&source, [width, height], alignment, subsampling, output)?;
                }
                destination
            };
            fs::write(output, result)?;
        }
        [command, input, icc] if command == "header" => {
            let header = decompress_header(&fs::read(input)?)?;
            let color = match header.color {
                ColorSpace::Rgb => 0,
                ColorSpace::YCbCr => 1,
                ColorSpace::Gray => 2,
                ColorSpace::Cmyk => 3,
                ColorSpace::Ycck => 4,
                _ => -1,
            };
            println!(
                "{} {} {} {} {} {} {} {} {} {} {} {} {}",
                header.width,
                header.height,
                header.precision,
                header.subsampling as i8,
                color,
                u8::from(header.progressive),
                u8::from(header.arithmetic),
                u8::from(header.lossless.is_some()),
                header.lossless.map_or(0, |settings| settings.predictor),
                header.scan_low,
                header.jfif.density[0],
                header.jfif.density[1],
                header.jfif.density_unit
            );
            assert!(header.warnings.is_empty());
            fs::write(icc, header.icc_profile.unwrap_or_default())?;
        }
        [command, input, output, bits, pixel_format, pitch, rows, num, den, x, y, width, height, flags]
            if command == "decompress" =>
        {
            let color = COLORS[pixel_format.parse::<usize>()?];
            let bits: u8 = bits.parse()?;
            let pitch: usize = pitch.parse()?;
            let rows: usize = rows.parse()?;
            let flags: u8 = flags.parse()?;
            let options = DecompressOptions {
                scale: (num.parse()?, den.parse()?),
                crop: Region {
                    x: x.parse()?,
                    y: y.parse()?,
                    width: width.parse()?,
                    height: height.parse()?,
                },
                bottom_up: flags & 1 != 0,
                fast_dct: flags & 2 != 0,
                fast_upsample: flags & 4 != 0,
                ..DecompressOptions::default()
            };
            let jpeg = fs::read(input)?;
            if bits == 8 {
                let mut decoded = vec![0xa5; pitch * rows];
                let info = decompress8(&jpeg, &mut decoded, pitch, color, &options)?;
                assert_eq!(rows, info.height);
                assert!(info.warnings.is_empty());
                fs::write(output, decoded)?;
            } else {
                let mut decoded = vec![0xa5a5; pitch * rows];
                let decode = if bits == 12 {
                    decompress12
                } else {
                    decompress16
                };
                let info = decode(&jpeg, &mut decoded, pitch, color, &options)?;
                assert_eq!(rows, info.height);
                assert!(info.warnings.is_empty());
                let bytes: Vec<_> = decoded.into_iter().flat_map(u16::to_le_bytes).collect();
                fs::write(output, bytes)?;
            }
        }
        [command, input, output, width, height, pitch, pixel_format, subsamp, precision, lossless, flags, restart, icc]
            if command == "compress" =>
        {
            let color = COLORS[pixel_format.parse::<usize>()?];
            let (width, height, pitch) = (width.parse()?, height.parse()?, pitch.parse()?);
            let precision = precision.parse::<u8>()?;
            let flags = flags.parse::<u8>()?;
            let profile = fs::read(icc)?;
            let options = CompressOptions {
                quality: Some(89),
                subsampling: SAMPLING[(subsamp.parse::<i32>()? + 1) as usize],
                bottom_up: flags & 1 != 0,
                fast_dct: flags & 2 != 0,
                optimize: flags & 4 != 0,
                progressive: flags & 8 != 0,
                arithmetic: flags & 16 != 0,
                lossless: (lossless == "1").then_some(LosslessSettings {
                    precision,
                    predictor: 7,
                    point_transform: 1,
                }),
                restart: RestartInterval::Rows(restart.parse()?),
                icc_profile: &profile,
                ..CompressOptions::default()
            };
            let source = fs::read(input)?;
            let jpeg = if precision <= 8 {
                compress8(
                    PackedImage {
                        samples: &source,
                        width,
                        height,
                        pitch,
                        color,
                    },
                    &options,
                )?
            } else {
                let words: Vec<_> = source
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(u16::from_le_bytes)
                    .collect();
                let image = PackedImage {
                    samples: &words,
                    width,
                    height,
                    pitch,
                    color,
                };
                if precision <= 12 {
                    compress12(image, &options)?
                } else {
                    compress16(image, &options)?
                }
            };
            fs::write(output, jpeg)?;
        }
        _ => return Err("unknown oracle request".into()),
    }
    Ok(())
}
