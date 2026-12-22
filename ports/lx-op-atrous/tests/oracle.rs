use lx_op_atrous::{process, Frame, Params};
use std::{fs, path::PathBuf};

fn pixels(path: PathBuf) -> Vec<f32> {
    fs::read(path)
        .unwrap()
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
        .collect()
}

#[test]
fn shipped_cpu() {
    let root = PathBuf::from(
        std::env::var_os("P534_ORACLE_DIR")
            .expect("set P534_ORACLE_DIR to captures from tools/module_oracle/p534_capture.py"),
    );
    let mut failures = Vec::new();
    for (case, width, height, scale, full_width, full_height) in [
        ("curves", 67, 53, 1.0, 257, 191),
        ("fit", 49, 33, 0.25, 257, 191),
        ("tiny", 5, 3, 1.0, 5, 3),
    ] {
        let stem = root.join(format!("atrous-{case}"));
        let params =
            Params::from_history(2, &fs::read(stem.with_extension("params")).unwrap()).unwrap();
        let input = pixels(stem.with_extension("in.f32"));
        let frame = Frame {
            width,
            height,
            scale,
            full_width,
            full_height,
            input_scale: 1.0,
        };
        let mut actual = vec![0.0; input.len()];
        process(&input, &mut actual, &params, frame);
        for workers in [1, 8] {
            let reference = pixels(stem.with_extension(format!("{workers}.f32")));
            let different = actual
                .iter()
                .zip(&reference)
                .filter(|(a, b)| a.to_bits() != b.to_bits())
                .count();
            let max = actual
                .iter()
                .zip(&reference)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            if different > 0 {
                failures.push(format!(
                    "{case} vs {workers} workers: {different}/{} unequal, max {max:e}",
                    actual.len()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
