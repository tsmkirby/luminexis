use lx_app::controller::{CmdOutcome, PRESET_ROW, control_index};
use lx_app::headless::Headless;
use lx_core::ImageF32;
use lx_semantic::{ControlId, WbPreset};
use sha2::{Digest, Sha256};
use slint::{Model, platform::Key};
use std::path::Path;
use std::time::Duration;

const T: Duration = test_support::COMPLETION;

fn sha(path: &Path) -> [u8; 32] {
    Sha256::digest(std::fs::read(path).unwrap()).into()
}

fn tap(h: &Headless, key: &str) {
    h.key(key, true);
    h.key(key, false);
}

fn special(h: &Headless, key: Key) {
    h.key_special(key, true);
    h.key_special(key, false);
}

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
}

fn screen(h: &Headless, frame: &ImageF32, (x, y): (u32, u32)) -> (f32, f32) {
    (
        h.ui.get_photo_x() + (x as f32 + 0.5) * h.ui.get_photo_w() / frame.w as f32,
        h.ui.get_photo_y() + (y as f32 + 0.5) * h.ui.get_photo_h() / frame.h as f32,
    )
}

fn raw_rgb(frame: &ImageF32, x: u32, y: u32) -> &[f32] {
    let i = ((y * frame.w + x) * frame.channels) as usize;
    &frame.data[i..i + 3]
}

fn luma(rgb: &[f32]) -> f32 {
    0.2627 * rgb[0] + 0.6780 * rgb[1] + 0.0593 * rgb[2]
}

