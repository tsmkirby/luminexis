use lx_app::{LibraryState, MenuState, SlideshowState, headless::GpuHeadless};
use lx_library::{Catalogue, Decision, EditStep, FileRecord, PhotoMetadata, hash_file};
use lx_semantic::SemanticState;
use slint::{
    ComponentHandle, Model,
    platform::{Key, WindowEvent},
};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    time::{Duration, Instant},
};

const WAIT: Duration = test_support::COMPLETION;

fn key(h: &GpuHeadless, text: &str) {
    h.ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    h.ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}

fn at(h: &GpuHeadless, millis: u64) {
    h.set_slideshow_time(Duration::from_millis(millis));
}

fn wait_for(h: &GpuHeadless, test: impl Fn() -> bool) {
    let view = h.ui.global::<SlideshowState>();
    h.wait(WAIT, |_| test() || view.get_message().starts_with("Slide "))
        .unwrap_or_else(|error| panic!("{error}: {}", view.get_message()));
    assert!(test(), "{}", view.get_message());
}

fn make_slide(folder: &Path, i: usize) -> FileRecord {
    let path = folder.join(format!("slide-{i}.jpg"));
    let (w, h) = if i == 3 { (1440, 1920) } else { (1920, 1280) };
    let image = image::RgbImage::from_fn(w, h, |x, y| {
        let theme = if i == 2 { 0 } else { i } as f32;
        let x = x as f32 / w as f32;
        let y = y as f32 / h as f32;
        let ridge = 0.54 + 0.12 * (7. * x + theme).sin() + 0.045 * (17. * x).sin();
        let glow = (1. - 3. * (x - 0.65).hypot(y - 0.33)).max(0.);
        let color = if y < ridge {
            [
                30. + theme * 12. + glow * 114.,
                50. + glow * 64.,
                64. + y * 83.,
            ]
        } else {
            let wave = (y * 58. + x * 6.).sin() * 5.;
            [17. + theme * 10. + wave, 45. + y * 50. + wave, 60. + wave]
        };
        image::Rgb(color.map(|value| value as u8))
    });
    image.save(&path).unwrap();
    FileRecord {
        hash: hash_file(&path).unwrap(),
        size: fs::metadata(&path).unwrap().len() as i64,
        path,
        mtime_ns: 1,
        metadata: PhotoMetadata {
            capture_us: Some(1_736_899_200_000_000 + i as i64 * 1_000_000),
            ..Default::default()
        },
    }
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;

#[test]
fn offscreen_slideshow_order_clock_keys_saved_edits_and_crossfade() {
    if test_support::run_isolated() {
        return;
    }
    let h = GpuHeadless::new().unwrap();
    let root = lx_app::data_dir();
    fs::create_dir_all(&root).unwrap();
    let tmp = tempfile::tempdir_in(root).unwrap();
    let photos = tmp.path().join("photos");
    fs::create_dir(&photos).unwrap();
    let entries: Vec<_> = (0..6).map(|i| make_slide(&photos, i)).collect();
    let title = photos.join("slide-2.xmp");
    fs::write(&title, r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:dc="http://purl.org/dc/elements/1.1/"><rdf:Description><dc:title><rdf:Alt><rdf:li xml:lang="fr">Brume</rdf:li><rdf:li xml:lang="x-default">Blue Hour</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF>"#).unwrap();
    let title_hash = hash_file(&title).unwrap();
    let mut catalogue = Catalogue::open(tmp.path().join("catalogue")).unwrap();
    let ids = catalogue.import_records(&photos, &entries).unwrap();
    catalogue
        .set_decision(
            ids[2],
            &Decision {
                rating: 4,
                ..Default::default()
            },
        )
        .unwrap();

    let baseline = SemanticState::default();
    let mut bright = baseline.clone();
    let mut grade = lx_grade::GradeV1::default();
    for handle in &mut grade.handles {
        handle.luminance = 0.18;
    }
    bright.set_live_grade(grade);
    let root_state = baseline.encode_edit(None).unwrap();
    let bright_state = bright.encode_edit(Some(&baseline)).unwrap();
    catalogue
        .save_edit(
            Some((ids[2], &entries[2].path)),
            None,
            0,
            1,
            &[
                EditStep {
                    id: 0,
                    parent: None,
                    timestamp_us: 1,
                    label: "Opened".into(),
                    state: root_state.as_slice(),
                },
                EditStep {
                    id: 1,
                    parent: Some(0),
                    timestamp_us: 2,
                    label: "Wheel luminance".into(),
                    state: bright_state.as_slice(),
                },
            ],
        )
        .unwrap();
    h.ctrl.install_library(catalogue).unwrap();
    h.ui.invoke_toggle_library();
    let view = h.ui.global::<SlideshowState>();
    let library = h.ui.global::<LibraryState>();
    library.invoke_key("g".into());
    h.repaint().unwrap();
    library.invoke_select_modified(2, false, false);
    library.invoke_select_modified(0, false, true);

    let menu = h.ui.global::<MenuState>();
    let window = menu
        .get_groups()
        .iter()
        .find(|group| group.title == "&Window")
        .unwrap();
    let item = window
        .items
        .iter()
        .find(|item| item.title == "&Slideshow Workspace")
        .unwrap();
    menu.invoke_item_selected(item.id);
    assert!(h.ui.get_slideshow_mode());
    assert!(!view.get_collection());
    assert_eq!(view.get_selection_count(), 2);
    assert_eq!(view.get_collection_count(), 6);
    view.set_captions(true);
    view.set_backdrop(slint::Color::from_rgb_u8(48, 51, 60));
    view.set_seconds(2);
    let shots = std::env::var_os("LX_SLIDESHOW_REVIEW").map(std::path::PathBuf::from);
    if let Some(shots) = &shots {
        fs::create_dir_all(shots).unwrap();
        capture::gpu_screenshot(&h, &shots.join("setup.png")).unwrap();
    }

    at(&h, 0);
    view.invoke_play();
    wait_for(&h, || view.get_slide_number() == 1);
    let size = view.get_frame().size();
    assert_eq!((size.width, size.height), (1920, 1080));
    assert!(view.get_caption_text().contains("slide-0.jpg"));
    let capture = |name: &str| {
        let path = tmp.path().join(format!("{name}.png"));
        capture::gpu_screenshot(&h, &path).unwrap();
        if let Some(shots) = &shots {
            fs::copy(&path, shots.join(format!("{name}.png"))).unwrap();
        }
        image::open(path).unwrap().into_rgb8()
    };
    let first = capture("slide");
    at(&h, 900);
    key(&h, " ");
    assert!(view.get_paused());
    at(&h, 3900);
    assert_eq!(view.get_slide_number(), 1);
    key(&h, " ");
    at(&h, 4999);
    let before = view.get_frame_id();
    at(&h, 5000);
    wait_for(&h, || view.get_message().is_empty());
    assert_eq!(view.get_slide_number(), 1);
    at(&h, 5225);
    assert_ne!(view.get_frame_id(), before);
    assert!(view.get_caption_text().contains("Blue Hour"));
    assert!(view.get_caption_text().contains("4 / 5 stars"));
    let mid = capture("crossfade");
    at(&h, 5450);
    let second = capture("edited");
    let pixel = |im: &image::RgbImage| im.get_pixel(960, 480).0;
    for ((old, halfway), new) in pixel(&first)
        .into_iter()
        .zip(pixel(&mid))
        .zip(pixel(&second))
    {
        assert!(old < halfway && halfway < new, "{old} → {halfway} → {new}");
        let decode = |code| lx_chroma::colour::srgb_decode(f32::from(code) / 255.);
        let expected =
            (lx_chroma::colour::srgb_encode((decode(old) + decode(new)) / 2.) * 255.).round() as u8;
        assert!(
            halfway.abs_diff(expected) <= 1,
            "{halfway} vs expected sRGB code {expected}"
        );
    }
    assert_eq!(first.get_pixel(4, 4).0, [48, 51, 60]);
    key(&h, &char::from(Key::LeftArrow).to_string());
    assert!(view.get_paused());
    at(&h, 5900);
    assert!(view.get_caption_text().contains("slide-0.jpg"));
    key(&h, &char::from(Key::RightArrow).to_string());
    at(&h, 6350);
    assert!(view.get_caption_text().contains("slide-2.jpg"));
    key(&h, &char::from(Key::Escape).to_string());
    assert!(!h.ui.get_slideshow_mode());
    assert!(!view.get_playing());
    assert!(h.ui.get_library_mode());

    view.invoke_open(false);
    view.set_collection(true);
    view.set_shuffled(true);
    at(&h, 7000);
    view.invoke_play();
    wait_for(&h, || view.get_slide_number() == 1);
    let shuffled_order = [4, 0, 1, 3, 2, 5];
    assert!(view.get_caption_text().contains("slide-4.jpg"));
    let mut seen = BTreeSet::new();
    seen.insert(view.get_caption_text().to_string());
    let right = char::from(Key::RightArrow).to_string();
    let measurement = test_support::Measurement::begin("slideshow-crossfade");
    let mut samples = Vec::new();
    for i in 1..6 {
        let start = 7000 + i * 600;
        at(&h, start);
        key(&h, &right);
        wait_for(&h, || view.get_message().is_empty());
        for frame in 1..30 {
            let old = view.get_frame_id();
            let started = Instant::now();
            at(&h, start + 15 * frame);
            h.repaint().unwrap();
            assert_ne!(view.get_frame_id(), old, "fade {i}, frame {frame}");
            samples.push(started.elapsed().as_secs_f64() * 1000.);
        }
        at(&h, start + 450);
        assert_eq!(view.get_slide_number(), i as i32 + 1);
        assert!(
            view.get_caption_text()
                .contains(&format!("slide-{}.jpg", shuffled_order[i as usize]))
        );
        assert!(seen.insert(view.get_caption_text().to_string()));
    }
    samples.sort_by(f64::total_cmp);
    let percentile = |pct: usize| samples[(samples.len() * pct).div_ceil(100) - 1];
    eprintln!(
        "1920x1080 crossfade n={}: median {:.3} ms p95 {:.3} ms p99 {:.3} ms max {:.3} ms",
        samples.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100),
    );
    assert!(
        percentile(95) <= 1_000. / 60.,
        "cross-fade p95 {:.3} ms exceeded the 60 fps budget; verify CPU and GPU load before interpreting the timing", percentile(95)
    );
    drop(measurement);
    let left = char::from(Key::LeftArrow).to_string();
    key(&h, &left);
    key(&h, &left);
    wait_for(&h, || view.get_message().is_empty());
    at(&h, 10_900);
    at(&h, 11_350);
    assert_eq!(view.get_slide_number(), 4);
    assert!(view.get_caption_text().contains("slide-3.jpg"));
    key(&h, &char::from(Key::Escape).to_string());
    for entry in &entries {
        assert_eq!(hash_file(&entry.path).unwrap(), entry.hash);
    }
    assert_eq!(hash_file(&title).unwrap(), title_hash);
}
