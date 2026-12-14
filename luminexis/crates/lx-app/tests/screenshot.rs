//! Offscreen end-to-end: loads the corpus RAW through darktable, renders the
//! whole window with Slint's software renderer, writes the screenshots to
//! docs/ui/shots, and checks the source file is byte-identical afterwards.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn sha(p: &Path) -> String {
    let mut h = Sha256::new();
    h.update(std::fs::read(p).unwrap());
    format!("{:x}", h.finalize())
}

fn mean(rgb: &[u8]) -> f64 {
    rgb.iter().map(|&b| b as f64).sum::<f64>() / rgb.len() as f64
}

#[test]
fn offscreen_screenshots_and_source_immutability() {
    let raw = PathBuf::from(lx_app::DEFAULT_RAW);
    assert!(raw.is_file(), "corpus file missing: {}", raw.display());
    let before = sha(&raw);

    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/ui/shots/p2-01.png");
    let shots = lx_app::headless::run_screenshots(&out, &raw).expect("screenshots");

    for p in [&shots.loaded, &shots.plus_one, &shots.before] {
        assert!(p.is_file(), "{} not written", p.display());
    }
    // +1 EV is brighter than the loaded frame; the before view is the loaded image again.
    let (a, b) = (mean(&shots.loaded_rgb), mean(&shots.plus_one_rgb));
    assert!(b > a + 1.0, "exposure +1 EV should brighten the window: {a} -> {b}");
    assert_eq!(shots.loaded_rgb.len(), shots.before_rgb.len());
    let diff_before_loaded = shots
        .loaded_rgb
        .iter()
        .zip(&shots.before_rgb)
        .filter(|(x, y)| x != y)
        .count();
    // Only the "BEFORE" badge and the footer toggle state differ from the loaded frame.
    assert!(diff_before_loaded < shots.loaded_rgb.len() / 50, "before view differs too much: {diff_before_loaded}");

    assert_eq!(before, sha(&raw), "source RAW changed");
}
