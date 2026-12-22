//! Offscreen pointer hover of every harmony relationship chip.
use lx_app::{
    ColorState,
    controller::same_edit,
    headless::Headless,
};
use slint::{ComponentHandle, Model};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const WAIT: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;

const CHARTS: &[(i32, &[f64])] = &[
    (0, &[90.0, 120.0, 150.0, 90.0, 120.0, 150.0, 240.0]),
    (1, &[100.0, 280.0, 160.0]),
    (2, &[90.0, 120.0, 150.0, 240.0]),
    (3, &[95.0, 245.0, 305.0, 170.0]),
    (4, &[75.0, 195.0, 315.0, 130.0]),
    (5, &[80.0, 140.0, 260.0, 320.0, 200.0]),
    (6, &[75.0, 165.0, 255.0, 345.0, 120.0]),
];

fn canvas(h: &Headless) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    h.ui.get_canvas_image().to_rgba8().unwrap()
}

fn color_photo(h: &Headless) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    h.ui.global::<ColorState>()
        .get_current()
        .photo
        .to_rgba8()
        .unwrap()
}

fn hover_chip(h: &mut Headless, index: i32, color: bool) {
    h.ui.set_harmony_chip_probe(index);
    h.repaint();
    let (x, y) = if color {
        (h.ui.get_color_chip_x(), h.ui.get_color_chip_y())
    } else {
        (h.ui.get_harmony_chip_x(), h.ui.get_harmony_chip_y())
    };
    assert!(x > 0.0 && y > 0.0, "chip {index} has no layout at {x},{y}");
    h.pointer_move(x, y);
}

fn leave(h: &Headless) {
    h.pointer_move(0.0, 0.0);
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

fn chart_path(index: i32) -> PathBuf {
    let dir = lx_app::data_dir().join("harmony-chip-hover");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{index}.png"));
    let hues = CHARTS[index as usize].1;
    synthetic_chart(&path, hues);
    path
}

fn load_chart(h: &mut Headless, index: i32) {
    let path = chart_path(index);
    h.load_and_wait(&path, WAIT).unwrap();
    h.wait(WAIT, |h| {
        h.ctrl.settled()
            && h.ctrl.live_instruments_current()
            && h.ui.get_harmony_scores().row_count() == 7
    })
    .unwrap();
    h.ui.invoke_harmony_select(0);
    h.repaint();
    leave(h);
}

#[test]
fn hovering_each_relationship_chip_previews_and_restores() {
    if test_support::run_isolated() {
        return;
    }
    let mut h = Headless::new().unwrap();
    for index in 0..7 {
        load_chart(&mut h, index);
        let committed = canvas(&h);
        let state = h.ctrl.state();
        let history = h.ctrl.history_len();
        hover_chip(&mut h, index, false);
        h.wait(WAIT, |h| h.ui.get_harmony_previewing())
            .unwrap_or_else(|e| {
                panic!(
                    "Develop chip {index} did not preview: {e}; advice={} summary={}",
                    h.ui.get_harmony_advice(),
                    h.ui.get_harmony_summary()
                )
            });
        let preview = canvas(&h);
        assert!(
            preview.as_slice() != committed.as_slice(),
            "Develop chip {index} preview must differ from the committed frame"
        );
        assert!(same_edit(&h.ctrl.state(), &state));
        assert_eq!(h.ctrl.history_len(), history);
        leave(&h);
        h.repaint();
        assert!(
            !h.ui.get_harmony_previewing(),
            "Develop chip {index} hover-exit must restore the committed photo"
        );
        assert!(canvas(&h).as_slice() == committed.as_slice());
        assert!(same_edit(&h.ctrl.state(), &state));
        assert_eq!(h.ctrl.history_len(), history);
        assert_eq!(h.ui.get_harmony_selected(), 0);

        h.ui.global::<ColorState>().invoke_open();
        h.wait(WAIT, |h| {
            h.ui.get_color_mode() && h.ui.global::<ColorState>().get_ready()
        })
        .unwrap();
        h.repaint();
        leave(&h);
        let color_committed = color_photo(&h);
        hover_chip(&mut h, index, true);
        h.wait(WAIT, |h| h.ui.get_harmony_previewing())
            .unwrap_or_else(|e| {
                panic!(
                    "Color chip {index} did not preview: {e}; advice={}",
                    h.ui.get_harmony_advice()
                )
            });
        let color_preview = color_photo(&h);
        assert!(
            color_preview.as_slice() != color_committed.as_slice(),
            "Color chip {index} preview must differ from the committed frame"
        );
        assert!(same_edit(&h.ctrl.state(), &state));
        leave(&h);
        h.repaint();
        assert!(!h.ui.get_harmony_previewing());
        assert!(color_photo(&h).as_slice() == color_committed.as_slice());
        assert!(same_edit(&h.ctrl.state(), &state));
        h.ui.set_color_mode(false);
        h.repaint();
    }
}
