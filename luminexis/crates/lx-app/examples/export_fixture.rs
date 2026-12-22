//! Render one explicit darktable-compatible fixture and export its comparison images.
use lx_app::export::{
    Format, Intent, JpegSubsampling, Metadata, MetadataMode, OutputProfile, Result, Settings, Size,
    TiffCompression, TiffDepth, publish, render_native_export, render_native_export_stages,
};
use lx_dtbridge::{Engine, ExportSize};
#[path = "../../lx-pipe/src/bridge_swap.rs"]
mod bridge_swap;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Instant,
};

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (source, xmp, name, flags) = match args.as_slice() {
        [source, xmp, name, flags @ ..]
            if flags.iter().all(|flag| {
                flag == "--jpeg-only"
                    || flag == "--metadata-all"
                    || flag == "--metadata-matrix"
                    || flag == "--tiff-only"
                    || flag == "--native"
                    || flag == "--stock-oracle"
            }) =>
        {
            (source, xmp, name, flags)
        }
        _ => {
            return Err(
                "Usage: export_fixture <source> <explicit XMP> <fixture name> [--native | --stock-oracle] [--jpeg-only | --tiff-only] [--metadata-all | --metadata-matrix]".into(),
            );
        }
    };
    let source = Path::new(source);
    let xmp = Path::new(xmp);
    let name = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid fixture name")?;
    let root = std::env::var_os("LX_EXPORT_ORACLE_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/p607-oracle"),
        PathBuf::from,
    );
    fs::create_dir_all(&root)?;
    let original = lx_library::hash_file(source)?;
    let original_xmp = lx_library::hash_file(xmp)?;
    let mut sidecar = OsString::from(source.as_os_str());
    sidecar.push(".xmp");
    let sidecar = PathBuf::from(sidecar);
    let original_sidecar = sidecar
        .exists()
        .then(|| lx_library::hash_file(&sidecar))
        .transpose()?;
    let jpeg_only = flags.iter().any(|flag| flag == "--jpeg-only");
    let tiff_only = flags.iter().any(|flag| flag == "--tiff-only");
    if tiff_only && jpeg_only {
        return Err("Choose one format filter".into());
    }
    let metadata = if flags.iter().any(|flag| flag == "--metadata-all") {
        MetadataMode::All
    } else {
        MetadataMode::None
    };
    let matrix = flags.iter().any(|flag| flag == "--metadata-matrix");
    let native = flags.iter().any(|flag| flag == "--native");
    let stock_oracle = flags.iter().any(|flag| flag == "--stock-oracle");
    if native && stock_oracle {
        return Err("Choose one renderer".into());
    }
    let modes: &[_] = if matrix {
        &[
            ("all", MetadataMode::All),
            ("some", MetadataMode::CopyrightAndContact),
            ("none", MetadataMode::None),
        ]
    } else {
        &[("", metadata)]
    };
    let result = render(
        source,
        xmp,
        name,
        &root,
        jpeg_only,
        tiff_only,
        modes,
        if native { Renderer::Native } else { Renderer::Bridge { stock_oracle } },
    );
    assert_eq!(original, lx_library::hash_file(source)?);
    assert_eq!(original_xmp, lx_library::hash_file(xmp)?);
    assert_eq!(
        original_sidecar,
        sidecar
            .exists()
            .then(|| lx_library::hash_file(&sidecar))
            .transpose()?
    );
    result
}

enum Renderer {
    Native,
    Bridge { stock_oracle: bool },
}

