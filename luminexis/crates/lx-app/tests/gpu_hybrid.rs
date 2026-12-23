//! Offscreen Native Develop routing: exposure, white balance, undo and redo
//! keep the Native path and restore earlier Fit hashes.

use lx_app::controller::control_index;
use lx_app::headless::{EXPO, Headless};
use lx_app::worker::RenderPath;
use lx_semantic::{ControlId, RenderingCharacter, WbPreset};
use lx_semantic::sharpening::Control;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

const TIMEOUT: Duration = test_support::COMPLETION;

fn settle(h: &mut Headless) -> u64 {
    h.wait(TIMEOUT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ctrl.last_frame_info().path, RenderPath::Native);
    // The in-window menu bar uses 32 px of the vertical space available to Fit.
    assert_eq!(h.ctrl.last_frame_px(), (1169, 782));
    assert_eq!(h.ctrl.last_frame_px(), (h.ui.get_photo_w().round() as u32, h.ui.get_photo_h().round() as u32));
    h.ctrl.last_hash()
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn native_previews_survive_exposure_white_balance_undo_and_redo() {
    if test_support::run_isolated() {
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
    h.ui.invoke_sharpening_commit(Control::Amount as i32, 0.0);
    let loaded = settle(&mut h);

    for ev in [0.25, 0.5, 0.75] {
        h.ctrl.control_live(EXPO, ev);
        assert_ne!(settle(&mut h), loaded);
    }
    h.ctrl.control_commit(EXPO, 0.75);
    let exposed = settle(&mut h);
    let contrast = control_index(ControlId::Contrast);
    h.ctrl.control_commit(contrast, 30.0);
    let contrasted = settle(&mut h);
    assert_ne!(exposed, contrasted);
    h.ctrl.control_reset(contrast);
    assert_eq!(settle(&mut h), exposed);

    let temp = control_index(ControlId::Temp);
    h.ctrl.control_commit(temp, 25.0);
    assert_eq!(h.ui.get_render_state().as_str(), "Rendering");
    let warmer = settle(&mut h);
    assert_ne!(warmer, exposed);
    h.ctrl.preset_select(h.ctrl.state().wb_menu.position(&WbPreset::D65).expect("D65 row"));
    let preset = settle(&mut h);
    assert_ne!(preset, warmer);

    for expected in [warmer, exposed, contrasted, exposed, loaded] {
        h.ctrl.undo();
        assert_eq!(settle(&mut h), expected);
    }
    for expected in [exposed, contrasted, exposed, warmer, preset] {
        h.ctrl.redo();
        assert_eq!(settle(&mut h), expected);
    }
    drop(h);
    assert_eq!(before, hash(), "source RAW changed");
}

mod common;
