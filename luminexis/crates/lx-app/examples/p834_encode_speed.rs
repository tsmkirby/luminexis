//! Time the native PNG and compressed-TIFF writers on the same pixels the export
//! fixture renders, so `bench/p834_export_speed.py` can compare them with
//! darktable's libpng and libtiff.
//!
//! Usage: p834_encode_speed <source> <xmp> <out folder>
//! The pixels come from the real native export graph at full resolution.

use lx_app::export::{
    Format, Intent, Metadata, MetadataMode, OutputProfile, Result, Settings, Size, TiffCompression,
    TiffDepth, publish, render_native_export,
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Instant,
};

const RUNS: usize = 5;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (source, xmp, out) = match args.as_slice() {
        [source, xmp, out] => (PathBuf::from(source), PathBuf::from(xmp), PathBuf::from(out)),
        _ => return Err("Usage: p834_encode_speed <source> <xmp> <out folder>".into()),
    };
    std::fs::create_dir_all(&out)?;
    // Every run would otherwise collide with the previous file's name.
    for entry in std::fs::read_dir(&out)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "tif" || ext == "png") {
            std::fs::remove_file(path)?;
        }
    }
    let raw = lx_pipe::raw_input::open(&source, lx_par::threads())?;
    let imported = lx_history::read_xmp(&std::fs::read_to_string(&xmp)?)?;
    let history = lx_history::History::load_import(raw.metadata.clone(), Default::default(), imported)?;
    if !history.import_issues().is_empty() {
        return Err(format!("invalid export history {:?}", history.import_issues()).into());
    }
    let mut settings = Settings {
        profile: OutputProfile::Rec2020,
        intent: Intent::Relative,
        size: Size::Original,
        metadata: MetadataMode::None,
        destination: out.clone(),
        ..Settings::default()
    };
    let started = Instant::now();
    let (frame, icc) = render_native_export(&raw, &history, lx_grade::GradeV1::default(), &settings)?;
    println!(
        "{}x{} native render {:.3} s",
        frame.w,
        frame.h,
        started.elapsed().as_secs_f64()
    );
    let cancelled = AtomicBool::new(false);
    let metadata = Metadata::default();
    for (label, format) in [
        ("png8", Format::Png { sixteen_bit: false }),
        ("png16", Format::Png { sixteen_bit: true }),
        (
            "tiff8deflate",
            Format::Tiff { depth: TiffDepth::Eight, compression: TiffCompression::Deflate },
        ),
        (
            "tiff16deflate",
            Format::Tiff { depth: TiffDepth::Sixteen, compression: TiffCompression::Deflate },
        ),
        (
            "tiff8lzw",
            Format::Tiff { depth: TiffDepth::Eight, compression: TiffCompression::Lzw },
        ),
        (
            "tiff16lzw",
            Format::Tiff { depth: TiffDepth::Sixteen, compression: TiffCompression::Lzw },
        ),
    ] {
        settings.format = format;
        settings.filename = format!("lx-{label}");
        let mut times = Vec::new();
        let mut bytes = 0;
        for _ in 0..RUNS {
            let started = Instant::now();
            let path = publish(&frame, &icc, &settings, &metadata, &source, 1, &cancelled)?;
            times.push(started.elapsed().as_secs_f64());
            bytes = std::fs::metadata(&path)?.len();
        }
        times.sort_by(f64::total_cmp);
        let median = times[times.len() / 2];
        println!(
            "{label} {bytes} bytes, median {median:.3} s, runs {times:?}"
        );
    }
    // Leave one file of each of the two PNG depths for the decoder check.
    for (label, sixteen_bit) in [("png8", false), ("png16", true)] {
        settings.format = Format::Png { sixteen_bit };
        settings.filename = format!("keep-{label}");
        publish(&frame, &icc, &settings, &metadata, &source, 1, &cancelled)?;
    }
    let _ = Path::new(&source);
    Ok(())
}
