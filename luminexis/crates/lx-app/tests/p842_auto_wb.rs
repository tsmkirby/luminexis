//! P8-42: Auto white balance estimate against GreyCard `auto_neutral`, on six corpus photos.

use lx_app::auto_wb::{estimate, sample_camera_grid};
use lx_pipe::raw_input;
use lx_semantic::auto_wb::auto_neutral;
use lx_semantic::geometry::Edit;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn sha(path: &Path) -> [u8; 32] {
    Sha256::digest(std::fs::read(path).unwrap()).into()
}

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus")
}

fn photos() -> Vec<(&'static str, PathBuf)> {
    let root = corpus();
    vec![
        ("Canon EOS R5 CR3 Bayer", root.join("libraw-extra/cr3-more/Canon_-_EOS_R5_-_3_2.CR3")),
        ("Nikon Z fc NEF Bayer", root.join("rawspeed/nikon/Nikon_-_Z_fc_-_14bit_compressed_(Lossless)_(3_2).NEF")),
        ("Sony A7RM3 ARW Bayer", root.join("rawspeed/sony/Sony_-_ILCE-7RM3_-_12bit_12bit_uncompressed_(3_2).ARW")),
        ("Panasonic S5II RW2 Bayer", root.join("rawspeed/panasonic/Panasonic_-_DC-S5M2_-_14bit_(3_2).RW2")),
        ("Fuji X-T4 RAF X-Trans", root.join("rawspeed/fujifilm/Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF")),
        ("Fuji X-T5 RAF X-Trans", root.join("fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF")),
        ("Panasonic S1RM2 45MP", root.join("rawspeed/panasonic/Panasonic_-_DC-S1RM2_-_2.71.RW2")),
    ]
}

/// Verbatim GreyCard `auto_neutral` and the helpers it needs, used as the oracle.
mod greycard {
    pub type Matrix3 = [[f32; 3]; 3];
    const AUTO_CLIP: f32 = 0.95;
    const AUTO_FLOOR: f32 = 0.005;
    const AUTO_MIN_PIXELS: usize = 300;
    const AUTO_PRIOR_SPREAD: f32 = 0.25;
    const AUTO_GREY_SPREAD: f32 = 0.1;

    fn apply3(m: &Matrix3, v: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
    }

