use lx_grade::{GradeV1, Handle};
use lx_pipe::gpu::{encode_rgba8, EncodeLut, GpuPipe, Stage};

#[test]
#[ignore = "explicit GPU safety gate after the isolated probes pass"]
fn grade_persistent_graph_gpu_gate() {
    let input: Vec<f32> = (0..64)
        .flat_map(|i| {
            let x = 0.01 + i as f32 / 100.0;
            [x, x * 0.8, x * 0.6, 1.0]
        })
        .collect();
    let mut pipe = GpuPipe::new().unwrap();
    pipe.upload_rgba(&input, 8, 8).unwrap();
    pipe.run().unwrap();
    let baseline = pipe.read_display().unwrap();
    let mapped = pipe.read_sigmoid().unwrap();
    let mut grade = GradeV1::default();
    grade.handles[1] = Handle { hue: 90.0, radius: 0.5, luminance: 0.0 };
    pipe.set_grade(grade);
    let report = pipe.run().unwrap();
    assert_eq!(report.stages, [Stage::Agx, Stage::Filmic, Stage::Grade, Stage::Display]);
    let mut linear = vec![0.0; mapped.len()];
    lx_grade::process(&mapped, &mut linear, &grade);
    let mut expected = vec![0; mapped.len()];
    encode_rgba8(&linear, &EncodeLut::new(), &mut expected);
    let display = pipe.read_display().unwrap();
    assert_ne!(display, baseline);
    assert_eq!(display.len(), expected.len());
    assert!(display.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1));
    pipe.set_grade(GradeV1::default());
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), baseline);
    assert_eq!(pipe.uploads(), 1);
}
