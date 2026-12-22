//! Readable messages for file, disk and GPU failures.

use std::{
    error::Error,
    io,
    path::Path,
};

pub fn unreadable_file(path: &Path, error: impl std::fmt::Display) -> String {
    format!(
        "Cannot open {}: this file is unsupported or corrupt ({error})",
        path.display()
    )
}

pub fn is_disk_full(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::StorageFull
        || matches!(error.raw_os_error(), Some(112 | 39))
}

pub fn export_io(error: io::Error, destination: &Path) -> String {
    if is_disk_full(&error) {
        format!(
            "The disk is full. Export could not write {}.",
            destination.display()
        )
    } else {
        format!("Export could not write {}: {error}", destination.display())
    }
}

pub fn import_io(error: io::Error, path: &Path) -> String {
    if is_disk_full(&error) {
        format!(
            "The disk is full. Import could not copy {}.",
            path.display()
        )
    } else {
        format!("Import could not copy {}: {error}", path.display())
    }
}

pub fn gpu_feature(feature: &str) -> String {
    format!(
        "This GPU is missing a required feature ({feature}). Rendering continues on the CPU."
    )
}

pub fn readable_gpu(error: impl std::fmt::Display) -> String {
    let text = error.to_string();
    if let Some(feature) = missing_feature(&text) {
        gpu_feature(feature)
    } else {
        text
    }
}

pub fn map_error(error: &(dyn Error + 'static), path: Option<&Path>, action: &str) -> String {
    if let Some(io) = error.downcast_ref::<io::Error>() {
        if is_disk_full(io) {
            return match action {
                "import" => import_io(
                    io::Error::new(io::ErrorKind::StorageFull, io.to_string()),
                    path.unwrap_or_else(|| Path::new("the destination")),
                ),
                _ => export_io(
                    io::Error::new(io::ErrorKind::StorageFull, io.to_string()),
                    path.unwrap_or_else(|| Path::new("the destination")),
                ),
            };
        }
    }
    let text = error.to_string();
    if let Some(feature) = missing_feature(&text) {
        return gpu_feature(feature);
    }
    if let Some(path) = path {
        if action == "open" {
            return unreadable_file(path, text);
        }
    }
    text
}

fn missing_feature(text: &str) -> Option<&str> {
    for feature in ["SHADER_F64", "PASSTHROUGH_SHADERS", "TIMESTAMP_QUERY"] {
        if text.contains(feature) {
            return Some(feature);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn names_the_unsupported_file() {
        let message = unreadable_file(Path::new(r"C:\photos\bad.NEF"), "truncated");
        assert!(message.contains("bad.NEF"));
        assert!(message.contains("unsupported or corrupt"));
    }

    #[test]
    fn disk_full_export_and_import_are_readable() {
        let full = io::Error::from_raw_os_error(112);
        assert!(is_disk_full(&full));
        let export = export_io(full, Path::new(r"D:\out\photo.jpg"));
        assert!(export.contains("disk is full"));
        assert!(export.contains("photo.jpg"));
        let import = import_io(io::Error::from_raw_os_error(39), Path::new("IMG_0001.NEF"));
        assert!(import.contains("disk is full"));
        assert!(import.contains("IMG_0001.NEF"));
    }

    #[test]
    fn missing_gpu_feature_is_readable() {
        let message = readable_gpu("colorin: unsupported on this adapter (SHADER_F64)");
        assert!(message.contains("SHADER_F64"));
        assert!(message.contains("CPU"));
    }
}
