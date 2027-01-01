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
mod ai_repair;
pub mod display;
pub mod edit;
mod edit_storage;
pub mod export;
pub mod headless;
pub mod software_present;
mod instruments;
mod masks;
mod menu_input;
pub use menu_input::WinitMenuInput;
pub mod mixer_auto;
pub mod auto_wb;
pub mod light_auto;
pub mod pace;
pub mod photo;
pub mod print;
pub mod revision;
mod slideshow;
pub mod smoke;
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
    let data = data_dir();
    worker::Paths { runtime, config: data.join("config"), cache: data.join("cache") }
}

/// The marker a packaged trial folder carries beside its executable: with it
/// the folder keeps its settings, cache, catalogue and crash reports inside
/// itself, so it can be moved or deleted as one piece.
pub const PORTABLE_MARKER: &str = "LUMINEXIS-portable.txt";

/// The folder the app runs from, when that folder is a packaged one.
///
/// A portable folder names itself with [`PORTABLE_MARKER`] beside the
/// executable; `LX_DATA` still wins over it, as it does over everything.
pub fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join(PORTABLE_MARKER).is_file().then(|| dir.to_owned())
}

pub fn data_dir() -> PathBuf {
    if let Some(data) = std::env::var_os("LX_DATA") {
        return PathBuf::from(data);
    }
    if let Some(root) = portable_root() {
        return root.join("data");
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lx-app")
}

pub mod library;
pub mod library_viewport;

pub mod loupe;

#[cfg(test)]
#[path = "../../../test-support/mod.rs"]
mod test_support;

/// Full-size render tests and timed tests take turns, so that a speed gate does
/// not measure another test's load.
#[cfg(test)]
pub(crate) fn heavy_test() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
