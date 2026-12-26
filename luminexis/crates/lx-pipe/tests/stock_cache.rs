//! Cached native stock renders must stay bit-identical to the uncached pipe,
//! and later-stage edits must not rebuild RAW or demosaic checkpoints.

use lx_pipe::raw_input;
use lx_pipe::raw_prefix::{render_stock, render_stock_cached, StockCache};
use sha2::{Digest, Sha256};
use std::path::Path;

const NIKON: &str = concat!(env!("CARGO_MANIFEST_DIR"), r"\..\..\..\bench\work\corpus\d750.nef");

fn hash_file(path: &Path) -> Vec<u8> {
    Sha256::digest(std::fs::read(path).unwrap()).to_vec()
}

fn bits(image: &lx_core::ImageF32) -> Vec<u32> {
    image.data.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn stock_cache_matches_uncached_and_survives_exposure() {
    let path = Path::new(NIKON);
    let before = hash_file(path);
    let source = raw_input::open(path, 1).expect("open D750");
    let mut history = source.history(Default::default()).expect("history");
    let fit = Some([1600, 1600]);
    let mut cache = StockCache::default();

    let fresh = render_stock(&source, &history, fit).expect("uncached stock");
    let cached = render_stock_cached(&mut cache, &source, &history, fit).expect("cached stock");
    assert_eq!(bits(&fresh), bits(&cached));
    assert_eq!(cache.raw_renders, 1);
    assert_eq!(cache.demosaic_renders, 1);
    assert_eq!(cache.prefix_renders, 1);

    let again = render_stock_cached(&mut cache, &source, &history, fit).expect("stock hit");
    assert_eq!(bits(&fresh), bits(&again));
    assert_eq!(cache.raw_renders, 1);
    assert_eq!(cache.demosaic_renders, 1);
    assert_eq!(cache.prefix_renders, 1);

    let loaded = history.get_param("exposure", "exposure").unwrap_or(0.7);
    history.set_param("exposure", "exposure", loaded + 0.5).expect("exposure");
    let exposed_fresh = render_stock(&source, &history, fit).expect("uncached exposure");
    let exposed_cached = render_stock_cached(&mut cache, &source, &history, fit).expect("cached exposure");
    assert_eq!(bits(&exposed_fresh), bits(&exposed_cached));
    assert_ne!(bits(&fresh), bits(&exposed_fresh));
    assert_eq!(cache.raw_renders, 1, "exposure must not rebuild the RAW prefix");
    assert_eq!(cache.demosaic_renders, 1, "exposure must not rebuild demosaic");
    assert_eq!(cache.prefix_renders, 2);

    history.set_param("exposure", "exposure", loaded).expect("restore exposure");
    if history.get_param("colorbalancergb", "contrast").is_ok() {
        history.set_param("colorbalancergb", "contrast", 0.2).ok();
        let contrast_fresh = render_stock(&source, &history, fit).expect("uncached contrast");
        let contrast_cached = render_stock_cached(&mut cache, &source, &history, fit).expect("cached contrast");
        assert_eq!(bits(&contrast_fresh), bits(&contrast_cached));
        assert_eq!(cache.demosaic_renders, 1, "contrast must not rebuild demosaic");
        let suffix_after_contrast = cache.suffix_renders;
        history.set_param("colorbalancergb", "contrast", 0.4).ok();
        let again = render_stock_cached(&mut cache, &source, &history, fit).expect("cached contrast 2");
        let fresh = render_stock(&source, &history, fit).expect("uncached contrast 2");
        assert_eq!(bits(&fresh), bits(&again));
        assert_eq!(cache.demosaic_renders, 1);
        assert!(
            cache.suffix_renders > suffix_after_contrast,
            "a later contrast edit must re-run the changed suffix"
        );
    }

    assert_eq!(before, hash_file(path), "source RAW changed");
}

#[test]
fn sharpened_sensor_window_matches_full_and_fit_reuse() {
    use lx_pipe::sharpening::{Output, Sharpening};
    let path = Path::new(NIKON);
    let before = hash_file(path);
    let source = raw_input::open(path, 1).unwrap();
    let history = source.history(Default::default()).unwrap();
    assert!(lx_pipe::raw_prefix::supports_detail_window(&source, &history));
    let rect = [1472, 736, 1031, 839];
    let sharpen = |image: &lx_core::ImageF32| {
        Sharpening::default().render_rec2020(image, 1.0, Output::Image)
    };
    let expected = sharpen(&render_stock(&source, &history, None).unwrap());
    let mut cache = StockCache::default();
    for warm in [false, true] {
        if warm {
            render_stock_cached(&mut cache, &source, &history, Some([1708, 1142])).unwrap();
        }
        let actual = sharpen(&cache.render_window(&source, &history, rect).unwrap());
        assert_eq!([actual.w, actual.h], [rect[2], rect[3]]);
        for y in 144..actual.h - 144 {
            let start = ((rect[1] + y) * expected.w + rect[0] + 144) as usize * 4;
            let local = (y * actual.w + 144) as usize * 4;
            let len = (actual.w - 288) as usize * 4;
            assert!(actual.data[local..local + len].iter().zip(&expected.data[start..start + len])
                .all(|(a, b)| a.to_bits() == b.to_bits()), "window mismatch at y={y}, warm={warm}");
        }
    }
    assert_eq!(before, hash_file(path), "source RAW changed");
}

/// One cache through the edits a photo gets in turn. An exposure walk starts at
/// the camera picture and keeps no colorin plane, so every later edit must still
/// find a correct starting point, with and without a colour balance stage.
#[test]
fn edits_after_exposure_match_uncached_without_a_colorin_checkpoint() {
    let path = Path::new(NIKON);
    let before = hash_file(path);
    let source = raw_input::open(path, 1).expect("open D750");
    let mut history = source.history(Default::default()).expect("history");
    let fit = Some([1100, 1100]);
    let mut cache = StockCache::default();
    let mut previous = bits(&render_stock_cached(&mut cache, &source, &history, fit).expect("first"));
    let edits = [
        ("exposure", "exposure", 0.4),
        ("channelmixerrgb", "gamut", 2.0),
        ("exposure", "exposure", 1.1),
        ("colorbalancergb", "contrast", 0.2),
        ("channelmixerrgb", "gamut", 0.5),
        ("colorbalancergb", "saturation_global", 0.3),
        ("exposure", "exposure", -0.3),
        ("sigmoid", "middle_grey_contrast", 1.9),
        ("exposure", "exposure", 0.2),
        ("shadhi", "highlights", -35.0),
        ("channelmixerrgb", "gamut", 1.0),
        ("exposure", "exposure", 0.7),
    ];
    for (step, (module, field, value)) in edits.into_iter().enumerate() {
        history.add_module(module).expect(module);
        history.set_enabled(module, true).expect(module);
        history.set_param(module, field, value).expect(field);
        let cached = bits(&render_stock_cached(&mut cache, &source, &history, fit).expect("cached"));
        let fresh = bits(&render_stock(&source, &history, fit).expect("uncached"));
        assert!(cached == fresh, "step {step}: {module}.{field} differs from the uncached picture");
        assert!(cached != previous, "step {step}: {module}.{field} changed nothing");
        assert_eq!(cache.demosaic_renders, 1, "step {step} rebuilt demosaic");
        previous = cached;
    }
    assert_eq!(before, hash_file(path), "source RAW changed");
}

/// Detail windows reuse the whole-sensor highlight colour of an X-Trans photo.
#[test]
fn xtrans_windows_keep_the_highlight_colour_of_the_current_edit_only() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF");
    let before = hash_file(&path);
    let source = raw_input::open(&path, 1).expect("open X-T5");
    let mut history = source.history(Default::default()).expect("history");
    let fit = Some([1169, 782]);
    let rect = [512, 512, 384, 384];
    let mut cache = StockCache::default();
    let clip = history.get_param("highlights", "clip").expect("clip");
    let red = history.get_param("temperature", "red").expect("red");
    // A lower threshold guarantees clipped pixels inside the window.
    let edits = [("highlights", "clip", clip), ("highlights", "clip", 0.05), ("temperature", "red", red * 1.2)];
    let mut previous = Vec::new();
    for (module, name, value) in edits {
        history.set_param(module, name, value).expect("edit");
        let cold = bits(&StockCache::default().render_window(&source, &history, rect).expect("cold window"));
        // A stale entry of the edit before must not be used.
        assert_eq!(cold, bits(&cache.render_window(&source, &history, rect).expect("window after edit")));
        render_stock_cached(&mut cache, &source, &history, fit).expect("Fit");
        assert_eq!(cold, bits(&cache.render_window(&source, &history, rect).expect("warm window")));
        assert_ne!(previous, cold, "{module} {name} must change the window");
        previous = cold;
    }
    assert_eq!(before, hash_file(&path), "source RAW changed");
}
