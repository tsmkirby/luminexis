use lx_app::controller::{control_index, same_edit};
use lx_app::headless::Headless;
use lx_chroma::colour::{linear_srgb_to_xyz, srgb_decode};
use lx_chroma::harmony::{ORDER, analyze_harmony};
use lx_semantic::{ControlId, GradeRange};
use sha2::{Digest, Sha256};
use slint::Model;
use std::{path::Path, time::Duration};

const WAIT: Duration = test_support::COMPLETION;

fn wheel(h: &Headless) -> lx_chroma::Analysis {
    let display = h.ui.get_canvas_image().to_rgba8().unwrap();
    wheel_of_pixels(&display)
}

fn wheel_of_pixels(display: &slint::SharedPixelBuffer<slint::Rgba8Pixel>) -> lx_chroma::Analysis {
    let stride = (display.as_slice().len() / 8192).max(1);
    let xyz = display.as_slice().iter().step_by(stride).map(|p| {
        linear_srgb_to_xyz([p.r, p.g, p.b].map(|c| srgb_decode(f32::from(c) / 255.0)))
    });
    lx_chroma::analysis::analyse_xyz(xyz).unwrap()
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;

#[test]
fn v2_layout_history_and_wheel_use_the_normal_render_path() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let raw = fixture.path();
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
        h.wait(WAIT, |h| {
            let tone = h.ui.get_tone_density().size();
            let hue = h.ui.get_hue_density().size();
            (tone.width, tone.height) == (h.ui.get_tone_plot_width().round() as u32,
                                          h.ui.get_tone_plot_height().round() as u32)
                && (hue.width, hue.height) == (h.ui.get_hue_plot_width().round() as u32,
                                               h.ui.get_hue_plot_height().round() as u32)
        }).unwrap();
        h.render();
        assert_eq!(h.ui.get_wide(), wide, "{w}x{height}");
        let (fw, fh) = h.ctrl.last_frame_px();
        assert!(fw as f32 + 1.0 >= h.ui.get_photo_w());
        assert!(fh as f32 + 1.0 >= h.ui.get_photo_h());
        if wide {
            assert_eq!(h.ui.get_ribbon_y(), 48.0 + h.ui.get_system_menu_height());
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

    let before_grade_wheel = h.ui.get_wheel_image();
    let (wx, wy) = (h.ui.get_wheel_x(), h.ui.get_wheel_y());
    h.pointer_down(wx + 98.0, wy + 122.0);
    h.pointer_move(wx + 160.0, wy + 122.0);
    h.pointer_move(wx + 222.0, wy + 122.0);
    h.pointer_up(wx + 222.0, wy + 122.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    let state = h.ctrl.state();
    let requested = state.wheel_request(GradeRange::Shadows);
    let handle = state.wheel_handles()[GradeRange::Shadows as usize];
    assert!((requested.chroma - 1.0).abs() < 1e-6);
    assert!((requested.hue - 90.0).abs() < 1e-5);
    assert!(handle.grade.chroma > 0.0 && handle.grade.chroma <= requested.chroma);
    assert_eq!(handle.clamped, handle.grade.chroma < requested.chroma);
    assert_eq!(h.ui.get_grade_handles().row_data(0).unwrap().clamped, handle.clamped);
    assert_eq!(h.ctrl.state().get(ControlId::Exposure), 0.5);
    assert_eq!(state.live_grade().handles[0].radius, 1.0);
    assert_eq!(state.grade(GradeRange::Shadows), original_edit.grade(GradeRange::Shadows));
    h.wait(WAIT, |h| h.ctrl.live_instruments_current() && h.ui.get_wheel_image() != before_grade_wheel).unwrap();
    if let Some(path) = std::env::var_os("LX_GRADE_SCREENSHOT") {
        capture::write_png(Path::new(&path), &h.render()).unwrap();
    }
    // The dragged handle owns keyboard focus and accepts the corresponding arrow.
    h.key_special(slint::platform::Key::DownArrow, true);
    h.key_special(slint::platform::Key::DownArrow, false);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(h.ctrl.state().wheel_request(GradeRange::Shadows).chroma < requested.chroma);
    h.ui.invoke_grade_value(0, 2, "-0.5".into());
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ctrl.state().wheel_request(GradeRange::Shadows).luminance, -0.5);
    h.ui.invoke_grade_reset(0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(same_edit(&h.ctrl.state(), &original_edit));
    // A fresh path per run: saved edit history would otherwise restore an
    // earlier run's edit for a fixed file name.
    let second_fixture = common::CopiedRaw::new(raw);
    let second = second_fixture.path().to_owned();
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
    verify_harmony_cards(&mut h, "D750");
    assert_eq!(Sha256::digest(std::fs::read(raw).unwrap()), original);
    assert_eq!(Sha256::digest(std::fs::read(&second).unwrap()), original);
    verify_synthetic_harmonies(&mut h);
}

fn verify_harmony_cards(h: &mut Headless, name: &str) -> usize {
    verify_harmony_selections(h, name, 0..=6, None)
}

fn write_blind_crop(
    dir: &Path,
    name: &str,
    selection: i32,
    before: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    after: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
) {
    use std::io::Write;

    std::fs::create_dir_all(dir).unwrap();
    let hash = Sha256::digest(format!("{name}/{selection}"));
    let case = format!("{:02x}{:02x}{:02x}", hash[0], hash[1], hash[2]);
    let after_on_left = hash[3] & 1 == 0;
    let sides = if after_on_left { [after, before] } else { [before, after] };
    let w = before.width().min(360) as usize;
    let h = before.height().min(320) as usize;
    let stride = before.width() as usize;
    let left = (stride - w) / 2;
    let top = (before.height() as usize - h) / 2;
    let mut rgb = Vec::with_capacity(2 * w * h * 3);
    for row in top..top + h {
        let start = row * stride + left;
        for side in sides {
            for p in &side.as_slice()[start..start + w] {
                rgb.extend_from_slice(&[p.r, p.g, p.b]);
            }
        }
    }
    let file = std::fs::File::create(dir.join(format!("{case}.png"))).unwrap();
    let mut png = png::Encoder::new(file, (2 * w) as u32, h as u32);
    png.set_color(png::ColorType::Rgb);
    png.write_header().unwrap().write_image_data(&rgb).unwrap();
    let key_path = dir.join("review-key.txt");
    if std::fs::read_to_string(&key_path).is_ok_and(|key| key.lines().any(|line| line.starts_with(&case))) {
        return;
    }
    let mut key = std::fs::OpenOptions::new().create(true).append(true).open(key_path).unwrap();
    let relationship = if selection == 0 { "Auto" } else { ORDER[selection as usize - 1].name() };
    let side = if after_on_left { "left" } else { "right" };
    writeln!(key, "{case} | {relationship} | after: {side} | {name}").unwrap();
}

fn verify_harmony_selections(
    h: &mut Headless,
    name: &str,
    selections: impl IntoIterator<Item = i32>,
    crops: Option<&Path>,
) -> usize {
    let mut winners = 0;
    for selection in selections {
        h.ui.invoke_harmony_select(selection);
        // Refresh the display instruments while the render verification is pending.
        // This must neither discard the candidate nor leave the card verifying.
        h.ui.set_clipping_on(true);
        h.ctrl.pump();
        h.ui.set_clipping_on(false);
        h.wait(WAIT, |h| {
            let text = h.ui.get_harmony_advice();
            h.ui.get_harmony_can_apply() || text == "No further grading recommended"
                || h.ui.get_harmony_summary() == "Too little colour to judge"
        }).unwrap();
        assert_eq!(h.ui.get_harmony_selected(), selection);
        if !h.ui.get_harmony_can_apply() {
            eprintln!("{name} selection {selection}: {}", h.ui.get_harmony_advice());
            continue;
        }
        let ungraded = h.ui.get_canvas_image().to_rgba8().unwrap();
        let before_state = h.ctrl.state();
        let before = analyze_harmony(&wheel(h), None);
        let relationship = if selection == 0 { before.best().unwrap().harmony } else { ORDER[selection as usize - 1] };
        let before_fit = before.fit(relationship).unwrap();
        assert!(h.ui.get_harmony_summary().contains('→'));
        let ghost = h.ui.get_harmony_targets();
        assert_eq!(ghost.row_count(), 3);
        assert!(h.ui.get_harmony_sectors().row_count() > 0);
        assert!(h.ui.get_harmony_dominant() >= 0.0);
        h.pointer_move(h.ui.get_harmony_x(), h.ui.get_harmony_y());
        assert!(h.ui.get_harmony_previewing());
        let preview = h.ui.get_canvas_image().to_rgba8().unwrap();
        assert_eq!((preview.width(), preview.height()), (ungraded.width(), ungraded.height()));
        assert!(preview.as_slice() != ungraded.as_slice());
        assert!(same_edit(&h.ctrl.state(), &before_state));
        if name == "D750" {
            if let Some(path) = std::env::var_os("LX_GRADE_ADVICE_SCREENSHOT") {
                capture::write_png(Path::new(&path), &h.render()).unwrap();
            }
        }
        h.pointer_move(0.0, 0.0);
        assert!(!h.ui.get_harmony_previewing());
        assert!(h.ui.get_canvas_image().to_rgba8().unwrap().as_slice() == ungraded.as_slice());
        // The real Tab path must preview the same frame without changing history.
        h.ui.invoke_focus_keys();
        for _ in 0..128 {
            h.key_special(slint::platform::Key::Tab, true);
            h.key_special(slint::platform::Key::Tab, false);
            if h.ui.get_harmony_previewing()
                && h.ui.get_canvas_image().to_rgba8().unwrap().as_slice() == preview.as_slice()
            {
                break;
            }
        }
        assert!(h.ui.get_harmony_previewing(), "advice must preview when focused");
        assert!(same_edit(&h.ctrl.state(), &before_state));
        loop {
            h.key_special(slint::platform::Key::Tab, true);
            h.key_special(slint::platform::Key::Tab, false);
            h.repaint();
            if !h.ui.get_harmony_previewing() { break; }
        }
        assert!(!h.ui.get_harmony_previewing(), "leaving advice focus must restore the photo");
        h.pointer_move(h.ui.get_harmony_x(), h.ui.get_harmony_y());
        h.pointer_down(h.ui.get_harmony_x(), h.ui.get_harmony_y());
        h.pointer_up(h.ui.get_harmony_x(), h.ui.get_harmony_y());
        h.pointer_move(0.0, 0.0);
        h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
        assert!(!h.ui.get_harmony_previewing());
        let applied = h.ui.get_canvas_image().to_rgba8().unwrap();
        assert!(applied.as_slice() == preview.as_slice(), "applied pixels differ from preview");
        let after = analyze_harmony(&wheel(h), None);
        let score = after.fit(relationship).unwrap().score;
        assert!(score - before_fit.score >= lx_app::worker::MIN_HARMONY_GAIN);
        eprintln!("{name} selection {selection}: {relationship:?} {:.3} -> {score:.3}", before_fit.score);
        if let Some(dir) = crops {
            write_blind_crop(dir, name, selection, &ungraded, &applied);
        }
        let after_state = h.ctrl.state();
        for control in lx_semantic::ALL {
            assert_eq!(after_state.get(control), before_state.get(control));
        }
        assert_eq!(after_state.wb_preset, before_state.wb_preset);
        for range in GradeRange::ALL {
            assert_eq!(after_state.grade(range).luminance, before_state.grade(range).luminance);
        }
        let handles = h.ui.get_grade_handles();
        for i in 0..3 {
            assert_eq!(ghost.row_data(i), handles.row_data(i));
        }
        h.ctrl.undo();
        h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
        assert!(same_edit(&h.ctrl.state(), &before_state));
        winners += 1;
    }
    winners
}

#[test]
#[ignore = "offscreen review of every corpus photo and relationship"]
fn corpus_harmony() {
    if test_support::run_isolated() {
        return;
    }
    let corpus = std::env::var_os("LX_CALIBRATION_CORPUS").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Dev\LUMINEXIS_data\corpus\nikon"));
    let mut raws: Vec<_> = std::fs::read_dir(corpus).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nef"))).collect();
    raws.sort();
    let hashes: Vec<_> = raws.iter().map(|p| Sha256::digest(std::fs::read(p).unwrap())).collect();
    let mut h = Headless::new().unwrap();
    let mut winners = 0;
    for raw in &raws {
        let fixture = common::CopiedRaw::new(raw);
        let raw = fixture.path();
        let name = raw.file_name().unwrap().to_string_lossy();
        h.ctrl.load(raw);
        h.wait(WAIT, |h| (h.ctrl.is_loaded() && h.ctrl.settled())
            || h.ui.get_message().contains("preview: raw buffer unavailable")).unwrap();
        if !h.ctrl.is_loaded() || h.ui.get_message().contains("preview: raw buffer unavailable") {
            assert!(name.starts_with("Nikon_-_Z_8_-"), "failed loading {name}: {}", h.ui.get_message());
            eprintln!("{name}: {}", h.ui.get_message());
            continue;
        }
        let crops = std::env::var_os("LX_HARMONY_CROPS").map(std::path::PathBuf::from);
        winners += verify_harmony_selections(&mut h, &name, 0..=6, crops.as_deref());
    }
    assert!(winners > 0);
    for (raw, before) in raws.iter().zip(hashes) {
        assert_eq!(Sha256::digest(std::fs::read(raw).unwrap()), before, "{}", raw.display());
    }
}

fn synthetic_chart(path: &Path, hues: &[f64]) {
    use lx_chroma::colour::{oklab_to_xyz, srgb_encode, xyz_to_linear_srgb};
    use lx_chroma::wheel::wheel_to_oklab;

    let mut rgb = Vec::new();
    for _ in 0..96 {
        for &wheel in hues {
            let (b, a) = wheel_to_oklab(wheel).to_radians().sin_cos();
            let encoded = xyz_to_linear_srgb(oklab_to_xyz([0.66, 0.20 * a, 0.20 * b]))
                .map(|v| (srgb_encode(v.clamp(0.0, 1.0)) * 255.0).round() as u8);
            for _ in 0..48 {
                rgb.extend_from_slice(&encoded);
            }
        }
    }
    let file = std::fs::File::create(path).unwrap();
    let mut png = png::Encoder::new(file, 48 * hues.len() as u32, 96);
    png.set_color(png::ColorType::Rgb);
    png.write_header().unwrap().write_image_data(&rgb).unwrap();
}

fn verify_synthetic_harmonies(h: &mut Headless) {
    let data = lx_app::data_dir().join("harmony-charts");
    std::fs::create_dir_all(&data).unwrap();
    let examples: &[(i32, &[f64])] = &[
        (0, &[90.0, 120.0, 150.0, 90.0, 120.0, 150.0, 240.0]),
        (1, &[100.0, 280.0, 160.0]),
        (2, &[90.0, 120.0, 150.0, 240.0]),
        (3, &[95.0, 245.0, 305.0, 170.0]),
        (4, &[75.0, 195.0, 315.0, 130.0]),
        (5, &[80.0, 140.0, 260.0, 320.0, 200.0]),
        (6, &[75.0, 165.0, 255.0, 345.0, 120.0]),
    ];
    let mut missing = Vec::new();
    for &(selection, hues) in examples {
        let path = data.join(format!("{selection}.png"));
        synthetic_chart(&path, hues);
        h.load_and_wait(&path, WAIT).unwrap();
        let name = if selection == 0 { "Auto" } else { ORDER[selection as usize - 1].name() };
        let crops = std::env::var_os("LX_HARMONY_CROPS").map(std::path::PathBuf::from);
        let checked = verify_harmony_selections(h, name, [selection], crops.as_deref());
        if checked == 0 {
            missing.push(name);
        }
    }
    assert!(missing.is_empty(), "no verified action for {missing:?}");
}

#[test]
/// The skin line runs from the middle of the wheel to its rim at
/// `lx_chroma::wheel::SKIN_LINE`, and stays there when the white balance moves.
fn the_live_wheel_shows_the_skin_line() {
    if test_support::run_isolated() {
        return;
    }
    let data = lx_app::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let path = data.join("skin-line-chart.png");
    synthetic_chart(&path, &[200.0, 230.0]);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&path, WAIT).unwrap();
    let check = |h: &mut Headless, name: &str| {
        let frame = h.render();
        if let Some(dir) = std::env::var_os("LX_PANEL_SCREENSHOTS") {
            capture::write_png(&Path::new(&dir).join(name), &frame).unwrap();
        }
        let (x, y) = (h.ui.get_wheel_x() + 122.0, h.ui.get_wheel_y() + 122.0);
        let light = |degrees: f64, radius: f32| {
            let (sin, cos) = (degrees.to_radians() as f32).sin_cos();
            let (px, py) = ((x + radius * sin) as usize, (y - radius * cos) as usize);
            let p = &frame[(py * lx_app::headless::W as usize + px) * 3..][..3];
            p.iter().map(|&c| i32::from(c)).sum::<i32>()
        };
        // Outside the colour cloud, away from the two grid circles there.
        for radius in [78.0, 85.0, 92.0] {
            let line = light(lx_chroma::wheel::SKIN_LINE, radius);
            let beside = light(lx_chroma::wheel::SKIN_LINE + 6.0, radius).max(light(lx_chroma::wheel::SKIN_LINE - 6.0, radius));
            assert!(line > beside + 150, "{name}, radius {radius}: {line} against {beside}");
        }
    };
    h.wait(WAIT, |h| h.ctrl.settled() && h.ui.get_wheel_image().size().width > 0).unwrap();
    check(&mut h, "skin-line-as-shot.png");
    h.ui.invoke_control_committed(control_index(ControlId::Temp) as i32, 60.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    check(&mut h, "skin-line-warmer.png");
}

#[test]
#[ignore = "read-only portrait fixture in the adjacent ChromaScope checkout"]
fn portrait_harmony_preserves_face_skin() {
    if test_support::run_isolated() {
        return;
    }
    use lx_chroma::harmony::{is_skin_candidate, measure_skin_where, skin_check};

    let fixture = common::CopiedRaw::new(r"C:\Dev\ChromaScope\tests\data\astronaut.png");
    let path = fixture.path();
    let hash = Sha256::digest(std::fs::read(path).unwrap());
    let mut h = Headless::new().unwrap();
    h.load_and_wait(path, WAIT).unwrap();
    let face = |h: &Headless| {
        let display = h.ui.get_canvas_image().to_rgba8().unwrap();
        let w = display.width() as usize;
        let height = display.height() as usize;
        (90 * height / 512..170 * height / 512).flat_map(move |y| {
            let display = display.clone();
            (184 * w / 512..266 * w / 512).map(move |x| {
                let p = display.as_slice()[y * w + x];
                [p.r, p.g, p.b].map(|c| f64::from(c) / 255.0)
            })
        }).collect::<Vec<_>>()
    };
    let original = face(&h);
    let mask: Vec<_> = original.iter().copied().map(is_skin_candidate).collect();
    let baseline = skin_check(&measure_skin_where(original, |i, _| mask[i]));
    assert!(baseline.detected);
    let mut shown = 0;
    for selection in 0..=6 {
        h.ui.invoke_harmony_select(selection);
        h.wait(WAIT, |h| h.ui.get_harmony_can_apply()
            || h.ui.get_harmony_advice() == "No further grading recommended").unwrap();
        if h.ui.get_harmony_can_apply() {
            h.ui.invoke_harmony_hover(true);
            let trial = skin_check(&measure_skin_where(face(&h), |i, _| mask[i]));
            assert!(trial.detected);
            assert!(trial.deviation.unwrap().abs() <= baseline.deviation.unwrap().abs(),
                "face skin moved away from the line for selection {selection}: {baseline:?} -> {trial:?}");
            assert!(trial.saturation_verdict == baseline.saturation_verdict || trial.saturation_verdict == "ok");
            h.ui.invoke_harmony_hover(false);
            shown += 1;
        }
    }
    eprintln!("portrait face deviation {:?}, {shown} verified actions", baseline.deviation);
    assert_eq!(Sha256::digest(std::fs::read(path).unwrap()), hash);
}


mod common;
#[test]
#[ignore = "explicit headless Live-wheel presentation baseline on a staged RAW"]
fn live_wheel_presentation_baseline() {
    if test_support::run_isolated() {
        return;
    }
    use std::time::Instant;
    let raw = std::path::PathBuf::from(std::env::var_os("LX_GRADE_BENCH_RAW").expect("staged RAW path"));
    let hash = Sha256::digest(std::fs::read(&raw).unwrap());
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&raw, WAIT).unwrap();
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ui.invoke_grade_drag(0, 0.3, 0.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.repaint();
    let uploads = h.ctrl.last_frame_info().prefix_uploads;
    for y in [-0.1, -0.2, -0.3, -0.4, -0.5] {
        let before = h.ui.get_canvas_image();
        let start = Instant::now();
        h.ui.invoke_grade_drag(0, 0.3, y);
        h.wait(WAIT, |h| h.ui.get_canvas_image() != before).unwrap();
        let frame_ready = start.elapsed();
        h.repaint();
        let info = h.ctrl.last_frame_info();
        eprintln!("Live wheel {:?} {:?}: frame ready {frame_ready:?}, software presentation {:?}, breakdown {info:?}", info.path, h.ctrl.last_frame_px(), start.elapsed());
        if std::env::var("LX_GRADE_BENCH_GPU").as_deref() == Ok("1") {
            assert!(info.gpu);
            assert_eq!(info.prefix_uploads, uploads);
        }
    }
    assert_eq!(Sha256::digest(std::fs::read(&raw).unwrap()), hash);
}

#[test]
#[ignore = "explicit shared-device Live-wheel presentation on a staged RAW"]
fn live_wheel_gpu_presentation() {
    if test_support::run_isolated() {
        return;
    }
    use std::time::Instant;
    let raw = std::path::PathBuf::from(std::env::var_os("LX_GRADE_BENCH_RAW").expect("staged RAW path"));
    let hash = Sha256::digest(std::fs::read(&raw).unwrap());
    let h = lx_app::headless::GpuHeadless::new().unwrap();
    h.load_and_wait(&raw, WAIT).unwrap();
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ui.invoke_grade_drag(0, 0.3, 0.0);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.repaint().unwrap();
    let uploads = h.ctrl.last_frame_info().prefix_uploads;
    for y in [-0.1, -0.2, -0.3, -0.4, -0.5] {
        let before = h.ui.get_canvas_image();
        let start = Instant::now();
        h.ui.invoke_grade_drag(0, 0.3, y);
        h.wait(WAIT, |h| h.ui.get_canvas_image() != before).unwrap();
        let ready = start.elapsed();
        let paint = h.repaint_timed().unwrap();
        let info = h.ctrl.last_frame_info();
        assert!(info.gpu);
        assert_eq!(info.readback_bytes, 0);
        assert_eq!(info.prefix_uploads, uploads);
        eprintln!("Live wheel GPU {:?}: ready {ready:?}, presented {:?}, {paint:?}, {info:?}", h.ctrl.last_frame_px(), start.elapsed());
    }
    assert_eq!(Sha256::digest(std::fs::read(&raw).unwrap()), hash);
}

/// Explicit corpus audit at normal Fit. Run alone with --ignored --nocapture.
#[test]
#[ignore = "offscreen P5-18 corpus advice audit"]
fn live_wheel_advice_audit() {
    if test_support::run_isolated() {
        return;
    }
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus");
    let raws: Vec<_> = std::env::var_os("LX_WHEEL_ADVICE_RAW_LIST")
        .map(|value| std::env::split_paths(&value).collect())
        .unwrap_or_else(|| ["d750.nef", "z62.nef", "leica.dng", "canon.cr3"].map(|name| corpus.join(name)).to_vec());
    let output = std::env::var_os("LX_WHEEL_ADVICE_SHOTS").map(std::path::PathBuf::from);
    let initial = std::env::var("LX_WHEEL_ADVICE_INITIAL_SELECTION").ok()
        .and_then(|value| value.parse::<i32>().ok()).filter(|value| (0..=6).contains(value)).unwrap_or(0);
    let mut h = Headless::new().unwrap();
    let mut winners = 0;
    for raw in raws {
        let name = raw.file_name().unwrap().to_string_lossy();
        let original = Sha256::digest(std::fs::read(&raw).unwrap());
        let fixture = common::CopiedRaw::new(&raw);
        eprintln!("{name} original SHA-256 before: {original:x}");
        h.ui.invoke_harmony_select(initial);
        let start = std::time::Instant::now();
        h.ctrl.load(fixture.path());
        h.wait(WAIT, |h| h.ctrl.is_loaded()).unwrap();
        let loaded = start.elapsed();
        let last = std::cell::RefCell::new(String::new());
        h.ui.invoke_harmony_select(initial);
        h.wait(WAIT, |h| {
            let text = h.ui.get_harmony_advice();
            if text.as_str() != last.borrow().as_str() {
                eprintln!("{name} {:?}: {text}", start.elapsed());
                *last.borrow_mut() = text.to_string();
            }
            h.ctrl.live_instruments_current() && (h.ui.get_harmony_can_apply()
                || text == "No further grading recommended"
                || h.ui.get_harmony_summary() == "Too little colour to judge")
        }).unwrap();
        let resolved = start.elapsed();
        h.repaint();
        let presented = start.elapsed();
        eprintln!("{name} loaded={loaded:?} initial_selection={initial} resolved={:?}, cloud={} sectors={} ghosts={} dominant={} scores={:?} {}",
            resolved, wheel(&h).cloud.len(), h.ui.get_harmony_sectors().row_count(),
            h.ui.get_harmony_targets().row_count(), h.ui.get_harmony_dominant(),
            h.ui.get_harmony_scores().iter().collect::<Vec<_>>(), h.ui.get_harmony_summary());
        eprintln!("{name} initial advice presented {presented:?}");
        assert!(h.ui.get_wheel_image().size().width > 0);
        assert_eq!(h.ui.get_harmony_scores().row_count(), 7);
        assert!(h.ui.get_harmony_dominant() >= 0.0);
        assert!(h.ui.get_harmony_sectors().row_count() > 0);
        for selection in std::iter::once(initial).chain((0..=6).filter(|&selection| selection != initial)) {
            let selected = std::time::Instant::now();
            h.ui.invoke_harmony_select(selection);
            h.wait(WAIT, |h| h.ui.get_harmony_can_apply()
                || h.ui.get_harmony_advice() == "No further grading recommended").unwrap();
            eprintln!("{name} selection {selection} resolved {:?}: {}", selected.elapsed(), h.ui.get_harmony_advice());
            if !h.ui.get_harmony_can_apply() { continue; }
            eprintln!("{name} first verified advice since load {:?}", start.elapsed());
            let before = h.ctrl.state();
            let before_report = analyze_harmony(&wheel(&h), None);
            let relationship = if selection == 0 { before_report.best().unwrap().harmony } else { ORDER[selection as usize - 1] };
            let baseline = before_report.fit(relationship).unwrap().score;
            let ghost = h.ui.get_harmony_targets();
            assert_eq!(ghost.row_count(), 3);
            eprintln!("{name} ghost positions {:?}", ghost.iter().map(|g| (g.x, g.y)).collect::<Vec<_>>());
            if let Some(dir) = &output {
                capture::write_png(&dir.join(format!("wheel-advice-{name}-before.png")), &h.render()).unwrap();
            }
            let hover_start = std::time::Instant::now();
            h.pointer_move(h.ui.get_harmony_x(), h.ui.get_harmony_y());
            h.wait(WAIT, |h| h.ui.get_harmony_previewing()).unwrap();
            eprintln!("{name} hover ready {:?}", hover_start.elapsed());
            h.repaint();
            eprintln!("{name} hover presented {:?}", hover_start.elapsed());
            assert!(same_edit(&before, &h.ctrl.state()));
            let preview = h.ui.get_canvas_image().to_rgba8().unwrap();
            if let Some(dir) = &output {
                capture::write_png(&dir.join(format!("wheel-advice-{name}-preview.png")), &h.render()).unwrap();
            }
            h.ui.invoke_harmony_apply();
            h.pointer_move(0.0, 0.0);
            h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
            assert_eq!(preview.as_slice(), h.ui.get_canvas_image().to_rgba8().unwrap().as_slice());
            let after = analyze_harmony(&wheel(&h), None).fit(relationship).unwrap().score;
            assert!(after - baseline >= lx_app::worker::MIN_HARMONY_GAIN);
            assert!(ghost.iter().eq(h.ui.get_grade_handles().iter()));
            eprintln!("{name} actual fit {baseline:.3} -> {after:.3}");
            h.wait(WAIT, |h| h.ctrl.live_instruments_current() && (h.ui.get_harmony_can_apply()
                || h.ui.get_harmony_advice() == "No further grading recommended"
                || h.ui.get_harmony_summary() == "Too little colour to judge")).unwrap();
            eprintln!("{name} post-apply advice resolved: {}", h.ui.get_harmony_advice());
            if let Some(dir) = &output {
                capture::write_png(&dir.join(format!("wheel-advice-{name}-after.png")), &h.render()).unwrap();
            }
            winners += 1;
            break;
        }
        let after = Sha256::digest(std::fs::read(&raw).unwrap());
        eprintln!("{name} original SHA-256 after: {after:x}");
        assert_eq!(original, after);
    }
    assert!(winners > 0);
}

/// Reproducible open-to-presented-advice profile, with a fresh process per invocation.
#[test]
#[ignore = "explicit P5-22 launch and corpus profile"]
fn advice_launch_profile() {
    if test_support::run_isolated() {
        return;
    }
    let raw = std::path::PathBuf::from(std::env::var_os("LX_PROFILE_RAW").expect("staged RAW path"));
    let selection: i32 = std::env::var("LX_PROFILE_SELECTION").unwrap_or_else(|_| "6".into()).parse().unwrap();
    let delay: u64 = std::env::var("LX_PROFILE_WINDOW_DELAY_MS").unwrap_or_else(|_| "0".into()).parse().unwrap();
    let copies: Vec<_> = (0..3).map(|_| common::CopiedRaw::new(&raw)).collect();
    let launch = std::time::Instant::now();
    let mut h = Headless::new().unwrap();
    h.ui.invoke_harmony_select(selection);
    if delay > 0 {
        h.repaint();
        let window = std::time::Instant::now();
        while window.elapsed() < Duration::from_millis(delay) {
            h.ctrl.pump();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    for (index, copy) in copies.iter().enumerate() {
        let start = if index == 0 && delay == 0 { launch } else { std::time::Instant::now() };
        h.ctrl.load(copy.path());
        h.wait(WAIT, |h| h.ctrl.is_loaded()).unwrap();
        h.repaint();
        let fit = start.elapsed();
        h.wait(WAIT, |h| h.ctrl.live_instruments_current() && (h.ui.get_harmony_can_apply()
            || h.ui.get_harmony_advice() == "No further grading recommended"
            || h.ui.get_harmony_summary() == "Too little colour to judge")).unwrap();
        h.repaint();
        let advice = start.elapsed();
        let scores = h.ui.get_harmony_scores().iter().collect::<Vec<_>>();
        let action = h.ui.get_harmony_advice();
        let detail = h.ui.get_harmony_detail();
        let report = analyze_harmony(&wheel(&h), None);
        let relationship = if selection == 0 { report.best().unwrap().harmony } else { ORDER[selection as usize - 1] };
        let baseline = report.fit(relationship).unwrap().score;
        let mut verified = None;
        if h.ui.get_harmony_can_apply() {
            h.ui.invoke_harmony_hover(true);
            let pixels = h.ui.get_canvas_image().to_rgba8().unwrap();
            let score = analyze_harmony(&wheel_of_pixels(&pixels), None).fit(relationship).unwrap().score;
            assert!(score - baseline >= lx_app::worker::MIN_HARMONY_GAIN);
            verified = Some((score.to_bits(), format!("{:x}", Sha256::digest(pixels.as_bytes()))));
            h.ui.invoke_harmony_hover(false);
        }
        eprintln!("P522 {} delay={delay} load={index} fit={fit:?} advice={advice:?} px={:?} action={action:?} detail={detail:?} scores={scores:?} baseline_bits={} verified={verified:?}", raw.display(), h.ctrl.last_frame_px(), baseline.to_bits());
    }
}
/// Same launch boundary with the production shared GPU renderer and a completed
/// Slint presentation. Run alone, after the small numerical GPU gate.
#[test]
#[ignore = "explicit P5-22 shared-device launch profile"]
fn advice_gpu_launch_profile() {
    if test_support::run_isolated() {
        return;
    }
    use lx_app::headless::GpuHeadless;
    let raw = std::path::PathBuf::from(std::env::var_os("LX_PROFILE_RAW").expect("staged RAW path"));
    let selection: i32 = std::env::var("LX_PROFILE_SELECTION").unwrap_or_else(|_| "6".into()).parse().unwrap();
    let delay: u64 = std::env::var("LX_PROFILE_WINDOW_DELAY_MS").unwrap_or_else(|_| "0".into()).parse().unwrap();
    let copies: Vec<_> = (0..3).map(|_| common::CopiedRaw::new(&raw)).collect();
    let launch = std::time::Instant::now();
    let h = GpuHeadless::new().unwrap();
    h.ui.invoke_harmony_select(selection);
    if delay > 0 {
        h.repaint().unwrap();
        let window = std::time::Instant::now();
        while window.elapsed() < Duration::from_millis(delay) {
            h.ctrl.pump();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    for (index, copy) in copies.iter().enumerate() {
        let start = if index == 0 && delay == 0 { launch } else { std::time::Instant::now() };
        h.ctrl.load(copy.path());
        let requested = start.elapsed();
        if index == 0 && delay == 0 {
            eprintln!("P522 GPU loading paint {:?}", h.repaint_timed().unwrap());
        }
        h.wait(WAIT, |h| h.ctrl.is_loaded()).unwrap();
        let ready = start.elapsed();
        let fit_paint = h.repaint_timed().unwrap();
        let fit = start.elapsed();
        h.wait(WAIT, |h| h.ctrl.live_instruments_current() && (h.ui.get_harmony_can_apply()
            || h.ui.get_harmony_advice() == "No further grading recommended"
            || h.ui.get_harmony_summary() == "Too little colour to judge")).unwrap();
        let advice_paint = h.repaint_timed().unwrap();
        let advice = start.elapsed();
        eprintln!("P522 GPU {} delay={delay} load={index} requested={requested:?} ready={ready:?} fit={fit:?} advice={advice:?} px={:?} action={:?} fit_paint={fit_paint:?} advice_paint={advice_paint:?}", raw.display(), h.ctrl.last_frame_px(), h.ui.get_harmony_advice());
        if h.ui.get_harmony_can_apply() {
            let baseline = analyze_harmony(&wheel_of_pixels(&gpu_canvas_pixels(&h)), None);
            let relationship = if selection == 0 { baseline.best().unwrap().harmony } else { ORDER[selection as usize - 1] };
            let score = baseline.fit(relationship).unwrap().score;
            h.ui.invoke_harmony_hover(true);
            let preview = gpu_canvas_pixels(&h);
            let verified = analyze_harmony(&wheel_of_pixels(&preview), None).fit(relationship).unwrap().score;
            assert!(verified - score >= lx_app::worker::MIN_HARMONY_GAIN);
            eprintln!("P522 GPU fit bits {} -> {} preview={:x}", score.to_bits(), verified.to_bits(), Sha256::digest(preview.as_bytes()));
            h.ui.invoke_harmony_hover(false);
        }
    }
}

/// Read the actual immutable canvas texture only in this explicit test. The
/// normal app presentation continues to use zero-copy textures.
fn gpu_canvas_pixels(h: &lx_app::headless::GpuHeadless) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    use slint::wgpu_30::wgpu;
    let image = h.ui.get_canvas_image();
    if let Some(pixels) = image.to_rgba8() { return pixels; }
    let texture = image.to_wgpu_30_texture().expect("GPU-backed photo");
    let size = texture.size();
    let stride = (size.width * 4).div_ceil(256) * 256;
    let staging = h.core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("P5-18 canvas verification"),
        size: u64::from(stride) * u64::from(size.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = h.core.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo {
        buffer: &staging,
        layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(size.height) },
    }, size);
    h.core.queue.submit([encoder.finish()]);
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
    h.core.wait();
    rx.recv_timeout(WAIT).unwrap().unwrap();
    let mapped = slice.get_mapped_range().unwrap();
    let bytes: Vec<_> = mapped.chunks_exact(stride as usize)
        .flat_map(|row| row[..(size.width * 4) as usize].iter().copied()).collect();
    slint::SharedPixelBuffer::clone_from_slice(&bytes, size.width, size.height)
}

#[test]
#[ignore = "explicit shared-device GPU advice verification after tiny safety gate"]
fn live_wheel_gpu_advice_verification() {
    if test_support::run_isolated() {
        return;
    }
    let data = lx_app::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let path = data.join("gpu-advice-chart.png");
    synthetic_chart(&path, &[90.0, 120.0, 150.0, 90.0, 120.0, 150.0, 240.0]);
    let h = lx_app::headless::GpuHeadless::new().unwrap();
    h.load_and_wait(&path, WAIT).unwrap();
    h.ui.invoke_grade_drag(0, 0.01, 0.0);
    h.ui.invoke_grade_finish(true);
    h.wait(WAIT, |h| h.ctrl.settled() && h.ctrl.live_instruments_current()).unwrap();
    assert!(h.ctrl.last_frame_info().gpu);
    assert_eq!(h.ctrl.last_frame_info().readback_bytes, 0);
    let baseline = gpu_canvas_pixels(&h);
    let before = analyze_harmony(&wheel_of_pixels(&baseline), None);
    for selection in 0..=6 {
        h.ui.invoke_harmony_select(selection);
        h.wait(WAIT, |h| h.ui.get_harmony_can_apply()
            || h.ui.get_harmony_advice() == "No further grading recommended").unwrap();
        if !h.ui.get_harmony_can_apply() { continue; }
        let relationship = if selection == 0 { before.best().unwrap().harmony } else { ORDER[selection as usize - 1] };
        let before_score = before.fit(relationship).unwrap().score;
        let before_state = h.ctrl.state();
        let ghost = h.ui.get_harmony_targets();
        assert_eq!(ghost.row_count(), 3);
        h.ui.invoke_harmony_hover(true);
        assert!(same_edit(&before_state, &h.ctrl.state()));
        let preview = gpu_canvas_pixels(&h);
        h.ui.invoke_harmony_apply();
        h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
        let applied = gpu_canvas_pixels(&h);
        assert_eq!(preview.as_slice(), applied.as_slice());
        assert!(ghost.iter().eq(h.ui.get_grade_handles().iter()));
        let after = analyze_harmony(&wheel_of_pixels(&applied), None).fit(relationship).unwrap().score;
        assert!(after - before_score >= lx_app::worker::MIN_HARMONY_GAIN);
        eprintln!("actual GPU canvas {relationship:?}: {before_score:.3} -> {after:.3}");
        return;
    }
    panic!("no verified advice on the GPU chart");
}
