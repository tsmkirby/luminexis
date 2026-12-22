use lx_op_hazeremoval::{process, Params};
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
    for (case, width, height, scale) in [
        ("adaptive", 67, 53, 0.25),
        ("legacy", 67, 53, 0.25),
        ("tiles", 529, 41, 1.0),
    ] {
        let stem = root.join(format!("hazeremoval-{case}"));
        let params =
            Params::from_history(3, &fs::read(stem.with_extension("params")).unwrap()).unwrap();
        let input = pixels(stem.with_extension("in.f32"));
        let mut actual = vec![0.0; input.len()];
        process(&input, &mut actual, width, height, params, scale, 1.0);
        let reference = pixels(stem.with_extension("1.f32"));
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
                "{case}: {different}/{} unequal, max {max:e}",
                actual.len()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn history_versions() {
    let strength = (-0.3_f32).to_le_bytes();
    let distance = (0.6_f32).to_le_bytes();
    let off = 0_u32.to_le_bytes();
    let on = 1_u32.to_le_bytes();
    let v1 = [strength, distance].concat();
    let v2 = [strength, distance, off].concat();
    let v3 = [strength, distance, off, on].concat();
    let expected = Params {
        strength: -0.3,
        distance: 0.6,
        compatibility_mode: true,
        adaptive: false,
    };
    assert_eq!(Params::from_history(1, &v1), Some(expected));
    assert_eq!(
        Params::from_history(2, &v2),
        Some(Params {
            compatibility_mode: false,
            ..expected
        })
    );
    assert_eq!(
        Params::from_history(3, &v3),
        Some(Params {
            compatibility_mode: false,
            adaptive: true,
            ..expected
        })
    );
    assert_eq!(Params::from_history(3, &v2), None);
}
