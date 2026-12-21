use lx_jpeg::{
    BufferedDecoder, ColorSpace, DecodeOptions, EncodeOptions, HuffmanTables, Progression,
    ScanStatus, ScanlineEncoder, ScanlineEncoding, SentTables, StreamingDecoder,
};
use std::io::{BufWriter, Write};

fn blob(out: &mut impl Write, bytes: &[u8]) -> std::io::Result<()> {
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(bytes)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [output, precision, mode] = args.as_slice() else {
        return Err("expected OUTPUT PRECISION MODE".into());
    };
    let options = EncodeOptions {
        optimize_huffman: mode != "0",
        progression: if mode == "2" {
            Progression::DefaultScript
        } else {
            Progression::Sequential
        },
        ..EncodeOptions::default()
    };
    let mut out = BufWriter::new(std::fs::File::create(output)?);
    let huffman = HuffmanTables::default();
    let mut state = SentTables::default();
    let tables = huffman.encode_tables_with_state(&options, &mut state)?;
    blob(&mut out, &tables)?;
    assert_eq!(state.quantization, [true, true, false, false]);
    assert_eq!(state.huffman[..2], [[true, true]; 2]);
    state.suppress_all(true);
    state.quantization[1] = false;
    state.huffman[0][1] = false;
    let partial_tables = huffman.encode_tables_with_state(&options, &mut state)?;
    blob(&mut out, &partial_tables)?;
    state.quantization[0] = false;
    state.huffman[1][0] = false;
    let samples: Vec<u16> = (0..17)
        .flat_map(|y| {
            (0..57).map(move |x| {
                (x * 53 + y * 193 + x * y) & if precision == "8" { 255 } else { 4095 }
            })
        })
        .collect();
    let bytes: Vec<_> = samples.iter().map(|&s| s as u8).collect();
    let encode = |state: &mut SentTables| {
        if precision == "8" {
            huffman.encode_with_table_state(&bytes, 19, 17, ColorSpace::Rgb, &options, state)
        } else {
            huffman.encode_12_with_table_state(&samples, 19, 17, ColorSpace::Rgb, &options, state)
        }
    };
    let abbreviated = encode(&mut state)?;
    state.suppress_all(false);
    let complete = encode(&mut state)?;
    let decode = DecodeOptions::default();
    let mut decoder = BufferedDecoder::new(&abbreviated, decode)?;
    decoder.load_tables(&tables)?;
    assert!(decoder
        .load_tables(&partial_tables[..partial_tables.len() - 2])
        .is_err());
    decoder.load_tables(&partial_tables)?;
    let mut streaming = StreamingDecoder::with_mcu_suspension(decode, 64 * 1024);
    streaming.load_tables(&tables)?;
    streaming.load_tables(&partial_tables)?;
    for image in [&abbreviated, &complete] {
        blob(&mut out, image)?;
        while decoder.advance_scan()?.is_some() {}
        streaming.push(image)?;
        streaming.finish_input();
        while streaming.advance_scan()? != ScanStatus::Complete {}
        let buffered = decoder.render()?.samples;
        assert_eq!(buffered, streaming.render()?.samples);
        for sample in buffered {
            out.write_all(&sample.to_le_bytes())?;
        }
        decoder.abort_and_restart(&complete)?;
        streaming.abort();
    }
    let mut encoder =
        ScanlineEncoder::start(19, 17, ColorSpace::Rgb, ScanlineEncoding::Dct8, &options)?;
    encoder.write_marker(0xfe, b"discarded")?;
    encoder.write_scanlines(&[&bytes[..57]])?;
    encoder.abort();
    assert_eq!(encoder.next_scanline(), 0);
    let rows: Vec<_> = bytes
        .as_chunks::<57>()
        .0
        .iter()
        .map(|row| row.as_slice())
        .collect();
    assert_eq!(encoder.write_scanlines(&rows)?, 17);
    if precision == "8" {
        assert_eq!(encoder.finish(false)?, complete);
    }
    out.flush()?;
    Ok(())
}
