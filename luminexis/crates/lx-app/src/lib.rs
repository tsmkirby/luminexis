//! LUMINEXIS Develop shell, slice 1 (docs/ui/DEVELOP-UI.md). The UI holds no
//! pixel algorithms; the Native renderer runs on a worker thread.

mod camera;
pub mod crash;
pub mod errors;
mod color_viewport;
#[cfg(feature = "map-workspace")]
mod map;
#[cfg(feature = "map-workspace")]
pub use map::tiles as map_tiles;
mod pipeline_cache;
pub mod controller;
pub mod ai_denoise;
pub mod display;
pub mod edit;
mod edit_storage;
pub mod export;
pub mod headless;
mod instruments;
mod masks;
mod menu_input;
pub use menu_input::WinitMenuInput;
pub mod mixer_auto;
pub mod photo;
pub mod print;
pub mod revision;
mod slideshow;
pub mod worker;

slint::include_modules!();

use std::path::PathBuf;

pub const MAP_WORKSPACE_LINK: &str = "luminexis://workspace/map";

/// Route a Map destination from a saved workspace name or a launch link.
pub fn request_map_workspace(ui: &MainWindow, destination: &str) -> bool {
    use slint::ComponentHandle;

    if !destination.eq_ignore_ascii_case("map") && destination != MAP_WORKSPACE_LINK {
        return false;
    }
    ui.global::<MapState>().invoke_open();
    true
}

/// The default corpus file (P1-08 notes): Nikon D750, 14-bit lossless NEF.
pub const DEFAULT_RAW: &str = match option_env!("LX_DEFAULT_RAW") {
    Some(path) => path,
    None => r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
};

pub fn default_paths() -> worker::Paths {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let runtime = std::env::var_os("LX_RUNTIME")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../runtime/darktable"));
    let data = std::env::var_os("LX_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../target/lx-app"));
    worker::Paths { runtime, config: data.join("config"), cache: data.join("cache") }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LX_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lx-app"))
}

pub mod library;
pub mod library_viewport;

pub mod loupe;

#[cfg(test)]
#[path = "../../../test-support/mod.rs"]
mod test_support;
