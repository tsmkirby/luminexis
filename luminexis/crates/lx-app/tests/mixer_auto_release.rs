use lx_app::{
    controller::{control_index, same_edit},
    headless::Headless,
};
use lx_semantic::ControlId;
use std::{path::PathBuf, time::Duration};

mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn mixer_auto_refreshes_on_release_without_applying_an_edit() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let raw = common::CopiedRaw::new(source);
    let mut app = Headless::new().unwrap();
    let timeout = Duration::from_secs(90);
    app.load_and_wait(raw.path(), timeout).unwrap();
    app.ui.invoke_harmony_select(6);
    app.ctrl.mixer_commit(0, 12.0);
    let baseline = app.ctrl.state();

    app.ui.invoke_mixer_auto_toggle();
    app.wait(timeout, |app| app.ui.get_mixer_auto_status() != "Measuring…").unwrap();
    assert!(app.ui.get_mixer_auto_ready(), "{}", app.ui.get_mixer_auto_status());
    assert!(same_edit(&app.ctrl.state(), &baseline));

    app.ui.invoke_sharpening_preview(0);
    assert!(app.ui.get_mixer_auto_ready(), "{}", app.ui.get_mixer_auto_status());
    app.ui.invoke_sharpening_preview(-1);
    assert!(app.ui.get_mixer_auto_ready(), "{}", app.ui.get_mixer_auto_status());

    let exposure = control_index(ControlId::Exposure);
    let value = baseline.get(ControlId::Exposure);
    app.ctrl.control_live(exposure, value + 0.25);
    assert!(!app.ui.get_mixer_auto_ready());
    app.ctrl.control_commit(exposure, value + 0.25);
    app.ctrl.control_live(exposure, value + 0.5);
    assert!(!app.ui.get_mixer_auto_ready());
    app.ctrl.control_commit(exposure, value + 0.5);
    let released = app.ctrl.state();
    app.wait(timeout, |app| app.ui.get_mixer_auto_status() != "Measuring…").unwrap();
    assert!(app.ui.get_mixer_auto_ready(), "{}", app.ui.get_mixer_auto_status());
    assert!(same_edit(&app.ctrl.state(), &released));
    assert!(app.ctrl.state().same_mixer(&baseline));
}
