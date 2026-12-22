use lx_app::{MainWindow, MenuState, headless::Headless};
use slint::{
    ComponentHandle, Model,
    platform::{Key, WindowEvent},
    private_unstable_api::re_exports::{AccessibleStringProperty, LogicalPoint, WindowInner},
};

#[path = "common/capture.rs"]
mod capture;
#[path = "../../../test-support/mod.rs"]
mod test_support;

fn visible_label(ui: &MainWindow, label: &str) -> Option<LogicalPoint> {
    let window = WindowInner::from_pub(ui.window());
    let mut items = vec![window.window_item_rc().unwrap()];
    while let Some(item) = items.pop() {
        if item.is_visible()
            && item
                .accessible_string_property(AccessibleStringProperty::Label)
                .is_some_and(|value| value.trim() == label)
        {
            return Some(item.map_to_window(item.geometry().center()));
        }
        let mut child = item.first_child();
        while let Some(item) = child {
            child = item.next_sibling();
            items.push(item);
        }
    }
    None
}

fn tap(h: &Headless, x: f32, y: f32) {
    h.pointer_down(x, y);
    h.pointer_up(x, y);
}

fn review(h: &mut Headless, name: &str) {
    if let Some(dir) = std::env::var_os("LX_BRAND_REVIEW") {
        capture::write_png(&std::path::Path::new(&dir).join(name), &h.render()).unwrap();
    }
}

#[cfg(not(feature = "map-workspace"))]
#[test]
fn map_is_unreachable_by_default() {
    use lx_app::{MAP_WORKSPACE_LINK, MapState, controller::CmdOutcome, request_map_workspace};

    if test_support::run_isolated() {
        return;
    }
    let mut h = Headless::new().unwrap();
    let ui = h.ui.clone_strong();
    h.repaint();
    assert!(visible_label(&ui, "Color").is_some());
    assert!(visible_label(&ui, "Map").is_none());
    review(&mut h, "develop-map-hidden.png");

    for group in ui.global::<MenuState>().get_groups().iter() {
        assert!(!group.title.to_ascii_lowercase().contains("map"));
        for item in group.items.iter() {
            assert!(!item.title.to_ascii_lowercase().contains("map"));
        }
    }
    for command in ["Map", "Map Workspace"] {
        ui.invoke_command_preview(command.into());
        assert!(!ui.get_cmd_status().starts_with("Map"));
        assert_eq!(h.ctrl.run_command(command), CmdOutcome::NoMatch);
    }
    for library in [true, false] {
        h.key_special(Key::F2, true);
        h.key_special(Key::F2, false);
        assert_eq!(ui.get_library_mode(), library);
        assert!(!ui.get_map_mode());
    }

    // A stale mode value cannot make the Map view active.
    let map = ui.global::<MapState>();
    map.set_active(true);
    assert!(!ui.get_map_mode());
    for destination in ["Map", MAP_WORKSPACE_LINK] {
        assert!(!ui.get_library_mode());
        assert!(request_map_workspace(&ui, destination));
        h.repaint();
        assert!(ui.get_library_mode());
        assert!(!ui.get_map_mode());
        assert!(visible_label(&ui, "Library space").is_some());
        assert!(visible_label(&ui, "Map").is_none());
        ui.invoke_toggle_library();
    }
    map.invoke_open();
    assert!(ui.get_library_mode());
    review(&mut h, "library-map-hidden.png");
}

#[test]
fn help_about_shows_brand_version_license_and_notices() {
    if test_support::run_isolated() {
        return;
    }
    let mut h = Headless::new().unwrap();
    let ui = h.ui.clone_strong();
    h.repaint();
    assert!(!ui.get_about_open());
    tap(&h, 46. + 76. * 9., 16.);
    h.repaint();
    assert_eq!(ui.global::<MenuState>().get_open_index(), 9);
    tap(&h, 46. + 76. * 9., 79.);
    h.repaint();
    assert!(ui.get_about_open());
    let version = format!("Version {} · GPL-3.0", env!("CARGO_PKG_VERSION"));
    assert!(visible_label(&ui, &version).is_some());
    assert!(visible_label(&ui, "LUMINEXIS Counterform splash card").is_some());
    let splash = ui.get_about_splash().size();
    assert_eq!((splash.width, splash.height), (1600, 900));
    review(&mut h, "about-luminexis.png");

    let link = visible_label(&ui, "Third-party notices").expect("third-party notices link");
    tap(&h, link.x, link.y);
    h.repaint();
    assert!(ui.get_about_notices_open());
    assert!(
        ui.get_third_party_notices()
            .starts_with("# Third-party licences")
    );
    assert!(visible_label(&ui, "LUMINEXIS Counterform splash card").is_none());
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    assert!(!ui.get_about_open());
}

#[test]
fn window_icon_uses_counterform_at_each_scale() {
    if test_support::run_isolated() {
        return;
    }
    let h = Headless::new().unwrap();
    let window = WindowInner::from_pub(h.ui.window()).window_item().unwrap();
    for (scale, png) in [
        (1., include_bytes!("../assets/brand/icon-32.png").as_slice()),
        (
            1.5,
            include_bytes!("../assets/brand/icon-48.png").as_slice(),
        ),
        (2., include_bytes!("../assets/brand/icon-64.png").as_slice()),
    ] {
        h.ui.window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        let actual = window.as_pin_ref().icon().to_rgba8().unwrap();
        let expected = image::load_from_memory(png).unwrap().to_rgba8();
        assert_eq!((actual.width(), actual.height()), expected.dimensions());
        assert_eq!(actual.as_bytes(), expected.as_raw());
    }
}
