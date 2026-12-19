#[path = "../../../../ports/lx-op-toneequal/tests/common/mod.rs"]
mod common;

use lx_op_toneequal::{Roi, commit_params, modify_roi_in, process};
use lx_pipe::gpu::GpuPipe;

#[test]
fn toneequal_fixtures() {
    let mut pipe = GpuPipe::new().unwrap();
    let mut overall_abs = 0.0f32;
    let mut overall_ulp = 0u32;
    let mut count = 0;
    for path in common::fixture_files() {
        let v = common::load(&path);
        let name = common::stem(&path);
        let input = common::f32s(&path.with_extension("in.f32"));
        let (w, h) = (common::width(&v), common::height(&v));
        let params = common::params_of(&v);
        let scale = common::roi_scale(&v);
        let mut data = commit_params(&params);
        let full = v["full_buffer_wh"]
            .as_array()
            .map(|a| (a[0].as_i64().unwrap(), a[1].as_i64().unwrap()))
            .unwrap_or((w as i64, h as i64));
        modify_roi_in(&mut data, full, &Roi::new(0, 0, full.0, full.1, scale));
        assert_eq!(full, (w as i64, h as i64));
        let mut cpu = vec![0.0; input.len()];
        process(&data, &input, &mut cpu, &common::roi(&v)).unwrap();
        let gpu = pipe
            .eval_toneequal(&input, w as u32, h as u32, &params, scale)
            .unwrap();
        assert_eq!(gpu.len(), cpu.len());
        let mut max_abs = 0.0f32;
        let mut max_ulp = 0u32;
        for (&a, &b) in gpu.iter().zip(&cpu) {
            assert!(a.is_finite() && b.is_finite(), "{name}: {a} {b}");
            max_abs = max_abs.max((a - b).abs());
            let ordered = |x: f32| {
                let bits = x.to_bits();
                if bits >> 31 != 0 {
                    !bits
                } else {
                    bits | 0x80000000
                }
            };
            max_ulp = max_ulp.max(ordered(a).abs_diff(ordered(b)));
        }
        println!("{name}: max abs {max_abs:e}, max ULP {max_ulp}");
        overall_abs = overall_abs.max(max_abs);
        overall_ulp = overall_ulp.max(max_ulp);
        count += 1;
    }
    println!("{count} fixtures: max abs {overall_abs:e}, max ULP {overall_ulp}");
    assert_eq!(count, 22);
    assert_eq!(overall_abs, 0.0, "toneequal fixture ceiling");
    assert_eq!(overall_ulp, 0, "toneequal fixture ULP ceiling");
}

/// Full-resolution device timing on the saved Leica linear RGBA capture.
#[test]
#[ignore = "full-resolution GPU benchmark"]
fn toneequal_fixture_timing() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/fixtures/filmicrgb/leica_m10__enable_highlight_reconstruction-1_full.in.f32");
    let input = common::f32s(&path);
    let (w, h) = (5976, 3984);
    assert_eq!(input.len(), (w * h * 4) as usize);
    let mut pipe = GpuPipe::new().unwrap();
    for details in [
        lx_op_toneequal::details::EIGF,
        lx_op_toneequal::details::GUIDED,
        lx_op_toneequal::details::AVG_GUIDED,
    ] {
        let params = lx_op_toneequal::Params {
            details,
            deep_blacks: 1.0,
            blacks: 1.0,
            shadows: 1.0,
            ..Default::default()
        };
        let mut runs = pipe.bench_toneequal(&input, w, h, &params, 1.0, 6).unwrap();
        runs.remove(0);
        runs.sort();
        println!(
            "toneequal details={details} {w}x{h} p50 {:.3} ms, samples {runs:?}",
            runs[2].as_secs_f64() * 1000.0
        );
    }
}

#[test]
fn toneequal_can_be_enabled_and_disabled_per_frame() {
    use lx_op_exposure::Data;
    use lx_op_toneequal::{Params, details};
    use lx_pipe::gpu::Stage;

    let path = common::fixture_files()
        .into_iter()
        .find(|p| common::stem(p) == "guided-average")
        .unwrap();
    let v = common::load(&path);
    let input = common::f32s(&path.with_extension("in.f32"));
    let (w, h) = (common::width(&v) as u32, common::height(&v) as u32);
    let mut pipe = GpuPipe::new().unwrap();
    pipe.upload_rgba(&input, w, h).unwrap();
    pipe.set_exposure(&Data::from_committed(0.0, 0.0, 50.0, -4.0, false))
        .unwrap();
    pipe.run().unwrap();
    let baseline = pipe.read_basecurve().unwrap();
    let params = Params {
        details: details::AVG_GUIDED,
        shadows: 1.0,
        ..Default::default()
    };
    pipe.set_toneequal(&params, 1.0).unwrap();
    assert_eq!(pipe.run().unwrap().stages.first(), Some(&Stage::ToneEqual));
    let filtered = pipe.read_basecurve().unwrap();
    assert_ne!(filtered, baseline);
    assert!(pipe.run().unwrap().stages.is_empty());
    pipe.disable_toneequal();
    assert_eq!(pipe.run().unwrap().stages.first(), Some(&Stage::ToneEqual));
    assert_eq!(pipe.read_basecurve().unwrap(), baseline);
    pipe.set_toneequal(&params, 1.0).unwrap();
    assert_eq!(pipe.run().unwrap().stages.first(), Some(&Stage::ToneEqual));
    assert_eq!(pipe.read_basecurve().unwrap(), filtered);
}
