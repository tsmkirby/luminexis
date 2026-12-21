//! Colour touch (P4-08): weighted colorequal drags on the full fit frame.
//! One test function: Slint's platform can be set once per process.

use lx_app::controller::CmdOutcome;
use lx_app::headless::Headless;
use lx_app::photo::luma;
use lx_core::ImageF32;
use lx_semantic::ControlId;
use lx_semantic::mixer::{
    self, Band, MixerChannel, MixerId, band_weights, edit_weights, sample_ucs,
};
use sha2::{Digest, Sha256};
use slint::{ComponentHandle, platform::Key};
use std::path::Path;
use std::time::Duration;

const T: Duration = test_support::COMPLETION;

fn sha(path: &Path) -> [u8; 32] {
    Sha256::digest(std::fs::read(path).unwrap()).into()
}

fn tap(h: &Headless, key: &str) {
    h.key(key, true);
    h.key(key, false);
}

fn special(h: &Headless, key: Key) {
    h.key_special(key, true);
    h.key_special(key, false);
}

fn press(h: &Headless, x: f32, y: f32) {
    h.pointer_move(x, y);
    h.pointer_down(x, y);
}

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
}

fn screen(h: &Headless, frame: &ImageF32, (x, y): (u32, u32)) -> (f32, f32) {
    (
        h.ui.get_photo_x() + (x as f32 + 0.5) * h.ui.get_photo_w() / frame.w as f32,
        h.ui.get_photo_y() + (y as f32 + 0.5) * h.ui.get_photo_h() / frame.h as f32,
    )
}

fn raw_rgb<'a>(frame: &'a ImageF32, x: u32, y: u32) -> &'a [f32] {
    let i = ((y * frame.w + x) * frame.channels) as usize;
    &frame.data[i..i + 3]
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn weights_at(
    frame: &ImageF32,
    x: u32,
    y: u32,
    shift: f32,
) -> (lx_semantic::mixer::UcsSample, [f64; 8]) {
    let sample = sample_ucs(raw_rgb(frame, x, y));
    (sample, edit_weights(band_weights(sample.hue, shift)))
}

fn mixer(h: &Headless, band: Band, channel: MixerChannel) -> f64 {
    h.ctrl.state().mixer(MixerId::new(band, channel))
}

