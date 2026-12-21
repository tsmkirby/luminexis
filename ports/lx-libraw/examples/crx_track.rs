use std::env;
use std::fs;
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 6 || args[1] != "crx-track" {
        return Err("usage: crx_track crx-track input output workers shot_select".into());
    }
    let data = fs::read(&args[2])?;
    let shot_select = args[5].to_str().ok_or("invalid shot_select")?.parse()?;
    let media = lx_libraw::open_crx_media(&data, shot_select)?;
    let tiles = media.tiles()?;
    let compression = media.compression;
    let mut out = BufWriter::new(fs::File::create(&args[3])?);
    writeln!(
        out,
        "track {} {} {} {}",
        media.track_index,
        media.raw_count,
        media.offset,
        media.sample.len()
    )?;
    writeln!(
        out,
        "cmp1 {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
        compression.version,
        compression.width,
        compression.height,
        compression.tile_width,
        compression.tile_height,
        compression.bits,
        compression.planes,
        compression.cfa_layout,
        compression.encoding,
        compression.levels,
        u8::from(compression.has_tile_columns),
        u8::from(compression.has_tile_rows),
        compression.media_header_size,
        compression.median_bits
    )?;
    for tile in tiles {
        writeln!(
            out,
            "tile {} {} {} {} {} {}",
            tile.column,
            tile.row,
            tile.width,
            tile.height,
            tile.qp_data.len(),
            tile.extra_data.len()
        )?;
        for component in tile.components {
            writeln!(
                out,
                "plane {} {}",
                u8::from(component.supports_partial),
                component.rounded_bits_mask
            )?;
            for band in component.subbands {
                writeln!(
                    out,
                    "band {} {} {} {} {}",
                    band.data.len(),
                    u8::from(band.supports_partial),
                    band.q_param,
                    band.q_step_base,
                    band.q_step_multiplier
                )?;
            }
        }
        for step in tile.quantization {
            writeln!(out, "qp {} {}", step.width, step.height)?;
            for value in step.values {
                out.write_all(&value.to_le_bytes())?;
            }
            out.write_all(b"\n")?;
        }
    }
    writeln!(out, "crx end")?;
    out.flush()?;
    Ok(())
}
