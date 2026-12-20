//! Compare all four lanes, including tile seams and the linear border.
use lx_pipe::gpu::{Core, GpuPipe, Stage, XTrans, XTransMode};
use std::path::Path;

#[path = "../examples/xtrans_raw/mod.rs"]
mod xtrans_raw;

const PATTERN: &[u8; 36] = b"102120211011011211120102011211211011";

fn phase(dy: usize, dx: usize) -> XTrans {
    std::array::from_fn(|y| {
        std::array::from_fn(|x| PATTERN[((y + dy) % 6) * 6 + (x + dx) % 6] - b'0')
    })
}

fn test_pipe() -> GpuPipe {
    if std::env::var_os("LX_P480_WGSL").is_none() {
        return GpuPipe::new().expect("headless wgpu device");
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
        .into_iter()
        .find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::DiscreteGpu)
        .expect("discrete Vulkan adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .unwrap();
    GpuPipe::with_core(Core::from_device(device, queue, adapter.get_info())).unwrap()
}

fn compare(
    pipe: &mut GpuPipe,
    input: &[f32],
    width: u32,
    height: u32,
    cfa: &XTrans,
    mode: XTransMode,
    label: &str,
) {
    let actual = pipe.eval_xtrans(input, width, height, cfa, mode).unwrap();
    let mut expected = vec![0.0; actual.len()];
    let kernel: fn(&mut [f32], &[f32], usize, usize, &XTrans) = match mode {
        XTransMode::Vng => lx_op_demosaic_xtrans::vng,
        XTransMode::Markesteijn1 => lx_op_demosaic_xtrans::markesteijn_1pass,
        XTransMode::Markesteijn3 => lx_op_demosaic_xtrans::markesteijn_3pass,
        XTransMode::FdcHybrid => lx_op_demosaic_xtrans::fdc_hybrid,
        XTransMode::FdcPure => lx_op_demosaic_xtrans::fdc_pure,
        XTransMode::Dual => |out, input, w, h, cfa| {
            lx_op_demosaic_xtrans::markesteijn_3pass_dual(out, input, w, h, cfa, Default::default())
        },
    };
    kernel(&mut expected, input, width as usize, height as usize, cfa);
    let mut max = 0.0f32;
    let mut different = 0;
    let mut first = None;
    for (i, (&cpu, &gpu)) in expected.iter().zip(&actual).enumerate() {
        let error = (cpu - gpu).abs();
        if !error.is_finite() || error > 1e-5 {
            first.get_or_insert((
                i / 4 % width as usize,
                i / 4 / width as usize,
                i % 4,
                cpu,
                gpu,
            ));
        }
        max = max.max(error);
        different += usize::from(cpu.to_bits() != gpu.to_bits());
    }
    eprintln!(
        "{label} {mode:?} max={max:.9} different={different}/{}",
        actual.len()
    );
    assert!(
        first.is_none(),
        "{label} {mode:?} first failure (x,y,lane,cpu,gpu) {first:?}"
    );
}

#[test]
fn xtrans_all_phases_and_tile_seams() {
    let mut pipe = test_pipe();
    for mode in XTransMode::ALL {
        for dy in 0..6 {
            for dx in 0..6 {
                let cfa = phase(dy, dx);
                let (w, h) = (219u32, 233u32);
                let input = (0..w * h)
                    .map(|p| {
                        let x = p % w;
                        let y = p / w;
                        let noise = (p.wrapping_mul(2_654_435_761) >> 24) as f32 / 4096.0;
                        (x as f32 / 512.0
                            + y as f32 / 1024.0
                            + if x < 96 { 0.0 } else { 0.375 }
                            + noise
                            + 0.03 * f32::from(cfa[y as usize % 6][x as usize % 6])
                            - 0.125)
                            .min(0.72)
                    })
                    .collect::<Vec<_>>();
                compare(
                    &mut pipe,
                    &input,
                    w,
                    h,
                    &cfa,
                    mode,
                    &format!("phase {dy},{dx}"),
                );
            }
        }
    }
}

#[test]
fn xtrans_dual_small() {
    let (w, h) = (39, 41);
    let input = (0u32..w * h)
        .map(|p| (p.wrapping_mul(2_654_435_761) >> 24) as f32 / 512.0)
        .collect::<Vec<_>>();
    compare(&mut test_pipe(), &input, w, h, &phase(5, 3), XTransMode::Dual, "small");
}

#[test]
fn xtrans_fdc_small() {
    let (w, h) = (39, 41);
    let input = (0u32..w * h)
        .map(|p| (p.wrapping_mul(2_654_435_761) >> 24) as f32 / 512.0 - 0.125)
        .collect::<Vec<_>>();
    let mut pipe = test_pipe();
    for mode in [XTransMode::FdcHybrid, XTransMode::FdcPure] {
        compare(&mut pipe, &input, w, h, &phase(5, 3), mode, "small");
    }
}

#[test]
fn native_xtrans_method_edits_keep_the_source_resident() {
    let (w, h) = (137, 135);
    let input: Vec<_> = (0u32..w * h)
        .map(|p| (p.wrapping_mul(2_654_435_761) >> 24) as f32 / 512.0)
        .collect();
    let mut pipe = test_pipe();
    pipe.upload_native_xtrans(&input, w, h, phase(1, 2), Default::default())
        .unwrap();
    assert!(pipe.run().unwrap().stages.contains(&Stage::Demosaic));
    let first = pipe.read_display().unwrap();
    pipe.set_native_demosaicing_method(XTransMode::Markesteijn1 as i32)
        .unwrap();
    assert!(pipe.run().unwrap().stages.is_empty());
    pipe.set_native_demosaicing_method(XTransMode::Vng as i32)
        .unwrap();
    assert!(pipe.run().unwrap().stages.contains(&Stage::Demosaic));
    assert_ne!(first, pipe.read_display().unwrap());
    for mode in [XTransMode::Dual, XTransMode::FdcHybrid, XTransMode::FdcPure] {
        if mode == XTransMode::FdcPure {
            pipe.set_native_xtrans_mode(mode).unwrap();
        } else {
            pipe.set_native_demosaicing_method(mode.method()).unwrap();
        }
        assert!(pipe.run().unwrap().stages.contains(&Stage::Demosaic));
        assert_eq!(pipe.read_display().unwrap().len(), first.len());
    }
    assert_eq!(pipe.uploads(), 1);
}

#[test]
fn native_xtrans_raw_prefix_uses_the_decoded_cfa() {
    use lx_op_rawprepare::{Call, Ctx, Data};
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (w, h) = (139, 141);
    let cfa = phase(2, 3);
    let input: Vec<_> = (0..w * h).map(|p| 64.0 + (p % 403) as f32).collect();
    let rawprepare = Data {
        crop: [0; 4],
        sub: [64.0; 4],
        div: [1024.0; 4],
        black: 64,
        white: 1088,
        apply_gainmaps: false,
    };
    let temperature = lx_op_temperature::Data {
        coeffs: [1.25, 1.0, 1.5, 1.0],
        preset: 0,
    };
    let highlights = lx_op_highlights::Data {
        params: lx_op_highlights::Params {
            mode: lx_op_highlights::mode::CLIP,
            clip: 1.0,
            ..Default::default()
        },
    };
    let mut ctx = lx_op_highlights::Ctx::mosaic(9);
    ctx.xtrans = cfa;
    pipe.upload_native_raw(
        &input,
        &rawprepare,
        &Call::new(w, h, w, [0, 0]),
        &Ctx::plain(),
        &temperature,
        &highlights,
        &ctx,
        1.5,
        Default::default(),
    )
    .unwrap();
    assert_eq!(
        pipe.run().unwrap().stages[..4],
        [
            Stage::RawPrepare,
            Stage::Temperature,
            Stage::Highlights,
            Stage::Demosaic
        ]
    );
    let from_raw = pipe.read_display().unwrap();
    let prepared: Vec<_> = input
        .iter()
        .enumerate()
        .map(|(p, &sample)| {
            let color = cfa[p / w % 6][p % w % 6] as usize;
            ((sample - 64.0) / 1024.0) * temperature.coeffs[color]
        })
        .collect();
    pipe.upload_native_xtrans(&prepared, w as u32, h as u32, cfa, Default::default())
        .unwrap();
    pipe.run().unwrap();
    assert_eq!(from_raw, pipe.read_display().unwrap());
}

#[test]
#[ignore = "full real X-T5 mosaic requires LX_XTRANS_RAW or the local corpus RAF"]
fn xtrans_full_xt5() {
    let path = std::env::var_os("LX_XTRANS_RAW").unwrap_or_else(|| xtrans_raw::XT5.into());
    let (input, w, h, cfa) = xtrans_raw::decode(Path::new(&path));
    let mut pipe = test_pipe();
    for mode in XTransMode::ALL {
        compare(&mut pipe, &input, w, h, &cfa, mode, "X-T5");
    }
}
