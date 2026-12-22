//! Run against the captures from tools/p623_ashift_oracle.py (render and --simplex-only).

use lx_op_ashift::{commit_params, simplex, Params, PARAMS_SIZE};
use std::fs;
use std::path::{Path, PathBuf};

fn take<const N: usize>(input: &mut &[u8]) -> [u8; N] {
    let (head, tail) = input.split_at(N);
    *input = tail;
    head.try_into().unwrap()
}

fn compare_commits(directory: &Path) {
    let mut fixtures = 0;
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("in") {
            continue;
        }
        let source = fs::read(&path).unwrap();
        let params = Params::from_bytes(&source[..PARAMS_SIZE]).unwrap();
        let data = commit_params(&params, false);
        let actual = [
            data.rotation,
            data.lens_shift_v,
            data.lens_shift_h,
            data.shear,
            data.focal_length,
            data.orthocorrection,
            data.aspect,
            data.crop[0],
            data.crop[1],
            data.crop[2],
            data.crop[3],
        ];
        for filter in ["bilinear", "bicubic", "lanczos2", "lanczos3"] {
            for workers in [1, 8] {
                let name = path.file_stem().unwrap().to_str().unwrap();
                let output =
                    fs::read(directory.join(format!("{name}-{filter}.{workers}.out"))).unwrap();
                let mut expected = &output[4..48];
                for (field, value) in actual.iter().enumerate() {
                    assert_eq!(
                        value.to_bits(),
                        u32::from_le_bytes(take(&mut expected)),
                        "{name}, {filter}, {workers} workers, committed field {field}"
                    );
                }
                fixtures += 1;
            }
        }
    }
    assert_eq!(fixtures, 64);
    println!("{fixtures} committed render headers match bit-for-bit");
}

fn constrain(point: &mut [f64]) {
    for coordinate in point {
        *coordinate = coordinate.clamp(0.0, 1.0);
    }
}

fn compare_simplex(path: &Path) {
    let capture = fs::read(path).unwrap();
    let mut expected = capture.as_slice();
    let cases = [
        (&[0.75][..], &[-0.2][..], 400, 1e-3, 1.0, false, false),
        (&[-0.5, 0.75], &[0.125, -0.25], 400, 1e-3, 1.0, false, false),
        (
            &[0.95, 0.2, 0.6, 0.1],
            &[1.5, -0.5, 0.4, 0.8],
            100,
            1e-8,
            0.5,
            true,
            false,
        ),
        (
            &[0.25, 0.5, -0.75, 0.125],
            &[-0.4, 0.8, 0.4, 0.8],
            1,
            1e-8,
            1.0,
            false,
            false,
        ),
        (
            &[0.25, 0.5, -0.75, 0.125],
            &[0.0; 4],
            100,
            1e-3,
            1.0,
            false,
            true,
        ),
    ];
    assert_eq!(
        u32::from_le_bytes(take(&mut expected)) as usize,
        cases.len()
    );
    let mut total = 0;
    for (case, (start, target, limit, epsilon, scale, constrained, flat)) in
        cases.into_iter().enumerate()
    {
        assert_eq!(
            i32::from_le_bytes(take(&mut expected)) as usize,
            start.len()
        );
        let evaluations = u32::from_le_bytes(take(&mut expected));
        let mut count = 0;
        let mut point = start.to_vec();
        let iterations = simplex::minimize(
            &mut point,
            epsilon,
            scale,
            limit,
            constrained.then_some(constrain),
            |coordinates| {
                assert!(count < evaluations, "case {case} evaluated too many points");
                let mut terms = [0.0; 4];
                for (axis, (&value, &target)) in coordinates.iter().zip(target).enumerate() {
                    let want = f64::from_le_bytes(take(&mut expected));
                    assert_eq!(
                        value.to_bits(),
                        want.to_bits(),
                        "case {case} evaluation {count} axis {axis}: {value:?} vs {want:?}"
                    );
                    if !flat {
                        let delta = value - target;
                        terms[axis] = (delta * delta) * (axis + 1) as f64;
                    }
                }
                // GCC reduces the four synthetic objective terms in SSE pairs.
                let score = (terms[0] + terms[2]) + (terms[1] + terms[3]);
                let want = f64::from_le_bytes(take(&mut expected));
                assert_eq!(
                    score.to_bits(),
                    want.to_bits(),
                    "case {case} evaluation {count} score"
                );
                count += 1;
                score
            },
        );
        assert_eq!(count, evaluations, "case {case} evaluation count");
        assert_eq!(
            iterations,
            i32::from_le_bytes(take(&mut expected)) as usize,
            "case {case} iterations"
        );
        for coordinate in point {
            assert_eq!(
                coordinate.to_bits(),
                u64::from_le_bytes(take(&mut expected)),
                "case {case} result"
            );
        }
        total += count;
    }
    assert!(expected.is_empty());
    println!(
        "{}: five simplex cases and {total} evaluations match bit-for-bit",
        path.display()
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let directory = PathBuf::from(
        args.next()
            .expect("provide the ashift render capture directory"),
    );
    assert!(args.next().is_none(), "expected one capture directory");
    compare_commits(&directory);
    for workers in [1, 8] {
        compare_simplex(&directory.join(format!("simplex.{workers}.out")));
    }
}
