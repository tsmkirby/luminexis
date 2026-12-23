//! Tone and colour strip drags through the real Slint pointer path.
//! One test fn: Slint's platform can be set once per process.

use lx_app::headless::{Headless, H, W};
use lx_semantic::ControlId;
use lx_semantic::mixer::{Band, MixerChannel, MixerId};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Model};
use std::time::Duration;

const T: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;
mod common;

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
}

fn drag(h: &Headless, x: f32, y: f32, dx: f32, dy: f32) {
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_move(x + dx / 2.0, y + dy / 2.0);
    h.pointer_move(x + dx, y + dy);
    h.pointer_up(x + dx, y + dy);
}

fn band_point(h: &Headless, tone: bool, index: usize, count: usize) -> (f32, f32) {
    let (x, y, w, height) = if tone {
        (
            h.ui.get_tone_plot_x(),
            h.ui.get_tone_plot_y(),
            h.ui.get_tone_plot_w(),
            h.ui.get_tone_plot_h(),
        )
    } else {
        (
            h.ui.get_hue_plot_x(),
            h.ui.get_hue_plot_y(),
            h.ui.get_hue_plot_w(),
            h.ui.get_hue_plot_h(),
        )
    };
    assert!(w > 40.0 && height > 20.0, "strip plot not laid out: {w}x{height}");
    (x + (index as f32 + 0.5) / count as f32 * w, y + height * 0.5)
}

fn drag_tone(h: &mut Headless) {
    let before = h.ctrl.value(ControlId::Exposure);
    let before_hash = h.ctrl.last_hash();
    let history = h.ctrl.history_len();
    let (x, y) = band_point(h, true, 2, 5);
    // Leave the strip: a real up/down drag cannot stay inside the 50 px band.
    // Keep moving after the pointer has left, which is the owner-reported case.
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_move(x, y - 12.0);
    settle(h);
    let mid = h.ctrl.value(ControlId::Exposure);
    h.pointer_move(x, y - 40.0);
    settle(h);
    let after = h.ctrl.value(ControlId::Exposure);
    h.pointer_up(x, y - 40.0);
    settle(h);
    assert!(
        (mid - before).abs() > 0.05,
        "tone strip first vertical movement must change Exposure: before {before}, mid {mid}"
    );
    assert!(
        after > mid + 0.4,
        "tone strip vertical drag must keep changing Exposure after leaving the band: before {before}, mid {mid}, after {after}"
    );
    assert!(
        (after - before) > 0.8,
        "tone strip 40 px vertical drag must apply the full travel: before {before}, after {after}"
    );
    assert_ne!(h.ctrl.last_hash(), before_hash, "tone strip drag must change the rendered frame");
    assert_eq!(h.ctrl.history_len(), history + 1, "tone strip drag must commit one edit");
    h.ctrl.undo();
    settle(h);
    assert!(
        (h.ctrl.value(ControlId::Exposure) - before).abs() < 1e-9,
        "undo must restore Exposure"
    );
    assert_eq!(h.ctrl.last_hash(), before_hash, "undo must restore the frame");
}

fn drag_colour(h: &mut Headless) {
    let id = MixerId::new(Band::Blue, MixerChannel::Lum);
    let before = h.ctrl.state().mixer(id);
    let before_hash = h.ctrl.last_hash();
    let history = h.ctrl.history_len();
    let (x, y) = band_point(h, false, Band::Blue as usize, 8);
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_move(x, y - 12.0);
    settle(h);
    let mid = h.ctrl.state().mixer(id);
    h.pointer_move(x, y - 40.0);
    settle(h);
    let after = h.ctrl.state().mixer(id);
    h.pointer_up(x, y - 40.0);
    settle(h);
    assert!(
        (mid - before).abs() >= 1.0,
        "colour strip first vertical movement must change Blue luminance: before {before}, mid {mid}"
    );
    assert!(
        after > mid + 20.0,
        "colour strip vertical drag must keep changing luminance after leaving the band: before {before}, mid {mid}, after {after}"
    );
    assert!(
        (after - before) >= 40.0,
        "colour strip 40 px vertical drag must apply the full travel: before {before}, after {after}"
    );
    assert_ne!(h.ctrl.last_hash(), before_hash, "colour strip drag must change the rendered frame");
    assert_eq!(h.ctrl.history_len(), history + 1, "colour strip drag must commit one edit");
    h.ctrl.undo();
    settle(h);
    assert!(
        (h.ctrl.state().mixer(id) - before).abs() < 1e-9,
        "undo must restore Blue luminance"
    );
    assert_eq!(h.ctrl.last_hash(), before_hash, "undo must restore the frame");
}

fn drag_colour_hue(h: &mut Headless) {
    let id = MixerId::new(Band::Blue, MixerChannel::Hue);
    let before = h.ctrl.state().mixer(id);
    let (x, y) = band_point(h, false, Band::Blue as usize, 8);
    drag(h, x, y, 36.0, 0.0);
    settle(h);
    let after = h.ctrl.state().mixer(id);
    assert!(
        (after - before).abs() >= 1.0,
        "colour strip horizontal drag must change Blue hue: before {before}, after {after}"
    );
    h.ctrl.undo();
    settle(h);
}

#[test]
fn tone_and_colour_strips_drag_with_the_real_pointer() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let raw = fixture.path().to_owned();
    assert!(raw.is_file(), "corpus file missing");
    let mut h = Headless::new().expect("headless");
    h.load_and_wait(&raw, T).expect("load");
    h.wait(T, |h| h.ui.get_instruments_ready()).expect("instruments");
    h.render();

    assert!(h.ui.get_has_image(), "photo must be loaded for the strips");
    assert_eq!(h.ui.get_mask_layer(), -1);
    assert_eq!(h.ui.get_tone_values().row_count(), 5, "tone strip needs five bands");
    assert_eq!(h.ui.get_tone_edges().row_count(), 6, "tone strip needs six edges");
    assert_eq!(h.ui.get_tone_labels().row_count(), 5);

    drag_tone(&mut h);
    drag_colour(&mut h);
    drag_colour_hue(&mut h);

    // Same logical layout at 2x DPI: hit geometry is in logical pixels.
    h.ui.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    h.resize(W * 2, H * 2);
    h.wait(T, |h| h.ctrl.settled() && h.ui.get_instruments_ready())
        .expect("2x instruments");
    h.render();
    drag_tone(&mut h);
    drag_colour(&mut h);
    drag_colour_hue(&mut h);
}
