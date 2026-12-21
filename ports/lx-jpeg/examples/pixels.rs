use lx_jpeg::{decode_with_diagnostics, ColorSpace, DctMethod, DecodeOptions};
use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [input, output, fancy, color, x86_idct, dct, scaling @ ..] = args.as_slice() else {
        return Err(
            "usage: pixels INPUT OUTPUT FANCY OUT_COLOR X86_IDCT DCT [SCALE_NUM SCALE_DENOM [OUTPUT_PRECISION]]"
                .into(),
        );
    };
    let color_space = match color.parse::<i32>()? {
        -1 => ColorSpace::Default,
        1 => ColorSpace::Gray,
        2 | 6 => ColorSpace::Rgb,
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
        _ => return Err("unsupported output color".into()),
    };
    let dct_method = match dct.as_str() {
        "0" => DctMethod::Islow,
        "1" => DctMethod::Ifast,
        "2" => DctMethod::Float,
        _ => return Err("unsupported DCT method".into()),
    };
    let (scale_num, scale_denom, output_precision) = match scaling {
        [] => (1, 1, None),
        [num, denom] => (num.parse()?, denom.parse()?, None),
        [num, denom, precision] => (num.parse()?, denom.parse()?, Some(precision.parse()?)),
        _ => return Err("expected two scaling arguments".into()),
    };
    let (image, warnings) = decode_with_diagnostics(
        &fs::read(input)?,
        DecodeOptions {
            color_space,
            dct_method,
            scale_num,
            output_precision,
            scale_denom,
            fancy_upsampling: fancy == "1",
            match_x86_idct: x86_idct == "1",
            ..DecodeOptions::default()
        },
    );
    for warning in warnings {
        eprintln!("warning {:?} at byte {}", warning.kind, warning.offset);
    }
    let image = image?;
    let mut stream = BufWriter::new(File::create(output)?);
    for word in [
        u16::try_from(image.width)?,
        u16::try_from(image.height)?,
        u16::from(image.precision),
        u16::try_from(image.components)?,
    ] {
        stream.write_all(&word.to_le_bytes())?;
    }
    if image.precision <= 8 {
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
