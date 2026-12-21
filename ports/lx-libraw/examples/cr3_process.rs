use lx_libraw::decoders::cr3::Cr3;
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [mode, input, output, workers, shot]: [_; 5] = std::env::args_os()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "expected CR3 processing mode input output workers shot_select")?;
    let half_size = mode == "cr3-process-half";
    let srgb = mode == "cr3-process-srgb";
    let enhanced = mode == "cr3-process-dcb-enhanced";
    let dcb = enhanced || mode == "cr3-process-dcb";
    let dht = mode == "cr3-process-dht";
    let aahd = mode == "cr3-process-aahd";
    if !half_size && !srgb && !dcb && !dht && !aahd && mode != "cr3-process-ahd" {
        return Err("invalid CR3 processing mode".into());
    }
    let workers = workers.to_str().ok_or("invalid worker count")?.parse()?;
    let shot = shot.to_str().ok_or("invalid shot index")?.parse()?;
    let bytes = std::fs::read(input)?;
    let begin = Instant::now();
    let cr3 = Cr3::open(&bytes, shot)?;
    let opened = Instant::now();
    let unpacked = cr3.unpack(workers)?;
    let decoded = Instant::now();
    let (image, histogram) = if dcb {
        unpacked.process_srgb_dcb(2, enhanced, workers)?
    } else if dht {
        unpacked.process_srgb_dht(workers)?
    } else if aahd {
        unpacked.process_srgb_aahd(workers)?
    } else if srgb {
        unpacked.process_srgb(workers)?
    } else if half_size {
        unpacked.process_half_size_camera_space(workers)?
    } else {
        unpacked.process_ahd_camera_space(workers)?
    };
    let processed = Instant::now();
    println!(
        "{:.9} {:.9} {:.9}",
        (opened - begin).as_secs_f64(),
        (decoded - opened).as_secs_f64(),
        (processed - decoded).as_secs_f64()
    );

    let mut out = BufWriter::new(std::fs::File::create(output)?);
    let (kind, filters) = if enhanced {
        ("enhanced", unpacked.darktable_filters())
    } else if dcb {
        ("dcb", unpacked.darktable_filters())
    } else if dht {
        ("dht", unpacked.darktable_filters())
    } else if aahd {
        ("aahd", unpacked.darktable_filters())
    } else if srgb {
        ("srgb", unpacked.darktable_filters())
    } else if half_size {
        ("half", 0)
    } else {
        ("ahd", unpacked.darktable_filters())
    };
    writeln!(out, "CR3 process {kind} 1\nresult.shape 16")?;
    for value in [image.width as u32, image.height as u32, 3, filters] {
        out.write_all(&value.to_le_bytes())?;
    }
    writeln!(out, "\nresult.pixels {}", image.pixels.len() * 8)?;
    let mut row = Vec::with_capacity(image.width * 8);
    for pixels in image.pixels.chunks_exact(image.width) {
        row.clear();
        row.extend(
            pixels
                .iter()
                .flatten()
                .flat_map(|sample| sample.to_le_bytes()),
        );
        out.write_all(&row)?;
    }
    writeln!(
        out,
        "\nresult.histogram {}",
        histogram.iter().map(|bins| bins.len() * 4).sum::<usize>()
    )?;
    for value in histogram.into_iter().flatten() {
        out.write_all(&value.to_le_bytes())?;
    }
    writeln!(out)?;
    out.flush()?;
    Ok(())
}
