//! P2-06: every Basic control is bound through lx-semantic. Headless (offscreen Slint,
//! real darktable engine, small frames): direction of each control, neutral is
//! bit-identical to the load, multi-control undo, the command bar, offscreen screenshots.
//! One test fn (Slint's platform is process-global).

use lx_app::controller::{control_index, CmdOutcome, PRESET_ROW};
use lx_app::headless::Headless;
use lx_core::ImageF32;
use lx_semantic::{spec, ControlId, WbPreset};
use sha2::{Digest, Sha256};
use slint::Model;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const T: Duration = test_support::COMPLETION;

fn sha(p: &Path) -> String {
    let mut h = Sha256::new();
    h.update(std::fs::read(p).unwrap());
    format!("{:x}", h.finalize())
}

fn luma(p: &[f32]) -> f64 {
    0.2627 * p[0] as f64 + 0.6780 * p[1] as f64 + 0.0593 * p[2] as f64
}

fn chroma(p: &[f32]) -> f64 {
    let c = [p[0].cbrt(), p[1].cbrt(), p[2].cbrt()];
    (c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])) as f64
}

struct Stats {
    top: f64,    // mean luma, brightest 3% (by loaded luma)
    bottom: f64, // mean luma, darkest 30%
    mean: f64,
    rb: f64, // mean R / mean B
    gm: f64, // mean G / mean (R+B)/2
    chroma: f64,
}

struct Ref {
    top: Vec<usize>,
    bottom: Vec<usize>,
}

impl Ref {
    fn new(base: &ImageF32) -> Self {
        let n = (base.w * base.h) as usize;
        let ch = base.channels as usize;
        let mut idx: Vec<usize> = (0..n).collect();
        idx.sort_by(|&a, &b| luma(&base.data[a * ch..]).partial_cmp(&luma(&base.data[b * ch..])).unwrap());
        Self { bottom: idx[..n * 30 / 100].to_vec(), top: idx[n - n * 3 / 100..].to_vec() }
    }
}

