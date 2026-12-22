//! Offscreen check that every workspace draws the same tab bar geometry.

use lx_app::{
    ColorState, ExportState, PrintState, SlideshowState, WorkspaceTabLayout,
    headless::{Headless, encode_png, W},
};
use slint::ComponentHandle;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/library_fixture.rs"]
mod library_fixture;

const REVIEW: &str = r"D:\Dev-temp\luminexis\P8-12\review";
const HEADER_H: u32 = 96;

#[derive(Clone, Debug, PartialEq)]
struct TabGeom {
    name: &'static str,
    x: f32,
    w: f32,
}

fn tabs(ui: &lx_app::MainWindow) -> Vec<TabGeom> {
    let layout = ui.global::<WorkspaceTabLayout>();
    let mut out = vec![
        TabGeom { name: "Library", x: layout.get_library_x(), w: layout.get_library_w() },
        TabGeom { name: "Develop", x: layout.get_develop_x(), w: layout.get_develop_w() },
        TabGeom { name: "Color", x: layout.get_color_x(), w: layout.get_color_w() },
        TabGeom { name: "Export", x: layout.get_export_x(), w: layout.get_export_w() },
        TabGeom { name: "Print", x: layout.get_print_x(), w: layout.get_print_w() },
        TabGeom { name: "Slideshow", x: layout.get_slideshow_x(), w: layout.get_slideshow_w() },
    ];
    if layout.get_map_visible() {
        out.insert(4, TabGeom { name: "Map", x: layout.get_map_x(), w: layout.get_map_w() });
    }
    out
}

fn save_header(rgb: &[u8], path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let stride = (W * 3) as usize;
    let crop = &rgb[..stride * HEADER_H as usize];
    let file = fs::File::create(path).unwrap();
    encode_png(file, crop, (W, HEADER_H)).unwrap();
}

fn record(h: &mut Headless, workspace: &str, shots: &Path) -> Vec<TabGeom> {
    h.repaint();
    let geom = tabs(&h.ui);
    for tab in &geom {
        assert!(tab.w > 8.0, "{workspace} {} width {}", tab.name, tab.w);
        assert!(tab.x > 0.0, "{workspace} {} x {}", tab.name, tab.x);
    }
    eprintln!("P8-12 {workspace} tabs {geom:?}");
    save_header(&h.render(), &shots.join(format!("{workspace}.png")));
    geom
}

fn assert_same(baseline: &[TabGeom], other: &[TabGeom], workspace: &str) {
    assert_eq!(baseline.len(), other.len(), "{workspace} tab count");
    for (a, b) in baseline.iter().zip(other) {
        assert_eq!(a.name, b.name, "{workspace} tab order");
        assert!(
            (a.x - b.x).abs() < 0.01 && (a.w - b.w).abs() < 0.01,
            "{workspace} {} moved: baseline x/w {}/{} vs {}/{}",
            a.name, a.x, a.w, b.x, b.w
        );
    }
}

#[test]
fn workspace_tabs_keep_identical_geometry() {
    if test_support::run_isolated() {
        return;
    }
    let shots = PathBuf::from(REVIEW);
    fs::create_dir_all(&shots).unwrap();
    let data = lx_app::data_dir();
    fs::create_dir_all(&data).unwrap();
    let scratch = tempfile::tempdir_in(&data).unwrap();
    let mut h = Headless::new().unwrap();
    h.ctrl
        .install_library(library_fixture::synthetic_catalogue(scratch.path()))
        .unwrap();

    let develop = record(&mut h, "develop", &shots);
    assert!(!h.ui.get_library_mode());

    h.ui.invoke_toggle_library();
    assert!(h.ui.get_library_mode());
    let library = record(&mut h, "library", &shots);
    assert_same(&develop, &library, "Library");

    h.ui.global::<ColorState>().invoke_open();
    assert!(h.ui.get_color_mode());
    let color = record(&mut h, "color", &shots);
    assert_same(&develop, &color, "Color");

    h.ui.global::<ExportState>().invoke_open(0);
    assert!(h.ui.get_export_mode());
    let export = record(&mut h, "export", &shots);
    assert_same(&develop, &export, "Export");

    h.ui.global::<PrintState>().invoke_open(false);
    assert!(h.ui.get_print_mode());
    let print = record(&mut h, "print", &shots);
    assert_same(&develop, &print, "Print");

    h.ui.global::<SlideshowState>().invoke_open(false);
    assert!(h.ui.get_slideshow_mode());
    let slideshow = record(&mut h, "slideshow", &shots);
    assert_same(&develop, &slideshow, "Slideshow");
}
