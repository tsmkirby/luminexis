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
pub(crate) use render::{Rgb8Rows, finish_resized_linear, gpu_finalscale, output_roi, discard_export_pipe, release_export_frame, with_export_pipe};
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

/// Finished pixels in the output profile, on their way to a file.
#[derive(Debug)]
pub enum Picture {
    Float(ImageF32),
    /// Packed RGB. A JPEG needs no more, at a fifth of the memory.
    Rgb8 { w: u32, h: u32, data: Vec<u8> },
}

impl Picture {
    pub fn samples(&self) -> Samples<'_> {
        match self {
            Self::Float(image) => Samples::Float(image),
            Self::Rgb8 { w, h, data } => Samples::Rgb8 { w: *w, h: *h, data },
        }
    }
}

#[derive(Clone, Copy)]
pub enum Samples<'a> {
    Float(&'a ImageF32),
    Rgb8 { w: u32, h: u32, data: &'a [u8] },
}

impl<'a> Samples<'a> {
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Float(image) => (image.w, image.h),
            Self::Rgb8 { w, h, .. } => (w, h),
        }
    }

    fn float(self) -> Result<&'a ImageF32> {
        match self {
            Self::Float(image) => Ok(image),
            Self::Rgb8 { .. } => Err("This format needs the unrounded picture".into()),
        }
    }

    fn valid(self) -> bool {
        let (w, h) = self.size();
        let (channels, len) = match self {
            Self::Float(image) if image.channels == 4 => (4, image.data.len()),
            Self::Float(_) => return false,
            Self::Rgb8 { data, .. } => (3, data.len()),
        };
        let expected = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(channels));
        w != 0 && h != 0 && expected == Some(len)
    }
}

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
    publish_samples(Samples::Float(image), icc, settings, metadata, source, sequence, cancelled)
}

/// [`publish`] for either kind of finished pixels.
pub fn publish_samples(
    samples: Samples<'_>,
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
    if !samples.valid() {
        return Err("Invalid export buffer".into());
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
            samples,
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
