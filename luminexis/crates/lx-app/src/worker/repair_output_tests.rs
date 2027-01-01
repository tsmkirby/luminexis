use super::*;
use crate::ai_repair::{TEST_ENGINE, TEST_RUNS};
use lx_semantic::retouch::{Method, Patch, Retouch};
use std::sync::atomic::Ordering;

#[test]
fn ai_repair_output_reopens_and_fails_closed() {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off").env_remove("LX_MASK_MODELS");
    }) {
        return;
    }
    lx_ai::store::choose_user_folder(Some(crate::data_dir().join("empty-models")));
    let photo = crate::data_dir().join("fixture.jpg");
    image::RgbImage::from_fn(681, 453, |x, y| image::Rgb([x as u8, 120, y as u8]))
        .save(&photo)
        .unwrap();
    let hash = lx_library::hash_file(&photo).unwrap();
    let mut doc = Document::open(&photo).unwrap();
    let mut state = doc.baseline.clone();
    let mut edit = Retouch::default();
    edit.patches.push(Patch {
        id: 1,
        method: Method::AiHeal,
        points: vec![[0.5, 0.35]],
        radius: 0.045,
        ..Default::default()
    });
    state.set_retouch(edit.clone());
    let settings = crate::export::Settings::default();
    let error = doc
        .export_opened(Some(&state), &settings, None)
        .err()
        .expect("missing model");
    assert!(error.to_string().contains("Download"), "{error}");
    let plain = doc.export_opened(None, &settings, None).unwrap().0;
    TEST_ENGINE.store(true, Ordering::Relaxed);
    let result = doc.export_opened(Some(&state), &settings, None).unwrap().0;
    assert_ne!(plain.data, result.data);
    assert_eq!(TEST_RUNS.load(Ordering::Relaxed), 1);
    let key = doc.answers.as_ref().unwrap().1.fills[0].1.key;
    let entry = crate::ai_denoise::folder().join(format!("{}.lxai", blake3::Hash::from(key)));
    for _ in 0..200 {
        if entry.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    crate::ai_repair::wait_for_writes();
    assert!(entry.exists());
    drop(doc);
    let mut fresh = Document::open(&photo).unwrap();
    let start = Instant::now();
    let reopened = fresh
        .export_opened(Some(&state), &settings, None)
        .unwrap()
        .0;
    eprintln!(
        "AI repair disk reopen including full export {:?}",
        start.elapsed()
    );
    assert_eq!(result.data, reopened.data);
    state.set(lx_semantic::ControlId::Exposure, 1.);
    state.set_preset(lx_semantic::WbPreset::D50);
    fresh.export_opened(Some(&state), &settings, None).unwrap();
    assert_eq!(TEST_RUNS.load(Ordering::Relaxed), 1);
    std::fs::write(&entry, b"broken").unwrap();
    let mut other = Document::open(&photo).unwrap();
    other.require_ai(&state, &Default::default()).unwrap();
    assert_eq!(TEST_RUNS.load(Ordering::Relaxed), 2);
    edit.patches[0].points[0][0] += 0.12;
    state.set_retouch(edit);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(true));
    assert!(other.require_ai(&state, &stop).is_err());
    assert_eq!(TEST_RUNS.load(Ordering::Relaxed), 2);
    assert_eq!(hash, lx_library::hash_file(&photo).unwrap());
}

/// The real networks on a real photo. `LX_CA_PHOTO`, `LX_MASK_MODELS`, the
/// runtime on PATH, and `LX_REPAIR_AT` as "x,y,radius;..." in units of the
/// photo's width, one repair per entry. Pictures go to `LX_PANEL_SHOTS`.
#[test]
#[ignore = "needs both models and a WebGPU card"]
fn ai_repairs_with_the_real_models() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let shots = std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let lut = EncodeLut::new();
    let req = RenderReq { rev: 1, full: false };
    let save = |image: &ImageF32, name: &str| {
        image::RgbImage::from_fn(image.w, image.h, |x, y| {
            let p = &image.data[((y * image.w + x) * image.channels) as usize..][..3];
            image::Rgb(crate::display::REC2020_TO_SRGB.map(|m| {
                (crate::display::srgb_encode((m[0] * p[0] + m[1] * p[1] + m[2] * p[2]).clamp(0., 1.)) * 255.).round() as u8
            }))
        })
        .save(shots.join(format!("{name}.png")))
        .unwrap();
    };
    let spots: Vec<[f32; 3]> = std::env::var("LX_REPAIR_AT").unwrap().split(';').map(|s| {
        let v: Vec<f32> = s.split(',').map(|v| v.parse().unwrap()).collect();
        [v[0], v[1], v[2]]
    }).collect();
    let name = path.file_stem().unwrap().to_string_lossy()[..12].to_string();
    for method in [Method::AiHeal, Method::AiRemove] {
        let mut doc = Document::open(&path).unwrap();
        let mut state = doc.baseline.clone();
        let plain = doc.frame(&state, req, &lut, (1400, 1000)).unwrap().photo.linear();
        save(&plain, &format!("{name}-before"));
        let mut edit = Retouch::default();
        for (i, [x, y, radius]) in spots.iter().enumerate() {
            edit.patches.push(Patch { id: i as u64 + 1, method, points: vec![[*x, *y]], radius: *radius, ..Default::default() });
            state.set_retouch(edit.clone());
            let start = Instant::now();
            doc.require_ai(&state, &Default::default()).unwrap();
            let made = start.elapsed();
            let fills = &doc.answers.as_ref().unwrap().1;
            eprintln!("REAL {name} {method:?} {} radius {radius}: {made:?}, fallback {:?}", i + 1, fills.fallback);
            crate::ai_repair::publish(Arc::downgrade(&doc.source), crate::ai_repair::signature(&state), fills.clone());
            let shown = doc.frame(&state, req, &lut, (1400, 1000)).unwrap().photo.linear();
            assert_ne!(shown.data, plain.data);
            save(&shown, &format!("{name}-{method:?}-{}", i + 1));
        }
        crate::ai_repair::wait_for_writes();
        let key = crate::ai_repair::signature(&state);
        let kept = doc.answers.take().unwrap().1;
        crate::ai_repair::publish(Arc::downgrade(&doc.source), key, Default::default());
        let start = Instant::now();
        let mut fresh = Document::open(&path).unwrap();
        let open = start.elapsed();
        let start = Instant::now();
        fresh.require_ai(&state, &Default::default()).unwrap();
        eprintln!("REAL {name} {method:?} reopen: photo {open:?}, repairs {:?}", start.elapsed());
        let again = &fresh.answers.as_ref().unwrap().1;
        for (a, b) in kept.fills.iter().zip(&again.fills) { assert!(a.1.key == b.1.key && a.1.rgb == b.1.rgb); }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}
