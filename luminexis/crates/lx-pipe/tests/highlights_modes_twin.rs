//! Small, independent GPU gates for highlights and offline shader validation.
#[path = "../../../../ports/lx-op-highlights/tests/common/mod.rs"]
mod common;
use common::{cases, f32s, ulp_delta};
use lx_op_highlights::{mode, process, Ctx, Data, Params, Roi, opposed::OpposedCache};
use lx_pipe::gpu::GpuPipe;

fn compare(pipe: &mut GpuPipe, label: &str, input: &[f32], data: &Data, ctx: &Ctx, rin: &Roi, rout: &Roi, ceiling: f32) -> (f32, i64) {
    let mut cpu = vec![0.0; rout.samples() * if ctx.filters == 0 { 4 } else { 1 }];
    process(data, ctx, &mut OpposedCache::cold(), rin, input, rout, &mut cpu).unwrap();
    let gpu = pipe.eval_highlights(input, data, ctx, rin, rout).unwrap();
    assert_eq!(gpu.len(), cpu.len(), "{label}");
    let mut abs = 0.0f32;
    let mut ulp = 0;
    for (i, (&a, &b)) in gpu.iter().zip(&cpu).enumerate() {
        assert!(a.is_finite() && b.is_finite(), "{label} lane {i}: {a} vs {b}");
        let err = (a-b).abs();
        abs = abs.max(err);
        ulp = ulp.max(ulp_delta(a,b).abs());
        if ceiling == 0.0 { assert_eq!(a.to_bits(), b.to_bits(), "{label} lane {i}"); }
        else { assert!(err <= ceiling, "{label} lane {i}: {a} vs {b}, abs {err:e}"); }
    }
    eprintln!("{label}: max abs {abs:e}, max ULP {ulp}");
    (abs, ulp)
}

#[test]
fn highlights_clip_fixtures() {
    let mut pipe = GpuPipe::new().unwrap();
    let mut count = 0;
    for c in cases().into_iter().filter(|c| c.synthetic() && c.params().mode == mode::CLIP) {
        let roi = Roi::new(0,0,c.width(),c.height());
        let input = f32s(&c.path.with_extension("in.f32"));
        compare(&mut pipe, &c.name, &input[..roi.samples()], &Data {params:c.params()}, &c.ctx(), &roi, &roi, 0.0);
        count += 1;
    }
    assert_eq!(count,5);
    let data = Data {params: Params { mode:mode::CLIP, clip:0.75, ..Params::default() }};
    let roi = Roi::new(0,0,3,2);
    let rgba = [0.2,2.0,0.4,9.0,0.1,0.1,0.1,0.1,1.0,1.0,1.0,3.0,0.0,0.5,2.0,0.25,0.8,0.2,0.2,4.0,0.3,0.3,0.3,0.9];
    compare(&mut pipe,"active RGBA clip",&rgba,&data,&Ctx::mosaic(0),&roi,&roi,0.0);
    let mut ctx = Ctx::mosaic(0xb4);
    ctx.late_correction = true;
    ctx.d65 = [2.0,1.0,1.0,1.0];
    ctx.as_shot = [1.0,1.0,2.0,1.0];
    let rin = Roi::new(0,0,40,20);
    let rout = Roi::new(-2,1,40,20);
    compare(&mut pipe,"active shifted mosaic clip",&vec![5.0;rin.samples()],&data,&ctx,&rin,&rout,0.0);
}

#[test]
fn highlights_lch_and_inpaint_fixtures_and_active_probes() {
    let mut pipe = GpuPipe::new().unwrap();
    let cref = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/lx-op-highlights/cref");
    for selected in [mode::LCH,mode::INPAINT] {
        let mut count = 0;
        let mut abs = 0.0f32;
        let mut ulp = 0;
        for c in cases().into_iter().filter(|c| c.synthetic() && c.params().mode == selected) {
            let roi = Roi::new(0,0,c.width(),c.height());
            let paths = [c.path.with_extension("in.f32"),cref.join(format!("{}.active.in.f32",c.name))];
            for path in paths {
                let input = f32s(&path);
                let (a,u) = compare(&mut pipe, &path.display().to_string(), &input[..roi.samples()], &Data {params:c.params()}, &c.ctx(), &roi, &roi, 1e-6);
                abs = abs.max(a);
                ulp = ulp.max(u);
                count += 1;
            }
        }
        assert_eq!(count,4,"mode {selected}");
        eprintln!("mode {selected}: {count} comparisons, max abs {abs:e}, max ULP {ulp}");
    }
}

