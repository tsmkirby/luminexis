//! Installed Adobe Camera Raw roots. Windows paths stay behind cfg(windows).
//! The macOS roots are the seam for the later Metal build.

use std::path::PathBuf;

pub fn installed_roots() -> Vec<PathBuf> {
    if let Some(override_roots) = std::env::var_os("LX_PROFILE_ROOTS") {
        return std::env::split_paths(&override_roots)
            .filter(|path| !path.as_os_str().is_empty())
            .collect();
    }
    #[cfg(windows)]
    {
        windows_roots()
    }
    #[cfg(target_os = "macos")]
    {
        macos_roots()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

pub fn windows_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(program_data) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(program_data).join("Adobe").join("CameraRaw"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(appdata).join("Adobe").join("CameraRaw"));
    }
    roots
}

/// System and user `Library/Application Support/Adobe/CameraRaw` roots.
pub fn macos_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(
        "/Library/Application Support/Adobe/CameraRaw",
    )];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Adobe")
                .join("CameraRaw"),
        );
    }
    roots
}

pub fn profile_subdirs() -> [&'static str; 3] {
    ["CameraProfiles", "LensProfiles", "Settings"]
}
