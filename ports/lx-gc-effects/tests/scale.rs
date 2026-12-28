//! Compare the same analytical scene at Fit and after a twofold box resize.
//! The two sampling grids differ. Report the difference separately from
//! backend parity, which compares the exact same grid.
use lx_gc_effects::{GlowStyle, Values, glow, vignette};

fn scene(w: usize, h: usize, style: Option<GlowStyle>, active: bool) -> Vec<f32> {
    let mut data: Vec<_> = (0..w * h)
        .flat_map(|i| {
            let x = (i % w) as f32 / w as f32 + 0.5 / w as f32;
            let y = (i / w) as f32 / h as f32 + 0.5 / h as f32;
            let l = 0.15 + 2.0 * (-200.0 * ((x - 0.3).powi(2) + (y - 0.6).powi(2))).exp();
            [l, l * 0.7, l * 0.5, 1.]
        })
        .collect();
    if !active {
        return data;
    }
    let mut values = Values::default();
    if let Some(style) = style {
        values.glow_style = style;
        values.glow[style as usize].amount = 55.;
        let plan = glow::Plan::commit(values, w, h, w);
        let grid = plan.spread_rgba(&data);
        plan.apply_rgba(&mut data, &grid, w, [0, 0]);
    } else {
        values.vignette_amount = -55.;
        vignette::Plan::new(values, [w as u32, h as u32], [0, 0])
            .unwrap()
            .apply(&mut data, w);
    }
    data
}

#[test]
fn fit_against_box_resize() {
    let (w, h) = (641, 427);
    for style in std::iter::once(None).chain(GlowStyle::ALL.map(Some)) {
        let fit = scene(w, h, style, true);
        let base = scene(w, h, style, false);
        let full = scene(2 * w, 2 * h, style, true);
        let mut max = 0f32;
        let mut sum = 0f64;
        for (i, p) in fit.chunks_exact(4).enumerate() {
            let start = ((i / w) * 4 * w + (i % w) * 2) * 4;
            for c in 0..3 {
                let j = start + c;
                let avg = (full[j] + full[j + 4] + full[j + 8 * w] + full[j + 8 * w + 4]) * 0.25;
                let diff = (avg - p[c]).abs();
                assert!(diff.is_finite());
                max = max.max(diff);
                sum += f64::from(diff);
            }
        }
        eprintln!("{style:?} max {max:e} mean {:e}", sum / (w * h * 3) as f64);
        let effect: f64 = fit
            .iter()
            .zip(base)
            .map(|(a, b)| f64::from((a - b).abs()))
            .sum();
        assert!(sum < effect, "resampling error obscures {style:?}");
    }
}