fn render(
    source: &Path,
    xmp: &Path,
    name: &str,
    root: &Path,
    jpeg_only: bool,
    tiff_only: bool,
    modes: &[(&str, MetadataMode)],
    renderer: Renderer,
) -> Result<()> {
    let render: Box<dyn Fn(&Settings) -> Result<_>>;
    let started = Instant::now();
    let mut export_metadata = Metadata::default();
    if matches!(renderer, Renderer::Native) {
        let raw = lx_pipe::raw_input::open(source, lx_par::threads())?;
        let imported = lx_history::read_xmp(&fs::read_to_string(xmp)?)?;
        let history =
            lx_history::History::load_import(raw.metadata.clone(), Default::default(), imported)?;
        if !history.import_issues().is_empty() {
            return Err(format!("invalid export history {:?}", history.import_issues()).into());
        }
        export_metadata.history_xmp = Some(lx_history::write_export_xmp(&history));
        let trace = std::env::var_os("LX_EXPORT_TRACE_STAGES").is_some();
        render = Box::new(move |settings| {
            let grade = lx_grade::GradeV1::default();
            if trace {
                render_native_export_stages(&raw, &history, grade, settings, |name, pixels| {
                    let hash = Sha256::digest(bytemuck::cast_slice(pixels));
                    eprintln!("native-export-stage\t{:?}\t{name}\t{}\t{hash:x}", settings.size, pixels.len());
                })
            } else {
                render_native_export(&raw, &history, grade, settings)
            }
        });
    } else {
        let paths = lx_app::default_paths();
        let scratch = tempfile::tempdir_in(root)?;
        let engine = Engine::start(
            paths.runtime,
            scratch.path().join("config"),
            scratch.path().join("cache"),
        )?;
        if matches!(renderer, Renderer::Bridge { stock_oracle: false }) {
            bridge_swap::apply_swap(&engine)?;
        }
        let id = engine.load(source)?;
        engine.apply_xmp(id, xmp)?;
        let session = (engine, scratch, source.to_owned(), xmp.to_owned());
        render = Box::new(move |settings| {
            let (engine, _scratch, source, xmp) = &session;
            bridge_export(engine, id, source, xmp, settings)
        });
    }
    let cancelled = AtomicBool::new(false);
    let mut settings = Settings {
        profile: OutputProfile::Rec2020,
        intent: Intent::Relative,
        strip_gps: modes.len() == 1 && Settings::default().strip_gps,
        filename: name.to_owned(),
        ..Settings::default()
    };
    let render_ms = Instant::now();
    let (frame, icc) = render(&settings)?;
    let render_elapsed = render_ms.elapsed();
    println!(
        "{}x{} import and render {:.3}s (render {:.3}s)",
        frame.w,
        frame.h,
        started.elapsed().as_secs_f64(),
        render_elapsed.as_secs_f64()
    );
    for (label, format) in [
        (
            "jpeg",
            Format::Jpeg {
                quality: 95,
                subsampling: JpegSubsampling::S444,
            },
        ),
        (
            "tiff8",
            Format::Tiff {
                depth: TiffDepth::Eight,
                compression: TiffCompression::None,
            },
        ),
        (
            "tiff16",
            Format::Tiff {
                depth: TiffDepth::Sixteen,
                compression: TiffCompression::None,
            },
        ),
        (
            "tiff32",
            Format::Tiff {
                depth: TiffDepth::Float,
                compression: TiffCompression::None,
            },
        ),
        ("png8", Format::Png { sixteen_bit: false }),
        ("png16", Format::Png { sixteen_bit: true }),
    ] {
        if tiff_only && !matches!(format, Format::Tiff { .. }) {
            continue;
        }
        settings.format = format;
        for &(mode, metadata) in modes {
            settings.destination = root.join("lx").join(mode).join(label);
            settings.metadata = metadata;
            let started = Instant::now();
            let output = publish(
                &frame,
                &icc,
                &settings,
                &export_metadata,
                source,
                1,
                &cancelled,
            )?;
            let encode = started.elapsed();
            println!(
                "{mode}/{label} {:.3}s encode, {:.3}s render + encode, {}",
                encode.as_secs_f64(),
                (render_elapsed + encode).as_secs_f64(),
                output.display()
            );
        }
        if jpeg_only {
            return Ok(());
        }
    }
    if modes.len() > 1 {
        return Ok(());
    }
    settings.size = Size::LongEdge(2048);
    settings.format = Format::Tiff {
        depth: TiffDepth::Float,
        compression: TiffCompression::None,
    };
    settings.destination = root.join("lx/tiff32-2048");
    let started = Instant::now();
    drop(frame);
    let (frame, icc) = render(&settings)?;
    let output = publish(
        &frame,
        &icc,
        &settings,
        &export_metadata,
        source,
        1,
        &cancelled,
    )?;
    println!(
        "tiff32-2048 {:.3}s render + encode, {}",
        started.elapsed().as_secs_f64(),
        output.display()
    );
    Ok(())
}

fn bridge_export(
    engine: &Engine,
    id: lx_dtbridge::ImageId,
    source: &Path,
    xmp: &Path,
    settings: &Settings,
) -> Result<(lx_core::ImageF32, Vec<u8>)> {
    let upscale = !settings.dont_enlarge;
    let size = match settings.size {
        Size::Original => ExportSize::Original,
        Size::LongEdge(edge) => ExportSize::Fit(edge, edge),
        Size::Fit(w, h) => ExportSize::Fit(w, h),
        Size::Percent(percent) => ExportSize::Scale(percent / 100.0),
        Size::ShortEdge(_) | Size::Megapixels(_) => {
            let full = engine.render_export(id, ExportSize::Original, false)?;
            let (w, h) = (f64::from(full.w), f64::from(full.h));
            let scale = match settings.size {
                Size::ShortEdge(edge) => f64::from(edge) / w.min(h),
                Size::Megapixels(mp) => (mp * 1_000_000.0 / (w * h)).sqrt(),
                _ => unreachable!(),
            };
            ExportSize::Scale(scale)
        }
    };
    let frame = engine.render_export(id, size, upscale)?;
    let raw = lx_pipe::raw_input::open(source, lx_par::threads())?;
    let imported = lx_history::read_xmp(&fs::read_to_string(xmp)?)?;
    let history = lx_history::History::load_import(raw.metadata.clone(), Default::default(), imported)?;
    let (_, icc) = render_native_export(&raw, &history, lx_grade::GradeV1::default(), settings)?;
    Ok((frame, icc))
}
