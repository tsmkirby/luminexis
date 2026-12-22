//! Offscreen integration on the pinned darktable runtime. It must protect the
//! bridge output when the pre:exposure tap is still in camera space.

use lx_app::controller::control_index;
use lx_app::headless::{EXPO, Headless};
use lx_app::worker::RenderPath;
use lx_semantic::{ControlId, RenderingCharacter};
use lx_semantic::sharpening::Control;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

const TIMEOUT: Duration = test_support::COMPLETION;

fn settle(h: &mut Headless, uploads_before_stock: u64) -> u64 {
    h.wait(TIMEOUT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ctrl.last_frame_info().path, RenderPath::Bridge);
    assert_eq!(h.ctrl.last_frame_info().prefix_uploads, uploads_before_stock);
    // The in-window menu bar uses 32 px of the vertical space available to Fit.
    assert_eq!(h.ctrl.last_frame_px(), (1169, 782));
    assert_eq!(h.ctrl.last_frame_px(), (h.ui.get_photo_w().round() as u32, h.ui.get_photo_h().round() as u32));
    h.ctrl.last_hash()
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn pinned_runtime_preserves_bridge_previews_when_the_split_is_incompatible() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "bridge");
    }) {
        return;
    }
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let fixture = common::CopiedRaw::new(if raw.is_file() { raw } else { std::path::PathBuf::from(lx_app::DEFAULT_RAW) });
    let raw = fixture.path().to_owned();
    let hash = || Sha256::digest(std::fs::read(&raw).unwrap());
    let before = hash();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&raw, TIMEOUT).unwrap();
    assert_eq!(h.ctrl.state().character(), RenderingCharacter::Sigmoid);
    // The 2026-12-21 owner decision (P6-16) enables a separate Develop pass.
    // Its mapped upload shares the counter with prefix uploads. Stock renders
    // must use the bridge and add zero uploads.
    assert_eq!(h.ctrl.last_frame_info().prefix_taps, 0);
    let uploads_before_stock = h.ctrl.last_frame_info().prefix_uploads;
    h.ui.invoke_sharpening_commit(Control::Amount as i32, 0.0);
    let loaded = settle(&mut h, uploads_before_stock);
    assert_eq!(h.ctrl.last_frame_info().prefix_taps, 1);

    for ev in [0.25, 0.5, 0.75] {
        h.ctrl.control_live(EXPO, ev);
        assert_ne!(settle(&mut h, uploads_before_stock), loaded);
        assert_eq!(h.ctrl.last_frame_info().prefix_taps, 1);
    }
    h.ctrl.control_commit(EXPO, 0.75);
    let exposed = settle(&mut h, uploads_before_stock);
    let contrast = control_index(ControlId::Contrast);
    h.ctrl.control_commit(contrast, 30.0);
    let contrasted = settle(&mut h, uploads_before_stock);
    assert_ne!(exposed, contrasted);
    h.ctrl.control_reset(contrast);
    assert_eq!(settle(&mut h, uploads_before_stock), exposed);
    assert_eq!(h.ctrl.last_frame_info().prefix_taps, 1);

    let temp = control_index(ControlId::Temp);
    h.ctrl.control_commit(temp, 25.0);
    assert_eq!(h.ui.get_render_state().as_str(), "Rendering");
    let warmer = settle(&mut h, uploads_before_stock);
    assert_ne!(warmer, exposed);
    assert_eq!(h.ctrl.last_frame_info().prefix_taps, 2);
    h.ctrl.preset_select(5); // D65
    let preset = settle(&mut h, uploads_before_stock);
    assert_ne!(preset, warmer);
    assert_eq!(h.ctrl.last_frame_info().prefix_taps, 3);

    for expected in [warmer, exposed, contrasted, exposed, loaded] {
        h.ctrl.undo();
        assert_eq!(settle(&mut h, uploads_before_stock), expected);
    }
    for expected in [exposed, contrasted, exposed, warmer, preset] {
        h.ctrl.redo();
        assert_eq!(settle(&mut h, uploads_before_stock), expected);
    }
    assert_eq!(h.ctrl.last_frame_info().prefix_taps, 7);
    drop(h);
    assert_eq!(before, hash(), "source RAW changed");
}

mod common;