fn stats(r: &Ref, img: &ImageF32) -> Stats {
    let ch = img.channels as usize;
    let n = (img.w * img.h) as usize;
    let mean_of = |ix: &[usize]| ix.iter().map(|&i| luma(&img.data[i * ch..])).sum::<f64>() / ix.len() as f64;
    let (mut sr, mut sg, mut sb, mut sl, mut sc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 0..n {
        let p = &img.data[i * ch..i * ch + 3];
        sr += p[0] as f64;
        sg += p[1] as f64;
        sb += p[2] as f64;
        sl += luma(p);
        sc += chroma(p);
    }
    Stats {
        top: mean_of(&r.top),
        bottom: mean_of(&r.bottom),
        mean: sl / n as f64,
        rb: sr / sb,
        gm: sg / ((sr + sb) / 2.0),
        chroma: sc / n as f64,
    }
}

fn set(h: &mut Headless, id: ControlId, v: f64) -> Arc<ImageF32> {
    h.ctrl.control_commit(control_index(id), v);
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
    h.ctrl.last_float().expect("float render kept (LX_KEEP_FLOAT)")
}

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn basic_controls_bound_through_semantic_layer() {
    if test_support::run_isolated() {
        return;
    }
    let fixture = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let raw = fixture.path().to_owned();
    assert!(raw.is_file(), "corpus file missing");
    let raw_sha = sha(&raw);
    let mut h = Headless::new().expect("headless");
    h.load_and_wait(&raw, T).expect("load");
    h.render();
    let loaded_hash = h.ctrl.loaded_hash();
    let base = h.ctrl.last_float().expect("float");
    let loaded_canvas = h.ui.get_canvas_image().to_rgba8().expect("canvas pixels");
    let refr = Ref::new(&base);
    let b = stats(&refr, &base);

    // ---- semantic values on screen: Exposure 0.00 = the loaded state (the shell used to show +0.70)
    assert_eq!(h.ctrl.current_exposure(), Some(0.0));
    let rows = h.ui.get_rows();
    assert_eq!(rows.row_count(), lx_semantic::ALL.len());
    let exp_row = rows.row_data(2).unwrap();
    assert_eq!(exp_row.text.as_str(), "0.00");
    assert!(!exp_row.changed);
    let baseline_ev = h.ctrl.state().baseline.exposure;
    assert!((baseline_ev - 0.7).abs() < 1e-3, "baseline exposure is read from the engine: {baseline_ev}");
    // registry ranges, steps, neutral and units reach the rows
    for (i, id) in lx_semantic::ALL.iter().enumerate() {
        let (r, s) = (rows.row_data(i).unwrap(), spec(*id));
        assert_eq!(r.label.as_str(), s.label);
        assert_eq!((r.minimum as f64, r.maximum as f64), (s.min, s.max), "{}", s.label);
        assert!((r.step as f64 - s.step).abs() < 1e-6 && r.neutral as f64 == s.neutral && r.units.as_str() == s.units);
    }
    assert_eq!(h.ui.get_basic_changed(), 0);
    // darktable's menu for the D750: As Shot, Camera reference, sixteen camera rows, eleven illuminants.
    let menu = h.ctrl.state().wb_menu.clone();
    assert_eq!(menu.len(), 1 + 1 + 16 + lx_semantic::wb::PRESETS.len());
    assert_eq!(h.ui.get_preset_labels().row_count() as usize, menu.len());
    assert_eq!(h.ui.get_preset_labels().row_data(2).unwrap().as_str(), "Direct Sunlight");

    // ---- direction of every control, and neutral = bit-identical to the load
    let mut report = String::new();
    for id in lx_semantic::ALL {
        let s = spec(id);
        let amp = match id {
            ControlId::Temp => 60.0,
            ControlId::Tint => 40.0,
            ControlId::Exposure => 1.0,
            _ => 100.0,
        };
        let hi = stats(&refr, &set(&mut h, id, amp));
        let hi_hash = h.ctrl.last_hash();
        assert_ne!(hi_hash, loaded_hash, "{}: +{amp} changed nothing", s.label);
        let lo = stats(&refr, &set(&mut h, id, -amp));
        let lo_hash = h.ctrl.last_hash();
        // back to neutral through the reset gesture
        h.ctrl.control_reset(control_index(id));
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), loaded_hash, "{}: neutral after use is not bit-identical to the load", s.label);
        assert_eq!(h.ctrl.value(id), s.neutral);
        let (ok, what) = match id {
            ControlId::Temp => (hi.rb > b.rb && b.rb > lo.rb, format!("R/B {:.4} < {:.4} < {:.4}", lo.rb, b.rb, hi.rb)),
            ControlId::Tint => (hi.gm < b.gm && b.gm < lo.gm, format!("G/(R+B) {:.4} > {:.4} > {:.4}", lo.gm, b.gm, hi.gm)),
            ControlId::Exposure => (hi.mean > b.mean && b.mean > lo.mean, format!("mean luma {:.5} < {:.5} < {:.5}", lo.mean, b.mean, hi.mean)),
            ControlId::Contrast => {
                let sp = |x: &Stats| (x.top / x.bottom).ln();
                (sp(&hi) > sp(&b) && sp(&b) > sp(&lo), format!("ln(top/bottom) {:.4} < {:.4} < {:.4}", sp(&lo), sp(&b), sp(&hi)))
            }
            ControlId::Highlights | ControlId::Whites => (hi.top > lo.top, format!("top-3% luma {:.5} (-) < {:.5} (+), base {:.5}", lo.top, hi.top, b.top)),
            ControlId::Shadows | ControlId::Blacks => (hi.bottom > lo.bottom, format!("bottom-30% luma {:.6} (-) < {:.6} (+), base {:.6}", lo.bottom, hi.bottom, b.bottom)),
            ControlId::Texture | ControlId::Clarity | ControlId::Structure | ControlId::Dehaze => (
                lo_hash != hi_hash && lo_hash != loaded_hash,
                format!("render hashes -100={lo_hash:x} 0={loaded_hash:x} +100={hi_hash:x}"),
            ),
            ControlId::Vibrance | ControlId::Saturation => (hi.chroma > b.chroma && b.chroma > lo.chroma, format!("chroma {:.4} < {:.4} < {:.4}", lo.chroma, b.chroma, hi.chroma)),
        };
        report.push_str(&format!("{}: {what}\n", s.label));
        assert!(ok, "{}: wrong direction: {what}", s.label);
    }
    eprintln!("DIRECTIONS\n{report}");

    // ---- WB presets: a preset changes the render; As Shot restores it exactly
    // The menu is darktable's for this camera: As Shot, Camera reference, the camera's rows, then the
    // illuminants. Look the row up instead of assuming an index.
    let menu = h.ctrl.state().wb_menu.clone();
    assert_eq!(menu.choice(0).map(|c| c.preset.clone()), Some(WbPreset::AsShot));
    assert!(matches!(menu.choice(1).map(|c| &c.preset), Some(WbPreset::CameraReference { .. })));
    let d65 = menu.position(&WbPreset::D65).expect("D65 row");
    let auto = menu.position(&WbPreset::Auto).expect("Auto row");
    h.ctrl.preset_select(d65);
    settle(&mut h);
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::D65);
    assert_ne!(h.ctrl.last_hash(), loaded_hash, "D65 changed nothing");
    assert!(h.ui.get_preset_changed());
    assert_eq!(h.ui.get_preset_current(), d65 as i32);
    h.ctrl.preset_select(0); // As Shot
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), loaded_hash, "As Shot after D65 is not bit-identical to the load");
    assert!(!h.ui.get_preset_changed());

    // ---- multi-control edit and undo/redo of snapshots
    let steps: [(ControlId, f64); 5] = [
        (ControlId::Exposure, 0.5),
        (ControlId::Shadows, 40.0),
        (ControlId::Saturation, 30.0),
        (ControlId::Temp, 20.0),
        (ControlId::Highlights, -35.0),
    ];
    let h0 = h.ctrl.history_len();
    let mut hashes = vec![loaded_hash];
    for (id, v) in steps {
        set(&mut h, id, v);
        hashes.push(h.ctrl.last_hash());
    }
    h.ctrl.preset_select(d65);
    settle(&mut h);
    hashes.push(h.ctrl.last_hash());
    assert_eq!(h.ctrl.history_len(), h0 + 6);
    assert_eq!(h.ui.get_basic_changed(), 6, "five controls and the preset");
    let all_edit = h.ctrl.state();
    for k in (0..6).rev() {
        h.ctrl.undo();
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), hashes[k], "undo to step {k} differs");
    }
    assert_eq!(h.ctrl.last_hash(), loaded_hash, "full undo is not identical to the load");
    assert!(h.ctrl.state().is_neutral());
    for k in 1..=6 {
        h.ctrl.redo();
        settle(&mut h);
        assert_eq!(h.ctrl.last_hash(), hashes[k], "redo to step {k} differs");
    }
    assert_eq!(h.ctrl.value(ControlId::Shadows), all_edit.get(ControlId::Shadows));
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::D65);
    // Ctrl+Z through the key path undoes one snapshot
    h.key_special(slint::platform::Key::Control, true);
    h.key("z", true);
    h.key("z", false);
    h.key_special(slint::platform::Key::Control, false);
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), hashes[5]);
    h.ctrl.redo();
    settle(&mut h);

    // ---- before/after shows the loaded state
    let edited_canvas = h.ui.get_canvas_image().to_rgba8().unwrap();
    assert_ne!(edited_canvas.as_bytes(), loaded_canvas.as_bytes());
    h.key("\\", true);
    assert!(h.ui.get_before_view());
    assert_eq!(h.ui.get_canvas_image().to_rgba8().unwrap().as_bytes(), loaded_canvas.as_bytes(), "before view is not the loaded state");
    h.key("\\", false);
    assert!(!h.ui.get_before_view());
    assert_eq!(h.ui.get_canvas_image().to_rgba8().unwrap().as_bytes(), edited_canvas.as_bytes());

    // ---- reset all through the controller is the load again
    h.ctrl.run_command("reset");
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), loaded_hash);

    // ---- command bar: parse -> apply
    let run = |h: &mut Headless, t: &str| {
        let o = h.ctrl.run_command(t);
        settle(h);
        o
    };
    assert!(matches!(run(&mut h, "shadows +20"), CmdOutcome::Applied(_)));
    assert_eq!(h.ctrl.value(ControlId::Shadows), 20.0);
    run(&mut h, "shadows +20"); // relative adds
    assert_eq!(h.ctrl.value(ControlId::Shadows), 40.0);
    run(&mut h, "shadows 10"); // unsigned = absolute
    assert_eq!(h.ctrl.value(ControlId::Shadows), 10.0);
    run(&mut h, "exposure to 0.3");
    assert_eq!(h.ctrl.value(ControlId::Exposure), 0.3);
    run(&mut h, "exposure -0.1");
    assert!((h.ctrl.value(ControlId::Exposure) - 0.2).abs() < 1e-9);
    let t0 = h.ctrl.value(ControlId::Temp);
    run(&mut h, "warmer");
    assert!(h.ctrl.value(ControlId::Temp) > t0, "alias warmer");
    let e0 = h.ctrl.value(ControlId::Exposure);
    run(&mut h, "darker");
    assert!(h.ctrl.value(ControlId::Exposure) < e0, "alias darker");
    run(&mut h, "more vibrance");
    assert!(h.ctrl.value(ControlId::Vibrance) > 0.0);
    run(&mut h, "sat 500"); // clamped to the registry range
    assert_eq!(h.ctrl.value(ControlId::Saturation), 100.0);
    assert!(matches!(run(&mut h, "d65"), CmdOutcome::Applied(_)));
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::D65);
    run(&mut h, "reset wb");
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::AsShot);
    assert_eq!(h.ctrl.value(ControlId::Temp), 0.0);
    run(&mut h, "reset shadows");
    assert_eq!(h.ctrl.value(ControlId::Shadows), 0.0);
    // unknown text focuses the best-matching control and changes nothing
    let before = h.ctrl.state();
    assert_eq!(run(&mut h, "tint"), CmdOutcome::Focused(control_index(ControlId::Tint)));
    assert_eq!(run(&mut h, "highl"), CmdOutcome::Focused(control_index(ControlId::Highlights)));
    assert_eq!(run(&mut h, "balance"), CmdOutcome::Focused(PRESET_ROW));
    assert_eq!(run(&mut h, "qqqq"), CmdOutcome::NoMatch);
    assert_eq!(h.ctrl.state(), before);
    h.ctrl.run_command("reset all");
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), loaded_hash);
    // typed value through the row text path
    h.ctrl.control_typed(control_index(ControlId::Contrast), "+25");
    assert_eq!(h.ctrl.value(ControlId::Contrast), 25.0);
    h.ctrl.control_typed(control_index(ControlId::Contrast), "junk");
    assert_eq!(h.ctrl.value(ControlId::Contrast), 25.0);
    h.ctrl.run_command("reset");
    settle(&mut h);
    assert_eq!(h.ctrl.last_hash(), loaded_hash);

    // ---- Ctrl+K opens the overlay (key path), Escape closes it
    h.key_special(slint::platform::Key::Control, true);
    h.key("k", true);
    h.key("k", false);
    h.key_special(slint::platform::Key::Control, false);
    assert!(h.ui.get_cmd_open(), "Ctrl+K did not open the command bar");
    h.ui.set_cmd_open(false);

    // ---- screenshots at fit size
    let shots = lx_app::data_dir().join("shots");
    for (id, v) in [
        (ControlId::Exposure, 0.5),
        (ControlId::Contrast, 20.0),
        (ControlId::Highlights, -30.0),
        (ControlId::Shadows, 40.0),
        (ControlId::Vibrance, 25.0),
        (ControlId::Temp, 15.0),
    ] {
        set(&mut h, id, v);
    }
    // The in-window menu bar uses 32 px of the vertical space available to Fit.
    assert_eq!(h.ctrl.last_frame_px(), (1169, 782));
    h.ui.invoke_focus_keys();
    h.ui.set_preset_open(false); // the "balance" command above opened the list
    let basic = h.render();
    write_png(&shots.join("p2-06-basic.png"), &basic).unwrap();
    h.ui.set_preset_open(true);
    write_png(&shots.join("p2-06-wb.png"), &h.render()).unwrap();
    h.ui.set_preset_open(false);
    h.ui.set_cmd_text("shadows +20".into());
    h.ui.set_cmd_status("Shadows +40".into());
    h.ui.set_cmd_open(true);
    write_png(&shots.join("p2-06-cmd.png"), &h.render()).unwrap();

    assert_eq!(raw_sha, sha(&raw), "source RAW changed");
}

mod common;
