use lx_jpeg::decode_coefficients;
use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn Error>> {
    let paths: Vec<_> = env::args_os().skip(1).collect();
    let [input, output] = paths.as_slice() else {
        return Err("usage: coefficients INPUT OUTPUT".into());
    };
    let image = decode_coefficients(&fs::read(input)?)?;
    let mut output = BufWriter::new(File::create(output)?);
    let mut word = |value: u16| output.write_all(&value.to_le_bytes());
    for value in [
        image.width,
        image.height,
        u16::from(image.precision),
        u16::from(image.progressive),
        u16::try_from(image.components.len())?,
    ] {
        word(value)?;
    }
    for plane in &image.components {
        for value in [
            u16::from(plane.id),
            u16::from(plane.horizontal_sampling),
            u16::from(plane.vertical_sampling),
            u16::try_from(plane.blocks_wide)?,
            u16::try_from(plane.blocks_high)?,
            u16::from(plane.quantization.is_some()),
        ] {
            word(value)?;
        }
        if let Some(table) = plane.quantization {
            for value in table {
                word(value)?;
            }
        }
        for block in &plane.blocks {
            for &value in block {
                word(value as u16)?;
            }
        }
    }
    output.flush()?;
    Ok(())
}
