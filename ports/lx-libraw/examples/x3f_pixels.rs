use lx_libraw::decoders::x3f::X3f;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::time::Instant;

fn record(out: &mut impl Write, name: &str, bytes: &[u8]) -> io::Result<()> {
    writeln!(out, "{name} {}", bytes.len())?;
    out.write_all(bytes)?;
    out.write_all(b"\n")
}

fn pixels(
    out: &mut impl Write,
    name: &str,
    count: usize,
    samples: impl Iterator<Item = u16>,
) -> io::Result<()> {
    writeln!(out, "{name} {}", count * 2)?;
    for sample in samples {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.write_all(b"\n")
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || args[1] != "x3f-pixels" || args[5] != "0" {
        return Err("usage: x3f_pixels x3f-pixels input output workers 0".into());
    }
    let data = fs::read(&args[2])?;
    let mut out = BufWriter::new(File::create(&args[3])?);
    writeln!(out, "X3F pixels 1")?;
    let begin = Instant::now();
    let opened = X3f::open(&data)?;
    let open_seconds = begin.elapsed().as_secs_f64();
    record(&mut out, "status.open", &0_i32.to_le_bytes())?;
    record(&mut out, "open.make", opened.make.as_bytes())?;
    record(&mut out, "open.model", opened.model.as_bytes())?;
    let s = opened.sizes;
    for (field, value) in [
        ("raw_width", s.raw_width),
        ("raw_height", s.raw_height),
        ("width", s.width),
        ("height", s.height),
        ("left_margin", s.left),
        ("top_margin", s.top),
    ] {
        record(
            &mut out,
            &format!("open.{field}"),
            &u16::try_from(value)?.to_le_bytes(),
        )?;
    }
    record(
        &mut out,
        "open.raw_pitch",
        &u32::try_from(s.pitch_bytes)?.to_le_bytes(),
    )?;
    record(&mut out, "open.flip", &s.flip.to_le_bytes())?;
    record(&mut out, "open.black", &opened.black.to_le_bytes())?;
    record(&mut out, "open.maximum", &opened.maximum.to_le_bytes())?;

    let begin = Instant::now();
    let raw = opened.unpack()?;
    let unpack_seconds = begin.elapsed().as_secs_f64();
    record(&mut out, "status.unpack", &0_i32.to_le_bytes())?;
    pixels(
        &mut out,
        "pixels.u16x3",
        raw.pixels.len() * 3,
        raw.pixels.iter().flatten().copied(),
    )?;
    let begin = Instant::now();
    let image = raw.raw2image()?;
    let image_seconds = begin.elapsed().as_secs_f64();
    record(&mut out, "status.raw2image", &0_i32.to_le_bytes())?;
    pixels(
        &mut out,
        "image.u16x4",
        image.pixels.len() * 4,
        image.pixels.into_iter().flatten(),
    )?;
    let preview = opened.preview()?.ok_or("expected X3F preview")?;
    record(&mut out, "status.thumbnail", &0_i32.to_le_bytes())?;
    record(
        &mut out,
        &format!(
            "preview.-1.0.{}.{}.{}.3",
            if preview.jpeg { 1 } else { 2 },
            preview.width,
            preview.height
        ),
        &preview.bytes,
    )?;
    out.flush()?;
    println!("{open_seconds:.9} {unpack_seconds:.9} {image_seconds:.9}");
    Ok(())
}
