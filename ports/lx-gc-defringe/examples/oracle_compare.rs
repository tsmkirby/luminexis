use lx_gc_defringe::{DefringeOptions, HueWindow, defringe};
use std::{path::Path, time::Instant};

fn read(path: &Path) -> (usize, usize, Vec<f32>) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(bytes.len() % 4, 0);
    let mut values = bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()));
    let (w, h) = (
        values.next().unwrap() as usize,
        values.next().unwrap() as usize,
    );
    let pixels: Vec<_> = values.map(f32::from_bits).collect();
    assert_eq!(pixels.len(), w * h * 3);
    (w, h, pixels)
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let (w, h, mut actual) = read(Path::new(&args[1]));
    let (ow, oh, expected) = read(Path::new(&args[2]));
    assert_eq!((w, h), (ow, oh));
    let workers = args[3].parse().unwrap();
    let [radius, pixels_per_site, threshold, pc, pw, pa, gc, gw, ga] =
        std::array::from_fn(|i| args[4 + i].parse::<f32>().unwrap());
    let options = DefringeOptions {
        radius,
        pixels_per_site,
        threshold,
        purple: HueWindow {
            center: pc,
            width: pw,
            amount: pa,
        },
        green: HueWindow {
            center: gc,
            width: gw,
            amount: ga,
        },
    };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()
        .unwrap();
    let start = Instant::now();
    let stats = pool.install(|| defringe(&mut actual, w, h, &options));
    eprintln!(
        "Port {w}×{h} at {workers} workers: {:?}, moved={:.4}%",
        start.elapsed(),
        stats.fraction * 100.0
    );
    for (i, (&got, &want)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "sample {i}: {got:?} vs {want:?}"
        );
    }
}
