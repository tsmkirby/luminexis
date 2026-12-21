//! Compare the RAW CPU port with a capture from oracle/raw.c.

use lx_blend::{BlendMode, MaskPlane, Roi, raw};
use std::{env, fs};

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> {
    assert_eq!(bytes.len() % 4, 0);
    bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
}

fn floats(words: &mut impl Iterator<Item = u32>, count: usize) -> Vec<f32> {
    let values: Vec<_> = words.take(count).map(f32::from_bits).collect();
    assert_eq!(values.len(), count);
    values
}

#[derive(Default)]
struct Comparison {
    cases: usize,
    samples: usize,
    mismatches: usize,
    reported: usize,
}

impl Comparison {
    fn compare(&mut self, actual: &[f32], expected: &mut impl Iterator<Item = u32>, case: &str) {
        self.cases += 1;
        self.samples += actual.len();
        let mut case_mismatches = 0;
        for (i, value) in actual.iter().enumerate() {
            let want = expected.next().unwrap();
            if value.to_bits() != want {
                if case_mismatches == 0 && self.reported < 32 {
                    self.reported += 1;
                    eprintln!(
                        "{case} sample {i}: got {value:?} ({:08x}), expected {:?} ({want:08x})",
                        value.to_bits(),
                        f32::from_bits(want)
                    );
                }
                case_mismatches += 1;
            }
        }
        self.mismatches += case_mismatches;
    }
}

fn main() -> std::io::Result<()> {
    let path = env::args_os().nth(1).expect("missing capture path");
    let bytes = fs::read(path)?;
    if env::args_os().nth(2).as_deref() == Some(std::ffi::OsStr::new("bench")) {
        benchmark(&bytes);
        return Ok(());
    }
    assert_eq!(&bytes[..4], b"LXB1");
    let mut captured = words(&bytes[4..]);
    let shape_count = captured.next().unwrap();
    let mut masks = Comparison::default();
    let mut blends = Comparison::default();
    let mut display = Comparison::default();
    for _ in 0..shape_count {
        let [width, height, x, y, iw, ih] = std::array::from_fn(|_| captured.next().unwrap());
        let input_roi = Roi {
            x: -5,
            y: 8,
            width: iw as usize,
            height: ih as usize,
            scale: 0.5,
        };
        let output_roi = Roi {
            x: -5 + x as i32,
            y: 8 + y as i32,
            width: width as usize,
            height: height as usize,
            scale: 0.5,
        };
        let count = (width * height) as usize;
        let input = floats(&mut captured, (iw * ih) as usize);
        let processed = floats(&mut captured, count);
        let form = floats(&mut captured, count);
        let mask = MaskPlane::new(output_roi, &form).unwrap();

        for percent in [-3.0, -0.0, 0.0, 11.123, 50.0, 73.759, 100.0, 120.0] {
            for invert in [false, true] {
                let mut output = form.clone();
                raw::prepare_mask(&mut output, percent, invert);
                masks.compare(
                    &output,
                    &mut captured,
                    &format!("{width}x{height} mask {percent} invert={invert}"),
                );
            }
        }
        for mode in 0..=255 {
            for reverse in [0, BlendMode::REVERSE] {
                let mut output = processed.clone();
                raw::blend(
                    &input,
                    input_roi,
                    &mut output,
                    output_roi,
                    mask,
                    BlendMode::from_bits(mode | reverse),
                    false,
                )
                .unwrap();
                blends.compare(
                    &output,
                    &mut captured,
                    &format!("{width}x{height} mode={mode:#04x} reverse={reverse:#x}"),
                );
            }
        }
        let mut output = processed.clone();
        raw::blend(
            &input,
            input_roi,
            &mut output,
            output_roi,
            mask,
            BlendMode::NORMAL,
            true,
        )
        .unwrap();
        display.compare(&output, &mut captured, &format!("{width}x{height} display"));
    }
    assert!(captured.next().is_none(), "trailing data in capture");
    println!("lx-par workers: {}", lx_par::threads());
    for (label, result) in [("mask", masks), ("blend", blends), ("display", display)] {
        println!(
            "{label}: {} cases, {} samples, {} bit mismatches",
            result.cases, result.samples, result.mismatches
        );
        assert_eq!(result.mismatches, 0, "{label}");
    }
    Ok(())
}

fn benchmark(bytes: &[u8]) {
    assert_eq!(&bytes[..4], b"LXC1");
    let mut captured = words(&bytes[4..]);
    let [width, height, iw, ih, x, y] = std::array::from_fn(|_| captured.next().unwrap());
    let count = (width * height) as usize;
    let input_roi = Roi {
        x: 0,
        y: 0,
        width: iw as usize,
        height: ih as usize,
        scale: 1.0,
    };
    let output_roi = Roi {
        x: x as i32,
        y: y as i32,
        width: width as usize,
        height: height as usize,
        scale: 1.0,
    };
    let input = floats(&mut captured, (iw * ih) as usize);
    let processed = floats(&mut captured, count);
    let form = floats(&mut captured, count);
    assert!(captured.next().is_none());
    let mut output = processed.clone();
    let mut weights = form.clone();
    let mut samples = Vec::new();
    for i in 0..26 {
        output.copy_from_slice(&processed);
        weights.copy_from_slice(&form);
        let start = std::time::Instant::now();
        raw::prepare_mask(&mut weights, 73.759, true);
        let mask = MaskPlane::new(output_roi, &weights).unwrap();
        raw::blend(
            &input,
            input_roi,
            &mut output,
            output_roi,
            mask,
            BlendMode::NORMAL,
            false,
        )
        .unwrap();
        std::hint::black_box(&output);
        if i >= 5 {
            samples.push(start.elapsed());
        }
    }
    samples.sort_unstable();
    println!(
        "{width}x{height} mask + normal, Rust CPU {} worker(s) median {:.3} ms",
        lx_par::threads(),
        samples[10].as_secs_f64() * 1000.0
    );
}
