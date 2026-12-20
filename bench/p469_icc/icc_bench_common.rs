use std::{hint::black_box, path::{Path, PathBuf}, time::{Duration, Instant}};

pub const SIZES: [(usize, usize); 2] = [(5976, 3984), (9504, 6336)];

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/p469_icc/lcms2-fixtures")
}

pub fn profile(name: &str) -> lx_cms::Profile {
    lx_cms::Profile::from_file(fixtures().join(format!("{name}.icc"))).unwrap()
}

pub fn buffers(name: &str) -> (Vec<f32>, Vec<f32>) {
    let bytes = std::fs::read(fixtures().join(format!("{name}.f32"))).unwrap();
    let pattern: Vec<f32> = bytes.chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    assert!(!pattern.is_empty() && pattern.len() % 4 == 0);
    let (width, height) = SIZES[1];
    let lanes = width * height * 4;
    let input = pattern.iter().copied().cycle().take(lanes).collect();
    (input, vec![0.0; lanes])
}

pub fn measure(
    name: &str,
    construction: Duration,
    input: &[f32],
    output: &mut [f32],
    mut transform: impl FnMut(&[f32], &mut [f32]),
) {
    for (width, height) in SIZES {
        let lanes = width * height * 4;
        let input = &input[..lanes];
        let output = &mut output[..lanes];
        output.fill(0.0);
        transform(input, output);
        let mut samples = [Duration::ZERO; 5];
        for sample in &mut samples {
            let start = Instant::now();
            transform(black_box(input), black_box(output));
            *sample = start.elapsed();
        }
        samples.sort_unstable();
        black_box(&output);
        println!(
            "{name},{width}x{height},{},{:.3},{:.3},{:.3}",
            lx_par::threads(),
            construction.as_secs_f64() * 1000.0,
            samples[2].as_secs_f64() * 1000.0,
            samples[0].as_secs_f64() * 1000.0,
        );
    }
}

pub fn header() {
    println!("path,size,workers,construction_ms,p50_ms,min_ms");
}
