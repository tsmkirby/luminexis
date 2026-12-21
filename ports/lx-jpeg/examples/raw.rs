use lx_jpeg::{decode_raw, DctMethod, DecodeOptions};
use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [input, output, dct, scale_num, scale_denom, precision, simd] = args.as_slice() else {
        return Err("usage: raw INPUT OUTPUT DCT SCALE_NUM SCALE_DENOM PRECISION X86_IDCT".into());
    };
    let dct_method = match dct.as_str() {
        "0" => DctMethod::Islow,
        "1" => DctMethod::Ifast,
        "2" => DctMethod::Float,
        _ => return Err("unsupported DCT method".into()),
    };
    let image = decode_raw(
        &fs::read(input)?,
        DecodeOptions {
            dct_method,
            scale_num: scale_num.parse()?,
            scale_denom: scale_denom.parse()?,
            output_precision: Some(precision.parse()?),
            match_x86_idct: simd == "1",
            ..DecodeOptions::default()
        },
    )?;
    let mut out = BufWriter::new(File::create(output)?);
    for value in [
        u16::try_from(image.width)?,
        u16::try_from(image.height)?,
        u16::from(image.precision),
        u16::try_from(image.components.len())?,
    ] {
        out.write_all(&value.to_le_bytes())?;
    }
    for plane in &image.components {
        for value in [
            u16::from(plane.id),
            u16::try_from(plane.width)?,
            u16::try_from(plane.height)?,
            u16::from(plane.horizontal_sampling),
            u16::from(plane.vertical_sampling),
            u16::from(plane.samples_per_block),
        ] {
            out.write_all(&value.to_le_bytes())?;
        }
    }
    for plane in image.components {
        for sample in plane.samples {
            out.write_all(&sample.to_le_bytes())?;
        }
    }
    out.flush()?;
    Ok(())
}