    fn invert3(m: Matrix3) -> Option<Matrix3> {
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        if det.abs() < 1e-12 {
            return None;
        }
        let d = 1.0 / det;
        Some([
            [
                (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * d,
                (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * d,
                (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * d,
            ],
            [
                (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * d,
                (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * d,
                (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * d,
            ],
            [
                (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * d,
                (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * d,
                (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * d,
            ],
        ])
    }

    fn to_camera(px: [f32; 3], gains: [f32; 3], inv: &Matrix3) -> [f32; 3] {
        let cam = apply3(inv, px);
        std::array::from_fn(|r| cam[r] / gains[r])
    }

    fn chroma2(px: [f32; 3], white: [f32; 3]) -> f32 {
        let g = px[1] / white[1];
        let rg = (px[0] / white[0] / g).ln();
        let bg = (px[2] / white[2] / g).ln();
        rg * rg + bg * bg
    }

    fn weighted_mean(pixels: &[[f32; 3]], weight: impl Fn([f32; 3]) -> f32) -> Option<[f32; 3]> {
        let (mut sum, mut total) = ([0.0f64; 3], 0.0f64);
        for &p in pixels {
            let w = f64::from(weight(p));
            total += w;
            for k in 0..3 {
                sum[k] += w * f64::from(p[k]);
            }
        }
        (total > 1e-12 && sum.iter().all(|&s| s > 0.0)).then(|| sum.map(|s| (s / total) as f32))
    }

    fn edges(grid: &[Option<[f32; 3]>], width: usize) -> Vec<[f32; 3]> {
        if width < 2 {
            return Vec::new();
        }
        let rows = grid.len() / width;
        let mut out = Vec::new();
        for y in 0..rows.saturating_sub(1) {
            for x in 0..width - 1 {
                let i = y * width + x;
                let (Some(a), Some(right), Some(below)) = (grid[i], grid[i + 1], grid[i + width]) else {
                    continue;
                };
                let g: [f32; 3] = std::array::from_fn(|c| (right[c] - a[c]).hypot(below[c] - a[c]));
                if g.iter().all(|&v| v > 0.0) {
                    out.push(g);
                }
            }
        }
        out
    }

    pub fn auto_neutral(
        pixels: &[[f32; 3]],
        width: usize,
        gains: [f32; 3],
        matrix: Matrix3,
        clip: f32,
        as_shot: [f32; 3],
    ) -> Option<[f32; 3]> {
        let inv = invert3(matrix)?;
        let top: [f32; 3] = std::array::from_fn(|c| (clip / gains[c]).min(1.0));
        let camera: Vec<Option<[f32; 3]>> = pixels
            .iter()
            .map(|&p| {
                let v = to_camera(p, gains, &inv);
                (0..3)
                    .all(|c| v[c].is_finite() && v[c] > AUTO_FLOOR && v[c] <= top[c] * AUTO_CLIP)
                    .then_some(v)
            })
            .collect();
        let usable: Vec<[f32; 3]> = camera.iter().flatten().copied().collect();
        if usable.len() < AUTO_MIN_PIXELS {
            return None;
        }
        let edges = edges(&camera, width);
        let samples = if edges.len() >= AUTO_MIN_PIXELS { &edges } else { &usable };
        let shot = as_shot.map(|g| 1.0 / g);
        let prior = AUTO_PRIOR_SPREAD * AUTO_PRIOR_SPREAD;
        let first = weighted_mean(samples, |p| 1.0 / (1.0 + chroma2(p, shot) / prior))?;
        let spread = 2.0 * AUTO_GREY_SPREAD * AUTO_GREY_SPREAD;
        let light = weighted_mean(samples, |p| (-chroma2(p, first) / spread).exp()).unwrap_or(first);
        Some(apply3(&matrix, std::array::from_fn(|c| light[c] * gains[c])))
    }
}

#[test]
fn auto_wb_matches_greycard_on_six_photos() {
    const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let photos = photos();
    let before: Vec<_> = photos.iter().map(|(_, p)| sha(p)).collect();
    for ((name, path), hash) in photos.iter().zip(&before) {
        assert!(path.is_file(), "missing {name}: {}", path.display());
        let source = raw_input::open(path, 1).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (pixels, width, as_shot) = sample_camera_grid(&source, Edit::default()).expect(name);
        let ours = auto_neutral(&pixels, width, [1.0; 3], IDENTITY, 1.0, as_shot);
        let reference = greycard::auto_neutral(&pixels, width, [1.0; 3], IDENTITY, 1.0, as_shot);
        match (ours, reference) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                for c in 0..3 {
                    assert_eq!(a[c].to_bits(), b[c].to_bits(), "{name} channel {c}: {a:?} vs {b:?}");
                }
            }
            other => panic!("{name}: port {other:?}"),
        }
        let started = Instant::now();
        let result = estimate(&source, Edit::default());
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let as_shot_xy = lx_pipe::wb_menu::gains_xy(
            &source,
            [f64::from(as_shot[0]), 1.0, f64::from(as_shot[2]), 0.0],
            None,
        );
        eprintln!(
            "{name}: as_shot_xy={as_shot_xy:?} auto_xy={:?} fallback={} {ms:.2} ms",
            result.xy, result.fallback
        );
        if let Some((x, y)) = result.xy {
            assert!((0.22..=0.55).contains(&(x as f32)) && (0.22..=0.45).contains(&(y as f32)), "{name} extreme {x} {y}");
        }
        assert_eq!(&sha(path), hash, "{name} changed");
        let _ = hash;
    }
    for ((_, path), hash) in photos.iter().zip(&before) {
        assert_eq!(&sha(path), hash);
    }
}
