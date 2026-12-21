//! Verify every prepared coefficient against the shipped DLL.

use lx_blend::{ColorSpace, ranges::Parameters};
use std::{env, fs};

fn main() -> std::io::Result<()> {
    let bytes = fs::read(env::args_os().nth(1).expect("missing capture path"))?;
    let chunks = bytes.chunks_exact(4);
    assert!(chunks.remainder().is_empty());
    let mut words = chunks.map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()));
    let shapes = words.next().unwrap();
    let mut checked = 0;
    for space in [
        ColorSpace::SceneRgb,
        ColorSpace::DisplayRgb,
        ColorSpace::Lab,
    ] {
        for case in 0..shapes {
            let params = Parameters {
                flags: words.next().unwrap(),
                points: std::array::from_fn(|_| {
                    std::array::from_fn(|_| f32::from_bits(words.next().unwrap()))
                }),
                boosts: std::array::from_fn(|_| f32::from_bits(words.next().unwrap())),
            };
            if case == 0 {
                assert_eq!(Parameters::for_space(space), params);
            }
            for (channel, range) in params.prepare(space).into_iter().enumerate() {
                for (index, value) in range.coefficients().into_iter().enumerate() {
                    let expected = words.next().unwrap();
                    assert_eq!(
                        value.to_bits(),
                        expected,
                        "{space:?} case {case}, channel {channel}, coefficient {index}",
                    );
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(words.next(), None);
    println!(
        "Prepared ranges: {} cases, {checked} bit-exact coefficients.",
        shapes * 3
    );
    Ok(())
}