fn hybrid_gate(selected: i32, expected: usize, ceiling: f32) {
    let mut pipe = GpuPipe::new().unwrap();
    let cref = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/lx-op-highlights/cref");
    let mut count = 0;
    for c in cases().into_iter().filter(|c| c.synthetic() && c.params().mode == selected) {
        let roi = Roi::new(0,0,c.width(),c.height());
        for path in [c.path.with_extension("in.f32"),cref.join(format!("{}.active.in.f32",c.name))] {
            let input = f32s(&path);
            compare(&mut pipe, &path.display().to_string(), &input[..roi.samples()],
                &Data {params:c.params()}, &c.ctx(), &roi, &roi, ceiling);
            count += 1;
        }
    }
    assert_eq!(count, expected);
}

#[test]
fn laplacian_hybrid_fixtures_and_active_probes() { hybrid_gate(mode::LAPLACIAN, 22, 1e-5); }

#[test]
fn segmentation_hybrid_fixtures_and_active_probes() { hybrid_gate(mode::SEGMENTS, 76, 0.0); }

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn highlights_shaders_validate_offline() {
    let scratch = test_support::scratch("highlights-spv-");
    let shaders: &[(&str,&str,&[&str],&str)] = &[
        ("clip",include_str!("../src/gpu/highlights_clip.wgsl"), &["cs"], "vulkan1.0"),
        ("opposed",concat!(include_str!("../src/gpu/ucrt_math.wgsl"), include_str!("../src/gpu/highlights.wgsl")), &["mask_pixels","dilate","gather","compact","reduce","fold","reconstruct","clear_mask"], "spv1.0"),
        ("modes",include_str!("../src/gpu/highlights_modes.wgsl"), &["lch","inpaint"], "vulkan1.0"),
        ("laplacian IO",include_str!("../src/gpu/highlights_laplacian_io.wgsl"), &["interpolate","horizontal","vertical","downsample","remosaic"], "vulkan1.0"),
        ("wavelet",include_str!("../src/gpu/highlights_laplacian_blur.wgsl"), &["cs"], "vulkan1.0"),
        ("guide",include_str!("../src/gpu/highlights_laplacian_guide.wgsl"), &["cs"], "vulkan1.0"),
        ("morphology",include_str!("../src/gpu/highlights_morphology.wgsl"), &["cs"], "vulkan1.0"),
        ("candidate",include_str!("../src/gpu/highlights_candidate.wgsl"), &["cs"], "vulkan1.0"),
        ("recovery Gaussian",include_str!("../src/gpu/highlights_recovery_gauss.wgsl"), &["cs"], "vulkan1.0"),
        ("rawprepare",include_str!("../src/gpu/rawprepare.wgsl"), &["cs"], "vulkan1.0"),
        ("temperature",include_str!("../src/gpu/temperature.wgsl"), &["cs"], "vulkan1.0"),
        ("colorin",concat!(include_str!("../src/gpu/ucrt_math.wgsl"), include_str!("../src/gpu/colorin.wgsl")), &["cs"], "vulkan1.0"),
    ];
    for &(name,source,entries,target) in shaders {
        let module = naga::front::wgsl::parse_str(source).unwrap();
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap();
        for &entry in entries {
            let words = naga::back::spv::write_vec(&module,&info,&naga::back::spv::Options::default(),Some(&naga::back::spv::PipelineOptions {shader_stage:naga::ShaderStage::Compute,entry_point:entry.into()})).unwrap();
            if let Some(validator) = std::env::var_os("LX_SPIRV_VAL") {
                let path = scratch.path().join(format!("{name}-{entry}.spv"));
                let bytes: Vec<_> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
                test_support::io_retry(|| std::fs::write(&path, &bytes)).unwrap();
                let output = std::process::Command::new(validator).args(["--target-env",target]).arg(&path).output().unwrap();
                test_support::io_retry(|| std::fs::remove_file(&path)).unwrap();
                assert!(output.status.success(),"{name}/{entry}: {}",String::from_utf8_lossy(&output.stderr));
            }
        }
    }
}

#[path="../examples/highlights_timing/mod.rs"]
mod timing;
#[test]
#[ignore = "full-frame GPU timing; run only after submission safety and small parity gates"]
fn highlights_modes_full_resolution_timing() { timing::run(); }
