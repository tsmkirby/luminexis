use lx_op_cacorrect::rgb::{Mode, Params, Prepared};

fn noisy(w: usize, h: usize) -> Vec<[f32; 4]> {
    let mut seed = 12121u32;
    (0..w * h)
        .map(|i| {
            let mut p = [1.; 4];
            for (j, v) in p[..3].iter_mut().enumerate() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *v = 0.05
                    + ((i % w + j) / 21 + i / w / 13).rem_euclid(2) as f32 * 0.55
                    + (seed >> 8) as f32 * (0.16 / 16777216.);
            }
            p
        })
        .collect()
}
#[test]
fn strength_reuses_preparation() {
    let p = noisy(235, 137);
    let mut prepared = Prepared::default();
    prepared.prepare(&p, 235, 1., Params::default());
    let mut a = p.clone();
    let mut b = p.clone();
    prepared.render(&p, &mut a, 0.5);
    prepared.render(&p, &mut b, 1.);
    assert!(a.iter().zip(&b).any(|(a, b)| a != b));
    assert!(p.iter().zip(&a).all(|(a, b)| a[1] == b[1] && a[3] == b[3]));
}

#[cfg(windows)]
#[test]
#[ignore = "requires the shipped RGB plugin and test driver"]
fn shipped_rgb() {
    use std::{
        io::Write,
        path::PathBuf,
        process::{Command, Stdio},
        time::Instant,
    };
    let root = PathBuf::from(std::env::var_os("LX_S4").unwrap());
    let exe = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").unwrap()).join("ca-oracle.exe");
    let (w, h) = match std::env::var("LX_CA_SIZE").as_deref() {
        Ok("45") => (8257, 5505),
        Ok("24") => (6001, 4001),
        _ => (947, 719),
    };
    let p = noisy(w, h);
    let mut prepared = Prepared::default();
    let mut out = p.clone();
    let mut worst = 0f32;
    for (guide, mode, radius, strength, refine) in [
        (1, Mode::Standard, 5., 0.5, false),
        (0, Mode::Darken, 3., 1., false),
        (2, Mode::Brighten, 1., 0.25, false),
        (1, Mode::Standard, 5., 0.5, true),
    ] {
        let params = Params {
            guide,
            mode,
            radius,
            refine,
        };
        let start = Instant::now();
        prepared.prepare(&p, w, 1., params);
        let prep = start.elapsed();
        let start = Instant::now();
        prepared.render(&p, &mut out, strength);
        eprintln!(
            "{params:?} {w}x{h} {} workers prepare {prep:?} strength {:?}",
            lx_par::threads(),
            start.elapsed()
        );
        let mut child = Command::new(&exe)
            .arg(root.join("install/lib/darktable/plugins/libcacorrectrgb.dll"))
            .args([
                w.to_string(),
                h.to_string(),
                "0".into(),
                "1".into(),
                lx_par::threads().to_string(),
                guide.to_string(),
                radius.to_string(),
                strength.to_string(),
                (mode as usize).to_string(),
                (refine as usize).to_string(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stream = child.stdin.take().unwrap();
        for chunk in p.chunks(16384) {
            let data: Vec<_> = chunk
                .iter()
                .flatten()
                .flat_map(|v| v.to_ne_bytes())
                .collect();
            stream.write_all(&data).unwrap();
        }
        drop(stream);
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "{:?}", result.status);
        assert_eq!(result.stdout.len(), p.len() * 16);
        let mut different = 0;
        let mut changed = 0;
        let mut max = 0f32;
        for ((&src, &v), word) in p
            .iter()
            .flatten()
            .zip(out.iter().flatten())
            .zip(result.stdout.chunks_exact(4))
        {
            let r = f32::from_ne_bytes(word.try_into().unwrap());
            assert!(r.is_finite() && v.is_finite());
            different += usize::from(v.to_bits() != r.to_bits());
            changed += usize::from((src - r).abs() > 1e-5);
            max = max.max((r - v).abs());
        }
        eprintln!("changed {changed} different {different} max {max:e}");
        assert!(changed > 10000);
        worst = worst.max(max);
    }
    assert!(worst <= 1e-5, "{worst:e}");
}

#[test]
fn odd_window_matches_whole() {
    let (w, h) = (1367, 971);
    let (x, y, a, b) = (143, 67, 927, 821);
    let pixels = noisy(w, h);
    let crop = |p: &[[f32; 4]]| {
        (y..y + b)
            .flat_map(|j| p[j * w + x..j * w + x + a].iter().copied())
            .collect::<Vec<_>>()
    };
    let part = crop(&pixels);
    let mut work = Prepared::default();
    let mut full = pixels.clone();
    work.prepare(&pixels, w, 1., Params::default());
    work.render(&pixels, &mut full, 0.5);
    let reference = crop(&full);
    let mut out = part.clone();
    work.prepare_region(&part, a, 1., Params::default(), [x, y, w, h]);
    work.render(&part, &mut out, 0.5);
    let mut worst = 0f32;
    for j in 136..b - 136 {
        for i in 136..a - 136 {
            for c in 0..4 {
                worst = worst.max((reference[j * a + i][c] - out[j * a + i][c]).abs());
            }
        }
    }
    eprintln!("interior max {worst:e}");
    assert!(worst <= 1e-5);
}

#[test]
fn large_and_refined_windows() {
    let (w, h) = (1801, 1553);
    let pixels = noisy(w, h);
    for (radius, refine, halo) in [(10., false, 496usize), (5., true, 616)] {
        let params = Params {
            radius,
            refine,
            ..Params::default()
        };
        let mut work = Prepared::default();
        let mut full = pixels.clone();
        work.prepare(&pixels, w, 1., params);
        work.render(&pixels, &mut full, 0.5);
        let (x, y, a, b) = (813 - halo, 697 - halo, 147 + 2 * halo, 93 + 2 * halo);
        let part: Vec<_> = (y..y + b)
            .flat_map(|j| pixels[j * w + x..j * w + x + a].iter().copied())
            .collect();
        let mut out = part.clone();
        work.prepare_region(&part, a, 1., params, [x, y, w, h]);
        work.render(&part, &mut out, 0.5);
        let mut worst = 0f32;
        for j in halo..b - halo {
            for i in halo..a - halo {
                for c in 0..4 {
                    let delta = (full[(y + j) * w + x + i][c] - out[j * a + i][c]).abs();
                    assert!(delta.is_finite());
                    worst = worst.max(delta);
                }
            }
        }
        eprintln!("radius {radius} refine {refine} halo {halo} max {worst:e}");
        assert!(worst <= 1e-5);
    }
}

#[test]
fn noisy_export_bands() {
    let (w, h) = if std::env::var("LX_CA_SIZE").as_deref() == Ok("45") {
        (8257, 5505)
    } else {
        (1367, 1931)
    };
    let pixels = noisy(w, h);
    let mut full = pixels.clone();
    let mut bands = pixels.clone();
    let params = Params::default();
    let mut work = Prepared::default();
    work.prepare(&pixels, w, 1., params);
    work.render(&pixels, &mut full, 0.5);
    drop(work);
    Prepared::default().render_bands(&pixels, &mut bands, w, params, 0.5, 136);
    let mut worst = 0f32;
    for (a, b) in full.iter().flatten().zip(bands.iter().flatten()) {
        let delta = (a - b).abs();
        assert!(delta.is_finite());
        worst = worst.max(delta);
    }
    eprintln!("bands {w}x{h} max {worst:e}");
    assert!(worst <= 1e-5);
}