fn pct(samples: &[f64], p: f64) -> f64 {
    let mut v = samples.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p).round() as usize]
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn colour_touch_uses_the_full_fit_preview() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let raw = fixture.path().to_owned();
    let original = sha(&raw);
    let mut h = Headless::new().expect("headless");
    // This suite checks the calibrated single-pixel Mixer response.
    h.ui.set_touch_sample(1);
    h.load_and_wait(&raw, T).expect("load");
    h.render();
    let frame = h.ctrl.last_float().expect("float frame");
    assert!(frame.w as f32 + 1.0 >= h.ui.get_photo_w());
    assert_eq!(h.ctrl.last_frame_px(), (frame.w, frame.h));
    let shift = h.ctrl.state().hue_shift();
    let shots = lx_app::data_dir().join("shots");

    #[derive(Clone, Copy)]
    struct Hit {
        x: u32,
        y: u32,
        chroma: f32,
        luma: f32,
        bands: usize,
    }
    let gate = mixer::chroma_threshold();
    let mut oklab_min = f32::MAX;
    let mut oklab_max = 0.0_f32;
    let mut center: Vec<Hit> = Vec::new();
    let mut margin: Vec<Hit> = Vec::new();
    let mut coloured_two: Option<Hit> = None;
    let mut coloured_any: Option<Hit> = None;
    let mut cast: Option<Hit> = None;
    for y in (8..frame.h - 8).step_by(4) {
        for x in (8..frame.w - 8).step_by(4) {
            let rgb = raw_rgb(&frame, x, y);
            let chroma = mixer::oklab_chroma(rgb);
            oklab_min = oklab_min.min(chroma);
            oklab_max = oklab_max.max(chroma);
            let full = band_weights(sample_ucs(rgb).hue, shift);
            let bands = full.iter().filter(|w| **w >= mixer::KEEP_MIN).count();
            let hit = Hit {
                x,
                y,
                chroma,
                luma: luma(rgb),
                bands,
            };
            let cool = full[Band::Cyan as usize].max(full[Band::Blue as usize]);
            let other = full
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != Band::Cyan as usize && *i != Band::Blue as usize)
                .fold(0.0_f64, |m, (_, w)| m.max(*w));
            let nx = x as f32 / frame.w as f32;
            let ny = y as f32 / frame.h as f32;
            if (0.32..0.68).contains(&nx) && (0.30..0.75).contains(&ny) {
                center.push(hit);
            }
            if nx < 0.16 && (0.12..0.88).contains(&ny) {
                margin.push(hit);
            }
            if cool >= mixer::KEEP_MIN
                && cool >= other
                && chroma < gate
                && cast.as_ref().map(|h| chroma > h.chroma).unwrap_or(true)
            {
                cast = Some(hit);
            }
            if !mixer::has_colour(rgb) || x + 280 >= frame.w {
                continue;
            }
            let better =
                |cur: &Option<Hit>| cur.as_ref().map(|h| chroma > h.chroma).unwrap_or(true);
            if better(&coloured_any) {
                coloured_any = Some(hit);
            }
            if bands == 2 && better(&coloured_two) {
                coloured_two = Some(hit);
            }
        }
    }
    let lumas: Vec<f32> = {
        let mut v: Vec<f32> = center.iter().map(|h| h.luma).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v
    };
    let luma_at = |p: f64| lumas[((lumas.len() - 1) as f64 * p).round() as usize];
    let silver = center
        .iter()
        .filter(|h| h.luma >= luma_at(0.85))
        .min_by(|a, b| a.chroma.partial_cmp(&b.chroma).unwrap())
        .copied()
        .expect("silver");
    let gold = center
        .iter()
        .max_by(|a, b| a.chroma.partial_cmp(&b.chroma).unwrap())
        .copied()
        .expect("gold");
    let fabric = margin
        .iter()
        .copied()
        .max_by(|a, b| a.chroma.partial_cmp(&b.chroma).unwrap())
        .expect("fabric");
    let cast = cast.expect("no near-neutral cool pixel on the fit render");
    let grey_at = (
        ((0.50 * frame.w as f32) as u32).min(frame.w - 1),
        ((0.52 * frame.h as f32) as u32).min(frame.h - 1),
    );
    let grey_rgb = raw_rgb(&frame, grey_at.0, grey_at.1);
    let grey_c = mixer::oklab_chroma(grey_rgb);
    let grey_l = luma(grey_rgb);
    let fabric_drag = margin
        .iter()
        .filter(|h| h.chroma >= gate)
        .max_by(|a, b| a.chroma.partial_cmp(&b.chroma).unwrap())
        .copied();
    let drag = fabric_drag
        .or(coloured_two)
        .or(coloured_any)
        .unwrap_or_else(|| panic!("no coloured pixel above OKLab {gate}"));
    let (sx, sy) = (drag.x, drag.y);
    let neutral = (silver.x, silver.y);
    let probe_line = |name: &str, fx: f32, fy: f32| {
        let x = ((fx * frame.w as f32) as u32).min(frame.w - 1);
        let y = ((fy * frame.h as f32) as u32).min(frame.h - 1);
        let rgb = raw_rgb(&frame, x, y);
        eprintln!(
            "  probe {name} ({x},{y}) luma={:.4} oklab={:.4} colour={}",
            luma(rgb),
            mixer::oklab_chroma(rgb),
            mixer::has_colour(rgb)
        );
    };
    eprintln!("CHROMA gate={gate:.4} oklab {oklab_min:.4}..{oklab_max:.4}");
    eprintln!(
        "  silver ({},{}) luma={:.4} oklab={:.4}",
        silver.x, silver.y, silver.luma, silver.chroma
    );
    eprintln!(
        "  grey-centre ({},{}) luma={:.4} oklab={:.4}",
        grey_at.0, grey_at.1, grey_l, grey_c
    );
    eprintln!(
        "  cool-cast ({},{}) luma={:.4} oklab={:.4}",
        cast.x, cast.y, cast.luma, cast.chroma
    );
    eprintln!(
        "  gold ({},{}) luma={:.4} oklab={:.4}",
        gold.x, gold.y, gold.luma, gold.chroma
    );
    eprintln!(
        "  fabric ({},{}) luma={:.4} oklab={:.4}",
        fabric.x, fabric.y, fabric.luma, fabric.chroma
    );
    eprintln!(
        "  drag ({sx},{sy}) luma={:.4} oklab={:.4} bands={}",
        drag.luma, drag.chroma, drag.bands
    );
    probe_line("centre", 0.50, 0.52);
    probe_line("left-fabric", 0.08, 0.45);
    probe_line("top-fabric", 0.50, 0.12);
    probe_line("right-fabric", 0.92, 0.50);
    probe_line("lower-fabric", 0.22, 0.88);
    assert!(
        silver.chroma < gate,
        "silver OKLab {} is at or over the gate {gate}",
        silver.chroma
    );
    assert!(
        grey_c < gate,
        "grey centre OKLab {grey_c} is at or over the gate {gate}"
    );
    assert!(
        cast.chroma < gate,
        "cool metal cast {} at ({},{}) is still editable",
        cast.chroma,
        cast.x,
        cast.y
    );
    assert!(
        fabric.chroma >= gate,
        "saturated fabric OKLab {} is under the gate {gate}",
        fabric.chroma
    );
    assert!(
        gold.chroma >= gate,
        "brass OKLab {} is under the gate {gate}",
        gold.chroma
    );
    assert!(!mixer::has_colour(raw_rgb(&frame, silver.x, silver.y)));
    assert!(!mixer::has_colour(grey_rgb));
    assert!(mixer::has_colour(raw_rgb(&frame, fabric.x, fabric.y)));
    assert!(mixer::has_colour(raw_rgb(&frame, sx, sy)));

    let (x, y) = screen(&h, &frame, (sx, sy));
    let before = h.ctrl.history_len();
    press(&h, x, y);
    h.pointer_move(x + 80.0, y);
    assert!(
        h.ui.get_colour_dragging(),
        "horizontal drag did not lock to colour"
    );
    let (px, py) = h.ctrl.probe_position().expect("probe");
    let (_, sky_w) = weights_at(&frame, px, py, shift);
    eprintln!("locked pixel ({px},{py}) weights {sky_w:?}");
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    assert!(
        h.ui.get_range_mask().to_rgba8().is_none(),
        "colour drag must never mask the photo"
    );
    let d = 80.0 * 0.5;
    for band in Band::ALL {
        let w = sky_w[band as usize];
        let expected = round3((w * d).clamp(-100.0, 100.0));
        let got = mixer(&h, band, MixerChannel::Sat);
        assert!(
            (got - expected).abs() < 1e-6,
            "{band:?} sat {got} vs {expected} (w {w})"
        );
        assert_eq!(mixer(&h, band, MixerChannel::Hue), 0.0, "{band:?} hue");
        assert_eq!(mixer(&h, band, MixerChannel::Lum), 0.0, "{band:?} lum");
    }
    let text = h.ui.get_tone_text();
    assert!(text.starts_with("Saturation"), "{text}");
    assert!(text.contains('+') && !text.contains('−'), "{text}");
    let moved = sky_w.iter().filter(|w| **w > 0.0).count();
    assert!(moved >= 1 && moved <= 3, "moved {moved} weights {sky_w:?}");
    assert!(sky_w.iter().all(|w| *w >= 0.0), "{sky_w:?}");
    for band in Band::ALL {
        if sky_w[band as usize] > 0.0 {
            assert!(text.contains(band.label()), "{text} missing {band:?}");
            assert!(
                mixer(&h, band, MixerChannel::Sat) > 0.0,
                "{band:?} moved against the drag"
            );
        }
    }
    let hue = sample_ucs(raw_rgb(&frame, px, py)).hue;
    let full = band_weights(hue, shift);
    let basis_kept = full.iter().filter(|w| **w >= mixer::KEEP_MIN).count();
    let locked_sky = basis_kept <= 2
        && full[Band::Cyan as usize] >= mixer::KEEP_MIN
        && full[Band::Blue as usize] >= mixer::KEEP_MIN;
    if locked_sky {
        assert!(
            moved <= 2,
            "mid-hue sky pixel moved {moved} bands {sky_w:?} full {full:?}"
        );
    }
    let curve = mixer::curve_delta(hue, shift, &sky_w, d);
    assert!(
        (curve - d).abs() < 1e-4,
        "curve moved {curve}, gesture {d}, full {full:?} edit {sky_w:?}"
    );
    eprintln!("locked full {full:?} edit {sky_w:?}");
    let check_hover_mask = |h: &Headless| {
        let mask = h.ui.get_range_mask().to_rgba8().unwrap();
        assert_eq!((mask.width(), mask.height()), (frame.w, frame.h));
        let bytes = mask.as_bytes();
        let sample_px = |qx: u32, qy: u32| {
            let i = ((qy * frame.w + qx) * 4) as usize;
            (bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3])
        };
        let mut min_alpha = u8::MAX;
        let mut max_dim = 0_u8;
        let mut outline = false;
        for qy in 0..frame.h {
            for qx in 0..frame.w {
                let (r, g, b, a) = sample_px(qx, qy);
                min_alpha = min_alpha.min(a);
                if r > 180 && g > 180 && a > 80 {
                    outline = true;
                }
                if r == 0 && g == 0 && b == 0 {
                    max_dim = max_dim.max(a);
                }
            }
        }
        assert!(
            outline,
            "range highlight should outline the affected colour"
        );
        assert!(
            (125..=150).contains(&max_dim),
            "unaffected pixels should sit near 45% brightness, max dim alpha {max_dim}"
        );
        assert!(min_alpha < 30, "the hovered band should stay bright");
    };
    let sat_fields: Vec<_> = h
        .ctrl
        .state()
        .compose()
        .into_iter()
        .filter(|w| w.module == "colorequal")
        .map(|w| w.field.to_string())
        .collect();
    assert!(
        sat_fields.iter().all(|f| f.starts_with("sat_")),
        "{sat_fields:?}"
    );
    assert_eq!(
        sat_fields.len(),
        moved,
        "history wrote bands the gesture did not keep: {sat_fields:?}"
    );
    assert_eq!(h.ctrl.history_len(), before);
    assert_eq!(h.ctrl.last_frame_px(), (frame.w, frame.h));
    write_png(&shots.join("p4-08-colour-touch.png"), &h.render()).unwrap();
    let hash = h.ctrl.last_hash();
    h.pointer_up(x + 80.0, y);
    assert!(h.ctrl.settled(), "release reuses the shown frame");
    assert_eq!(h.ctrl.last_hash(), hash);
    assert_eq!(h.ctrl.history_len(), before + 1);
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), h.ctrl.loaded_hash());
    assert_eq!(h.ctrl.state().mixer_edit_count(), 0);
    h.ui.set_range_on(true);
    h.ui.invoke_ribbon_hover(
        1,
        sky_w
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0 as i32,
    );
    h.wait(T, |h| h.ui.get_range_mask().to_rgba8().is_some())
        .unwrap();
    check_hover_mask(&h);
    h.ui.invoke_ribbon_hover(1, -1);
    assert!(h.ui.get_range_mask().to_rgba8().is_none());
    h.ui.set_range_on(false);

    // An edit already on a band is the start value, not reset.
    match h.ctrl.run_command("blue saturation 10") {
        CmdOutcome::Applied(s) => assert!(s.contains('+') && s.contains("10"), "{s}"),
        other => panic!("blue saturation 10: {other:?}"),
    }
    settle(&mut h);
    let kept = h.ctrl.last_float().unwrap();
    let (_, kept_w) = weights_at(&kept, sx, sy, h.ctrl.state().hue_shift());
    press(&h, x, y);
    h.pointer_move(x + 80.0, y);
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    for band in Band::ALL {
        let start = if band == Band::Blue { 10.0 } else { 0.0 };
        let expected = round3((start + kept_w[band as usize] * d).clamp(-100.0, 100.0));
        assert!(
            (mixer(&h, band, MixerChannel::Sat) - expected).abs() < 1e-6,
            "{band:?} kept"
        );
    }
    h.pointer_up(x + 80.0, y);
    h.ctrl.undo();
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), h.ctrl.loaded_hash());

    // Ctrl selects hue, Shift selects luminance, and Alt scales the drag.
    let drag = |h: &mut Headless, key: Option<Key>, dx: f32, fine: bool| {
        if let Some(k) = key {
            h.key_special(k, true);
        }
        if fine {
            h.key_special(Key::Alt, true);
        }
        press(&h, x, y);
        h.pointer_move(x + dx, y);
        h.wait(T, |h| h.ctrl.settled()).unwrap();
        h.pointer_up(x + dx, y);
        if fine {
            h.key_special(Key::Alt, false);
            h.repaint();
            assert_eq!(h.ui.global::<lx_app::MenuState>().get_open_index(), -1);
        }
        if let Some(k) = key {
            h.key_special(k, false);
        }
        settle(h);
    };
    drag(&mut h, Some(Key::Control), 40.0, false);
    let hue_fields: Vec<_> = h
        .ctrl
        .state()
        .compose()
        .into_iter()
        .filter(|w| w.module == "colorequal")
        .map(|w| w.field.to_string())
        .collect();
    assert!(
        hue_fields.iter().all(|f| f.starts_with("hue_")),
        "{hue_fields:?}"
    );
    assert_eq!(
        hue_fields.len(),
        sky_w.iter().filter(|w| **w > 0.0).count(),
        "{hue_fields:?}"
    );
    for band in Band::ALL {
        let expected = round3((sky_w[band as usize] * 20.0).clamp(-180.0, 180.0));
        assert!(
            (mixer(&h, band, MixerChannel::Hue) - expected).abs() < 1e-6,
            "{band:?}"
        );
        assert_eq!(mixer(&h, band, MixerChannel::Sat), 0.0);
        assert_eq!(mixer(&h, band, MixerChannel::Lum), 0.0);
    }
    h.ctrl.undo();
    settle(&mut h);

    drag(&mut h, Some(Key::Shift), 40.0, false);
    let lum_fields: Vec<_> = h
        .ctrl
        .state()
        .compose()
        .into_iter()
        .filter(|w| w.module == "colorequal")
        .map(|w| w.field.to_string())
        .collect();
    assert!(
        lum_fields.iter().all(|f| f.starts_with("bright_")),
        "{lum_fields:?}"
    );
    for band in Band::ALL {
        let expected = round3((sky_w[band as usize] * 20.0).clamp(-100.0, 100.0));
        assert!(
            (mixer(&h, band, MixerChannel::Lum) - expected).abs() < 1e-6,
            "{band:?}"
        );
        assert_eq!(mixer(&h, band, MixerChannel::Sat), 0.0);
        assert_eq!(mixer(&h, band, MixerChannel::Hue), 0.0);
    }
    h.ctrl.undo();
    settle(&mut h);

    drag(&mut h, None, 80.0, true);
    for band in Band::ALL {
        let expected = round3((sky_w[band as usize] * 10.0).clamp(-100.0, 100.0));
        assert!(
            (mixer(&h, band, MixerChannel::Sat) - expected).abs() < 1e-6,
            "{band:?} fine"
        );
    }
    h.ctrl.undo();
    settle(&mut h);

    // Vertical stays tone touch. Lock the zone from the press frame, before the drag repaints it.
    let tone = h.ctrl.probe_readout().unwrap().control;
    let entries_before_tone = h.ctrl.history_len();
    press(&h, x, y);
    h.pointer_move(x, y - 80.0);
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    assert!(h.ui.get_range_mask().to_rgba8().is_none());
    let expected_tone = if tone == ControlId::Exposure {
        0.8
    } else {
        40.0
    };
    assert!(
        (h.ctrl.value(tone) - expected_tone).abs() < 1e-6,
        "vertical locked to {tone:?}"
    );
    assert_eq!(h.ctrl.state().mixer_edit_count(), 0);
    h.pointer_up(x, y - 80.0);
    assert_eq!(h.ctrl.history_len(), entries_before_tone + 1);
    h.ctrl.undo();
    settle(&mut h);

    // Esc restores the start state bit for bit.
    let start = h.ctrl.state();
    let start_hash = h.ctrl.last_hash();
    let entries = h.ctrl.history_len();
    press(&h, x, y);
    h.pointer_move(x + 60.0, y);
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    assert_ne!(h.ctrl.state(), start);
    special(&h, Key::Escape);
    assert_eq!(h.ctrl.state(), start);
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), start_hash);
    assert_eq!(h.ctrl.history_len(), entries);

    // Silver and grey: the message, and no edit. Saturated fabric was the drag above.
    let still = h.ctrl.state();
    for (name, at) in [("silver", neutral), ("grey", grey_at), ("cool cast", (cast.x, cast.y))] {
        let (nx, ny) = screen(&h, &frame, at);
        press(&h, nx, ny);
        h.pointer_move(nx + 40.0, ny);
        h.render();
        assert!(
            h.ui.get_tone_text().contains("No colour here"),
            "{name}: {}",
            h.ui.get_tone_text()
        );
        assert_eq!(h.ctrl.state(), still, "{name} edited");
        h.pointer_up(nx + 40.0, ny);
        assert_eq!(h.ctrl.state(), still, "{name} committed");
        assert_eq!(h.ctrl.history_len(), entries, "{name} history");
    }

    // A click, including a double-click, does not edit.
    press(&h, x, y);
    h.pointer_up(x, y);
    press(&h, x, y);
    h.pointer_up(x, y);
    assert_eq!(h.ctrl.state(), still);
    assert_eq!(h.ctrl.history_len(), entries);

    // Alt during a photo click must preserve the mode and editing state.
    assert_eq!(h.ui.get_photo_mode(), 0);
    h.key_special(Key::Alt, true);
    press(&h, x, y);
    h.pointer_up(x, y);
    h.key_special(Key::Alt, false);
    h.repaint();
    assert_eq!(h.ui.global::<lx_app::MenuState>().get_open_index(), -1);
    assert_eq!(h.ui.get_photo_mode(), 0);
    assert_eq!(h.ctrl.state(), still);

    // C targets the probe. Shift selects luminance and Alt gives quarter steps.
    tap(&h, "i");
    h.pointer_move(x, y);
    assert_eq!(h.ctrl.probe_position(), Some((sx, sy)));
    tap(&h, "c");
    assert_eq!(h.ui.get_photo_mode(), 3);
    special(&h, Key::RightArrow);
    settle(&mut h);
    for band in Band::ALL {
        let expected = round3((sky_w[band as usize] * 1.0).clamp(-100.0, 100.0));
        assert!(
            (mixer(&h, band, MixerChannel::Sat) - expected).abs() < 1e-6,
            "{band:?} key"
        );
    }
    h.ctrl.undo();
    settle(&mut h);
    h.key_special(Key::Shift, true);
    h.key_special(Key::Alt, true);
    special(&h, Key::RightArrow);
    h.key_special(Key::Alt, false);
    h.key_special(Key::Shift, false);
    settle(&mut h);
    for band in Band::ALL {
        let expected = round3((sky_w[band as usize] * 0.25).clamp(-100.0, 100.0));
        assert!(
            (mixer(&h, band, MixerChannel::Lum) - expected).abs() < 1e-6,
            "{band:?} luminance fine key"
        );
        assert_eq!(mixer(&h, band, MixerChannel::Sat), 0.0);
    }
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(h.ctrl.state().mixer_edit_count(), 0);

    // Command bar: one band, and sky split across the probe (or blue/cyan).
    let applied = h.ctrl.run_command("blue saturation -20");
    match applied {
        lx_app::controller::CmdOutcome::Applied(s) => {
            assert!(s.contains("blue") || s.contains("Blue"), "{s}")
        }
        other => panic!("blue saturation -20: {other:?}"),
    }
    settle(&mut h);
    assert!((mixer(&h, Band::Blue, MixerChannel::Sat) + 20.0).abs() < 1e-9);
    for band in Band::ALL.into_iter().filter(|b| *b != Band::Blue) {
        assert_eq!(mixer(&h, band, MixerChannel::Sat), 0.0, "{band:?}");
    }
    let edited = h.ctrl.last_float().unwrap();
    let (spx, spy) = h.ctrl.probe_position().unwrap();
    let (_, sky_now) = weights_at(&edited, spx, spy, h.ctrl.state().hue_shift());
    let sky_cmd = h.ctrl.run_command("sky hue +5");
    match sky_cmd {
        lx_app::controller::CmdOutcome::Applied(s) => assert!(s.starts_with("Sky hue"), "{s}"),
        other => panic!("sky hue +5: {other:?}"),
    }
    settle(&mut h);
    for band in Band::ALL {
        let expected = round3((sky_now[band as usize] * 5.0).clamp(-180.0, 180.0));
        assert!(
            (mixer(&h, band, MixerChannel::Hue) - expected).abs() < 1e-6,
            "{band:?} sky"
        );
    }
    assert!((mixer(&h, Band::Blue, MixerChannel::Sat) + 20.0).abs() < 1e-9);
    // Eight sequential drag steps, each waited out, so coalescing cannot fold them into one frame.
    h.ctrl.undo();
    h.ctrl.undo();
    settle(&mut h);
    let logged = h.ctrl.latencies_split().0.len();
    press(&h, x, y);
    for step in 1..=8 {
        h.pointer_move(x + 16.0 * step as f32, y);
        h.wait(T, |h| h.ctrl.settled()).unwrap();
        assert_eq!(h.ctrl.last_frame_px(), (frame.w, frame.h));
    }
    let samples = h.ctrl.latencies_split().0;
    let fresh = &samples[logged..];
    assert!(fresh.len() >= 8, "colour-touch frames: {}", fresh.len());
    let p50 = pct(fresh, 0.50);
    let p95 = pct(fresh, 0.95);
    eprintln!(
        "LATENCY colour-touch drag n={} p50={p50:.1} p95={p95:.1} (debug)",
        fresh.len()
    );
    h.pointer_up(x + 128.0, y);

    h.ui.invoke_reveal_mixer();
    h.render();
    assert!(h.ui.get_mixer_open());
    write_png(&shots.join("p4-08-mixer.png"), &h.render()).unwrap();

    // A bare Alt tap still leaves the photo mode and the edit intact.
    let mode = h.ui.get_photo_mode();
    let edit = h.ctrl.state();
    special(&h, Key::Alt);
    h.repaint();
    assert_eq!(h.ui.global::<lx_app::MenuState>().get_open_index(), 0);
    assert_eq!(h.ui.get_photo_mode(), mode);
    assert_eq!(h.ctrl.state(), edit);

    drop(h);
    assert_eq!(sha(&raw), original, "source RAW changed");
    assert!(!raw.with_extension("xmp").exists());
}

mod common;
