use lx_op_shadhi::{commit, process, Params, BILATERAL, GAUSSIAN};
use std::{fs, path::PathBuf, process::Command};

fn write_floats(path: &std::path::Path, values: &[f32]) {
    let bytes: Vec<u8> = values.iter().flat_map(|x| x.to_le_bytes()).collect();
    fs::write(path, bytes).unwrap();
}

#[test]
fn shipped_object_bits() {
    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/cref");
    let oracle = target.join("shipped.exe");
    assert!(
        oracle.exists(),
        "build the oracle with cref/build_shipped.py"
    );
    let mut failures = Vec::new();
    for (w, h) in [
        (1, 1),
        (9, 1),
        (1, 9),
        (35, 33),
        (129, 65),
        (127, 95),
        (131, 97),
    ] {
        for pattern in if w == 127 {
            5..6
        } else if w == 131 {
            6..7
        } else {
            0..5
        } {
            let mut seed = 123456789u32;
            let input: Vec<f32> = if pattern == 6 {
                use std::io::{Read, Seek, SeekFrom};
                let mut file = fs::File::open(target.join("full/leica.lab.f32"))
                    .expect("run cref/capture_full.py");
                let mut crop = Vec::with_capacity(w * h * 4);
                let mut row = vec![0u8; w * 16];
                for y in 0..h {
                    file.seek(SeekFrom::Start((((y + 1900) * 5976 + 2800) * 16) as u64))
                        .unwrap();
                    file.read_exact(&mut row).unwrap();
                    crop.extend(
                        row.chunks_exact(4)
                            .map(|x| f32::from_le_bytes(x.try_into().unwrap())),
                    );
                }
                crop
            } else if pattern == 5 {
                let photo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../fixtures/sharpen/leica_m10__s1_defaults_fit512.in.f32");
                let bytes = fs::read(photo).expect("Leica pre-sharpen Lab capture");
                assert_eq!(bytes.len(), 512 * 341 * 16);
                (0..h)
                    .flat_map(|y| {
                        let start = ((y + 123) * 512 + 192) * 16;
                        bytes[start..start + w * 16]
                            .chunks_exact(4)
                            .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
                    })
                    .collect()
            } else {
                (0..w * h)
                    .flat_map(|i| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        let r = (seed >> 16) as f32 / 65535.0;
                        let l = match pattern {
                            0 => 50.0,
                            1 => 100.0 * i as f32 / (w * h) as f32,
                            2 => {
                                if i % w < w / 2 {
                                    12.0
                                } else {
                                    88.0
                                }
                            }
                            3 => 100.0 * r,
                            _ => 240.0 * r - 70.0,
                        };
                        [l, r * 180.0 - 90.0, 80.0 - r * 160.0, r]
                    })
                    .collect()
            };
            for algorithm in [GAUSSIAN, BILATERAL] {
                // The source's blur_line assumes spatial axes >= 4 grid points.
                // Probe normal bilateral fixtures here; narrow grids need isolated capture.
                if algorithm == BILATERAL && (w != h && (w < 9 || h < 9)) {
                    continue;
                }
                let mut cases = vec![
                    (2.0, 0, 1.0, 0, 0),
                    (8.0, 1, 0.5, 127, 0),
                    (1.2, 2, 0.75, 255, 0),
                    (100.0, 0, 1.0, 127, 0),
                    (7.0, 0, 0.25, 8, 1),
                    (5.0, 0, 0.5, 128, 2),
                    (3.0, 0, 1.0, 1, 3),
                    (0.01, 0, 0.125, 127, 0),
                    (0.1, 1, 1.0, 0, 0),
                    (500.0, 0, 1.0, 255, 0),
                    (11.0, 3, 2.0, 64, 0),
                ];
                if w == 35 && pattern == 4 {
                    cases.extend((0..64).map(|flags| (4.0, 0, 0.5, flags, 4)));
                }
                for (radius, order, scale, flags, variant) in cases {
                    let iscale = if variant == 4 { 1.5 } else { 1.0 };
                    let p = Params {
                        radius,
                        order,
                        flags,
                        shadhi_algo: algorithm,
                        ..match variant {
                            1 => Params {
                                shadows: -100.0,
                                highlights: 72.0,
                                whitepoint: -10.0,
                                compress: 19.0,
                                shadows_ccorrect: 36.0,
                                highlights_ccorrect: 85.0,
                                low_approximation: 0.01,
                                ..Params::default()
                            },
                            2 => Params {
                                shadows: 0.0,
                                highlights: -100.0,
                                whitepoint: 10.0,
                                compress: 99.0,
                                shadows_ccorrect: 0.0,
                                highlights_ccorrect: 100.0,
                                ..Params::default()
                            },
                            3 => Params {
                                shadows: 90.0,
                                highlights: 0.0,
                                whitepoint: 3.0,
                                compress: 0.0,
                                shadows_ccorrect: 65.0,
                                ..Params::default()
                            },
                            _ => Params::default(),
                        }
                    };
                    let d = commit(&p);
                    let name =
                        format!("{w}x{h}-p{pattern}-a{algorithm}-o{order}-r{radius}-f{flags}");
                    let src = target.join(format!("{name}.in.f32"));
                    let params = target.join(format!("{name}.piece.bin"));
                    let dst = target.join(format!("{name}.out.f32"));
                    write_floats(&src, &input);
                    let mut bytes = Vec::new();
                    bytes.extend(d.order.to_le_bytes());
                    for x in [
                        d.radius,
                        d.shadows,
                        d.highlights,
                        d.whitepoint,
                        d.compress,
                        d.shadows_ccorrect,
                        d.highlights_ccorrect,
                    ] {
                        bytes.extend(x.to_le_bytes());
                    }
                    bytes.extend(d.flags.to_le_bytes());
                    bytes.extend(d.low_approximation.to_le_bytes());
                    bytes.extend(d.shadhi_algo.to_le_bytes());
                    fs::write(&params, bytes).unwrap();
                    let path = format!("C:/msys64/ucrt64/bin;{}", std::env::var("PATH").unwrap());
                    let status = Command::new(&oracle)
                        .env("PATH", path)
                        .args([src.as_os_str(), params.as_os_str()])
                        .args([
                            w.to_string(),
                            h.to_string(),
                            scale.to_string(),
                            iscale.to_string(),
                        ])
                        .arg(&dst)
                        .status()
                        .unwrap();
                    assert!(status.success(), "{name}: oracle {status}");
                    let expected = fs::read(&dst).unwrap();
                    let expected: Vec<f32> = expected
                        .chunks_exact(4)
                        .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
                        .collect();
                    let mut actual = vec![0.0; input.len()];
                    process(&d, &input, w, h, scale, iscale, &mut actual);
                    assert_eq!(actual.len(), expected.len());
                    let mut differences = [0; 4];
                    let mut max_error = 0.0f32;
                    for (i, (&a, &b)) in actual.iter().zip(&expected).enumerate() {
                        if a.to_bits() != b.to_bits() {
                            differences[i % 4] += 1;
                            max_error = max_error.max((a - b).abs());
                        }
                    }
                    if differences != [0; 4] {
                        failures.push(format!("{name}: {differences:?}, max {max_error:e}"));
                    }
                }
            }
        }
    }
    for failure in &failures {
        eprintln!("{failure}");
    }
    assert!(
        failures.is_empty(),
        "{} cases differ bitwise",
        failures.len()
    );
}
