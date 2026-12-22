//! P8-11: Library selection opens in Develop, tile double-click, load-failure
//! recovery, and a 1×1 first-start canvas.

use lx_app::{
    headless::{Headless, H, W},
    LibraryState, DEFAULT_RAW,
};
use lx_library::{hash_file, Catalogue, FileRecord, PhotoMetadata};
use slint::{
    ComponentHandle, Model,
    platform::WindowEvent,
    private_unstable_api::re_exports::{AccessibleRole, LogicalPoint, WindowInner},
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn original() -> PathBuf {
    PathBuf::from(DEFAULT_RAW)
}

fn catalogue_with(temp: &Path, raw: &Path) -> Catalogue {
    let store = temp.join("catalogue");
    let mut cat = Catalogue::open(&store).unwrap();
    let record = FileRecord {
        path: raw.to_path_buf(),
        hash: hash_file(raw).unwrap(),
        size: std::fs::metadata(raw).unwrap().len() as i64,
        mtime_ns: 1,
        metadata: PhotoMetadata {
            camera: "Nikon D750".into(),
            orientation: 1,
            width: 6016,
            height: 4016,
            ..Default::default()
        },
    };
    cat.import_records(raw.parent().unwrap(), &[record]).unwrap();
    cat.regroup().unwrap();
    cat
}

fn enter_library(h: &mut Headless, catalogue: Catalogue) {
    h.ctrl.install_library(catalogue).unwrap();
    if !h.ui.get_library_mode() {
        h.ui.invoke_toggle_library();
    }
    h.render();
    h.wait(test_support::COMPLETION, |h| {
        h.ui.global::<LibraryState>().get_tiles().row_count() > 0
    })
    .unwrap();
}

fn first_tile_center(h: &Headless) -> LogicalPoint {
    let window = WindowInner::from_pub(h.ui.window());
    let mut items = vec![window.window_item_rc().unwrap()];
    while let Some(item) = items.pop() {
        if item.is_visible() && item.accessible_role() == AccessibleRole::ListItem {
            return item.map_to_window(item.geometry().center());
        }
        let mut child = item.first_child();
        while let Some(item) = child {
            child = item.next_sibling();
            items.push(item);
        }
    }
    panic!("no visible Library tile");
}

fn double_click(h: &Headless, point: LogicalPoint) {
    std::thread::sleep(Duration::from_millis(600));
    slint::platform::update_timers_and_animations();
    for _ in 0..2 {
        h.pointer_down(point.x, point.y);
        h.pointer_up(point.x, point.y);
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn assert_photo_loaded(h: &mut Headless) {
    h.wait(test_support::COMPLETION, |h| h.ctrl.is_loaded())
        .unwrap();
    assert!(!h.ui.get_library_mode());
    assert!(h.ui.get_has_image());
    assert!(
        !h.ui.get_message().contains("Fit bounds"),
        "Fit error after open: {}",
        h.ui.get_message()
    );
}

#[test]
fn develop_tab_opens_the_selected_library_photo() {
    if test_support::run_isolated() {
        return;
    }
    let raw = original();
    let before = hash_file(&raw).unwrap();
    let temp = test_support::scratch("p811-develop-");
    let mut h = Headless::new().unwrap();
    enter_library(&mut h, catalogue_with(temp.path(), &raw));
    assert!(h.ui.global::<LibraryState>().get_selection_count() > 0);
    h.ui.global::<LibraryState>().invoke_develop();
    assert_photo_loaded(&mut h);
    assert_eq!(hash_file(&raw).unwrap(), before);
}

#[test]
fn library_tile_double_click_opens_develop() {
    if test_support::run_isolated() {
        return;
    }
    let raw = original();
    let before = hash_file(&raw).unwrap();
    let temp = test_support::scratch("p811-dblclick-");
    let mut h = Headless::new().unwrap();
    enter_library(&mut h, catalogue_with(temp.path(), &raw));
    h.repaint();
    let tile = first_tile_center(&h);
    double_click(&h, tile);
    assert_photo_loaded(&mut h);
    assert_eq!(hash_file(&raw).unwrap(), before);
}

#[test]
fn failed_load_clears_loading_so_a_later_open_works() {
    if test_support::run_isolated() {
        return;
    }
    let raw = original();
    let before = hash_file(&raw).unwrap();
    let mut h = Headless::new().unwrap();
    let missing = test_support::scratch("p811-missing-")
        .path()
        .join("missing.NEF");
    h.ctrl.load(&missing);
    h.wait(test_support::COMPLETION, |h| h.ui.get_render_state() == "Error")
        .unwrap();
    assert_eq!(h.ui.get_render_state(), "Error");
    h.load_and_wait(&raw, test_support::COMPLETION).unwrap();
    assert!(h.ctrl.is_loaded());
    assert!(h.ui.get_has_image());
    assert_eq!(hash_file(&raw).unwrap(), before);
}

#[test]
fn first_start_1x1_canvas_fits_once_sized() {
    if test_support::run_isolated() {
        return;
    }
    let raw = original();
    let before = hash_file(&raw).unwrap();
    let mut h = Headless::new_at(1, 1).unwrap();
    h.repaint();
    h.ctrl.load(&raw);
    h.wait(test_support::COMPLETION, |h| {
        h.ctrl.is_loaded() || h.ui.get_render_state() == "Error"
    })
    .unwrap();
    assert_ne!(h.ui.get_render_state(), "Error", "{}", h.ui.get_message());
    assert!(
        !h.ui.get_message().contains("Fit bounds"),
        "1x1 canvas reported Fit bounds: {}",
        h.ui.get_message()
    );
    assert!(h.ctrl.is_loaded());
    h.ui.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
    h.resize(W, H);
    h.repaint();
    h.wait(test_support::COMPLETION, |h| {
        h.ctrl.settled() && h.ctrl.last_frame_px().0 > 32 && h.ctrl.last_frame_px().1 > 32
    })
    .unwrap();
    assert!(h.ui.get_has_image());
    assert!(h.ctrl.last_frame_px().0 > 32);
    let (fw, fh) = h.ctrl.last_frame_px();
    assert!(fw > 32 && fh > 32, "photo did not render after resize: {fw}x{fh}");
    assert_eq!(hash_file(&raw).unwrap(), before);
}
