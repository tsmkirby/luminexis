use lx_op_shadhi::{commit, params_from_history, Data, Params, BILATERAL, GAUSSIAN};

#[test]
fn history_layout_and_migration() {
    use std::{fs, path::PathBuf, process::Command};
    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/cref");
    let oracle = target.join("shipped.exe");
    assert!(
        oracle.exists(),
        "build the oracle with cref/build_shipped.py"
    );
    let path = format!("C:/msys64/ucrt64/bin;{}", std::env::var("PATH").unwrap());
    assert_eq!(std::mem::size_of::<Params>(), 48);
    assert_eq!(std::mem::size_of::<Data>(), 44);
    assert_eq!(Params::default().shadhi_algo, BILATERAL);
    for radius in [-13.0f32, 13.0, -0.0, 0.0] {
        let words = [
            2,
            radius.to_bits(),
            48.0f32.to_bits(),
            3.0f32.to_bits(),
            60.0f32.to_bits(),
            7.0f32.to_bits(),
            33.0f32.to_bits(),
            71.0f32.to_bits(),
            14.0f32.to_bits(),
            255,
            0.02f32.to_bits(),
            1,
        ];
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        for (version, size) in [(1, 28), (2, 36), (3, 40), (4, 44), (5, 48)] {
            let p = params_from_history(version, &bytes[..size]).unwrap();
            assert_eq!(p.order, 2);
            assert_eq!(
                p.radius.to_bits(),
                if version == 5 { radius } else { radius.abs() }.to_bits()
            );
            assert_eq!(
                p.shadhi_algo,
                if version == 5 || radius < 0.0 {
                    BILATERAL
                } else {
                    GAUSSIAN
                }
            );
            assert_eq!(p.shadows, if version == 1 { 24.0 } else { 48.0 });
            assert_eq!(p.highlights, if version == 1 { -30.0 } else { 60.0 });
            assert_eq!(p.whitepoint, 3.0);
            assert_eq!(p.reserved2, 7.0);
            assert_eq!(p.compress, 33.0);
            assert_eq!(p.shadows_ccorrect, if version == 1 { 100.0 } else { 71.0 });
            assert_eq!(p.highlights_ccorrect, if version == 1 { 0.0 } else { 14.0 });
            assert_eq!(p.flags, if version >= 3 { 255 } else { 0 });
            assert_eq!(p.low_approximation, if version >= 4 { 0.02 } else { 0.01 });
            if version < 5 {
                let src = target.join("legacy.in.bin");
                let out = target.join("legacy.out.bin");
                fs::write(&src, &bytes[..size]).unwrap();
                assert!(Command::new(&oracle)
                    .env("PATH", &path)
                    .args(["--legacy", &version.to_string()])
                    .arg(src)
                    .arg(&out)
                    .status()
                    .unwrap()
                    .success());
                let actual = fs::read(out).unwrap();
                let mut expected = Vec::new();
                for word in [
                    0,
                    48,
                    5,
                    p.order as u32,
                    p.radius.to_bits(),
                    p.shadows.to_bits(),
                    p.whitepoint.to_bits(),
                    p.highlights.to_bits(),
                    p.reserved2.to_bits(),
                    p.compress.to_bits(),
                    p.shadows_ccorrect.to_bits(),
                    p.highlights_ccorrect.to_bits(),
                    p.flags,
                    p.low_approximation.to_bits(),
                    p.shadhi_algo as u32,
                ] {
                    expected.extend(word.to_le_bytes());
                }
                assert_eq!(actual, expected, "legacy v{version}, radius={radius}");
            }
            let d = commit(&p);
            assert_eq!(d.highlights, p.highlights);
            assert_eq!(d.whitepoint, p.whitepoint);
        }
        assert!(params_from_history(0, &bytes).is_none());
        assert!(params_from_history(6, &bytes).is_none());
        assert!(params_from_history(4, &bytes).is_none());
    }
}
