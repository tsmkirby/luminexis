//! Offscreen end-to-end: loads the corpus RAW through darktable, renders the
//! whole window with Slint's software renderer, writes the screenshots to
//! the test scratch directory, and checks the source file is byte-identical afterwards.

use sha2::{Digest, Sha256};
use std::path::Path;

fn sha(p: &Path) -> String {
    let mut h = Sha256::new();
    h.update(std::fs::read(p).unwrap());
    format!("{:x}", h.finalize())
}

fn mean(rgb: &[u8]) -> f64 {
    rgb.iter().map(|&b| b as f64).sum::<f64>() / rgb.len() as f64
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;

#[test]
fn offscreen_screenshots_and_source_immutability() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let raw = fixture.path().to_owned();
    assert!(raw.is_file(), "corpus file missing: {}", raw.display());
    let before = sha(&raw);

    let out = lx_app::data_dir().join("shots/p2-01.png");
    let shots = lx_app::headless::run_screenshots_with(
        &out, &raw, test_support::COMPLETION, test_support::COMPLETION, capture::write_png,
    ).expect("screenshots");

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

mod common;
