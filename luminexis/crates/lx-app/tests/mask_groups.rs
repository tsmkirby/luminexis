use lx_app::{
    ExportState,
    headless::{GpuHeadless, Headless, W, write_png},
};
use lx_library::{Catalogue, hash_file};
use lx_semantic::SemanticState;
use slint::{ComponentHandle, Model, platform::Key};
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[path = "../../../test-support/mod.rs"]
mod test_support;

const WAIT: Duration = Duration::from_secs(60);

fn action(h: &Headless, name: &str, index: i32) {
    h.ui.invoke_mask_action(name.into(), index);
}

fn key(h: &Headless, modifier: Key, text: &str) {
    h.key_special(modifier, true);
    h.key(text, true);
    h.key(text, false);
    h.key_special(modifier, false);
}

fn escape(h: &Headless) {
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
}

fn tap(h: &Headless, x: f32, y: f32) {
    h.pointer_down(x, y);
    h.pointer_up(x, y);
}

fn select(h: &Headless, index: i32) {
    action(h, "scope", index);
}

fn circle(h: &Headless, x: f32) {
    action(h, "add", 4);
    h.ui.invoke_mask_pointer(0, x, 0.5);
    h.ui.invoke_mask_pointer(2, x + 0.09, 0.5);
}

fn settle(h: &mut Headless) {
    h.wait(WAIT, |h| {
        h.ctrl.settled() || h.ui.get_render_state() == "Error"
    })
    .unwrap();
    assert_ne!(h.ui.get_render_state(), "Error", "{}", h.ui.get_message());
}

fn samples(h: &Headless) -> [f32; 3] {
    let frame = h.ctrl.last_float().unwrap();
    [0.25, 0.75, 0.5]
        .map(|x| frame.data[((frame.h / 2 * frame.w + (x * frame.w as f32) as u32) * 4) as usize])
}

