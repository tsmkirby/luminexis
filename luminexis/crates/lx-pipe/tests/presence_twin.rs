use lx_pipe::gpu::GpuPipe;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

fn floats(path: &Path) -> Vec<f32> {
    fs::read(path)
        .unwrap()
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
        .collect()
}

#[test]
fn presence_twins_against_shipped_opencl() {
    let dir = PathBuf::from(std::env::var_os("P534_ORACLE_DIR").expect(
        "set P534_ORACLE_DIR to captures from tools/module_oracle/p534_capture.py --opencl",
    ));
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let mut failures = Vec::new();
    for (name, w, h, scale, fw, fh) in [
        ("atrous-curves", 67, 53, 1.0, 257, 191),
        ("atrous-fit", 49, 33, 0.25, 257, 191),
        ("atrous-tiny", 5, 3, 1.0, 5, 3),
        ("hazeremoval-adaptive", 67, 53, 0.25, 257, 191),
        ("hazeremoval-legacy", 67, 53, 0.25, 257, 191),
        ("hazeremoval-tiles", 529, 41, 1.0, 529, 41),
    ] {
        let stem = dir.join(name);
        let input = floats(&stem.with_extension("in.f32"));
        let expected = floats(&stem.with_extension("opencl.f32"));
        let blob = fs::read(stem.with_extension("params")).unwrap();
        let mut run = || {
            if name.starts_with("atrous") {
                let frame = lx_op_atrous::Frame {
                    width: w,
                    height: h,
                    full_width: fw,
                    full_height: fh,
                    scale,
                    input_scale: 1.0,
                };
                let params = lx_op_atrous::Params::from_history(2, &blob).unwrap();
                pipe.eval_atrous(&input, &params, frame).unwrap()
            } else {
                let params = lx_op_hazeremoval::Params::from_history(3, &blob).unwrap();
                pipe.eval_hazeremoval(&input, w as u32, h as u32, params, scale, 1.0)
                    .unwrap()
            }
        };
        let _cold = run();
        let time = Instant::now();
        let actual = run();
        let elapsed = time.elapsed();
        assert_eq!(actual.len(), expected.len());
        let max = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| {
                let err = (a - b).abs();
                assert!(err.is_finite(), "{name}: nonfinite values {a} and {b}");
                err
            })
            .fold(0.0, f32::max);
        eprintln!(
            "{name}, {} lanes, max abs {max:e}, upload + compute + readback {:.3} ms",
            actual.len(),
            elapsed.as_secs_f64() * 1e3
        );
        if max > 1e-5 {
            failures.push(format!("{name}: max abs {max:e} exceeds 1e-5"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
