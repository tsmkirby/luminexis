use lx_app::controller::{CmdOutcome, control_index, same_edit};
use lx_app::headless::Headless;
use lx_app::DEFAULT_RAW;
use lx_core::ImageF32;
use lx_semantic::rendering::SIGMOID;
use lx_semantic::{ALL, ControlId, RenderingCharacter as Character};
use sha2::{Digest, Sha256};
use slint::Model;
use slint::platform::Key;
use std::path::{Path, PathBuf};
use std::time::Duration;

const WAIT: Duration = test_support::COMPLETION;

fn hash(path: &Path) -> Vec<u8> {
    Sha256::digest(std::fs::read(path).unwrap()).to_vec()
}

fn key(h: &Headless, k: Key) {
    h.key_special(k, true);
    h.key_special(k, false);
}

fn char_key(h: &Headless, k: &str) {
    h.key(k, true);
    h.key(k, false);
}

fn capture(h: &mut Headless, name: &str) {
    let shots = lx_app::data_dir().join("shots");
    write_png(&shots.join(format!("p4-06-{name}.png")), &h.render()).unwrap();
}

fn settled(h: &mut Headless) -> u64 {
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ui.get_render_state().as_str(), "Ready");
    h.ctrl.last_hash()
}

fn luminance(img: &ImageF32) -> Vec<f64> {
    let pixels = img.data.chunks_exact(img.channels as usize)
        .map(|p| 0.2627 * f64::from(p[0]) + 0.6780 * f64::from(p[1]) + 0.0593 * f64::from(p[2]))
        .collect::<Vec<_>>();
    assert!(pixels.iter().all(|v| v.is_finite()));
    pixels
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn rendering_characters_at_full_fit() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(DEFAULT_RAW);
    let raw = fixture.path();
    let original = hash(raw);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw, test_support::COMPLETION).unwrap();
    let baseline = h.ctrl.last_float().unwrap();
    let loaded = h.ctrl.loaded_hash();
    assert_eq!((baseline.w, baseline.h), h.ctrl.last_frame_px());
    assert!(baseline.w as f32 + 1.0 >= h.ui.get_photo_w());
    assert!(baseline.h as f32 + 1.0 >= h.ui.get_photo_h());
    assert_eq!(h.ctrl.state().character(), Character::Sigmoid);
    assert!(!h.ui.get_rendering_open());
    capture(&mut h, "basic");

    let values = luminance(&baseline);
    let mut ranked: Vec<_> = (0..values.len()).collect();
    ranked.sort_unstable_by(|&a, &b| values[a].total_cmp(&values[b]));
    // Track fixed shadow and highlight regions of the loaded photo. The
    // shallow midtone percentiles of this dark RAW are below the grey pivot.
    let n = ranked.len() / 100;
    let spread = |luma: &[f64]| {
        let mean = |indices: &[usize]| indices.iter().map(|&p| luma[p]).sum::<f64>() / indices.len() as f64;
        mean(&ranked[ranked.len() - n..]) - mean(&ranked[10 * n..20 * n])
    };
    let contrast = control_index(ControlId::Contrast);
    let mut means = Vec::new();
    for value in [-100.0, -50.0, 0.0, 50.0, 100.0] {
        h.ctrl.control_commit(contrast, value);
        let current = settled(&mut h);
        if value == 0.0 {
            assert_eq!(current, loaded, "Contrast neutral must match the load bit for bit");
        }
        means.push(spread(&luminance(&h.ctrl.last_float().unwrap())));
    }
    eprintln!("Contrast mean-luminance spread at -100/-50/0/+50/+100: {means:?}");
    assert!(means.windows(2).all(|p| p[0] < p[1]), "{means:?}");
    h.ctrl.control_reset(contrast);
    assert_eq!(settled(&mut h), loaded);

    for id in ALL {
        h.ctrl.control_commit(control_index(id), if id == ControlId::Exposure { 0.35 } else { 12.0 });
    }
    settled(&mut h);
    let basic_values = ALL.map(|id| h.ctrl.value(id));
    assert!(matches!(h.ctrl.run_command("sigmoid target black"), CmdOutcome::OpenedRendering(_)));
    assert!(h.ui.get_rendering_open() && h.ui.get_advanced_open());
    h.ui.invoke_rendering_typed(12, "0.0225%".into());
    assert_eq!(h.ctrl.state().rendering_value(&SIGMOID[12]), f64::from(0.0225_f32));
    let sigmoid = settled(&mut h);
    capture(&mut h, "advanced-sigmoid");

    let mut direct = Vec::new();
    for character in [Character::AgX, Character::Filmic, Character::Sigmoid] {
        h.ctrl.set_character(character);
        direct.push(settled(&mut h));
        assert_eq!(ALL.map(|id| h.ctrl.value(id)), basic_values);
        assert_eq!(h.ctrl.state().rendering_value(&SIGMOID[12]), f64::from(0.0225_f32));
    }
    assert_eq!(direct[2], sigmoid);
    h.ctrl.undo();
    assert_eq!(settled(&mut h), direct[1]);
    assert_eq!(h.ctrl.state().character(), Character::Filmic);
    h.ctrl.redo();
    assert_eq!(settled(&mut h), sigmoid);

    let snapshot = h.ctrl.state();
    let committed_canvas = h.ui.get_canvas_image();
    let entries = h.ctrl.history_len();
    h.ui.set_rendering_open(false);
    h.ui.invoke_focus_keys();
    h.key_special(Key::Shift, true);
    char_key(&h, "R");
    h.key_special(Key::Shift, false);
    h.wait(WAIT, |h| h.ctrl.compare_hashes().iter().all(Option::is_some)).unwrap();
    let tiles = h.ctrl.compare_hashes();
    assert_eq!(tiles[0], Some(direct[0]));
    assert_eq!(tiles[1], Some(sigmoid));
    assert_eq!(tiles[2], Some(direct[1]));
    assert_ne!(tiles[1], tiles[3]);
    for tile in h.ui.get_compare_tiles().iter() {
        assert_eq!(tile.status.as_str(), "");
        let image = tile.image.size();
        assert_eq!((image.width, image.height), h.ctrl.last_frame_px());
    }
    key(&h, Key::RightArrow);
    assert_eq!(h.ui.get_compare_selected(), 2);
    assert!(h.ui.get_canvas_image() == committed_canvas);
    assert!(same_edit(&h.ctrl.state(), &snapshot));
    capture(&mut h, "compare");
    key(&h, Key::Escape);
    assert!(same_edit(&h.ctrl.state(), &snapshot));
    assert_eq!(h.ctrl.history_len(), entries);
    assert_eq!(h.ctrl.last_hash(), sigmoid);
    assert!(!h.ui.get_compare_open());
    assert!(h.ui.get_canvas_image() == committed_canvas);

    h.ctrl.run_command("agx");
    assert_eq!(h.ui.get_compare_selected(), 0);
    h.wait(WAIT, |h| h.ctrl.compare_hashes()[0].is_some()).unwrap();
    assert!(h.ui.get_canvas_image() == committed_canvas);
    key(&h, Key::Return);
    assert_eq!(settled(&mut h), direct[0]);
    assert_eq!(h.ctrl.history_len(), entries + 1);
    assert_eq!(ALL.map(|id| h.ctrl.value(id)), basic_values);
    h.ctrl.undo();
    assert_eq!(settled(&mut h), sigmoid);

    h.ui.invoke_rendering_reset(12);
    settled(&mut h);
    let state = h.ctrl.state();
    assert_eq!(state.rendering_value(&SIGMOID[12]), state.rendering_neutral(&SIGMOID[12]));
    // Cancel a fresh request while the worker may still be underway and
    // verify that a newly opened comparison receives only its own tiles.
    h.ctrl.run_command("compare characters");
    key(&h, Key::Escape);
    h.ctrl.run_command("compare characters");
    h.wait(WAIT, |h| h.ctrl.compare_hashes().iter().all(Option::is_some)).unwrap();
    let base_curve = h.ctrl.compare_hashes()[3].unwrap();
    // Bottom right is Base curve. Hover keeps the canonical canvas and selection.
    let canvas = h.ui.get_canvas_image();
    let x = h.ui.get_photo_x() + h.ui.get_photo_w() * 0.75;
    let y = h.ui.get_photo_y() + h.ui.get_photo_h() * 0.75;
    h.pointer_move(x, y);
    assert_eq!(h.ui.get_compare_selected(), -1);
    assert!(h.ui.get_canvas_image() == canvas);
    h.pointer_down(x, y);
    h.pointer_up(x, y);
    assert_eq!(settled(&mut h), base_curve);
    assert_eq!(h.ctrl.state().character(), Character::BaseCurve);

    drop(h);
    let after = hash(raw);
    assert_eq!(original, after);
    assert!(!raw.with_extension("xmp").exists() && !PathBuf::from(format!("{}.xmp", raw.display())).exists());
    eprintln!("RAW SHA-256 unchanged: {}", after.iter().map(|b| format!("{b:02x}")).collect::<String>());
}

mod common;
