//! Isolate sparse repair cost. Excludes base creation, display and all later stages.
use lx_gc_retouch::{Patch, Rect, Replay, Retouch};
use std::time::Instant;

fn main() {
    for (w, h) in [(2880, 1920), (8256, 5504)] {
        let view = Rect {
            x: (w - 2880) / 2,
            y: (h - 1620) / 2,
            w: 2880,
            h: 1620,
        };
        let mut out = vec![0.; 4 * view.w * view.h];
        let base = |r: Rect, dst: &mut [f32]| {
            for (i, p) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let k = (r.y + i / r.w) * w + r.x + i % r.w;
                let v = ((k as u32).wrapping_mul(2654435761) >> 12) as f32 / 1048576.;
                p.copy_from_slice(&[v, v * 0.8, v * 0.9, 1.]);
            }
            Ok::<_, ()>(())
        };
        base(view, &mut out).unwrap();
        let original = out.clone();
        for count in [1, 50] {
            let mut cache = Replay::default();
            let mut edit = Retouch::default();
            for i in 0..count {
                let x = view.x + 120 + 284 * (i % 10);
                let y = view.y + 120 + 310 * (i / 10);
                edit.patches.push(Patch {
                    id: i as u64,
                    points: vec![[x as f32 / w as f32, y as f32 / w as f32]],
                    radius: 0.006,
                    source: Some([0., 0.03]),
                    ..Default::default()
                });
            }
            for axis in ["move", "source", "hit"] {
                let mut times = Vec::new();
                for step in 0..120 {
                    let delta = ((step % 12) as f32 - 6.) / w as f32;
                    match axis {
                        "move" => {
                            edit.patches[0].points[0][0] = (view.x + 120) as f32 / w as f32 + delta
                        }
                        "source" => edit.patches[0].source = Some([delta, 0.03]),
                        _ => {}
                    }
                    // The caller supplies a fresh base. Keep that reset outside the timer.
                    out.copy_from_slice(&original);
                    let start = Instant::now();
                    let n = cache
                        .render(1, (w, h), &edit, view, &mut out, base)
                        .unwrap();
                    let elapsed = start.elapsed();
                    std::hint::black_box(&out);
                    if step >= 20 {
                        assert_eq!(n, usize::from(axis != "hit"));
                        times.push(elapsed);
                    }
                }
                times.sort();
                println!(
                    "{w} {count} {axis} {:?} [{:?}, {:?}]",
                    times[50], times[0], times[99]
                );
            }
        }
    }
}
