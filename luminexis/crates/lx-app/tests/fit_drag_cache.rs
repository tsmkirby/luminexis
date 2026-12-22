//! Native Fit capture-sharpening must keep RAW/demosaic work and the GPU
//! upload at the minimum across a scripted exposure drag.

use lx_app::controller::control_index;
use lx_app::headless::{EXPO, Headless};
use lx_semantic::ControlId;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

const TIMEOUT: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;
mod common;

fn settle(h: &mut Headless) {
    h.wait(TIMEOUT, |h| h.ctrl.settled()).unwrap();
}

#[test]
fn exposure_drag_keeps_prefix_and_uploads_at_the_minimum() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
    }) {
        return;
    }
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let fixture = common::CopiedRaw::new(if raw.is_file() {
        raw
    } else {
        std::path::PathBuf::from(lx_app::DEFAULT_RAW)
    });
    let raw = fixture.path().to_owned();
    let hash = || Sha256::digest(std::fs::read(&raw).unwrap());
    let before = hash();

    let mut h = Headless::new().unwrap();
    h.load_and_wait(&raw, TIMEOUT).unwrap();
    settle(&mut h);
    let loaded = h.ctrl.last_frame_info();
    assert!(loaded.gpu, "sharpened Fit must stay on the GPU");
    let uploads_after_load = loaded.prefix_uploads;
    let prefix_after_load = loaded.prefix_renders;
    let demosaic_after_load = loaded.demosaic_renders;
    let raw_after_load = loaded.raw_renders;

    for step in 1..=30 {
        h.ctrl.control_live(EXPO, step as f64 * 0.05);
        settle(&mut h);
        let info = h.ctrl.last_frame_info();
        assert!(info.gpu, "step {step} left the GPU");
        assert_eq!(info.raw_renders, raw_after_load, "step {step} rebuilt RAW");
        assert_eq!(info.demosaic_renders, demosaic_after_load, "step {step} rebuilt demosaic");
        assert_eq!(info.prefix_renders, prefix_after_load, "step {step} rebuilt the CPU prefix");
        assert_eq!(info.prefix_uploads, uploads_after_load, "step {step} reuploaded a CPU prefix");
    }

    h.ctrl.control_commit(EXPO, 0.0);
    settle(&mut h);
    let after_reset = h.ctrl.last_frame_info();

    for step in 1..=10 {
        h.ui.invoke_sharpening_live(0, 40.0 + step as f32);
        settle(&mut h);
        let info = h.ctrl.last_frame_info();
        assert!(info.gpu, "sharpening step {step} left the GPU");
        assert_eq!(info.raw_renders, after_reset.raw_renders);
        assert_eq!(info.demosaic_renders, after_reset.demosaic_renders);
        assert_eq!(info.prefix_renders, after_reset.prefix_renders);
        assert_eq!(
            info.prefix_uploads, after_reset.prefix_uploads,
            "sharpening amount must keep the mapped upload resident"
        );
    }

    let contrast = control_index(ControlId::Contrast);
    let before_contrast = h.ctrl.last_frame_info();
    h.ctrl.control_live(contrast, 20.0);
    settle(&mut h);
    let after_contrast = h.ctrl.last_frame_info();
    assert_eq!(after_contrast.demosaic_renders, before_contrast.demosaic_renders);
    assert_eq!(after_contrast.raw_renders, before_contrast.raw_renders);

    drop(h);
    assert_eq!(before, hash(), "source RAW changed");
}
