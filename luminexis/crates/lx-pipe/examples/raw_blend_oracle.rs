// SPDX-License-Identifier: GPL-3.0-or-later
//! Offscreen comparison against the shipped darktable OpenCL capture.

use lx_pipe::gpu::{Core, RawBlendKernels, RawBlendLayout, RawBlendRegion};
use wgpu::util::DeviceExt;

const MASK_CASES: usize = 2;
const BLEND_CASES: usize = 512;
const OPACITY: f32 = 0.73759;

fn upload(device: &wgpu::Device, bytes: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytes,
        usage: wgpu::BufferUsages::STORAGE,
    })
}

fn main() -> std::io::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .expect("missing OpenCL capture path");
    let file = std::fs::read(path)?;
    let (layout, lanes) = match &file[..4] {
        b"LXC1" => (RawBlendLayout::Raw, 1),
        b"LXC4" => (RawBlendLayout::Raw4, 4),
        _ => panic!("unknown OpenCL capture layout"),
    };
    let mut bytes = &file[4..];
    let [width, height, input_width, input_height, x, y] = std::array::from_fn(|_| {
        u32::from_le_bytes(bytes.split_off(..4).unwrap().try_into().unwrap())
    });
    let region = RawBlendRegion {
        extent: [width, height],
        input_width,
        input_offset: [x, y],
    };
    let count = (width * height) as usize;
    let plane = count * size_of::<f32>();
    let blend_plane = plane * lanes;
    let core = Core::headless().expect("offscreen GPU");
    let device = &core.device;
    let kernels = RawBlendKernels::new(device);
    let input = upload(
        device,
        bytes
            .split_off(..(input_width * input_height * 4) as usize * lanes)
            .unwrap(),
    );
    let processed = upload(device, bytes.split_off(..blend_plane).unwrap());
    let form = upload(device, bytes.split_off(..plane).unwrap());
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: blend_plane as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let option = std::env::args_os().nth(2);
    let option = option.as_deref().and_then(std::ffi::OsStr::to_str);
    if matches!(
        option,
        Some("bench" | "bench-fused" | "bench-fused-bind" | "bench-fused-batch")
    ) {
        assert!(bytes.is_empty());
        let weights = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: plane as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let fused = kernels.bind_normal_with_mask(
            device, region, OPACITY, true, false, &input, &processed, &form, &output,
        );
        if option != Some("bench") {
            assert!(matches!(layout, RawBlendLayout::Raw));
        }
        let dispatches = if option == Some("bench-fused-batch") {
            8
        } else {
            1
        };
        let mut samples = Vec::new();
        for i in 0..26 {
            let start = std::time::Instant::now();
            let mut encoder = device.create_command_encoder(&Default::default());
            match option {
                Some("bench-fused" | "bench-fused-batch") => {
                    for _ in 0..dispatches {
                        fused(&mut encoder);
                    }
                }
                Some("bench-fused-bind") => kernels.bind_normal_with_mask(
                    device, region, OPACITY, true, false, &input, &processed, &form, &output,
                )(&mut encoder),
                _ => {
                    kernels.prepare_mask(
                        device,
                        &mut encoder,
                        region.extent,
                        OPACITY,
                        true,
                        &form,
                        &weights,
                    );
                    kernels.blend(
                        device,
                        &mut encoder,
                        region,
                        0x18,
                        layout,
                        &input,
                        &processed,
                        &weights,
                        &output,
                    );
                }
            }
            core.queue.submit([encoder.finish()]);
            core.wait();
            if i >= 5 {
                samples.push(start.elapsed());
            }
        }
        samples.sort_unstable();
        println!(
            "{width}x{height} mask + normal, WGSL {} resident submit-to-finish median {:.3} ms per blend ({dispatches} per submission)",
            option.unwrap(),
            samples[10].as_secs_f64() * 1000.0 / f64::from(dispatches)
        );
        return Ok(());
    }
    let unfused_bytes = MASK_CASES * plane + BLEND_CASES * blend_plane;
    let fused_cases = if lanes == 1 && bytes.len() == unfused_bytes + 4 * plane {
        4
    } else {
        0
    };
    assert_eq!(bytes.len(), unfused_bytes + fused_cases * plane);
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    for (case, invert) in [false, true].into_iter().enumerate() {
        kernels.prepare_mask(
            device,
            &mut encoder,
            region.extent,
            OPACITY,
            invert,
            &form,
            &output,
        );
        encoder.copy_buffer_to_buffer(&output, 0, &staging, (case * plane) as u64, plane as u64);
    }
    for case in 0..BLEND_CASES {
        let mode = (case / 2) as u32 | (((case % 2) as u32) << 31);
        kernels.blend(
            device,
            &mut encoder,
            region,
            mode,
            layout,
            &input,
            &processed,
            &form,
            &output,
        );
        encoder.copy_buffer_to_buffer(
            &output,
            0,
            &staging,
            (MASK_CASES * plane + case * blend_plane) as u64,
            blend_plane as u64,
        );
    }
    for case in 0..fused_cases {
        let fused = kernels.bind_normal_with_mask(
            device,
            region,
            OPACITY,
            case / 2 != 0,
            case % 2 != 0,
            &input,
            &processed,
            &form,
            &output,
        );
        fused(&mut encoder);
        encoder.copy_buffer_to_buffer(
            &output,
            0,
            &staging,
            (unfused_bytes + case * plane) as u64,
            plane as u64,
        );
    }
    core.queue.submit([encoder.finish()]);
    let (send, receive) = std::sync::mpsc::channel();
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |status| {
            send.send(status).unwrap()
        });
    core.wait();
    receive.recv().unwrap().unwrap();
    let packed = staging.slice(..).get_mapped_range().unwrap();
    assert_eq!(packed.len(), bytes.len());
    let mut exact = [0; 3];
    let mut max_error = [0.0f32; 3];
    for (index, (actual, expected)) in packed
        .chunks_exact(4)
        .zip(bytes.chunks_exact(4))
        .enumerate()
    {
        let actual = f32::from_le_bytes(actual.try_into().unwrap());
        let expected = f32::from_le_bytes(expected.try_into().unwrap());
        let (group, case, sample) = if index < MASK_CASES * count {
            (0, index / count, index % count)
        } else if index * size_of::<f32>() >= unfused_bytes {
            let offset = index - unfused_bytes / size_of::<f32>();
            (2, offset / count, offset % count)
        } else {
            let offset = index - MASK_CASES * count;
            (1, offset / (count * lanes), offset % (count * lanes))
        };
        let error = (actual - expected).abs();
        assert!(
            error <= 1.0e-5,
            "group {group} case {case} sample {sample}: {actual} vs {expected} ({error})"
        );
        exact[group] += usize::from(actual.to_bits() == expected.to_bits());
        max_error[group] = max_error[group].max(error);
    }
    for (i, (label, cases)) in [
        ("mask", MASK_CASES),
        ("blend", BLEND_CASES),
        ("fused blend", fused_cases),
    ]
    .into_iter()
    .enumerate()
    {
        if cases == 0 {
            continue;
        }
        println!(
            "{label}: {cases} cases, {} samples, {} bit-exact, maximum absolute error {}",
            cases * count * if i == 0 { 1 } else { lanes },
            exact[i],
            max_error[i]
        );
    }
    Ok(())
}