#[test]
fn mask_group_controls_history_thumbnails_and_export() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native");
    }) {
        return;
    }
    let directory = test_support::scratch("mask-groups-");
    let photo = directory.path().join("Tree fixture.png");
    image::RgbImage::from_pixel(280, 176, image::Rgb([42, 42, 42]))
        .save(&photo)
        .unwrap();
    let before = hash_file(&photo).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&photo, WAIT).unwrap();
    let original = samples(&h);

    // The View mnemonic and command bar both use the same toggle as Shift+W.
    tap(&h, 578.0, 16.0);
    h.key("m", true);
    h.key("m", false);
    assert!(h.ui.get_masks_open());
    key(&h, Key::Control, "k");
    for ch in ["m", "a", "s", "k", "s"] {
        h.key(ch, true);
        h.key(ch, false);
    }
    h.key_special(Key::Return, true);
    h.key_special(Key::Return, false);
    assert!(!h.ui.get_masks_open());
    key(&h, Key::Shift, "W");
    assert!(h.ui.get_masks_open());
    h.repaint();
    tap(&h, 1860.0, 116.0);
    assert!(!h.ui.get_masks_open());
    tap(&h, 1867.0, 116.0);
    assert!(h.ui.get_masks_open());
    h.repaint();
    tap(&h, 1630.0, 165.0);
    assert!(!h.ctrl.state().mask_layers[0].group);
    h.ctrl.undo();
    tap(&h, 1795.0, 165.0);
    assert!(h.ctrl.state().mask_layers[0].group);
    h.repaint();
    tap(&h, 1670.0, 268.0);
    assert_eq!(h.ctrl.state().mask_layers[1].parent, Some(1));
    h.ctrl.undo();
    h.ctrl.undo();
    h.pointer_move(7.0, 180.0);
    h.ui.invoke_focus_keys();
    assert!(h.ctrl.state().mask_layers.is_empty());

    key(&h, Key::Shift, "G");
    key(&h, Key::Shift, "G");
    assert_eq!(h.ctrl.state().mask_layers[1].parent, None);
    action(&h, "move-target", 1);
    key(&h, Key::Shift, "G");
    action(&h, "move-target", 2);
    key(&h, Key::Shift, "A");
    assert_eq!(h.ctrl.state().mask_layers[3].parent, Some(3));
    circle(&h, 0.25);
    key(&h, Key::Shift, "M");
    assert_eq!(h.ctrl.state().mask_layers[4].parent, None);
    circle(&h, 0.75);
    action(&h, "move-target", 1);
    assert_eq!(h.ctrl.state().mask_layers[4].parent, Some(1));
    assert_eq!(
        h.ui.get_mask_tree()
            .iter()
            .map(|row| row.depth)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 1]
    );

    select(&h, 0);
    assert!(h.ui.get_mask_group_selected());
    assert_eq!(
        h.ui.get_mask_targets().row_count(),
        1,
        "descendants cannot become parents"
    );
    settle(&mut h);
    let started = Instant::now();
    h.ui.invoke_mask_value("basic.exposure".into(), 0.7, true);
    settle(&mut h);
    let inherited = samples(&h);
    assert!(inherited[0] > original[0] && inherited[1] > original[1]);
    assert_eq!(inherited[2].to_bits(), original[2].to_bits());
    eprintln!(
        "Grouped Fit exposure: {:.2} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    select(&h, 3);
    assert_eq!(h.ui.get_mask_move_target(), 3);
    h.ui.invoke_mask_value("basic.exposure".into(), 0.5, true);
    settle(&mut h);
    let stacked = samples(&h);
    assert!(stacked[0] > inherited[0]);
    assert_eq!(&stacked[1..], &inherited[1..]);

    let ready = Instant::now();
    h.wait(WAIT, |h| h.ui.get_mask_thumbnails().row_count() == 5)
        .unwrap();
    let thumbs = h.ui.get_mask_thumbnails();
    let group = thumbs.row_data(0).unwrap().to_rgba8().unwrap();
    let child = thumbs.row_data(3).unwrap().to_rgba8().unwrap();
    let pixel = |thumb: &slint::SharedPixelBuffer<slint::Rgba8Pixel>, x: u32| {
        thumb.as_slice()[(thumb.width() * (thumb.height() / 2) + x) as usize]
    };
    assert_eq!((group.width(), group.height()), (64, 40));
    assert_eq!(pixel(&group, 16), pixel(&child, 16));
    assert!(pixel(&group, 48).r > pixel(&child, 48).r);
    eprintln!(
        "Wait for five thumbnails after Fit settled: {:.2} ms",
        ready.elapsed().as_secs_f64() * 1000.0
    );
    action(&h, "overlay", 0);
    h.repaint();
    h.pointer_move(1640.0, 230.0);
    h.repaint();
    assert!(h.ui.get_mask_overlay_visible());
    let overlay = h.ui.get_mask_overlay().to_rgba8().unwrap();
    assert!(pixel(&overlay, overlay.width() / 4).a > 0);
    assert!(pixel(&overlay, overlay.width() * 3 / 4).a > 0);
    if let Some(review) = std::env::var_os("LX_MASK_GROUPS_REVIEW") {
        let review = Path::new(&review);
        std::fs::create_dir_all(review).unwrap();
        write_png(&review.join("group-union.png"), &h.render()).unwrap();
    }
    h.pointer_move(7.0, 180.0);
    h.repaint();
    assert!(!h.ui.get_mask_overlay_visible());

    action(&h, "move-target", 0);
    settle(&mut h);
    let moved = samples(&h);
    assert!(moved[0] < stacked[0] && moved[0] > original[0]);
    assert_eq!(&moved[1..], &stacked[1..]);
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(samples(&h), stacked);
    h.ctrl.redo();
    settle(&mut h);
    assert_eq!(samples(&h), moved);
    h.ctrl.undo();
    settle(&mut h);

    action(&h, "add", 4);
    h.ui.invoke_mask_pointer(0, 0.4, 0.4);
    escape(&h);
    assert!(h.ui.get_masks_open() && !h.ui.get_mask_drawing());
    assert_eq!(h.ui.get_mask_scope(), "Mask 4");
    assert_eq!(h.ctrl.state().mask_layers[3].components.len(), 1);
    escape(&h);
    assert!(h.ui.get_masks_open());
    assert_eq!(h.ui.get_mask_scope(), "Global");
    escape(&h);
    assert!(!h.ui.get_masks_open());

    h.ctrl.flush_history().unwrap();
    let catalogue =
        Catalogue::open(Path::new(&std::env::var_os("LX_LIBRARY_STORE").unwrap())).unwrap();
    let id = catalogue
        .photo_id_at(&photo.canonicalize().unwrap())
        .unwrap()
        .unwrap();
    let saved = catalogue
        .load_edit_history(id, SemanticState::decode_edit)
        .unwrap();
    let step = saved
        .steps
        .iter()
        .find(|step| step.id == saved.cursor)
        .unwrap();
    assert_eq!(step.state.mask_layers, h.ctrl.state().mask_layers);

    let dest = directory.path().join("export");
    let export = h.ui.global::<ExportState>();
    export.invoke_open(0);
    export.set_destination(dest.to_str().unwrap().into());
    export.set_format(4);
    export.set_profile(0);
    export.invoke_enqueue(false);
    h.wait(WAIT, |h| {
        h.ui.global::<ExportState>()
            .get_rows()
            .row_data(0)
            .is_some_and(|row| !row.active && row.status.starts_with("Saved "))
    })
    .unwrap();
    let png = image::open(dest.join("Tree fixture.png"))
        .unwrap()
        .to_rgb8();
    let sample = |x| png.get_pixel(x, png.height() / 2)[0];
    eprintln!(
        "Export {}x{} red samples: {:?}",
        png.width(),
        png.height(),
        [png.width() / 4, png.width() * 3 / 4, png.width() / 2].map(sample)
    );
    assert!(sample(png.width() / 4) > sample(png.width() * 3 / 4));
    assert!(sample(png.width() * 3 / 4) > sample(png.width() / 2));
    let expected_layers = h.ctrl.state().mask_layers;
    h.load_and_wait(&photo, WAIT).unwrap();
    settle(&mut h);
    assert_eq!(h.ctrl.state().mask_layers, expected_layers);
    assert_eq!(samples(&h), stacked);
    assert_eq!(hash_file(&photo).unwrap(), before);
    assert!(!photo.with_extension("png.xmp").exists());
}

