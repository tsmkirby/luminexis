use lx_jpeg::{
    decode_with_diagnostics, decode_with_palette, BufferedDecoder, ColorSpace, DctMethod,
    DecodeOptions, DitherMode, HorizontalCrop, PixelImage, ScanlineDecoder,
};
use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [input, output, fancy, color, x86_idct, dct, scaling @ ..] = args.as_slice() else {
        return Err(
            "usage: pixels INPUT OUTPUT FANCY OUT_COLOR X86_IDCT DCT [SCALE_NUM SCALE_DENOM [OUTPUT_PRECISION [DITHER [SIGNED_COLORS [external]]]]]"
                .into(),
        );
    };
    let color_space = match color.parse::<i32>()? {
        -1 => ColorSpace::Default,
        0 => ColorSpace::Unknown,
        1 => ColorSpace::Gray,
        2 => ColorSpace::Rgb,
        6 => ColorSpace::ExtRgb,
        3 => ColorSpace::YCbCr,
        4 => ColorSpace::Cmyk,
        5 => ColorSpace::Ycck,
        7 => ColorSpace::Rgbx,
        8 => ColorSpace::Bgr,
        9 => ColorSpace::Bgrx,
        10 => ColorSpace::Xbgr,
        11 => ColorSpace::Xrgb,
        12 => ColorSpace::Rgba,
        13 => ColorSpace::Bgra,
        14 => ColorSpace::Abgr,
        15 => ColorSpace::Argb,
        16 => ColorSpace::Rgb565,
        _ => return Err("unsupported output color".into()),
    };
    let dct_method = match dct.as_str() {
        "0" => DctMethod::Islow,
        "1" => DctMethod::Ifast,
        "2" => DctMethod::Float,
        _ => return Err("unsupported DCT method".into()),
    };
    let (scaling, region) = match scaling.iter().position(|arg| arg == "region") {
        Some(index) => (&scaling[..index], Some(&scaling[index + 1..])),
        None => (scaling, None),
    };
    let (scaling, scan) = match scaling {
        [leading @ .., flag, number] if matches!(flag.as_str(), "scan" | "smooth") => {
            (leading, Some((number.parse::<usize>()?, flag == "smooth")))
        }
        _ => (scaling, None),
    };
    let (scaling, external) = match scaling.split_last() {
        Some((flag, leading)) if flag == "external" => (leading, true),
        _ => (scaling, false),
    };
    let (scale_num, scale_denom, output_precision, dither, desired_colors) = match scaling {
        [] => (1, 1, None, 2, None),
        [num, denom] => (num.parse()?, denom.parse()?, None, 2, None),
        [num, denom, precision] => (
            num.parse()?,
            denom.parse()?,
            Some(precision.parse()?),
            2,
            None,
        ),
        [num, denom, precision, dither] => (
            num.parse()?,
            denom.parse()?,
            Some(precision.parse()?),
            dither.parse()?,
            None,
        ),
        [num, denom, precision, dither, colors] => (
            num.parse()?,
            denom.parse()?,
            Some(precision.parse()?),
            dither.parse()?,
            Some(colors.parse()?),
        ),
        _ => return Err("invalid scaling, precision or dithering arguments".into()),
    };
    let signed_colors: Option<i32> = desired_colors;
    let desired_colors = signed_colors
        .map(|colors| u16::try_from(colors.unsigned_abs()))
        .transpose()?;
    let dither_mode = match dither {
        0 => DitherMode::None,
        1 => DitherMode::Ordered,
        2 => DitherMode::FloydSteinberg,
        _ => return Err("unsupported dithering mode".into()),
    };
    let data = fs::read(input)?;
    let options = DecodeOptions {
        color_space,
        dct_method,
        dither_mode,
        desired_colors,
        two_pass_quantization: signed_colors.is_some_and(|colors| colors < 0),
        scale_num,
        output_precision,
        scale_denom,
        fancy_upsampling: fancy == "1",
        match_x86_idct: x86_idct == "1",
        ..DecodeOptions::default()
    };
    let mut x_offset = None;
    let image = if let Some(region) = region {
        let [x, width, skip, rows] = region else {
            return Err("expected region X WIDTH SKIP ROWS".into());
        };
        let crop = HorizontalCrop {
            x: x.parse()?,
            width: width.parse()?,
        };
        let mut decoder = ScanlineDecoder::new(&data, options, Some(crop))?;
        decoder.skip_scanlines(skip.parse()?)?;
        let count = rows
            .parse::<usize>()?
            .min(decoder.height() - decoder.output_scanline());
        let mut samples = vec![0; count * decoder.width() * decoder.components()];
        let stride = decoder.width() * decoder.components();
        for row in samples.chunks_exact_mut(stride) {
            decoder.read_scanlines(row);
        }
        x_offset = Some(decoder.x_offset());
        PixelImage {
            width: decoder.width() as u32,
            height: count as u32,
            precision: decoder.precision(),
            components: decoder.components(),
            samples,
            colormap: decoder.colormap().map(<[_]>::to_vec),
        }
    } else if let Some((scan, block_smoothing)) = scan {
        let mut decoder = BufferedDecoder::new(
            &data,
            DecodeOptions {
                block_smoothing,
                ..options
            },
        )?;
        for _ in 0..scan {
            if decoder.advance_scan()?.is_none() {
                break;
            }
        }
        decoder.render()?
    } else if external {
        let colors = desired_colors.ok_or("expected an external palette size")?;
        let precision = output_precision.ok_or("expected a palette precision")?;
        let mask = (1u32 << precision) - 1;
        let palette: Vec<_> = (0..u32::from(colors))
            .map(|j| {
                std::array::from_fn(|c| {
                    let c = c as u32;
                    ((j * (c + 1) * 59 + c * 123) & mask) as u16
                })
            })
            .collect();
        decode_with_palette(&data, options, &palette)?
    } else {
        let (image, warnings) = decode_with_diagnostics(&data, options);
        for warning in warnings {
            eprintln!("warning {:?} at byte {}", warning.kind, warning.offset);
        }
        image?
    };
    let mut stream = BufWriter::new(File::create(output)?);
    for word in [
        u16::try_from(image.width)?,
        u16::try_from(image.height)?,
        u16::from(image.precision),
        u16::try_from(image.components)?,
    ] {
        stream.write_all(&word.to_le_bytes())?;
    }
    if let Some(x_offset) = x_offset {
        stream.write_all(&u16::try_from(x_offset)?.to_le_bytes())?;
    }
    if let Some(colormap) = image.colormap {
        stream.write_all(&u16::try_from(colormap.len())?.to_le_bytes())?;
        stream.write_all(&u16::try_from(colormap[0].len())?.to_le_bytes())?;
        for channel in colormap {
            for sample in channel {
                stream.write_all(&sample.to_le_bytes())?;
            }
        }
    }
    if image.precision <= 8 && color_space != ColorSpace::Rgb565 {
        for sample in image.samples {
            stream.write_all(&[sample as u8])?;
        }
    } else {
        for sample in image.samples {
            stream.write_all(&sample.to_le_bytes())?;
        }
    }
    stream.flush()?;
    Ok(())
}
