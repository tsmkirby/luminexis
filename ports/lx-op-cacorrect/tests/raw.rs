use lx_op_cacorrect::{Bayer, Scratch};

const PHASES: [Bayer; 4] = [Bayer::Rggb, Bayer::Grbg, Bayer::Gbrg, Bayer::Bggr];

fn noisy(w: usize, h: usize) -> Vec<f32> {
    let mut seed = 15485863u32;
    (0..w * h)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let (x, y) = (i % w, i / w);
            let pattern = ((x / 13 + y / 17) % 2) as f32;
            0.13 + pattern * 0.4 + (seed >> 8) as f32 * (0.1 / 16777216.)
        })
        .collect()
}

#[test]
fn no_evidence_preserves_flat_mosaic() {
    let mut scratch = Scratch::default();
    for cfa in PHASES {
        let mut p = vec![0.25; 751 * 571];
        scratch.correct(&mut p, 751, cfa, 2.);
        assert!(p.iter().all(|&x| x == 0.25));
    }
}
#[test]
fn only_red_and_blue_change() {
    let mut scratch = Scratch::default();
    for (phase, cfa) in PHASES.into_iter().enumerate() {
        let p = noisy(947, 719);
        let mut out = p.clone();
        scratch.correct(&mut out, 947, cfa, 1.);
        let mut count = 0;
        for (i, (a, b)) in p.iter().zip(&out).enumerate() {
            if a != b {
                assert_eq!((i ^ phase ^ (phase >> 1)) & 1, 0);
                count += 1;
            }
        }
        assert!(count > 10000);
    }
}

#[cfg(windows)]
mod oracle {
    use super::*;
    use std::{
        io::Write,
        path::PathBuf,
        process::{Command, Stdio},
        time::Instant,
    };

    #[test]
    #[ignore = "requires the installed darktable plugin and the separate oracle driver"]
    fn shipped_bayer() {
        let root = PathBuf::from(std::env::var_os("LX_S4").unwrap());
        let exe =
            PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").unwrap()).join("ca-oracle.exe");
        let mut scratch = Scratch::default();
        let (w, h) = match std::env::var("LX_CA_SIZE").as_deref() {
            Ok("45") => (8257, 5505),
            Ok("24") => (6001, 4001),
            _ => (947, 719),
        };
        let p = noisy(w, h);
        let mut worst = 0f32;
        for (phase, cfa) in PHASES.into_iter().enumerate() {
            let filters = [0x94949494u32, 0x61616161, 0x49494949, 0x16161616][phase];
            let mut out = p.clone();
            let now = Instant::now();
            scratch.correct(&mut out, w, cfa, 2.125);
            eprintln!(
                "{cfa:?} {w}x{h} {} workers Rust {:?}",
                lx_par::threads(),
                now.elapsed()
            );
            let mut child = Command::new(&exe)
                .arg(root.join("install/lib/darktable/plugins/libcacorrect.dll"))
                .args([
                    w.to_string(),
                    h.to_string(),
                    filters.to_string(),
                    "2.125".into(),
                    lx_par::threads().to_string(),
                    "2".into(),
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut stream = child.stdin.take().unwrap();
            for chunk in p.chunks(65536) {
                let data: Vec<_> = chunk.iter().flat_map(|v| v.to_ne_bytes()).collect();
                stream.write_all(&data).unwrap();
            }
            drop(stream);
            let result = child.wait_with_output().unwrap();
            assert!(result.status.success(), "{:?}", result.status);
            assert_eq!(result.stdout.len(), p.len() * 4);
            let mut different = 0;
            let mut changed = 0;
            let mut max = 0f32;
            for ((&src, &v), word) in p.iter().zip(&out).zip(result.stdout.chunks_exact(4)) {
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
}