#[test]
fn mask_group_thumbnails_present_on_the_shared_gpu() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native");
    }) {
        return;
    }
    let directory = test_support::scratch("mask-thumbnails-gpu-");
    let photo = directory.path().join("Thumbnail fixture.png");
    image::RgbImage::from_fn(840, 500, |x, y| {
        image::Rgb([(30 + x / 40) as u8, (70 + y / 6) as u8, (90 + x / 9) as u8])
    })
    .save(&photo)
    .unwrap();
    let before = hash_file(&photo).unwrap();
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(&photo, WAIT).unwrap();
    let action = |name: &str, index| h.ui.invoke_mask_action(name.into(), index);
    action("toggle", 0);
    action("new-group", 0);
    action("add-mask", 0);
    action("add", 4);
    h.ui.invoke_mask_pointer(0, 0.4, 0.5);
    h.ui.invoke_mask_pointer(2, 0.65, 0.5);
    action("scope", 0);
    let started = Instant::now();
    h.wait(WAIT, |h| {
        h.ctrl.settled() && h.ui.get_mask_thumbnails().row_count() == 2
    })
    .unwrap();
    let first = h.capture_rgb().unwrap();
    let red_thumbnail_pixels = |frame: &[u8]| {
        // First two thumbnail slots in the offscreen inspector.
        (210..350)
            .flat_map(|y| (1590..1651).map(move |x| (y * W as usize + x) * 3))
            .filter(|&i| frame[i] > frame[i + 1].saturating_add(20))
            .count()
    };
    let red = red_thumbnail_pixels(&first);
    assert!(
        red > 10,
        "the GPU coverage must be present in the inspector"
    );
    eprintln!(
        "Shared GPU thumbnail frame after circle: {:.2} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    if let Some(review) = std::env::var_os("LX_MASK_GROUPS_REVIEW") {
        let review = Path::new(&review);
        std::fs::create_dir_all(review).unwrap();
        write_png(&review.join("group-add-mask.png"), &first).unwrap();
    }
    action("scope", 1);
    let old = h.ui.get_mask_thumbnails().row_data(0).unwrap();
    let started = Instant::now();
    action("invert", 0);
    h.wait(WAIT, |h| {
        h.ctrl.settled()
            && h.ui
                .get_mask_thumbnails()
                .row_data(0)
                .is_some_and(|image| image != old)
    })
    .unwrap();
    assert!(red_thumbnail_pixels(&h.capture_rgb().unwrap()) > red);
    eprintln!(
        "Shared GPU thumbnail frame after invert: {:.2} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(hash_file(&photo).unwrap(), before);
}

