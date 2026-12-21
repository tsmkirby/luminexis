use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 6 || args[1] != "crx-mosaic" {
        return Err("usage: crx_mosaic crx-mosaic input output workers shot_select".into());
    }
    let workers = args[4].to_str().ok_or("invalid workers")?.parse()?;
    let shot = args[5].to_str().ok_or("invalid shot select")?.parse()?;
    let file = fs::read(&args[2])?;
    let start = Instant::now();
    let media = lx_libraw::open_crx_media(&file, shot)?;
    let select = start.elapsed();
    if shot >= media.raw_count {
        fs::write(&args[3], b"CRX unpack status -3\n")?;
        println!("{:.9} 0", select.as_secs_f64());
        return Ok(());
    }
    let start = Instant::now();
    let mosaic = media.unpack(workers)?;
    let unpack = start.elapsed();

    let mut out = BufWriter::new(File::create(&args[3])?);
    writeln!(
        out,
        "CRX mosaic {} {} {}",
        mosaic.width, mosaic.height, mosaic.maximum
    )?;
    writeln!(out, "pixels.u16x1 {}", mosaic.pixels.len() * 2)?;
    let mut bytes = vec![0; mosaic.width * 2];
    for row in mosaic.pixels.chunks_exact(mosaic.width) {
        for (value, output) in row.iter().zip(bytes.as_chunks_mut::<2>().0) {
            *output = value.to_le_bytes();
        }
        out.write_all(&bytes)?;
    }
    out.write_all(b"\n")?;
    out.flush()?;
    println!("{:.9} {:.9}", select.as_secs_f64(), unpack.as_secs_f64());
    Ok(())
}
