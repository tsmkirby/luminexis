//! From the repository root in PowerShell:
//! $env:CARGO_BUILD_JOBS='8'; $env:LX_THREADS='8'; $env:LX_QUIET_CRASH='1'; cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-app --example readme_shots
//! All captures use the offscreen UI and disposable data, including a real process restart.

use lx_app::{
    LibraryState,
    controller::control_index,
    headless::{Headless, write_png},
};
use lx_semantic::{
    ControlId,
    mixer::{self, Band, MixerChannel, MixerId},
};
use sha2::{Digest, Sha256};
use slint::{ComponentHandle, Model, platform::Key};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[path = "../tests/common/library_fixture.rs"]
mod library_fixture;

const WAIT: Duration = Duration::from_secs(180);
const NAMES: &[&str] = &[
    "app-v3-colour-touch.png",
    "app-v3-tone-touch.png",
    "app-v3-strip-edits.png",
    "app-v3-sat-adjust.png",
    "app-v3-panels-collapsed.png",
    "library-river.png",
    "panels-restarted.png",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn settle(h: &mut Headless) {
    h.wait(WAIT, |h| {
        h.ctrl.settled() && h.ctrl.live_instruments_current()
    })
    .unwrap();
}

fn harmony_ready(h: &mut Headless) {
    h.wait(WAIT, |h| {
        !h.ui.get_harmony_advice().starts_with("Verifying")
            && !h.ui.get_harmony_summary().starts_with("Measuring")
    })
    .unwrap();
}

fn load(raw: &Path) -> Headless {
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw, WAIT).unwrap();
    settle(&mut h);
    harmony_ready(&mut h);
    h.repaint();
    h
}

fn shot(h: &mut Headless, scratch: &Path, name: &str) {
    if !h.ui.get_library_mode() {
        harmony_ready(h);
        layout(h);
    }
    write_png(&scratch.join(name), &h.render()).unwrap();
    println!("Captured {name}");
}

fn layout(h: &mut Headless) {
    // Drive animation ticks throughout the disclosure transition.
    for _ in 0..12 {
        h.repaint();
        std::thread::sleep(Duration::from_millis(25));
    }
    h.repaint();
}

fn cancel_drag(h: &mut Headless, x: f32, y: f32) {
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    h.pointer_up(x, y);
    settle(h);
}

fn develop(raw: &Path, scratch: &Path) {
    let mut h = load(raw);
    for (control, value) in [
        (ControlId::Exposure, 0.35),
        (ControlId::Vibrance, 12.0),
        (ControlId::Shadows, 30.0),
        (ControlId::Highlights, -25.0),
    ] {
        h.ctrl.control_commit(control_index(control), value);
        settle(&mut h);
    }
    h.ui.invoke_river_pin();
    for (band, channel, value) in [
        (Band::Red, MixerChannel::Hue, 40.0),
        (Band::Yellow, MixerChannel::Hue, -30.0),
        (Band::Yellow, MixerChannel::Lum, -20.0),
        (Band::Green, MixerChannel::Lum, 50.0),
        (Band::Blue, MixerChannel::Sat, 60.0),
        (Band::Blue, MixerChannel::Hue, 25.0),
        (Band::Magenta, MixerChannel::Sat, -45.0),
        (Band::Orange, MixerChannel::Sat, 20.0),
        (Band::Cyan, MixerChannel::Lum, -35.0),
    ] {
        h.ctrl
            .mixer_commit(mixer::index(MixerId::new(band, channel)), value);
        settle(&mut h);
    }

    // Expose the swatches alongside the strips.
    h.ui.set_light_open(false);
    h.ui.set_colour_open(true);
    h.ui.set_rendering_open(false);
    layout(&mut h);
    h.pointer_move(0.0, 0.0);
    assert_eq!(h.ui.get_sat_active(), -1);
    shot(&mut h, scratch, "app-v3-strip-edits.png");

    // Same controller callback as the wheel, before its idle commit.
    h.ctrl.band_wheel(Band::Blue as i32, 1.0, false);
    settle(&mut h);
    assert_eq!(h.ui.get_sat_active(), Band::Blue as i32);
    shot(&mut h, scratch, "app-v3-sat-adjust.png");
    h.ctrl.wheel_flush();
    settle(&mut h);

    h.ui.set_light_open(true);
    layout(&mut h);
    let x = h.ui.get_photo_x() + 0.32 * h.ui.get_photo_w();
    let y = h.ui.get_photo_y() + 0.32 * h.ui.get_photo_h();
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_move(x + 64.0, y);
    settle(&mut h);
    assert!(h.ui.get_colour_dragging() && h.ui.get_gesture_live());
    assert!(
        h.ui.get_touch_mix().contains("Red"),
        "{}",
        h.ui.get_touch_mix()
    );
    shot(&mut h, scratch, "app-v3-colour-touch.png");
    cancel_drag(&mut h, x + 64.0, y);

    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_move(x, y - 48.0);
    settle(&mut h);
    assert!(h.ui.get_tone_dragging() && h.ui.get_gesture_live());
    assert!(
        h.ui.get_tone_text().contains("Shadows"),
        "{}",
        h.ui.get_tone_text()
    );
    shot(&mut h, scratch, "app-v3-tone-touch.png");
    cancel_drag(&mut h, x, y - 48.0);

    h.pointer_move(0.0, 0.0);
    h.ui.set_light_open(false);
    h.ui.set_colour_open(true);
    h.ui.set_rendering_open(false);
    layout(&mut h);
    shot(&mut h, scratch, "app-v3-panels-collapsed.png");
}

