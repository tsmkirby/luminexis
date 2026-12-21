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
    if args.len() != 6 || args[5] != "0" {
        return Err("usage: x3f_pixels MODE input output workers 0".into());
    }
    let mode = args[1].to_str().ok_or("invalid mode")?;
    let process = matches!(
        mode,
        "x3f-process" | "x3f-process-half" | "x3f-process-srgb"
    );
    if mode != "x3f-pixels" && !process {
        return Err("invalid X3F mode".into());
    }
    let data = fs::read(&args[2])?;
    let mut out = BufWriter::new(File::create(&args[3])?);
    if process {
        let workers = args[4].to_str().ok_or("invalid worker count")?.parse()?;
        let start = Instant::now();
        let opened = X3f::open(&data)?;
        let identified = Instant::now();
        let raw = opened.unpack()?;
        let unpacked = Instant::now();
        let (image, histogram) = if mode == "x3f-process-srgb" {
            opened.process_srgb(&raw, workers)?
        } else {
            raw.process_camera_space(opened.black, workers)?
        };
        let processed = Instant::now();
        println!(
            "{:.9} {:.9} {:.9}",
            (identified - start).as_secs_f64(),
            (unpacked - identified).as_secs_f64(),
            (processed - unpacked).as_secs_f64()
        );
        writeln!(out, "X3F process 1")?;
        let shape = [image.width as u32, image.height as u32, 3, 0];
        let bytes = shape
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        record(&mut out, "result.shape", &bytes)?;
        pixels(
            &mut out,
            "result.pixels",
            image.pixels.len() * 4,
            image.pixels.into_iter().flatten(),
        )?;
        writeln!(
            out,
            "result.histogram {}",
            histogram.iter().map(|bins| bins.len() * 4).sum::<usize>()
        )?;
        for count in histogram.into_iter().flatten() {
            out.write_all(&count.to_le_bytes())?;
        }
        writeln!(out)?;
        return Ok(out.flush()?);
    }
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
