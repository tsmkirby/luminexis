use lx_jpeg::{calc_output_dimensions, DctMethod, DecodeOptions, RawDecoder};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, dct, num, denom, precision, simd] = args.as_slice() else {
        return Err("expected INPUT OUTPUT DCT NUM DENOM PRECISION SIMD".into());
    };
    let dct_method = match dct.as_str() {
        "0" => DctMethod::Islow,
        "1" => DctMethod::Ifast,
        "2" => DctMethod::Float,
        _ => return Err("invalid DCT method".into()),
    };
    let options = DecodeOptions {
        dct_method,
        scale_num: num.parse()?,
        scale_denom: denom.parse()?,
        output_precision: Some(precision.parse()?),
        match_x86_idct: simd == "1",
        ..DecodeOptions::default()
    };
    let data = std::fs::read(input)?;
    let mut decoder = RawDecoder::new(&data, options)?;
    let geometry = calc_output_dimensions(&data, options)?.core;
    let mut out = BufWriter::new(std::fs::File::create(output)?);
    let mut word = |value: u32| -> Result<(), Box<dyn std::error::Error>> {
        out.write_all(&u16::try_from(value)?.to_le_bytes())?;
        Ok(())
    };
    for value in [
        decoder.width(),
        decoder.height(),
        decoder.precision().into(),
        geometry.components.len() as u32,
    ] {
        word(value)?;
    }
    let mut group = decoder.read_imcu()?;
    for (plane, dimensions) in group
        .as_ref()
        .unwrap()
        .components
        .iter()
        .zip(&geometry.components)
    {
        for value in [
            plane.id.into(),
            dimensions.downsampled_width,
            dimensions.downsampled_height,
            plane.horizontal_sampling.into(),
            plane.vertical_sampling.into(),
            plane.samples_per_block.into(),
        ] {
            word(value)?;
        }
    }
    while let Some(imcu) = group {
        word(imcu.first_scanline)?;
        word(imcu.lines)?;
        assert_eq!(decoder.next_scanline(), imcu.first_scanline + imcu.lines);
        for plane in imcu.components {
            word(plane.width)?;
            word(plane.height)?;
            for value in plane.samples {
                word(value.into())?;
            }
        }
        group = decoder.read_imcu()?;
    }
    assert!(decoder.read_imcu()?.is_none());
    out.flush()?;
    Ok(())
}