fn reorder(raw: &Path) {
    let mut h = load(raw);
    h.ui.set_light_open(false);
    h.ui.set_colour_open(false);
    h.ui.set_rendering_open(true);
    layout(&mut h);
    let x = h.ui.get_panel_handle_xs().row_data(0).unwrap();
    let y = h.ui.get_panel_handle_ys().row_data(0).unwrap();
    let target = h.ui.get_panel_handle_ys().row_data(2).unwrap() + 15.0;
    h.pointer_down(x, y);
    h.pointer_move(x, target);
    assert!(h.ui.get_panel_drag_active());
    h.pointer_up(x, target);
    layout(&mut h);
    assert_eq!(
        h.ui.get_panel_ranks().iter().collect::<Vec<_>>(),
        [2, 0, 1, 3, 4]
    );
}

fn restarted(raw: &Path, scratch: &Path) {
    let mut h = load(raw);
    assert_eq!(
        h.ui.get_panel_ranks().iter().collect::<Vec<_>>(),
        [2, 0, 1, 3, 4]
    );
    assert!(!h.ui.get_light_open() && !h.ui.get_colour_open() && h.ui.get_rendering_open());
    assert!(
        h.ui.get_panel_handle_ys()
            .iter()
            .all(|y| y > h.ui.get_live_wheel_bottom())
    );
    shot(&mut h, scratch, "panels-restarted.png");
}

fn library(scratch: &Path) {
    let mut h = Headless::new().unwrap();
    h.ctrl
        .install_library(library_fixture::synthetic_catalogue(
            &scratch.join("library-fixture"),
        ))
        .unwrap();
    h.repaint();
    h.pointer_down(165., 24.);
    h.pointer_up(165., 24.);
    assert!(h.ui.get_library_mode());
    h.repaint();
    let state = h.ui.global::<LibraryState>();
    state.invoke_scrub(0.42);
    h.wait(WAIT, |h| {
        let state = h.ui.global::<LibraryState>();
        state.get_stage_generation() == state.get_requested_generation()
            && state.get_stage_image().size().width > 0
            && state
                .get_tiles()
                .iter()
                .all(|tile| tile.image.size().width > 0)
    })
    .unwrap();
    assert_eq!(h.ui.global::<LibraryState>().get_view(), 0);
    shot(&mut h, scratch, "library-river.png");
}

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() == 3 {
        let scratch = Path::new(&args[2]);
        let raw = scratch.join("d750.nef");
        match args[1].to_str().unwrap() {
            "develop" => develop(&raw, scratch),
            "reorder" => reorder(&raw),
            "restart" => restarted(&raw, scratch),
            "library" => library(scratch),
            phase => panic!("unknown capture phase: {phase}"),
        }
        return;
    }
    assert_eq!(args.len(), 1);
    let root = root();
    let scratch = tempfile::tempdir_in(&root).unwrap();
    let original = root.join("bench/work/corpus/d750.nef");
    let before = Sha256::digest(fs::read(&original).unwrap());
    fs::copy(&original, scratch.path().join("d750.nef")).unwrap();
    let mut success = true;
    for (phase, data) in [
        ("develop", "develop-data"),
        ("reorder", "panel-data"),
        ("restart", "panel-data"),
        ("library", "library-data"),
    ] {
        let status = Command::new(std::env::current_exe().unwrap())
            .arg(phase)
            .arg(scratch.path())
            .env("LX_DATA", scratch.path().join(data))
            .env_remove("LX_FIT_PX")
            .status()
            .unwrap();
        if !status.success() {
            eprintln!("{phase} failed: {status}");
            success = false;
            break;
        }
    }
    assert_eq!(
        Sha256::digest(fs::read(&original).unwrap()),
        before,
        "original RAW changed"
    );
    assert!(success, "capture failed");
    for name in NAMES {
        fs::copy(
            scratch.path().join(name),
            root.join("docs/readme").join(name),
        )
        .unwrap();
    }
    println!("All seven README captures written; source RAW SHA-256 unchanged.");
}
