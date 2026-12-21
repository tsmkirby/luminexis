use lx_jpeg::{BufferedDecoder, DecodeOptions, DitherMode};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, dither] = args.as_slice() else {
        return Err("expected INPUT OUTPUT DITHER".into());
    };
    let dither_mode = match dither.as_str() {
        "0" => DitherMode::None,
        "1" => DitherMode::Ordered,
        "2" => DitherMode::FloydSteinberg,
        _ => return Err("invalid dither mode".into()),
    };
    let data = std::fs::read(input)?;
    let options = DecodeOptions {
        dither_mode,
        ..DecodeOptions::default()
    };
    let mut decoder = BufferedDecoder::new(&data, options)?;
    while decoder.advance_scan()?.is_some() {}
    let precision = decoder.coefficients().unwrap().precision;
    let maximum = (1 << precision) - 1;
    let mut out = BufWriter::new(std::fs::File::create(output)?);
    for colors in [37, 61, 17] {
        let mut palette: Vec<_> = (0..colors)
            .map(|j| std::array::from_fn(|c| ((j * (c + 1) * 59 + c * 123) & maximum) as u16))
            .collect();
        if colors == 61 {
            palette.reverse();
        }
        decoder.set_palette(Some(&palette))?;
        assert!(decoder.set_palette(Some(&[])).is_err());
        let mut reader = decoder.start_scanlines(options)?;
        let colormap = reader.colormap().unwrap();
        out.write_all(&(colors as u16).to_le_bytes())?;
        for &sample in colormap.iter().flatten() {
            out.write_all(&sample.to_le_bytes())?;
        }
        let mut row = vec![0; reader.width()];
        while reader.read_scanlines(&mut row) > 0 {
            for sample in &row {
                out.write_all(&sample.to_le_bytes())?;
            }
        }
    }
    decoder.set_palette(None)?;
    assert!(decoder.render()?.colormap.is_none());
    out.flush()?;
    Ok(())
}
