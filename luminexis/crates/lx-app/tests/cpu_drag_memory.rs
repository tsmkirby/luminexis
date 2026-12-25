//! A CPU drag draws over the memory of frames the window has finished with.
//! No earlier picture may shine through, and no picture still in use may change.

use lx_app::headless::{EXPO, Headless};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

const TIMEOUT: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;
mod common;

fn digest(image: &lx_core::ImageF32) -> Vec<u8> {
    let mut sha = Sha256::new();
    for value in &image.data { sha.update(value.to_bits().to_le_bytes()); }
    sha.finalize().to_vec()
}

#[test]
fn default_photo_drag_reuses_frames_without_changing_pictures() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native").env("LX_GPU", "off");
    }) {
        return;
    }
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let fixture = common::CopiedRaw::new(if raw.is_file() {
        raw
    } else {
        std::path::PathBuf::from(lx_app::DEFAULT_RAW)
    });
    let mut h = Headless::new().unwrap();
    h.load_and_wait(fixture.path(), TIMEOUT).unwrap();
    let show = |h: &mut Headless, value: f64| {
        h.ctrl.control_live(EXPO, value);
        h.wait(TIMEOUT, |h| h.ctrl.settled()).unwrap();
        assert!(!h.ctrl.last_frame_info().gpu, "the drag must stay on the CPU");
        h.ctrl.last_float().expect("shown frame")
    };
    let values = [0.2, 0.9, -0.4, 0.5];
    // Holding the picture keeps its memory out of the drag.
    let held = show(&mut h, -0.8);
    let held_digest = digest(&held);
    let first: Vec<_> = values.iter().map(|v| digest(&show(&mut h, *v))).collect();
    for i in 1..first.len() { assert_ne!(first[0], first[i]); }
    for i in [2, 0, 3, 1] {
        assert_eq!(digest(&show(&mut h, values[i])), first[i], "exposure {}", values[i]);
    }
    // A pause frees the spare memory. The next drag starts without it.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(digest(&show(&mut h, values[2])), first[2]);
    assert_eq!(digest(&held), held_digest);
}
