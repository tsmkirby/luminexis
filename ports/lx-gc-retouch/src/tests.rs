use super::*;

fn crop(input: &[f32], w: usize, r: Rect) -> Vec<f32> {
    let mut out = Vec::new();
    for y in r.y..r.y + r.h {
        let start = 4 * (y * w + r.x);
        out.extend_from_slice(&input[start..start + 4 * r.w]);
    }
    out
}

#[test]
fn sparse_replay_tracks_dependencies_and_borders() {
    let (w, h) = (401, 303);
    let raw: Vec<_> = (0..4 * w * h)
        .map(|i| ((i as u32).wrapping_mul(2654435761) >> 10) as f32 / 4194304.)
        .collect();
    let spot = |x, y, dx, dy| Patch {
        points: vec![[x, y]],
        source: Some([dx, dy]),
        radius: 0.036,
        ..Default::default()
    };
    let mut edit = Retouch {
        enabled: true,
        patches: vec![
            spot(0.12, 0.12, -0.3, -0.4),
            spot(0.98, 0.01, 0.4, 0.4),
            Patch {
                method: Method::Clone,
                ..spot(0.8, 0.58, -0.68, -0.46)
            },
            Patch {
                opacity: 0.62,
                points: vec![[0.8, 0.58], [0.87, 0.64]],
                ..spot(0.8, 0.58, -0.2, -0.15)
            },
        ],
    };
    let mut cache = Replay::default();
    let mut check = |edit: &Retouch, view: Rect, key: u64| {
        let mut full = raw.clone();
        edit.apply(&mut Image {
            w,
            h,
            data: &mut full,
        });
        let mut got = crop(&raw, w, view);
        let n = cache
            .render(key, (w, h), edit, view, &mut got, |r, dst| {
                assert!(r.w < 120 && r.h < 120);
                dst.copy_from_slice(&crop(&raw, w, r));
                Ok::<_, ()>(())
            })
            .unwrap();
        assert_eq!(got, crop(&full, w, view));
        n
    };
    let view = Rect {
        x: 319,
        y: 230,
        w: 61,
        h: 43,
    };
    assert_eq!(check(&edit, view, 1), 3);
    assert_eq!(check(&edit, view, 1), 0);
    edit.patches[3].source = Some([0.24, 0.3]);
    assert_eq!(check(&edit, view, 1), 1);
    edit.patches[0].opacity = 0.36;
    assert_eq!(check(&edit, view, 1), 3);
    assert_eq!(check(&edit, view, 2), 3);
    for y in (0..h).step_by(37) {
        check(
            &edit,
            Rect {
                x: 0,
                y,
                w,
                h: 37.min(h - y),
            },
            2,
        );
    }
    edit.patches.remove(2);
    check(&edit, view, 2);
    edit.enabled = false;
    assert_eq!(check(&edit, view, 2), 0);
}

#[test]
fn eight_rgb_triples_match_scalar() {
    let mut src = [0.; 24];
    for (i, v) in src.iter_mut().enumerate() {
        *v = i as f32 * 0.043 - 0.7;
    }
    src[1] = -0.;
    src[5] = f32::NAN;
    let low = [0.; 24];
    let mut dst = [0.25; 24];
    dst[1] = -0.;
    let m = [1., 0., -0., f32::NAN, 0.6, 0.03, 0.8, 1.];
    let mut reference = src;
    for i in 0..24 {
        reference[i] = src[i] - low[i] + dst[i] / f32::max(m[i / 3], 1e-6);
    }
    combine(&mut src, &low, &dst, &m);
    assert_eq!(src.map(f32::to_bits), reference.map(f32::to_bits));
}

#[test]
fn flat_noisy_grey_and_exact_clone() {
    let mut raw = vec![0.5; 128 * 128 * 4];
    for (i, p) in raw.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let v = 0.5 + ((i * 37 % 31) as f32 - 15.) / 16384.;
        p[..3].fill(v);
    }
    let mid = 4 * (64 * 128 + 64);
    raw[mid..mid + 3].fill(0.);
    let mut p = Patch {
        points: vec![[0.5, 0.5]],
        radius: 0.1,
        source: Some([-0.25, 0.]),
        ..Default::default()
    };
    for method in [Method::Heal, Method::Clone] {
        p.method = method;
        let mut data = raw.clone();
        Retouch {
            enabled: true,
            patches: vec![p.clone()],
        }
        .apply(&mut Image {
            w: 128,
            h: 128,
            data: &mut data,
        });
        if method == Method::Clone {
            assert_eq!(data[mid..mid + 3], raw[mid - 128..mid - 125]);
        }
        assert!(data.iter().all(|v| (v - 0.5).abs() < 0.0015));
    }
}

#[test]
fn no_search_on_replay_and_move_keeps_offset() {
    let mut data = vec![0.3; 101 * 71 * 4];
    let mut image = Image {
        w: 101,
        h: 71,
        data: &mut data,
    };
    let mut p = Patch {
        points: vec![[0.43, 0.36]],
        ..Default::default()
    };
    p.choose_source(&image);
    let offset = p.source.unwrap();
    assert_ne!(offset, [0., 0.]);
    image.data.fill(0.1);
    p.choose_source(&image);
    assert_eq!(p.moved_to([0.3, 0.4]).source, Some(offset));
    p.source = None;
    image.data[4 * (36 * 101 + 43)] = 1.;
    let before = image.data.to_vec();
    Retouch {
        enabled: true,
        patches: vec![p],
    }
    .apply(&mut image);
    assert_eq!(image.data, &before);
}

