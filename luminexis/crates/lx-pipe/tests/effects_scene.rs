//! Isolate spread error by compositing all three grids on the same scene.
use lx_gc_effects::{GlowStyle, Values, glow::Plan};
use lx_pipe::{raw_input, raw_prefix};
use sha2::{Digest, Sha256};

#[test]
#[ignore = "set LX_EFFECTS_PHOTO to a RAW with the default sigmoid history"]
fn real_spread() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_EFFECTS_PHOTO").unwrap());
    let digest = || Sha256::digest(std::fs::read(&path).unwrap());
    let before = digest();
    let source = raw_input::open(&path, lx_par::threads()).unwrap();
    let history = source.history(Default::default()).unwrap();
    let scene = |fit| {
        let mut pixels = Vec::new();
        let mut done = false;
        let mut previous = String::new();
        let frame = raw_prefix::render_stages(&source, &history, fit, |op, src| {
            if op == "sigmoid" {
                done = true;
            }
            if !done {
                pixels.clear();
                pixels.extend_from_slice(src);
                previous = op.to_owned();
            }
        })
        .unwrap();
        eprintln!("scene {}x{} after {previous}", frame.w, frame.h);
        assert!(done && pixels.len() == frame.data.len());
        (frame.w as usize, frame.h as usize, pixels)
    };
    let full = scene(None);
    let fit = scene(Some([2880, 1620]));
    let detail = scene(Some([2048, 2048]));
    for style in GlowStyle::ALL {
        let mut v = Values {
            glow_style: style,
            ..Default::default()
        };
        v.glow[style as usize].amount = 100.;
        let spread = |(w, h, data): &(usize, usize, Vec<f32>)| {
            let plan = Plan::commit(v, *w, *h, *w.max(h));
            let grid = plan.spread_rgba(data);
            (plan, grid)
        };
        let models = [spread(&full), spread(&fit), spread(&detail)];
        let mut stats = [(0f64, 0f32); 3];
        for (band, src) in full.2.chunks(full.0 * 4 * 128).enumerate() {
            let frames = models.each_ref().map(|(plan, grid)| {
                let mut pixels = src.to_vec();
                let scale = plan.size.0.max(plan.size.1) as f32 / full.0.max(full.1) as f32;
                plan.apply_scaled(&mut pixels, grid, full.0, [0, band * 128], scale);
                pixels
            });
            for (i, (a, b)) in [(0, 1), (0, 2), (1, 2)].into_iter().enumerate() {
                for (x, y) in frames[a].chunks_exact(4).zip(frames[b].chunks_exact(4)) {
                    for k in 0..3 {
                        let d = (x[k] - y[k]).abs();
                        assert!(d.is_finite());
                        stats[i].0 += d as f64;
                        stats[i].1 = stats[i].1.max(d);
                    }
                }
            }
        }
        eprintln!(
            "{style:?} {:?}",
            stats.map(|(s, m)| (s / (full.0 * full.1 * 3) as f64, m))
        );
    }
    assert_eq!(before, digest());
}
