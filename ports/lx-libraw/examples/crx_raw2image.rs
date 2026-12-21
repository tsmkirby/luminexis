use lx_libraw::raw2image::{copy_bayer, BayerGeometry};
use std::collections::BTreeMap;
use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 3 {
        return Err("usage: crx_raw2image oracle-dump workers".into());
    }
    let workers = args[2].to_str().ok_or("invalid workers")?.parse()?;
    let mut dump = BufReader::new(File::open(&args[1])?);
    let mut line = String::new();
    dump.read_line(&mut line)?;
    if line != "LXLIBRAW 1\n" {
        return Err("invalid dump header".into());
    }
    let mut fields = BTreeMap::new();
    loop {
        line.clear();
        if dump.read_line(&mut line)? == 0 {
            break;
        }
        let (key, size) = line.trim_end().rsplit_once(' ').ok_or("invalid record")?;
        let size: usize = size.parse()?;
        if key.starts_with("unpack.rawdata.sizes.")
            || key == "unpack.rawdata.iparams.filters"
            || key.starts_with("raw2image.sizes.i")
            || key == "open.decoder"
            || key.starts_with("status.")
        {
            let mut value = vec![0; size];
            dump.read_exact(&mut value)?;
            fields.insert(key.to_owned(), value);
        } else if matches!(key, "pixels.u16x1" | "image.u16x4") {
            let position = dump.stream_position()?;
            fields.insert(key.to_owned(), position.to_le_bytes().to_vec());
            fields.insert(
                format!("{key}.length"),
                (size as u64).to_le_bytes().to_vec(),
            );
            dump.seek(SeekFrom::Current(size.try_into()?))?;
        } else {
            dump.seek(SeekFrom::Current(size.try_into()?))?;
        }
        let mut separator = [0];
        dump.read_exact(&mut separator)?;
        if separator != *b"\n" {
            return Err("invalid record separator".into());
        }
    }
    let get = |key: &str| {
        fields
            .get(key)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("missing {key}"))
    };
    let numeric = |key| -> Result<u16, Box<dyn std::error::Error>> {
        Ok(u16::from_le_bytes(get(key)?.try_into()?))
    };
    if get("open.decoder")? != b"crxLoadRaw()"
        || get("status.unpack")? != [0; 4]
        || get("status.raw2image")? != [0; 4]
    {
        return Err("expected a successful CRX Bayer decode".into());
    }
    let raw_width = numeric("unpack.rawdata.sizes.raw_width")?;
    let geometry = BayerGeometry {
        raw_width,
        raw_height: numeric("unpack.rawdata.sizes.raw_height")?,
        pitch_bytes: u32::from(raw_width) * 2,
        width: numeric("unpack.rawdata.sizes.width")?,
        height: numeric("unpack.rawdata.sizes.height")?,
        left_margin: numeric("unpack.rawdata.sizes.left_margin")?,
        top_margin: numeric("unpack.rawdata.sizes.top_margin")?,
        filters: u32::from_le_bytes(get("unpack.rawdata.iparams.filters")?.try_into()?),
    };
    let mosaic_bytes = u64::from(geometry.raw_width) * u64::from(geometry.raw_height) * 2;
    if mosaic_bytes != u64::from_le_bytes(get("pixels.u16x1.length")?.try_into()?) {
        return Err("unexpected mosaic length".into());
    }
    dump.seek(SeekFrom::Start(u64::from_le_bytes(
        get("pixels.u16x1")?.try_into()?,
    )))?;
    let mut mosaic = Vec::with_capacity((mosaic_bytes / 2).try_into()?);
    let mut row = vec![0; usize::from(geometry.raw_width) * 2];
    for _ in 0..geometry.raw_height {
        dump.read_exact(&mut row)?;
        mosaic.extend(
            row.as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes),
        );
    }
    let start = Instant::now();
    let output = copy_bayer(&mosaic, geometry, false, workers)?;
    let duration = start.elapsed();
    if output.width != usize::from(numeric("raw2image.sizes.iwidth")?)
        || output.height != usize::from(numeric("raw2image.sizes.iheight")?)
        || (output.pixels.len() * 8) as u64
            != u64::from_le_bytes(get("image.u16x4.length")?.try_into()?)
    {
        return Err("raw2image dimensions differ".into());
    }
    dump.seek(SeekFrom::Start(u64::from_le_bytes(
        get("image.u16x4")?.try_into()?,
    )))?;
    row.resize(output.width * 8, 0);
    for (y, pixels) in output.pixels.chunks_exact(output.width).enumerate() {
        dump.read_exact(&mut row)?;
        for (x, (actual, expected)) in pixels.iter().zip(row.as_chunks::<8>().0).enumerate() {
            for (channel, bytes) in expected.as_chunks::<2>().0.iter().enumerate() {
                if actual[channel] != u16::from_le_bytes(*bytes) {
                    return Err(
                        format!("raw2image mismatch at ({x}, {y}) channel {channel}").into(),
                    );
                }
            }
        }
    }
    println!("{:.9}", duration.as_secs_f64());
    Ok(())
}