#[test]
fn source_cycle_keys_and_linear_gain() {
    use std::hash::{DefaultHasher, Hasher};
    let key = |edit: &Retouch| {
        let mut h = DefaultHasher::new();
        edit.hash_into(&mut h);
        h.finish()
    };
    let mut edit = Retouch::default();
    assert_eq!(key(&edit), DefaultHasher::new().finish());
    let mut flat = vec![0.5; 256 * 192 * 4];
    let image = Image {
        w: 256,
        h: 192,
        data: &mut flat,
    };
    let mut p = Patch {
        points: vec![[0.4, 0.3]],
        ..Default::default()
    };
    p.choose_source(&image);
    edit.patches.push(p);
    let a = key(&edit);
    assert!(edit.patches[0].next_source(&image));
    assert_ne!(a, key(&edit));
    let b = key(&edit);
    edit.patches[0].more.push(Stroke {
        points: vec![[0.41, 0.31]],
        radius: 0.013,
    });
    assert_ne!(b, key(&edit));
    let render = |gain: f32| {
        let mut pixels: Vec<_> = (0..256 * 192 * 4)
            .map(|i| gain * ((i * 1237 % 997) as f32 / 997.))
            .collect();
        edit.apply(&mut Image {
            w: 256,
            h: 192,
            data: &mut pixels,
        });
        pixels
    };
    assert!(render(1.).iter().zip(render(2.)).all(|(v, w)| 2. * v == w));
}

#[test]
fn fifty_spots_only_one_recomputed() {
    let mut edit = Retouch {
        enabled: true,
        patches: (0..50)
            .map(|i| Patch {
                id: i,
                points: vec![[0.03 + (i % 10) as f32 * 0.1, 0.03 + (i / 10) as f32 * 0.1]],
                radius: 0.009,
                source: Some([0.03, 0.]),
                ..Default::default()
            })
            .collect(),
    };
    let mut cache = Replay::default();
    let r = Rect {
        x: 0,
        y: 0,
        w: 1000,
        h: 500,
    };
    let mut pixels = vec![0.5; r.w * r.h * 4];
    let mut run = |e: &Retouch| {
        cache
            .render(1, (r.w, r.h), e, r, &mut pixels, |_, out| {
                out.fill(0.5);
                Ok::<_, ()>(())
            })
            .unwrap()
    };
    assert_eq!(run(&edit), 50);
    assert_eq!(run(&edit), 0);
    edit.patches[4].points[0][0] += 0.002;
    assert_eq!(run(&edit), 1);
    edit.patches[4].source = Some([0.035, 0.]);
    assert_eq!(run(&edit), 1);
}

#[test]
fn sparse_runs_leave_device_surroundings_alone_and_evict_old_tiles() {
    let mut replay = Replay::default();
    let view = Rect {
        x: 0,
        y: 0,
        w: 128,
        h: 96,
    };
    let edit = Retouch {
        enabled: true,
        patches: vec![Patch {
            method: Method::Clone,
            points: vec![[0.5, 0.375]],
            radius: 0.1,
            source: Some([-0.25, 0.]),
            ..Default::default()
        }],
    };
    let region = edit.patches[0].region(view.w, view.h).unwrap();
    for _ in 0..2 {
        let mut device = vec![0.9; view.w * view.h * 4];
        let count = replay
            .render(9, (view.w, view.h), &edit, view, &mut device, |_, out| {
                out.fill(0.25);
                Ok::<_, ()>(())
            })
            .unwrap();
        assert_eq!(count, 1);
        for y in 0..region.height {
            for x in 0..region.width {
                let i = 4 * ((y + region.y) * view.w + x + region.x);
                if region.cover[y * region.width + x] > 0. {
                    assert_eq!(device[i], 0.25);
                } else {
                    assert_eq!(device[i], 0.9);
                }
            }
        }
        replay.trim(0);
    }
}

#[test]
fn ai_between_clone_and_heal_matches_whole() {
    let (w, h) = (129, 95);
    let input = (0..w * h * 4)
        .map(|i| (i % 97) as f32 / 97.)
        .collect::<Vec<_>>();
    let spot = |id, x, method, dx| Patch {
        id,
        points: vec![[x, 0.3]],
        radius: 0.06,
        method,
        source: Some([dx, 0.]),
        ..Default::default()
    };
    let mut ai = spot(2, 0.4, Method::AiHeal, 0.);
    ai.source = None;
    ai.fill = Some(Fill {
        key: [1; 32],
        gains: [1., 1.2, 0.8],
        rect: Rect {
            x: 48,
            y: 32,
            w: 9,
            h: 12,
        },
        rgb: vec![half::f16::from_f32(0.2).to_bits(); 9 * 12 * 3].into(),
    });
    let mut edit = Retouch {
        enabled: true,
        patches: vec![
            spot(1, 0.4, Method::Clone, -0.2),
            ai,
            spot(3, 0.7, Method::Heal, -0.3),
        ],
    };
    let mut replay = Replay::default();
    let view = Rect {
        x: 80,
        y: 26,
        w: 22,
        h: 28,
    };
    let mut previous = None;
    for key in [1, 2, 1] {
        let f = edit.patches[1].fill.as_mut().unwrap();
        f.key = [key; 32];
        f.rgb = vec![half::f16::from_f32(key as f32 * 0.2).to_bits(); 9 * 12 * 3].into();
        let mut full = input.clone();
        edit.apply(&mut Image {
            w,
            h,
            data: &mut full,
        });
        let mut out = crop(&input, w, view);
        replay
            .render(1, (w, h), &edit, view, &mut out, |r, v| {
                v.copy_from_slice(&crop(&input, w, r));
                Ok::<_, ()>(())
            })
            .unwrap();
        assert_eq!(out, crop(&full, w, view));
        if let Some(old) = previous {
            assert_ne!(out, old);
        }
        previous = Some(out);
    }
}
