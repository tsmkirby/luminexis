//! Develop AI denoise entry: six tiers at Fit and full on the task fixtures.

use lx_ai::denoise::RawMosaic;
use lx_ai::raw::{CfaColor, CfaPattern};
use lx_ai::{Provider, Store};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn sha256(path: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

fn apply_gains(samples: &mut [f32], width: usize, pattern: &CfaPattern, gains: [f32; 3]) {
    for (i, sample) in samples.iter_mut().enumerate() {
        let color = pattern.color_at(i / width, i % width);
        *sample *= gains[color.rgb_index().expect("CFA color")];
    }
}

fn load_mosaic(folder: &Path, size: &str) -> (Vec<f32>, Vec<f32>, usize, usize, CfaPattern, [f32; 3]) {
    let tag = fs::read_to_string(folder.join(format!("raw-{size}.txt"))).unwrap();
    let mut fields = tag.split_whitespace();
    let width: usize = fields.next().unwrap().parse().unwrap();
    let height: usize = fields.next().unwrap().parse().unwrap();
    let cw: usize = fields.next().unwrap().parse().unwrap();
    let ch: usize = fields.next().unwrap().parse().unwrap();
    let gains = [
        fields.next().unwrap().parse().unwrap(),
        fields.next().unwrap().parse().unwrap(),
        fields.next().unwrap().parse().unwrap(),
    ];
    let colors = fields
        .next()
        .unwrap()
        .bytes()
        .map(|color| match color {
            b'R' => CfaColor::Red,
            b'G' => CfaColor::Green,
            b'B' => CfaColor::Blue,
            _ => panic!("unsupported CFA color"),
        })
        .collect();
    let pattern = CfaPattern::new(cw, ch, colors).unwrap();
    let bytes = fs::read(folder.join(format!("raw-{size}.bin"))).unwrap();
    let normalized: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
        .collect();
    assert_eq!(normalized.len(), width * height);
    let mut prepared = normalized.clone();
    apply_gains(&mut prepared, width, &pattern, gains);
    (normalized, prepared, width, height, pattern, gains)
}

#[test]
#[ignore]
fn six_tiers_run_on_the_develop_entry_at_fit_and_full() {
    let root = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").expect("CARGO_TARGET_DIR"));
    let models = root.join("models");
    let fixtures = root.join("fixtures");
    let records = root.join("check").join("ai-denoise-records");
    fs::create_dir_all(&records).unwrap();
    let store = Store::read_only(&models, &records).unwrap();
    let offered = lx_app::ai_denoise::providers();
    println!("offered {offered:?}");

    let cases = [
        ("bayer", false, "fast"),
        ("bayer", false, "balanced"),
        ("bayer", false, "best"),
        ("xtrans", true, "fast"),
        ("xtrans", true, "balanced"),
        ("xtrans", true, "best"),
    ];
    for (mosaic, xtrans, tier) in cases {
        let folder = fixtures.join(mosaic);
        for size in ["fit", "full"] {
            let bin = folder.join(format!("raw-{size}.bin"));
            let txt = folder.join(format!("raw-{size}.txt"));
            let before = (sha256(&bin), sha256(&txt));
            let (normalized, prepared, width, height, pattern, gains) = load_mosaic(&folder, size);
            let mut denoiser = lx_app::ai_denoise::load(&store, tier, xtrans).unwrap();
            if offered.contains(&Provider::WebGpu) {
                assert_eq!(denoiser.provider(), Provider::WebGpu, "{mosaic} {tier} {size}");
            } else {
                assert_eq!(denoiser.provider(), Provider::Cpu, "{mosaic} {tier} {size}");
            }
            let input = RawMosaic {
                normalized: &normalized,
                prepared: &prepared,
                width,
                height,
                pattern: &pattern,
                gains,
            };
            let warm = lx_app::ai_denoise::run(&mut denoiser, input, &|| false).unwrap();
            assert_eq!(warm.len(), width * height * 3);
            assert!(warm.iter().all(|v| v.is_finite()));
            let start = Instant::now();
            let rgb = lx_app::ai_denoise::run(
                &mut denoiser,
                RawMosaic {
                    normalized: &normalized,
                    prepared: &prepared,
                    width,
                    height,
                    pattern: &pattern,
                    gains,
                },
                &|| false,
            )
            .unwrap();
            let seconds = start.elapsed().as_secs_f64();
            assert_eq!(rgb.len(), warm.len());
            let digest = format!("{:x}", Sha256::digest(bytemuck_f32(&rgb)));
            println!(
                "editor {mosaic} {tier} {size} {width}x{height} provider={:?} {seconds:.6}s hash={digest}",
                denoiser.provider()
            );
            assert_eq!((sha256(&bin), sha256(&txt)), before);
        }
    }
}

fn bytemuck_f32(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}