#[test]
fn drawn_group_drag_stays_on_the_integrated_vulkan_graph() {
    if test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native-vulkan").env("LX_FIT_PX", "1600");
    }) {
        return;
    }
    let directory = test_support::scratch("grouped-vulkan-");
    let original = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/fullcorpus/rawspeed/panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2");
    let before = hash_file(&original).unwrap();
    let photo = directory.path().join("Grouped Vulkan.rw2");
    std::fs::copy(&original, &photo).unwrap();
    let h = GpuHeadless::new().unwrap();
    h.ui.set_reduce_motion(true);
    h.load_and_wait(&photo, WAIT).unwrap();
    h.ui.invoke_sharpening_commit(lx_semantic::sharpening::Control::Amount as i32, 0.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(h.ctrl.last_frame_info().gpu);
    let action = |name: &str, index: i32| h.ui.invoke_mask_action(name.into(), index);
    action("toggle", 0);
    action("new-group", 0);
    action("new-group", 0);
    action("move", 0);
    action("add-mask", 0);
    action("add", 4);
    h.ui.invoke_mask_pointer(0, 0.36, 0.5);
    h.ui.invoke_mask_pointer(2, 0.49, 0.5);
    let layers = h.ctrl.state().mask_layers;
    assert_eq!(layers[1].parent, Some(1));
    assert_eq!(layers[2].parent, Some(2));
    assert_eq!(layers[2].components.len(), 1);
    action("scope", 0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    let exposure = |value, commit| h.ui.invoke_mask_value("basic.exposure".into(), value, commit);
    let settle = || {
        h.wait(WAIT, |h| h.ctrl.settled() || h.ui.get_render_state() == "Error").unwrap();
        assert_ne!(h.ui.get_render_state(), "Error", "{}", h.ui.get_message());
        assert!(h.ctrl.last_frame_info().gpu, "grouped Fit fell back to CPU");
        h.repaint().unwrap();
    };
    let started = Instant::now();
    exposure(0.45, true);
    settle();
    eprintln!("Integrated grouped Fit {:?}, render {:.2} ms, offscreen paint {:?}",
        h.ctrl.last_frame_px(), h.ctrl.last_frame_info().render_ms, started.elapsed());
    let first = h.ctrl.last_float().unwrap();
    let mut latency = Vec::new();
    let mut render = Vec::new();
    for step in 1..=5 {
        let started = Instant::now();
        exposure(0.45 + step as f32 * 0.05, false);
        settle();
        latency.push(started.elapsed());
        render.push(h.ctrl.last_frame_info().render_ms);
    }
    let last = h.ctrl.last_float().unwrap();
    let center = ((last.h / 2 * last.w + (last.w as f32 * 0.425) as u32) * 4) as usize;
    assert!(last.data[center] > first.data[center]);
    eprintln!("Integrated grouped drag render {render:?} ms, offscreen paint {latency:?}");
    assert_eq!(hash_file(&original).unwrap(), before);
    assert_eq!(hash_file(&photo).unwrap(), before);
}