fn find_pixel(frame: &ImageF32, luma_range: std::ops::Range<f32>) -> (u32, u32) {
    // Keep the pointer and its 80 px vertical drag comfortably inside the photo.
    for y in (frame.h / 3)..(frame.h * 3 / 4) {
        for x in (frame.w / 5)..(frame.w * 4 / 5) {
            if luma_range.contains(&luma(raw_rgb(frame, x, y))) {
                return (x, y);
            }
        }
    }
    panic!("fixture has no pixel in {luma_range:?}");
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn photo_interactions_use_the_full_fit_preview() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let raw = fixture.path().to_owned();
    let original = sha(&raw);
    let mut h = Headless::new().expect("headless");
    h.load_and_wait(&raw, T).expect("load");
    h.render();
    let frame = h.ctrl.last_float().expect("float frame in normal mode");
    // The in-window menu bar uses 32 px of the vertical space available to Fit.
    assert_eq!((frame.w, frame.h), (1169, 782));
    assert_eq!(frame.w, h.ui.get_photo_w().round() as u32);
    assert_eq!(frame.h, h.ui.get_photo_h().round() as u32);
    // Preserve the precision checks for the original single-pixel inspector.
    h.ui.set_touch_sample(1);
    let shadows = find_pixel(&frame, 0.04..0.1);
    let bright = find_pixel(&frame, 0.36..1.0);
    let shots = lx_app::data_dir().join("shots");
    let capture = |h: &mut Headless, name: &str| {
        write_png(&shots.join(format!("p3-06-{name}.png")), &h.render()).unwrap();
    };

    tap(&h, "i");
    let baseline = h.ctrl.state();
    for (p, id) in [(shadows, ControlId::Shadows), (bright, ControlId::Whites)] {
        let (x, y) = screen(&h, &frame, p);
        h.pointer_move(x, y);
        assert_eq!(h.ctrl.probe_position(), Some(p));
        let reading = h.ctrl.probe_readout().unwrap();
        let rgb = raw_rgb(&frame, p.0, p.1);
        let expected = (luma(rgb) / 0.18).log2();
        assert_eq!(reading.control, id);
        assert!((reading.ev - expected).abs() < 1e-6);
        assert_eq!(reading.high_clip, rgb.iter().any(|&v| v >= 1.0));
        assert_eq!(reading.low_clip, rgb.iter().any(|&v| v <= 0.0));
        assert!(
            h.ui.get_probe_tone()
                .as_str()
                .contains(&format!("{expected:+.2} EV"))
        );
        assert!(h.ui.get_probe_hue().as_str().contains(reading.hue));
    }
    let (x, y) = screen(&h, &frame, shadows);
    h.pointer_move(x, y);
    special(&h, Key::RightArrow);
    assert_eq!(h.ctrl.probe_position(), Some((shadows.0 + 1, shadows.1)));
    h.key_special(Key::Shift, true);
    special(&h, Key::DownArrow);
    h.key_special(Key::Shift, false);
    assert_eq!(
        h.ctrl.probe_position(),
        Some((shadows.0 + 1, shadows.1 + 10))
    );
    capture(&mut h, "inspector");
    h.pointer_down(x, y);
    h.pointer_up(x, y);
    assert!(h.ui.get_mini_open());
    assert!((2..=4).contains(&h.ui.get_mini_rows().row_count()));
    assert_eq!(
        h.ui.get_mini_rows().row_data(0),
        Some(control_index(ControlId::Shadows) as i32)
    );
    special(&h, Key::Escape);
    assert!(!h.ui.get_mini_open());
    assert_eq!(h.ctrl.state(), baseline);
    assert_eq!(h.ctrl.history_len(), 1);

    tap(&h, "t");
    for (point, id) in [(shadows, ControlId::Shadows), (bright, ControlId::Whites)] {
        let (x, y) = screen(&h, &frame, point);
        let previous_entries = h.ctrl.history_len();
        h.pointer_down(x, y);
        h.pointer_move(x, y - 80.0);
        h.wait(T, |h| h.ctrl.settled()).unwrap();
        assert!(h.ui.get_range_mask().to_rgba8().is_none(), "tone drag must never mask the photo");
        assert_eq!(h.ctrl.value(id), 40.0);
        assert_eq!(h.ctrl.history_len(), previous_entries);
        if id == ControlId::Shadows {
            assert_eq!(h.ui.get_tone_text().as_str(), "Shadows +40");
            capture(&mut h, "tonetouch");
        }
        let hash = h.ctrl.last_hash();
        let logged_frames = h.ctrl.latencies().len();
        h.pointer_up(x, y - 80.0);
        assert!(
            h.ctrl.settled(),
            "release at the shown value must reuse its frame"
        );
        assert_eq!(h.ctrl.last_hash(), hash);
        assert_eq!(h.ctrl.latencies().len(), logged_frames);
        assert_eq!(h.ctrl.history_len(), previous_entries + 1);
        assert_eq!(
            h.ui.get_rows()
                .row_data(control_index(id))
                .unwrap()
                .text
                .as_str(),
            "+40"
        );
        h.ctrl.undo();
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), h.ctrl.loaded_hash());
    }
    h.ui.set_range_on(true);
    h.ui.invoke_ribbon_hover(0, 1);
    h.wait(T, |h| h.ui.get_range_mask().to_rgba8().is_some()).unwrap();
    let mask = h.ui.get_range_mask().to_rgba8().unwrap();
    assert_eq!((mask.width(), mask.height()), (frame.w, frame.h));
    let alpha = |(x, y)| mask.as_bytes()[((y * frame.w + x) * 4 + 3) as usize];
    assert_ne!(alpha(shadows), 0);
    assert_eq!(alpha(bright), 0);
    h.ui.invoke_ribbon_hover(0, -1);
    assert!(h.ui.get_range_mask().to_rgba8().is_none());
    h.ui.set_range_on(false);
    special(&h, Key::UpArrow);
    assert_eq!(h.ctrl.value(ControlId::Whites), 1.0);
    h.key_special(Key::Shift, true);
    special(&h, Key::UpArrow);
    h.key_special(Key::Shift, false);
    assert_eq!(h.ctrl.value(ControlId::Whites), 11.0);
    h.ctrl.control_reset(control_index(ControlId::Whites));
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), h.ctrl.loaded_hash());

    // Wheel rebuilds the open strip. Changing the focused control again
    // cancels that generation. Escape must leave the state and history alone.
    let exp = control_index(ControlId::Exposure);
    let shadow_row = control_index(ControlId::Shadows);
    let untouched = h.ctrl.state();
    let entries = h.ctrl.history_len();
    h.ui.invoke_focus_row(exp as i32);
    tap(&h, "v");
    assert_eq!(h.ui.get_strip_title().as_str(), "Exposure · step 0.50");
    h.render();
    h.scroll(510.0, h.ui.get_strip_y() + 25.0, 120.0);
    assert_eq!(h.ui.get_strip_title().as_str(), "Exposure · step 0.75");
    h.ui.invoke_focus_row(shadow_row as i32);
    tap(&h, "v");
    assert_eq!(h.ui.get_strip_title().as_str(), "Shadows · step 25");
    special(&h, Key::Escape);
    assert!(!h.ui.get_strip_open());
    assert_eq!(h.ctrl.state(), untouched);
    assert_eq!(h.ctrl.history_len(), entries);

    // Put the comparison crop over the shadow being edited.
    tap(&h, "i");
    let (detail_x, detail_y) = screen(&h, &frame, (frame.w * 59 / 100, frame.h * 54 / 100));
    h.pointer_move(detail_x, detail_y);
    h.ui.invoke_focus_row(shadow_row as i32);
    tap(&h, "v");
    h.wait(T, |h| h.ctrl.variation_hashes().iter().all(Option::is_some))
        .unwrap();
    let tile_hash = h.ctrl.variation_hashes()[3].unwrap();
    let tiles = h.ui.get_strip_tiles();
    assert_eq!(tiles.row_data(3).unwrap().value.as_str(), "+25");
    for tile in tiles.iter() {
        let img = tile.image.to_rgba8().unwrap();
        assert_eq!((img.width(), img.height()), (frame.w, frame.h));
    }
    special(&h, Key::RightArrow);
    capture(&mut h, "variation");
    special(&h, Key::Return);
    settle(&mut h);
    assert_eq!(h.ctrl.value(ControlId::Shadows), 25.0);
    assert_eq!(h.ctrl.last_hash(), tile_hash);
    assert_eq!(h.ctrl.history_len(), entries + 1);
    h.ctrl.undo();
    settle(&mut h);
    h.ctrl.control_commit(shadow_row, 25.0);
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), tile_hash);

    tap(&h, "i");
    for (id, v) in [
        (ControlId::Exposure, 0.5),
        (ControlId::Contrast, 20.0),
        (ControlId::Highlights, -30.0),
    ] {
        h.ctrl.control_commit(control_index(id), v);
        settle(&mut h);
    }
    h.ui.invoke_focus_keys();
    capture(&mut h, "basic");

    h.ui.invoke_focus_row(PRESET_ROW as i32);
    h.render();
    // Down from As Shot reaches darktable's second row, "Camera reference".
    special(&h, Key::DownArrow);
    special(&h, Key::Return);
    assert!(matches!(h.ctrl.state().wb_preset, WbPreset::CameraReference { .. }));
    assert_eq!(h.ui.get_preset_current(), 1);
    assert!(!h.ui.get_preset_open());
    // The camera rows sit between the reference and our illuminants, so Auto is the row after them.
    let auto = h.ctrl.state().wb_menu.position(&WbPreset::Auto).expect("Auto row");
    h.ctrl.preset_select(auto);
    settle(&mut h);
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::Auto);
    assert_eq!(h.ui.get_preset_current(), auto as i32);
    assert_eq!(
        h.ctrl.run_command("shadows +15"),
        CmdOutcome::Applied("Shadows: +25 → +40".into())
    );
    assert_eq!(
        h.ctrl.run_command("shadows 20"),
        CmdOutcome::Applied("Set Shadows to +20".into())
    );
    settle(&mut h);

    h.ui.set_reduce_motion(true);
    let surround = |h: &mut Headless| {
        let rgb = h.render();
        let y = h.ui.get_photo_y() as usize - 20;
        let i = (y * lx_app::headless::W as usize + 6) * 3;
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    };
    assert_eq!(surround(&mut h), [119; 3]);
    let surround_y = h.ui.get_photo_y() - 28.0;
    for level in [244, 5, 119] {
        h.pointer_down(1500.0, surround_y);
        h.pointer_up(1500.0, surround_y);
        assert_eq!(surround(&mut h), [level; 3]);
    }
    assert_eq!(sha(&raw), original, "source RAW changed");
}

mod common;
