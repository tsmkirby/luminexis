//! P4-44 timings. Headless. Does not open the corpus originals: the mosaics
//! are 16-bit unprocessed LibRaw PGM dumps in a scratch directory.
//!
//! Channel mix and tone equaliser times are the device p50 of one dispatch
//! of that twin at the M10 full frame and at Fit 1600. Highlights opposed is
//! the whole pipeline and its ordered hot-tile reduction.

use lx_op_channelmixerrgb::{CommitContext, Params as CmParams};
use lx_op_highlights::{mode, CLIP_MAGICS};
use lx_op_toneequal::Params as TeParams;
use lx_pipe::gpu::GpuPipe;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn p50(mut samples: Vec<Duration>) -> f64 {
    if samples.len() > 1 {
        samples.remove(0);
    }
    samples.sort();
    ms(samples[samples.len() / 2])
}

fn rec2020() -> lx_op_channelmixerrgb::Profiles {
    lx_op_channelmixerrgb::Profiles {
        rgb_to_xyz: [
            [0.673_474_8, 0.165_675_46, 0.125_049_73, 0.0],
            [0.279_040_55, 0.675_347_3, 0.045_612_1, 0.0],
            [-0.001_932_709_7, 0.029_981_442, 0.796_851_3, 0.0],
            [0.0, 0.0, 0.0, 0.0],
        ],
        xyz_to_rgb: [
            [1.647_250_3, -0.393_625_86, -0.235_971_38, 0.0],
            [-0.682_616_65, 1.647_609_6, 0.012_813_048, 0.0],
            [0.029_678_674, -0.062_945_84, 1.253_884_9, 0.0],
            [0.0, 0.0, 0.0, 0.0],
        ],
    }
}

fn ramp(w: u32, h: u32) -> Vec<f32> {
    let mut rgba = vec![0.0f32; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            rgba[i] = 0.05 + 0.8 * u;
            rgba[i + 1] = 0.04 + 0.5 * v;
            rgba[i + 2] = 0.03 + 0.2 * (1.0 - u);
            rgba[i + 3] = 1.0;
        }
    }
    rgba
}

fn synthetic_clip(w: u32, h: u32) -> Vec<f32> {
    (0..h)
        .flat_map(|y| (0..w).map(move |x| if x < w / 2 && y < h / 2 { 1.0 } else { 0.65 }))
        .collect()
}

// The LibRaw sample tool emits three header lines and big-endian u16 data.
// Consume exactly those lines so a whitespace-valued first pixel byte survives.
fn load_mosaic(
    path: &Path,
    (width, height): (u32, u32),
    inset: u32,
    black: f32,
    white: f32,
) -> Vec<f32> {
    let bytes = fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    let mut parts = bytes.splitn(4, |&b| b == b'\n');
    assert_eq!(parts.next(), Some(b"P5".as_slice()));
    let sensor_w = width + 2 * inset;
    let sensor_h = height + 2 * inset;
    let dims = format!("{sensor_w} {sensor_h}");
    assert_eq!(parts.next(), Some(dims.as_bytes()));
    assert_eq!(parts.next(), Some(b"65535".as_slice()));
    let pixels = parts.next().expect("PGM raster");
    assert_eq!(pixels.len(), (sensor_w * sensor_h * 2) as usize);
    let mut samples = Vec::with_capacity((width * height) as usize);
    for y in inset..inset + height {
        let start = ((y * sensor_w + inset) * 2) as usize;
        for pair in pixels[start..start + (width * 2) as usize].chunks_exact(2) {
            let code = u16::from_be_bytes([pair[0], pair[1]]);
            samples.push((f32::from(code) - black) / (white - black));
        }
    }
    samples
}

// Sample the full field of view on the 2×2 Bayer grid. Each output site
// keeps its original colour phase and a real sensor value, including clipped sites.
fn fit_mosaic(samples: &[f32], (w, h): (u32, u32), (fw, fh): (u32, u32)) -> Vec<f32> {
    let mut fit = Vec::with_capacity((fw * fh) as usize);
    for y in 0..fh {
        let sy = 2 * ((y / 2) * (h / 2) / (fh / 2)) + y % 2;
        for x in 0..fw {
            let sx = 2 * ((x / 2) * (w / 2) / (fw / 2)) + x % 2;
            fit.push(samples[(sy * w + sx) as usize]);
        }
    }
    fit
}

fn time_highlights(pipe: &mut GpuPipe, label: &str, samples: &[f32], w: u32, h: u32) {
    let clip = CLIP_MAGICS[mode::OPPOSED as usize];
    let clipped = samples.iter().filter(|&&value| value >= clip).count();
    assert!(clipped > 0, "{label} must contain clipped sites");
    let (total, reduce) = pipe.bench_opposed_mosaic(samples, w, h, 6).expect(label);
    let frac = 100.0 * clipped as f64 / samples.len() as f64;
    println!(
        "highlights opposed {label} {w}x{h} clipped {clipped} ({frac:.2}%)  pipeline p50 {:.3} ms  reduce p50 {:.3} ms",
        p50(total),
        p50(reduce)
    );
}

fn main() {
    let dir = PathBuf::from(env::args().nth(1).unwrap_or_else(|| {
        PathBuf::from(env::temp_dir())
            .join("lx-p444")
            .display()
            .to_string()
    }));
    let mut pipe = GpuPipe::new().expect("headless device");
    pipe.set_memory_budget(8_000_000_000);
    println!("adapter {}", pipe.adapter_line());

    let m10 = (5976, 3984);
    let m10_fit = (1600, 1066);
    let z6 = (6064, 4040);
    let z6_fit = (1600, 1066);
    for (name, file, full, fit, inset, black, white) in [
        ("m10", "leica.dng.pgm", m10, m10_fit, 4, 0.0, 15000.0),
        ("z6", "z62.nef.pgm", z6, z6_fit, 0, 1008.0, 15520.0),
    ] {
        let mosaic = load_mosaic(&dir.join(file), full, inset, black, white);
        let preview = fit_mosaic(&mosaic, full, fit);
        time_highlights(
            &mut pipe,
            &format!("real {name}-full"),
            &mosaic,
            full.0,
            full.1,
        );
        time_highlights(
            &mut pipe,
            &format!("real {name}-fit"),
            &preview,
            fit.0,
            fit.1,
        );
    }
    for (label, (w, h)) in [("full", m10), ("fit", m10_fit)] {
        time_highlights(
            &mut pipe,
            &format!("synthetic-25% {label}"),
            &synthetic_clip(w, h),
            w,
            h,
        );
    }

    let profiles = rec2020();
    let ctx = CommitContext::synthetic();
    let cm = CmParams::default();
    let tone = TeParams {
        blacks: 0.4,
        shadows: 0.3,
        midtones: 0.8,
        highlights: -0.5,
        ..TeParams::default()
    };
    for (label, (w, h)) in [("m10-full", m10), ("m10-fit", m10_fit)] {
        let rgba = ramp(w, h);
        let cm_samples = pipe
            .bench_channelmixerrgb(&rgba, w, h, &cm, &ctx, &profiles, 6)
            .expect("channelmixerrgb");
        let te_samples = pipe
            .bench_toneequal(&rgba, w, h, &tone, 1.0, 4)
            .expect("toneequal");
        println!(
            "channelmixerrgb {label} {w}x{h} p50 {:.3} ms",
            p50(cm_samples)
        );
        println!(
            "toneequal EIGF {label} {w}x{h} p50 {:.3} ms",
            p50(te_samples)
        );
    }
}
