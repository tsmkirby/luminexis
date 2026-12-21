//! Save a captured frame without retrying rendering or assertions.
#![allow(dead_code)]

use crate::test_support::{io_retry, retry_sharing, sharing_violation};
use lx_app::headless::{GpuHeadless, H, W, encode_png};
use std::{fs, io::BufWriter, path::Path};

pub fn write_png(path: &Path, rgb: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        io_retry(|| fs::create_dir_all(parent))
            .map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    retry_sharing(
        || {
            let file = fs::File::create(path)?;
            encode_png(BufWriter::new(file), rgb, (W, H))
        },
        |error| matches!(error, png::EncodingError::IoError(e) if sharing_violation(e)),
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}

pub fn gpu_screenshot(scene: &GpuHeadless, path: &Path) -> Result<(), String> {
    write_png(path, &scene.capture_rgb()?)
}
