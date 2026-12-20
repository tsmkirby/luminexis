#[path = "../../../../ports/lx-op-highlights/tests/common/mod.rs"]
mod common;

use lx_op_highlights::{mode, process, Data, Roi, opposed::OpposedCache};
use lx_pipe::gpu::GpuPipe;

#[test]
fn highlights_lch_and_inpaint_fixtures_and_active_probes() {
    let mut pipe = GpuPipe::new().unwrap();
    eprintln!("pipe ready");
    let cref = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/lx-op-highlights/cref");
    let mut counts = [0; 6];
    let mut max_abs = [0.0f32; 6];
    let mut max_ulp = [0u32; 6];
    for c in common::cases().into_iter().filter(|c| c.synthetic() && matches!(c.params().mode, mode::LCH | mode::INPAINT)) {
        let data = Data { params: c.params() };
        let m = data.mode() as usize;
        let ctx = c.ctx();
        let roi = Roi::new(0, 0, c.width(), c.height());
        for path in [c.path.with_extension("in.f32"), cref.join(format!("{}.active.in.f32", c.name))] {
            let input = common::f32s(&path);
            let mut cpu = vec![0.0; roi.samples()];
            process(&data, &ctx, &mut OpposedCache::cold(), &roi, &input, &roi, &mut cpu).unwrap();
            eprintln!("dispatch {}", c.name);
            let gpu = pipe.eval_highlights(&input, &data, &ctx, &roi, &roi).unwrap();
            assert_eq!(gpu.len(), cpu.len());
            for (&a, &b) in gpu.iter().zip(&cpu) {
                assert!(a.is_finite() && b.is_finite());
                max_abs[m] = max_abs[m].max((a-b).abs());
                let ordered = |v: f32| {
                    let bits = v.to_bits();
                    if bits >> 31 != 0 { !bits } else { bits | 0x8000_0000 }
                };
                max_ulp[m] = max_ulp[m].max(ordered(a).abs_diff(ordered(b)));
            }
            counts[m] += 1;
            eprintln!("{} {:?}: max abs {:e}, ULP {}", c.name, path.file_name(), max_abs[m], max_ulp[m]);
        }
    }
    for m in [1, 2] {
        assert_eq!(counts[m], 4);
        assert!(max_abs[m] <= 1e-6, "mode {m}: max abs {:e}", max_abs[m]);
    }
}

// This gate runs without creating a device or submitting any GPU work.
#[test]
fn highlights_shaders_validate_offline() {
    for source in [
        include_str!("../src/gpu/highlights_modes.wgsl"),
        include_str!("../src/gpu/highlights.wgsl"),
    ] {
        let module = naga::front::wgsl::parse_str(source).expect("WGSL parse");
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        ).validate(&module).expect("WGSL validation");
        for entry in &module.entry_points {
            naga::back::spv::write_vec(
                &module, &info, &naga::back::spv::Options::default(),
                Some(&naga::back::spv::PipelineOptions {
                    shader_stage: entry.stage,
                    entry_point: entry.name.clone(),
                }),
            ).expect("offline SPIR-V lowering");
        }
    }
}

/// Run explicitly only after the small GPU parity tests and the full-resolution
/// submission safety review pass. This uses the captured M10 window as a
/// repeating mosaic at the actual full-frame dimensions.
#[test]
#[ignore = "full-resolution GPU timing; requires successful small parity and safety gates"]
fn highlights_modes_full_resolution_timing() {
    highlights_timing::run();
}

#[path = "../examples/highlights_timing/mod.rs"]
mod highlights_timing;
