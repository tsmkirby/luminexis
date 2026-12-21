use lx_app::{
    controller::same_edit,
    headless::Headless,
};
use lx_chroma::colour::{linear_srgb_to_xyz, srgb_decode};
use lx_chroma::harmony::{Harmony, analyze_harmony};
use slint::Model;
use std::time::{Duration, Instant};
mod common;

const WAIT: Duration = test_support::COMPLETION;

fn score(h: &Headless) -> f64 {
    let image = h.ui.get_canvas_image().to_rgba8().unwrap();
    let stride = (image.as_slice().len() / 8192).max(1);
    let xyz =
        image.as_slice().iter().step_by(stride).map(|p| {
            linear_srgb_to_xyz([p.r, p.g, p.b].map(|c| srgb_decode(f32::from(c) / 255.0)))
        });
    let wheel = lx_chroma::analysis::analyse_xyz(xyz).unwrap();
    analyze_harmony(&wheel, None)
        .fit(Harmony::Square)
        .unwrap()
        .score
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn amount_sweep_preview_apply_and_zone_history() {
    if test_support::run_isolated() {
        return;
    }
    // This fixture has headroom above the protected grade on the Square path.
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus/nikon");
    let raw = common::CopiedRaw::new(corpus.join("Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF"));
    let mut h = Headless::new().unwrap();
    h.ui.invoke_harmony_select(6);
    let start = Instant::now();
    h.load_and_wait(raw.path(), WAIT).unwrap();
    let ready = start.elapsed();
    h.wait(WAIT, |h| h.ui.get_harmony_can_apply()).unwrap();
    h.repaint();
    eprintln!(
        "Fit ready {ready:?}, advice presented {:?}",
        start.elapsed()
    );
    let base = h.ctrl.state();
    assert_eq!(base.live_grade().crossovers.controls(), [50., 0.]);
    let baseline = score(&h);
    assert_eq!(h.ui.get_amount(), 100);
    let original = h.ui.get_harmony_targets();
    h.wait(WAIT, |h| h.ui.get_best_amount() >= 0).unwrap();
    let best = h.ui.get_best_amount();
    eprintln!("Sweep ready {:?}, marker {best}", start.elapsed());
    let mut peak = f64::NEG_INFINITY;
    let mut times = Vec::new();
    for n in (0..=200).step_by(25) {
        let t = Instant::now();
        h.ui.invoke_amount_change(n);
        h.repaint();
        times.push(t.elapsed());
        let measured = score(&h);
        peak = peak.max(measured);
        assert!(
            h.ui.get_harmony_summary()
                .contains(&format!("{baseline:.1}% → {measured:.1}% at {n}%"))
        );
        assert!(same_edit(&base, &h.ctrl.state()));
        if n == 0 {
            assert!(
                h.ui.get_harmony_targets()
                    .iter()
                    .eq(h.ui.get_grade_handles().iter())
            );
        }
        if n == 100 {
            assert!(original.iter().eq(h.ui.get_harmony_targets().iter()));
        }
    }
    eprintln!("Cached drag presentations {times:?}");
    let uncached = Instant::now();
    h.ui.invoke_amount_change(63);
    h.ui.invoke_amount_change(134);
    h.ui.invoke_amount_change(160);
    assert!(!original.iter().eq(h.ui.get_harmony_targets().iter()));
    h.wait(WAIT, |h| !h.ui.get_harmony_summary().contains("…"))
        .unwrap();
    assert!(
        h.ui.get_harmony_summary()
            .contains(&format!("→ {:.1}% at 160%", score(&h)))
    );
    h.repaint();
    eprintln!("Coalesced 63/134/160 to measured presentation {:?}", uncached.elapsed());
    let x = h.ui.get_amount_start() + h.ui.get_amount_span() * best as f32 / 200.;
    let y = h.ui.get_amount_marker_y();
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_up(x, y);
    assert_eq!(h.ui.get_amount(), best);
    assert_eq!(score(&h), peak);
    assert!(same_edit(&base, &h.ctrl.state()));
    if let Some(dir) = std::env::var_os("LX_STRENGTH_SHOTS") {
        let dir = std::path::PathBuf::from(dir);
        h.ui.invoke_amount_change(150);
        write_png(&dir.join("advice-amount.png"), &h.render()).unwrap();
        h.ui.set_grading_open(true);
        write_png(&dir.join("grading-values.png"), &h.render()).unwrap();
    }
    h.ui.invoke_amount_change(150);
    let preview = h.ui.get_canvas_image().to_rgba8().unwrap();
    h.ui.invoke_harmony_apply();
    h.pointer_move(0., 0.);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert!(preview.as_slice() == h.ui.get_canvas_image().to_rgba8().unwrap().as_slice());
    let applied = h.ctrl.state();
    assert!(!same_edit(&base, &applied));
    h.ui.invoke_zones_change(75, -15);
    h.ui.invoke_zones_change(95, -60);
    h.ui.invoke_grade_finish(true);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(
        h.ctrl.state().live_grade().crossovers.controls(),
        [95., -60.]
    );
    assert_ne!(
        preview.as_bytes(),
        h.ui.get_canvas_image().to_rgba8().unwrap().as_bytes()
    );
    h.ctrl.undo();
    assert!(same_edit(&applied, &h.ctrl.state()));
    let [blending, balance] = applied.live_grade().crossovers.controls();
    assert_eq!((h.ui.get_blending(), h.ui.get_balance()), (blending as i32, balance as i32));
}
