//! Export settings and publication of already rendered, output-profile RGB pixels.

mod encode;
mod exif;
mod icc;
mod iptc;
mod metadata;
mod png_data;
pub(crate) mod queue;
mod render;
mod settings;
#[cfg(test)]
mod tests;

pub use metadata::Metadata;
pub use render::{finish_linear_rec2020, render_native_export, render_native_export_on, render_native_export_stages};
pub(crate) use render::with_export_pipe;
#[cfg(test)]
pub use render::render_export;
pub use settings::*;

/// Measure the EXIF packet an export of `source` would embed. Diagnostic only.
pub fn debug_exif_packet(
    source: &Path,
    settings: &Settings,
    metadata: &Metadata,
    w: u32,
    h: u32,
) -> Option<Vec<u8>> {
    exif::Exif::from_source(source, settings, metadata, w, h).map(|exif| exif.packet(false))
}

use lx_core::ImageF32;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Encode into a private temporary file and publish atomically without replacing any path.
/// Source metadata is read through a read-only handle before encoding.
pub fn publish(
    image: &ImageF32,
    icc: &[u8],
    settings: &Settings,
    metadata: &Metadata,
    source: &Path,
    sequence: usize,
    cancelled: &AtomicBool,
) -> Result<PathBuf> {
    check_cancelled(cancelled)?;
    if settings.destination.as_os_str().is_empty()
        || !(1..=u32::from(u16::MAX)).contains(&settings.ppi)
    {
        return Err("Choose a destination and a resolution from 1 to 65535 ppi".into());
    }
    let profile = lx_cms::Profile::from_bytes(icc)?;
    profile.rgb_bytes()?;
    let expected = (image.w as usize)
        .checked_mul(image.h as usize)
        .and_then(|n| n.checked_mul(4));
    if image.w == 0 || image.h == 0 || image.channels != 4 || expected != Some(image.data.len()) {
        return Err("Invalid RGBA export buffer".into());
    }
    let mut folder = settings.destination.clone();
    if !settings.subfolder.is_empty() {
        folder.push(settings::expand_name(
            &settings.subfolder,
            source,
            metadata,
            sequence,
        )?);
    }
    let name = settings::expand_name(&settings.filename, source, metadata, sequence)?;
    fs::create_dir_all(&folder).map_err(|error| crate::errors::export_io(error, &folder))?;
    for suffix in 0..100_000 {
        check_cancelled(cancelled)?;
        let stem = if suffix == 0 {
            name.clone()
        } else {
            format!("{name}-{suffix}")
        };
        let path = folder.join(format!("{stem}.{}", settings.format.extension()));
        if path.try_exists()? {
            continue;
        }
        let mut temporary = tempfile::Builder::new()
            .prefix(".luminexis-export-")
            .tempfile_in(&folder)
            .map_err(|error| crate::errors::export_io(error, &folder))?;
        encode::write(
            temporary.as_file_mut(),
            image,
            icc,
            settings,
            metadata,
            source,
            &path,
            cancelled,
        )
        .map_err(|error| {
            if let Some(io) = error.downcast_ref::<io::Error>() {
                crate::errors::export_io(
                    io::Error::new(io.kind(), io.to_string()),
                    &path,
                )
                .into()
            } else {
                error
            }
        })?;
        let sync_start = std::time::Instant::now();
        temporary.as_file().sync_all().map_err(|error| crate::errors::export_io(error, &path))?;
        check_cancelled(cancelled)?;
        match temporary.persist_noclobber(&path) {
            Ok(_) => {
                if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                    eprintln!("lx-export sync_publish={:?}", sync_start.elapsed());
                }
                return Ok(path);
            }
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(crate::errors::export_io(error.error, &path).into()),
        }
    }
    Err("No free export filename".into())
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Export cancelled",
        ));
    }
    Ok(())
}
