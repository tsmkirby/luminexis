use lx_app::controller::{control_index, same_edit};
use lx_app::headless::Headless;
use lx_chroma::advice::{Evidence, harmony_recommendations};
use lx_chroma::harmony::{Harmony, Wheel, analyze_harmony, fit_at, normalized_wheel};
use lx_semantic::mixer::{self, Band, MixerChannel, MixerId};
use lx_semantic::{ControlId, GradeRange};
use sha2::{Digest, Sha256};
use slint::Model;
use std::{path::Path, time::Duration};

const WAIT: Duration = Duration::from_secs(180);

fn wheel(h: &Headless) -> lx_chroma::Analysis {
    let frame = h.ctrl.last_float().unwrap();
    let stride = (frame.w as usize * frame.h as usize / 8192).max(1);
    let samples: Vec<_> = frame.data.chunks_exact(4).step_by(stride)
        .map(|p| [p[0], p[1], p[2]]).collect();
    lx_chroma::analyse_rgb(&samples).unwrap()
}

#[test]
fn v2_layout_history_and_wheel_use_the_normal_render_path() {
    let raw = Path::new(lx_app::DEFAULT_RAW);
    let original = Sha256::digest(std::fs::read(raw).unwrap());
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw, WAIT).unwrap();
    assert_eq!(h.ui.get_camera_title().as_str(), "Nikon D750");
    assert_eq!(h.ui.get_touch_sample(), 3);
    h.wait(WAIT, |h| h.ui.get_instruments_ready()).unwrap();
    h.render();
    assert!(!h.ui.get_wide());
    assert!(h.ui.get_ribbon_y() > h.ui.get_photo_y());
    assert!(h.ui.get_river_y() > h.ui.get_ribbon_y());
    let (x, y) = (h.ui.get_photo_x(), h.ui.get_photo_y());
    let (px, py) = (x + h.ui.get_photo_w() * 0.22, y + h.ui.get_photo_h() * 0.45);
    h.pointer_move(px, py);
    assert!(h.ui.get_probe_visible());
    let initial_marker = h.ui.get_tone_marker();
    assert!(h.ui.get_tone_probe_zone() >= 0);
    h.pointer_down(px, py);
    let pressed = h.ctrl.probe_position();
    assert!(pressed.is_some());
    h.pointer_move(px, py - 40.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ctrl.probe_position(), pressed);
    assert_ne!(h.ui.get_tone_marker(), initial_marker);
    h.ui.invoke_canvas_release(false);
    h.pointer_up(px, py - 40.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.pointer_move(x - 8.0, y);
    assert!(!h.ui.get_probe_visible());

    for (w, height, wide) in [
        (2199, 1000, false),
        (2200, 1200, false),
        (2560, 1080, true),
        (3440, 1440, true),
    ] {
        h.resize(w, height);
        h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
        h.render();
        assert_eq!(h.ui.get_wide(), wide, "{w}x{height}");
        let (fw, fh) = h.ctrl.last_frame_px();
        assert!(fw as f32 + 1.0 >= h.ui.get_photo_w());
        assert!(fh as f32 + 1.0 >= h.ui.get_photo_h());
        if wide {
            assert_eq!(h.ui.get_ribbon_y(), 48.0);
            assert_eq!(h.ui.get_wide_rail_width(), 344.0);
        }
    }

    h.resize(1920, 1080);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.render();
    let tap = |h: &Headless, key| {
        h.key(key, true);
        h.key(key, false);
    };
    tap(&h, "y");
    assert!(h.ui.get_split_active());
    tap(&h, "y");
    assert!(!h.ui.get_split_active());

    let exposure = control_index(ControlId::Exposure);
    h.ctrl.control_commit(exposure, 0.5);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    let original_edit = h.ctrl.state();
    tap(&h, "s");
    h.ctrl.undo();
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ctrl.control_commit(exposure, -0.4);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ui.get_river_nodes().row_count(), 3);
    let first_fork = h.ui.get_river_nodes().row_data(1).unwrap();
    assert!(first_fork.pinned && first_fork.branch);
    let latest = h.ctrl.state();
    let visible = h.ui.get_canvas_image();
    h.ui.invoke_river_hover(1);
    h.wait(WAIT, |h| h.ui.get_river_preview_image().size().width > 0)
        .unwrap();
    let size = h.ui.get_river_preview_image().size();
    assert_eq!((size.width, size.height), h.ctrl.last_frame_px());
    assert!(h.ui.get_canvas_image() != visible);
    assert!(same_edit(&h.ctrl.state(), &latest));
    h.ui.invoke_river_hover(-1);
    assert!(h.ui.get_canvas_image() == visible);
    h.ui.invoke_river_restore(1);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(same_edit(&h.ctrl.state(), &original_edit));
    assert!(h.ui.get_river_nodes().row_data(2).unwrap().branch);

    let (wx, wy) = (h.ui.get_wheel_x(), h.ui.get_wheel_y());
    h.pointer_down(wx + 98.0, wy + 122.0);
    h.pointer_move(wx + 160.0, wy + 122.0);
    h.pointer_move(wx + 222.0, wy + 122.0);
    h.pointer_up(wx + 222.0, wy + 122.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    let grade = h.ctrl.state().grade(GradeRange::Shadows);
    assert_eq!(grade.chroma, 1.0);
    assert_eq!(grade.hue, 90.0);
    assert_eq!(h.ctrl.state().get(ControlId::Exposure), 0.5);
    h.ui.invoke_grade_value(0, 2, "-0.5".into());
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ctrl.state().grade(GradeRange::Shadows).luminance, -0.5);
    h.ui.invoke_grade_reset(0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(same_edit(&h.ctrl.state(), &original_edit));
    let second = lx_app::data_dir().join("roll-second.nef");
    std::fs::copy(raw, &second).unwrap();
    h.ctrl.load(&second);
    h.wait(WAIT, |h| h.ctrl.is_loaded() && h.ctrl.settled())
        .unwrap();
    assert_eq!(h.ctrl.value(ControlId::Exposure), 0.0);
    h.ctrl.control_commit(exposure, 0.1);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ui.invoke_roll_selected(0);
    h.wait(WAIT, |h| h.ctrl.is_loaded() && h.ctrl.settled())
        .unwrap();
    assert!(same_edit(&h.ctrl.state(), &original_edit));
    assert!(h.ui.get_roll_photos().row_data(0).unwrap().current);
    h.ctrl.control_commit(exposure, 0.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    let before_advice = h.ctrl.state();
    let before_wheel = wheel(&h);
    let before_analysis = analyze_harmony(&before_wheel, None);
    let before_fit = before_analysis.fit(Harmony::Square).unwrap();
    let before_mass: Wheel = std::array::from_fn(|i| f64::from(before_wheel.wheel_hist[i]));
    let ungraded = h.ui.get_canvas_image();
    h.ui.invoke_harmony_select(6);
    h.wait(WAIT, |h| h.ui.get_harmony_can_apply()).unwrap();
    assert_eq!(h.ui.get_harmony_selected(), 6);
    assert!(h.ui.get_harmony_summary().starts_with("Square"));
    assert_eq!(h.ui.get_harmony_targets().row_count(), 0);
    let mut recommendations = harmony_recommendations(&before_mass, &before_analysis, before_fit);
    recommendations.sort_by(|a, b| a.priority.cmp(&b.priority).then(b.confidence.total_cmp(&a.confidence)));
    let advice = &recommendations[0];
    assert_eq!(h.ui.get_harmony_advice().as_str(), advice.action);
    let Evidence::Outside { shift_lo: Some(lo), shift_hi: Some(hi), .. } = advice.evidence else {
        panic!("expected selective hue advice");
    };
    assert_eq!(h.ui.get_harmony_preview_label().as_str(), "Previewing: Square advice");
    h.render();
    let (ax, ay) = (h.ui.get_harmony_x(), h.ui.get_harmony_y());
    h.pointer_move(ax, ay);
    h.wait(WAIT, |h| h.ui.get_harmony_previewing()).unwrap();
    let preview = h.ui.get_canvas_image();
    assert_ne!(preview, ungraded);
    assert_eq!(preview.size(), ungraded.size());
    assert!(same_edit(&h.ctrl.state(), &before_advice));
    h.pointer_move(0.0, 0.0);
    assert!(!h.ui.get_harmony_previewing());
    assert_eq!(h.ui.get_canvas_image(), ungraded);
    assert!(same_edit(&h.ctrl.state(), &before_advice));

    h.pointer_move(ax, ay);
    h.wait(WAIT, |h| h.ui.get_harmony_previewing()).unwrap();
    h.pointer_down(ax, ay);
    h.pointer_up(ax, ay);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(!h.ui.get_harmony_previewing());
    let applied = h.ui.get_canvas_image().to_rgba8().unwrap();
    assert!(applied.as_slice() == preview.to_rgba8().unwrap().as_slice(), "applied pixels differ from preview");
    let after_advice = h.ctrl.state();
    assert!(after_advice.same_grading(&before_advice));
    let changed: Vec<_> = mixer::IDS.into_iter()
        .filter(|&id| after_advice.mixer(id) != before_advice.mixer(id)).collect();
    assert_eq!(changed, [MixerId::new(Band::Red, MixerChannel::Hue)]);
    let after_wheel = wheel(&h);
    let after_mass: Wheel = std::array::from_fn(|i| f64::from(after_wheel.wheel_hist[i]));
    let fixed = fit_at(&normalized_wheel(&after_mass), before_fit.harmony, before_fit.rotation);
    let after_analysis = analyze_harmony(&after_wheel, None);
    let after_fit = after_analysis.fit(before_fit.harmony).unwrap();
    let total: f64 = before_mass.iter().sum();
    let delta = (f64::from(lo) + f64::from(hi)) / 2.0;
    let [start, end] = advice.hue_range;
    let destination = ((start + delta).ceil() as usize)..=((end + delta).floor() as usize);
    let destination_gain = destination.map(|i| after_mass[i] - before_mass[i]).sum::<f64>() / total;
    // The Red Mixer node has smooth shoulders. Check other hue families
    // independently so gains and losses in their bins cannot cancel.
    let outside_band = (50..290).map(|i| (after_mass[i] - before_mass[i]).abs()).sum::<f64>() / total;
    let outside_sweep = (0..360).filter(|&i| (i as f64) < start + delta || (i as f64) > end)
        .map(|i| (after_mass[i] - before_mass[i]).abs()).sum::<f64>() / total;
    eprintln!(
        "Square fit {:.4} -> {:.4} (fixed rotation {:.4}); destination gain {:.4}; outside band {:.4}; outside sweep {:.4}",
        before_fit.score, after_fit.score, fixed.score, destination_gain, outside_band, outside_sweep,
    );
    assert!(destination_gain > 0.5, "destination gained {destination_gain:.3}");
    assert!(outside_band < 0.005, "outside-band histogram change {outside_band:.4}");
    assert!(after_fit.score > before_fit.score, "fit {:.4} -> {:.4}", before_fit.score, after_fit.score);
    assert_eq!(after_advice.get(ControlId::Exposure), before_advice.get(ControlId::Exposure));
    for range in GradeRange::ALL {
        assert_eq!(after_advice.grade(range).luminance, before_advice.grade(range).luminance);
    }
    h.pointer_move(0.0, 0.0);
    h.ctrl.undo();
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(same_edit(&h.ctrl.state(), &before_advice));
    assert_eq!(Sha256::digest(std::fs::read(raw).unwrap()), original);
    assert_eq!(Sha256::digest(std::fs::read(&second).unwrap()), original);
}
