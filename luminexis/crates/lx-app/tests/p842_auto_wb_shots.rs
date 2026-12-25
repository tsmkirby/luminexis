//! P8-42: choosing Auto changes the picture; before/after JPEGs at 1600 px.

use lx_app::headless::Headless;
use lx_semantic::{ControlId, WbPreset};
use slint::ComponentHandle;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

const T: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn sha(path: &Path) -> [u8; 32] {
    Sha256::digest(std::fs::read(path).unwrap()).into()
}

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus")
}

fn photos() -> Vec<(&'static str, PathBuf)> {
    let root = corpus();
    vec![
        ("canon-r5", root.join("libraw-extra/cr3-more/Canon_-_EOS_R5_-_3_2.CR3")),
        ("nikon-zfc", root.join("rawspeed/nikon/Nikon_-_Z_fc_-_14bit_compressed_(Lossless)_(3_2).NEF")),
        ("sony-a7rm3", root.join("rawspeed/sony/Sony_-_ILCE-7RM3_-_12bit_12bit_uncompressed_(3_2).ARW")),
        ("panasonic-s5ii", root.join("rawspeed/panasonic/Panasonic_-_DC-S5M2_-_14bit_(3_2).RW2")),
        ("fuji-xt4", root.join("rawspeed/fujifilm/Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF")),
        ("fuji-xt5", root.join("fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF")),
    ]
}

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
}

fn write_shot(h: &mut Headless, path: &Path) {
    let rgb = h.render();
    let w = h.ui.window().size().width;
    let hgt = h.ui.window().size().height;
    let img = image::RgbImage::from_raw(w, hgt, rgb).expect("window rgb");
    let x = h.ui.get_photo_x().max(0.0) as u32;
    let y = h.ui.get_photo_y().max(0.0) as u32;
    let pw = h.ui.get_photo_w().max(1.0) as u32;
    let ph = h.ui.get_photo_h().max(1.0) as u32;
    let crop = image::imageops::crop_imm(&img, x.min(w.saturating_sub(1)), y.min(hgt.saturating_sub(1)), pw.min(w - x), ph.min(hgt - y)).to_image();
    let long = crop.width().max(crop.height()).max(1);
    let scale = 1600.0 / long as f32;
    let nw = ((crop.width() as f32) * scale).round().max(1.0) as u32;
    let nh = ((crop.height() as f32) * scale).round().max(1.0) as u32;
    let resized = image::imageops::resize(&crop, nw, nh, image::imageops::FilterType::Triangle);
    resized.save(path).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

#[test]
fn auto_wb_changes_the_picture_and_writes_shots() {
    if test_support::run_isolated() {
        return;
    }
    let shots = PathBuf::from(r"D:\Dev-temp\luminexis\P8-42\shots");
    std::fs::create_dir_all(&shots).unwrap();
    let photos = photos();
    let before: Vec<_> = photos.iter().map(|(_, p)| sha(p)).collect();
    let mut h = Headless::new().expect("headless");
    for ((stem, path), hash) in photos.iter().zip(&before) {
        h.load_and_wait(path, T).unwrap_or_else(|e| panic!("{stem}: {e}"));
        settle(&mut h);
        write_shot(&mut h, &shots.join(format!("{stem}-as-shot.jpg")));
        let as_shot_hash = h.ctrl.last_hash();
        let auto = h.ctrl.state().wb_menu.position(&WbPreset::Auto).expect("Auto row");
        h.ctrl.preset_select(auto);
        h.wait(T, |h| {
            let st = h.ctrl.state();
            st.wb_preset == WbPreset::Auto
                && st.auto_wb != lx_semantic::AutoWb::NotEstimated
                && h.ctrl.settled()
        })
        .unwrap_or_else(|e| panic!("{stem} Auto: {e}"));
        write_shot(&mut h, &shots.join(format!("{stem}-auto.jpg")));
        let state = h.ctrl.state();
        eprintln!(
            "{stem}: auto_xy={:?} hash_as_shot={as_shot_hash} hash_auto={} status={}",
            state.auto_xy,
            h.ctrl.last_hash(),
            h.ui.get_cmd_status()
        );
        if state.auto_xy.is_some() {
            assert_ne!(h.ctrl.last_hash(), as_shot_hash, "{stem}: Auto left the As Shot picture");
            let before_temp = state.get(ControlId::Temp);
            h.ctrl.control_commit(lx_app::controller::control_index(ControlId::Temp), 10.0);
            settle(&mut h);
            assert_eq!(h.ctrl.state().wb_preset, WbPreset::Auto);
            assert_eq!(h.ctrl.state().auto_xy, state.auto_xy);
            assert_ne!(h.ctrl.state().get(ControlId::Temp), before_temp);
            h.ctrl.undo();
            settle(&mut h);
        }
        h.ctrl.undo();
        settle(&mut h);
        assert_eq!(h.ctrl.state().wb_preset, WbPreset::AsShot, "{stem} undo");
        assert_eq!(&sha(path), hash, "{stem} original changed");
    }
}
